//! What every code template reads about where it is used — `project` and `style` — for a project root.
//!
//! The shape and the rules are `bennu-templates`' ([`bennu_templates::facts`], [`bennu_templates::requires`]).
//! This is where the answers come from: the Java level the index read, the classpath Maven resolved (the
//! same coordinates the capabilities are recognised by, so "has Lombok" means one thing everywhere), and
//! the two Code Style pages — Java's and Rust's.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use bennu_templates::prelude::{NamingFacts, ProjectFacts, RustStyleFacts, StyleFacts, TemplateFacts};

use crate::index_service::IndexService;

/// How long an answer is reused. Abbreviations ask on keystrokes, and a classpath or a setting that changed
/// a moment ago is not worth reading the local repository again for each of them.
const FRESH: Duration = Duration::from_secs(3);

/// `project` and `style` for templates rendered in the project at `root`.
pub(crate) fn facts_for(root: &str) -> TemplateFacts {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, TemplateFacts)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((at, facts)) = cache.lock().ok().and_then(|c| c.get(root).cloned()) {
        if at.elapsed() < FRESH {
            return facts;
        }
    }
    let facts = read(root);
    if let Ok(mut c) = cache.lock() {
        c.insert(root.to_string(), (Instant::now(), facts.clone()));
    }
    facts
}

fn read(root: &str) -> TemplateFacts {
    let java = IndexService::global().jdk_version_of(root).map(|v| crate::dtolab::java_major(&v)).unwrap_or(0);
    let coordinates = crate::capabilities::resolved_dependencies(Path::new(root));
    let resolved = !coordinates.is_empty();
    let project = ProjectFacts::new(java, coordinates, resolved);
    let config = bennu_core::config::load();
    let style = StyleFacts {
        final_params: config.java_final_params,
        lombok_val: config.java_lombok_val && project.version_of("org.projectlombok:lombok").is_some(),
        // A level not known yet (`0`) is not 10: `var` in a Java 8 project is a compile error, a type is not.
        local_var: config.java_local_var && project.java >= 10,
        // The arrow form is Java 14: before it, the colon form compiles and the arrow does not.
        switch_with_return: config.java_switch_with_return && project.java >= 14,
        space_in_braces: config.java_space_in_braces,
        blank_line_between_members: config.java_blank_line_between_members,
        rust: RustStyleFacts {
            // The trailing space is baked in here rather than in every template: an empty
            // visibility and a `pub ` have to read the same at the call site, and `{{ vis }} fn`
            // would leave a stray space for a private item.
            visibility: match config.rust_visibility.as_str() {
                "pub" => "pub ".to_string(),
                "private" => String::new(),
                _ => "pub(crate) ".to_string(),
            },
            derives: config.rust_derives.clone(),
            doc_comments: config.rust_doc_comments,
            error_style: config.rust_error_style.clone(),
            self_in_impl: config.rust_self_in_impl,
        },
    };
    TemplateFacts { project, style, naming: NamingFacts::default() }
}

/// [`facts_for`] the project, with how it names things where `file` goes — the output's path, since a project
/// can name its tests differently from the rest of its code.
pub(crate) fn facts_at(root: &str, file: &str) -> TemplateFacts {
    TemplateFacts { naming: crate::naming::template_naming(root, file), ..facts_for(root) }
}

/// [`facts_at`] for the project `file` belongs to — the defaults outside any project. What a template
/// expanded in the editor renders with: an abbreviation, a postfix template.
pub(crate) fn facts_of_file(file: &str) -> TemplateFacts {
    crate::index_service::IndexService::global()
        .root_for_file(file)
        .map(|root| facts_at(&root, file))
        .unwrap_or_default()
}

/// How generated Java is written in `file`'s project — what every quick fix, refactoring and postfix
/// template applies, gated like the templates' `style` (`val` only with Lombok, `var` only from Java 10).
///
/// Read through [`facts_for`]'s cache and not [`facts_of_file`]: completion asks on keystrokes, and the
/// naming half of the facts is not needed here. Outside any project the choices stand as made, minus
/// the two a project has to allow.
pub(crate) fn java_style_of_file(file: &str) -> bennu_java::prelude::JavaCodeStyle {
    if let Some(root) = IndexService::global().root_for_file(file) {
        return facts_for(&root).style.java();
    }
    let config = bennu_core::config::load();
    bennu_java::prelude::JavaCodeStyle {
        final_params: config.java_final_params,
        lombok_val: false,
        local_var: false,
        // no level to tell whether the arrow form compiles: the colon form always does
        switch_with_return: false,
        space_in_braces: config.java_space_in_braces,
        blank_line_between_members: config.java_blank_line_between_members,
    }
}
