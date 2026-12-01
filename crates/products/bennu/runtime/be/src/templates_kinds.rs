//! Each kind's context out of what the backend knows, and where its output goes — for the kinds that need
//! no more than a name, a class or the Spring model. The configuration class is [`crate::config_class`]'s;
//! the DTO Lab's tests, [`crate::dtolab`]'s. Called through [`crate::templates_render::render_request`].
//!
//! A kind whose output is Java renders with [`render_code`], which also says what the output imports; each kind
//! puts those where its output goes — see [`crate::templates_imports`].

use std::path::Path;

use bennu_lsp::prelude::parse_snippet;
use bennu_proto::prelude::SnippetStop;
use bennu_templates::prelude::{
    insert_members, render_code, render_with, ClassTemplateContext, ConfigPropertiesContext, ConfigProperty,
    Directives, EntityContext, EntityFieldContext, LiveContext, NewFileContext, PostfixApplicability, PostfixTemplateContext, Template,
};

use crate::frameworks::FrameworkService;
use crate::templates_facts::{facts_at, facts_for};
use crate::templates_imports::{import_edits, imports_note, with_imports};
use crate::templates_render::{class_of, ensure_relative_name, java_source_of, RenderArgs, Rendered};

/// A directive that reads as yes. Written out rather than "anything but empty", so a
/// `bennu.stops: later` in somebody's notes does not turn the snippet grammar on.
fn truthy(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("true" | "yes" | "on" | "1"))
}

/// `directory` + `name` with one separator style — the forward slashes the rest of the project's paths use —
/// instead of whatever mix `format!("{a}/{b}")` leaves on Windows.
fn joined(directory: &str, name: &str) -> String {
    Path::new(directory).join(name).to_string_lossy().replace('\\', "/")
}

/// A New file template, for the name typed in a directory. `bennu.file` can name the file.
pub(crate) fn new_file(args: &RenderArgs, template: &Template) -> Result<Rendered, String> {
    let directory = args.directory.as_deref().ok_or("A new file needs `directory`")?;
    let directory = directory.trim_end_matches(['/', '\\']);
    let typed = args.name.as_deref().unwrap_or("NewFile");
    let context = NewFileContext::new(Path::new(directory), typed, &template.extension);
    ensure_relative_name(&context.file_name)?;
    let facts = facts_at(&args.root, &joined(directory, &context.file_name));
    let parameters = args.parameters.as_ref();
    let output = render_code(&template.text, &context, &facts, parameters)?;
    let file_name = match Directives::read(&template.text).get("file") {
        Some(pattern) => render_with(pattern, &context, &facts, parameters)?.trim().to_string(),
        None => context.file_name.clone(),
    };
    // A `bennu.file` pattern is rendered from the typed name, so it is checked after rendering.
    ensure_relative_name(&file_name)?;
    let path = joined(directory, &file_name);
    let text = with_imports(&path, output.text, &output.imports);
    Ok(Rendered::file(&template.name, text, path, Vec::new()))
}

/// A template run on a class: members inserted into it, a file beside it, or text — `bennu.output` says
/// which, `members` when it does not.
pub(crate) fn class(args: &RenderArgs, template: &Template) -> Result<Rendered, String> {
    let (file, source) = java_source_of(args)?;
    // The class's file for naming: members go into it, and a file beside it is in the same part of the project.
    let facts = facts_at(&args.root, &file);
    let class = class_of(args, &file, &source)?;
    let path_in_file = class.path_in_file.clone();
    let context = ClassTemplateContext::new(class, &file);
    let parameters = args.parameters.as_ref();
    let output = render_code(&template.text, &context, &facts, parameters)?;
    let directives = Directives::read(&template.text);
    match directives.get("output").unwrap_or("members") {
        "file" => {
            let pattern = directives
                .get("file")
                .ok_or("A template with `bennu.output: file` names the file with `bennu.file: …`")?;
            let relative = render_with(pattern, &context, &facts, parameters)?;
            let path = format!("{}/{}", context.directory, relative.trim().trim_start_matches('/'));
            let text = with_imports(&path, output.text, &output.imports);
            Ok(Rendered::file(&template.name, text, path, Vec::new()))
        }
        "text" => Ok(Rendered::text(&template.name, output.text, imports_note(&output.imports).into_iter().collect())),
        _ => {
            let mut insertion = insert_members(&source, Some(&path_in_file), &output.text)?;
            // Asked for, never assumed: a template that writes `${spring.datasource.url}` into a
            // class would have it silently eaten by the snippet grammar. Parsed after the members
            // have been re-indented, so the stops are offsets into the text that actually lands.
            let stops = match truthy(directives.get("stops")) {
                false => Vec::new(),
                true => {
                    let parsed = parse_snippet(&insertion.text);
                    insertion.text = parsed.text;
                    parsed
                        .stops
                        .into_iter()
                        .map(|s| SnippetStop { start: s.start, end: s.end, group: s.index })
                        .collect()
                }
            };
            Ok(Rendered {
                output: "members".to_string(),
                file: Some(file),
                exists: true,
                template: template.name.clone(),
                import_edits: import_edits(&source, &output.imports),
                text: output.text,
                insertion: Some(insertion),
                insertion_stops: stops,
                notes: Vec::new(),
                source_lines: None,
            })
        }
    }
}

/// The keys a `@ConfigurationProperties` class binds, from the Spring model, as text for a property file.
pub(crate) fn config_properties(args: &RenderArgs, template: &Template) -> Result<Rendered, String> {
    let facts = facts_for(&args.root);
    let (file, source) = java_source_of(args)?;
    let class = class_of(args, &file, &source)?;
    let prefix = class
        .annotations
        .iter()
        .find(|a| a.name == "ConfigurationProperties")
        .and_then(|a| a.attributes.get("prefix").or_else(|| a.attributes.get("value")))
        .cloned()
        .ok_or("The class at the caret is not a @ConfigurationProperties class with a prefix")?;
    let properties: Vec<ConfigProperty> = FrameworkService::global()
        .config_bindings(&args.root)
        .iter()
        .filter(|b| b.root_prefix == prefix)
        .map(|b| ConfigProperty::new(&b.path, &prefix, &b.field, &b.owner_fqcn, &b.type_text))
        .collect();
    let mut notes = Vec::new();
    if properties.is_empty() {
        notes.push(format!(
            "No key binds under `{prefix}` — the class has no fields yet, or the Spring model is still being built."
        ));
    }
    let context = ConfigPropertiesContext::new(&prefix, &class.name, &class.fqn, properties);
    let text = render_with(&template.text, &context, &facts, args.parameters.as_ref())?;
    Ok(Rendered::text(&template.name, text, notes))
}

/// An entity for a database table, written into `directory`.
///
/// Its whole context comes as `parameters`, laid over a sample: Generate entity in Picus decides every
/// column's type, annotation and association, the constructors JPA needs and the imports, and sends them —
/// the template only lays them out. Without parameters the sample itself is rendered, so Settings ›
/// Templates has an entity to preview.
pub(crate) fn entity(args: &RenderArgs, template: &Template) -> Result<Rendered, String> {
    let directory = args.directory.as_deref().unwrap_or(&args.root).trim_end_matches(['/', '\\']);
    let context = sample_entity(args.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Customer"));
    let parameters = args.parameters.as_ref();
    let facts = facts_at(&args.root, &joined(directory, &format!("{}.java", context.name)));
    let output = render_code(&template.text, &context, &facts, parameters)?;
    let file_name = match Directives::read(&template.text).get("file") {
        Some(pattern) => render_with(pattern, &context, &facts, parameters)?.trim().to_string(),
        None => format!("{}.java", context.name),
    };
    ensure_relative_name(&file_name)?;
    let path = joined(directory, &file_name);
    let text = with_imports(&path, output.text, &output.imports);
    Ok(Rendered::file(&template.name, text, path, Vec::new()))
}

/// A small entity with an id, two columns and its accessors written — what an entity template previews on.
fn sample_entity(name: &str) -> EntityContext {
    let field = |field: &str, pascal: &str, type_name: &str, column: &str, annotations: &[&str], id: bool| EntityFieldContext {
        name: field.to_string(),
        pascal: pascal.to_string(),
        type_name: type_name.to_string(),
        annotations: annotations.iter().map(|a| a.to_string()).collect(),
        column: column.to_string(),
        id,
        ..EntityFieldContext::default()
    };
    let table = bennu_templates::prelude::snake(name);
    EntityContext {
        name: name.to_string(),
        package: "com.example.model".to_string(),
        imports: ["Column", "Entity", "Id", "Table"].iter().map(|n| format!("jakarta.persistence.{n}")).collect(),
        annotations: vec!["@Entity".to_string(), format!("@Table(name = \"{table}\")")],
        fields: vec![
            field("id", "Id", "Long", "id", &["@Id", "@Column(name = \"id\")"], true),
            field("fullName", "FullName", "String", "full_name", &["@Column(name = \"full_name\", nullable = false, length = 120)"], false),
            field("email", "Email", "String", "email", &["@Column(name = \"email\")"], false),
        ],
        table,
        ..EntityContext::default()
    }
    .dated()
}

/// An abbreviation, as it would expand in the file it is typed in.
pub(crate) fn live(args: &RenderArgs, template: &Template) -> Result<Rendered, String> {
    let (file, source) = java_source_of(args)?;
    let facts = facts_at(&args.root, &file);
    let context = LiveContext::new(&file, &source);
    let output = render_code(&template.text, &context, &facts, args.parameters.as_ref())?;
    let mut notes = vec!["An abbreviation expands in the editor, where Tab walks its $1, $2 stops.".to_string()];
    if !output.imports.is_empty() {
        notes.push("Typed in a file, it adds the imports it needs.".to_string());
    }
    Ok(Rendered::text(&template.name, output.text, notes))
}

/// A postfix template, as it would expand after a sample value — `orders`, a `List<Order>` — typed in the
/// file given when there is one. The value is the preview's to invent, since none is being typed after;
/// parameters change it (`{"expr": "ids", "type": "int[]"}`).
pub(crate) fn postfix(args: &RenderArgs, template: &Template) -> Result<Rendered, String> {
    // Read first, so a mistake in `bennu.applies` is what the preview shows — it is what keeps the template
    // out of the popup.
    PostfixApplicability::read(&template.text)?;
    let opened = java_source_of(args).ok();
    let typed_in = opened.as_ref().map(|(file, source)| (file.as_str(), source.as_str()));
    let facts = match typed_in {
        Some((file, _)) => facts_at(&args.root, file),
        None => facts_for(&args.root),
    };
    let level = match facts.project.java {
        0 => bennu_intel::prelude::POSTFIX_LEGACY_LEVEL,
        known => known,
    };
    let context = PostfixTemplateContext::sample(typed_in, level);
    let output = render_code(&template.text, &context, &facts, args.parameters.as_ref())?;
    let directives = Directives::read(&template.text);
    let applies = directives.list("applies");
    let mut offered = match applies.is_empty() {
        true => "Offered after the dot of any value".to_string(),
        false => format!("Offered after the dot of: {}", applies.join(", ")),
    };
    if let Some(level) = directives.get("level") {
        offered.push_str(&format!(", from Java {level}"));
    }
    let mut notes = vec![
        format!("{offered}. It replaces the value, and Tab walks its $1, $2 stops."),
    ];
    if !output.imports.is_empty() || !context.implied_imports(&output.text).is_empty() {
        notes.push("Typed in a file, it adds the imports it needs.".to_string());
    }
    Ok(Rendered::text(&template.name, output.text, notes))
}
