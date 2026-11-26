//! What the Projection modal writes: an interface, a record or a class over a set of properties, with
//! the files that go with it (a DTO with `from(…)`, the interface a class needs over a native query),
//! the edit that re-spells the query's aliases, the checks, and the text of the three preview tabs.
//!
//! The modal collects choices and renders; every rule — what a record must bridge, what Spring cannot
//! build from a native result, which names clash — is here, so the two cannot drift.
//!
//! ## What each shape is for
//!
//! - **interface** — a closed projection: Spring proxies it, the select is limited to its getters. A
//!   relation path becomes a nested interface and the projection stays closed.
//! - **record / class** — a DTO. Spring cannot build one from a *native* result, so over a native query
//!   a small `<Name>Projection` interface is written too, and `static from(<Name>Projection)` builds the
//!   DTO from it.
//! - **extends / implements** — an interface extends other projections; a record or class implements
//!   them (a record bridges `getX()` to its accessor `x()`).

use std::collections::BTreeSet;

use crate::generate::{body_end, package_of, Insertion};
use crate::model::{capitalize, Entity, JpaModel, Repository};
use crate::projection_check::{apply_rename_edits, family, literal_needs_escapes, rename_edits, select_end};
use crate::projection_query::{displayed, import_of, unwrap_java};
use crate::projection_sources::members_of;

const SPRING_VALUE: &str = "org.springframework.beans.factory.annotation.Value";

/// What the written type is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Interface,
    Record,
    Class,
}

impl Shape {
    pub fn parse(s: &str) -> Shape {
        match s {
            "record" => Shape::Record,
            "class" => Shape::Class,
            _ => Shape::Interface,
        }
    }
}

/// The boilerplate of a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lombok {
    /// Fields, constructor and getters written out.
    #[default]
    None,
    /// `@Value`.
    Value,
    /// `@Getter @AllArgsConstructor`.
    GetSet,
}

impl Lombok {
    pub fn parse(s: &str) -> Lombok {
        match s {
            "value" => Lombok::Value,
            "getset" => Lombok::GetSet,
            _ => Lombok::None,
        }
    }
}

/// One property of the projection, as the modal's table holds it.
#[derive(Debug, Clone, Default)]
pub struct PlanProperty {
    /// Where it comes from, as written: a select item, or an entity path.
    pub source: String,
    /// The property's name.
    pub name: String,
    pub type_text: String,
    /// The name the query gives the column; empty for a property read from the entity.
    pub column: String,
    /// What the query says the column's type is — to tell a type the user changed from one that is
    /// merely inferred.
    pub column_type: String,
    /// The entity path of a property read from the entity (`customer.name`); empty for a column.
    pub path: String,
    /// Why the type is `Object`, when it is.
    pub note: String,
    pub include: bool,
}

/// The query the properties come from, when they come from one.
#[derive(Debug, Clone, Default)]
pub struct PlanQuery {
    /// As the user sees it — possibly still wrapped in the `@Query(…)` it was pasted in.
    pub text: String,
    pub native: bool,
    /// The repository (fully qualified) and method it is written in, when it is an existing `@Query`.
    pub repository: String,
    pub method: String,
}

/// A DTO that already exists, and the text of its file — what `from(Row)` is written into.
#[derive(Debug, Clone, Default)]
pub struct DtoLink {
    pub file: String,
    pub text: String,
    /// The DTO's qualified name.
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct PlanSpec {
    /// Interface only: write `from(<this interface>)` into this existing DTO instead of a new one.
    pub link: Option<DtoLink>,
    pub name: String,
    pub package: String,
    pub shape: Shape,
    pub lombok: Lombok,
    /// Simple names of existing projection interfaces.
    pub extends: Vec<String>,
    pub properties: Vec<PlanProperty>,
    /// Written inside the repository instead of in a file of its own.
    pub nested: bool,
    /// Interface only: also a record `<Name>Dto` with `static from(<Name> p)`.
    pub dto: bool,
    /// Re-spell the query's aliases as the properties are named.
    pub rewrite_aliases: bool,
    pub query: Option<PlanQuery>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFile {
    pub path: String,
    pub content: String,
}

/// One replacement in an existing file (offsets in the text the plan was made over).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEdit {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanCheck {
    /// `error` | `warning` | `info` | `ok`.
    pub level: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Files to create.
    pub files: Vec<PlanFile>,
    /// Text to add to the repository, when the projection is nested in it.
    pub insertion: Option<Insertion>,
    /// Edits to existing files — the re-spelled aliases.
    pub edits: Vec<PlanEdit>,
    /// The Java tab: every type written, files separated by a `// — Name.java —` line.
    pub java: String,
    pub repository: String,
    pub query: String,
    pub checks: Vec<PlanCheck>,
    /// One line for the footer.
    pub summary: String,
    /// Something is wrong enough that writing it would be a mistake.
    pub blocked: bool,
}

// ── Rows ────────────────────────────────────────────────────────────────────────────────

/// One property as it is written.
#[derive(Debug, Clone)]
struct Row {
    name: String,
    ty: String,
    note: Option<String>,
    /// The projection it comes from, for an inherited row.
    inherited: Option<String>,
    /// The relation an entity path goes through — the row is a getter of a nested interface.
    group: Option<String>,
    /// `@Value("#{target.<column>}")`: the query calls it something else and is not re-spelled.
    open: Option<String>,
}

fn is_java_keyword(w: &str) -> bool {
    const K: &[&str] = &[
        "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue", "default", "do",
        "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if", "implements", "import",
        "instanceof", "int", "interface", "long", "native", "new", "package", "private", "protected", "public", "return",
        "short", "static", "strictfp", "super", "switch", "synchronized", "this", "throw", "throws", "transient", "try", "void",
        "volatile", "while", "record", "var", "true", "false", "null",
    ];
    K.contains(&w)
}

fn is_identifier(w: &str) -> bool {
    let mut chars = w.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

struct Ctx<'a> {
    model: &'a JpaModel,
    package: String,
    /// Written inside the repository: nothing can be imported, so types are qualified.
    nested: bool,
}

impl Ctx<'_> {
    fn ty(&self, t: &str) -> String {
        displayed(self.model, t, self.nested, &self.package)
    }

    fn import(&self, t: &str) -> Option<String> {
        import_of(self.model, t, &self.package)
    }

    /// An annotation, qualified when it cannot be imported.
    fn annotation(&self, simple: &str, fqcn: &str) -> String {
        if self.nested { format!("@{fqcn}") } else { format!("@{simple}") }
    }

    /// An interface the type extends or implements, as it is spelled here.
    fn parent(&self, simple: &str) -> String {
        match self.model.projection(simple) {
            Some(p) if self.nested || package_of(&p.fqcn) != self.package => {
                if self.nested { p.fqcn.clone() } else { p.simple.clone() }
            }
            _ => simple.to_string(),
        }
    }
}

fn getter(name: &str) -> String {
    format!("get{}", capitalize(name))
}

/// `@Value("#{target.x}")` over a getter, when the row is open.
fn value_line(cx: &Ctx, row: &Row, pad: &str) -> Option<String> {
    row.open.as_ref().map(|c| format!("{pad}{}(\"#{{target.{c}}}\")\n", cx.annotation("Value", SPRING_VALUE)))
}

fn note_of(row: &Row) -> String {
    row.note.as_ref().map(|n| format!(" // {n}")).unwrap_or_default()
}

// ── The types ───────────────────────────────────────────────────────────────────────────

fn interface_decl(cx: &Ctx, name: &str, extends: &[String], rows: &[Row], pad: &str, public: bool) -> String {
    let kw = if public { "public " } else { "" };
    let ext = if extends.is_empty() {
        String::new()
    } else {
        format!(" extends {}", extends.iter().map(|e| cx.parent(e)).collect::<Vec<_>>().join(", "))
    };
    let mut out = format!("{pad}{kw}interface {name}{ext} {{\n");
    let mut groups: Vec<&str> = Vec::new();
    for r in rows.iter().filter(|r| r.inherited.is_none()) {
        match &r.group {
            Some(g) => {
                if !groups.contains(&g.as_str()) {
                    groups.push(g);
                }
            }
            None => {
                if let Some(v) = value_line(cx, r, &format!("{pad}    ")) {
                    out.push_str(&v);
                }
                out.push_str(&format!("{pad}    {} {}();{}\n", cx.ty(&r.ty), getter(&r.name), note_of(r)));
            }
        }
    }
    for g in &groups {
        out.push_str(&format!("{pad}    {}Info {}();\n", capitalize(g), getter(g)));
    }
    for g in &groups {
        out.push_str(&format!("\n{pad}    interface {}Info {{\n", capitalize(g)));
        for r in rows.iter().filter(|r| r.group.as_deref() == Some(g)) {
            out.push_str(&format!("{pad}        {} {}();{}\n", cx.ty(&r.ty), getter(&r.name), note_of(r)));
        }
        out.push_str(&format!("{pad}    }}\n"));
    }
    out.push_str(&format!("{pad}}}"));
    out
}

/// `static Name from(Name Projection p)` — what builds a DTO from the interface a native query returns.
fn from_projection(name: &str, companion: &str, rows: &[Row], pad: &str) -> String {
    let args = rows.iter().map(|r| format!("p.{}()", getter(&r.name))).collect::<Vec<_>>().join(", ");
    format!("{pad}public static {name} from({companion} p) {{\n{pad}    return new {name}({args});\n{pad}}}\n")
}

fn record_decl(cx: &Ctx, name: &str, implements: &[String], rows: &[Row], companion: Option<&str>, pad: &str, public: bool) -> String {
    let kw = if public { "public " } else { "" };
    let comps = rows.iter().map(|r| format!("{} {}", cx.ty(&r.ty), r.name)).collect::<Vec<_>>().join(", ");
    let imp = if implements.is_empty() {
        String::new()
    } else {
        format!(" implements {}", implements.iter().map(|e| cx.parent(e)).collect::<Vec<_>>().join(", "))
    };
    let mut body = String::new();
    // A record's accessor is `x()`; an interface asks for `getX()`.
    for r in rows.iter().filter(|r| r.inherited.is_some()) {
        body.push_str(&format!(
            "{pad}    @Override\n{pad}    public {} {}() {{ return {}; }}\n",
            cx.ty(&r.ty),
            getter(&r.name),
            r.name
        ));
    }
    if let Some(c) = companion {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(&from_projection(name, c, rows, &format!("{pad}    ")));
    }
    if body.is_empty() {
        format!("{pad}{kw}record {name}({comps}){imp} {{}}")
    } else {
        format!("{pad}{kw}record {name}({comps}){imp} {{\n{body}{pad}}}")
    }
}

fn class_decl(cx: &Ctx, name: &str, implements: &[String], rows: &[Row], lombok: Lombok, companion: Option<&str>, pad: &str, public: bool) -> String {
    let kw = if public { "public " } else { "" };
    let imp = if implements.is_empty() {
        String::new()
    } else {
        format!(" implements {}", implements.iter().map(|e| cx.parent(e)).collect::<Vec<_>>().join(", "))
    };
    let ann = match lombok {
        Lombok::Value => format!("{pad}{}\n", cx.annotation("Value", "lombok.Value")),
        Lombok::GetSet => format!(
            "{pad}{}\n{pad}{}\n",
            cx.annotation("Getter", "lombok.Getter"),
            cx.annotation("AllArgsConstructor", "lombok.AllArgsConstructor")
        ),
        Lombok::None => String::new(),
    };
    let mut body = String::new();
    for r in rows {
        let fld = if lombok == Lombok::Value { String::new() } else { "private final ".to_string() };
        body.push_str(&format!("{pad}    {fld}{} {};{}\n", cx.ty(&r.ty), r.name, note_of(r)));
    }
    if lombok == Lombok::None {
        let params = rows.iter().map(|r| format!("{} {}", cx.ty(&r.ty), r.name)).collect::<Vec<_>>().join(", ");
        body.push_str(&format!("\n{pad}    public {name}({params}) {{\n"));
        for r in rows {
            body.push_str(&format!("{pad}        this.{0} = {0};\n", r.name));
        }
        body.push_str(&format!("{pad}    }}\n"));
        for r in rows {
            let over = if r.inherited.is_some() { format!("{pad}    @Override\n") } else { String::new() };
            body.push_str(&format!("\n{over}{pad}    public {} {}() {{ return {}; }}\n", cx.ty(&r.ty), getter(&r.name), r.name));
        }
    }
    if let Some(c) = companion {
        body.push('\n');
        body.push_str(&from_projection(name, c, rows, &format!("{pad}    ")));
    }
    format!("{ann}{pad}{kw}class {name}{imp} {{\n{body}{pad}}}")
}

fn companion_decl(cx: &Ctx, name: &str, rows: &[Row], pad: &str, public: bool) -> String {
    let flat: Vec<Row> = rows.iter().map(|r| Row { inherited: None, group: None, open: None, ..r.clone() }).collect();
    interface_decl(cx, name, &[], &flat, pad, public)
}

fn dto_decl(cx: &Ctx, name: &str, projection: &str, rows: &[Row], pad: &str, public: bool) -> String {
    let kw = if public { "public " } else { "" };
    let component = |r: &Row| match &r.group {
        Some(g) => format!("{g}{}", capitalize(&r.name)),
        None => r.name.clone(),
    };
    let comps = rows.iter().map(|r| format!("{} {}", cx.ty(&r.ty), component(r))).collect::<Vec<_>>().join(", ");
    let args = rows
        .iter()
        .map(|r| match &r.group {
            Some(g) => format!("p.{}().{}()", getter(g), getter(&r.name)),
            None => format!("p.{}()", getter(&r.name)),
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{pad}{kw}record {name}({comps}) {{\n{pad}    public static {name} from({projection} p) {{\n{pad}        return new {name}({args});\n{pad}    }}\n{pad}}}"
    )
}

// ── The plan ────────────────────────────────────────────────────────────────────────────

fn check(level: &'static str, message: impl Into<String>) -> PlanCheck {
    PlanCheck { level, message: message.into() }
}

/// The rows the properties and the parents make, and what is wrong with them.
fn rows_of(model: &JpaModel, spec: &PlanSpec, checks: &mut Vec<PlanCheck>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for parent in &spec.extends {
        for (owner, prop, ty) in members_of(model, parent) {
            match rows.iter().find(|r| r.name == prop) {
                Some(r) if r.ty != ty => checks.push(check(
                    "error",
                    format!("`{prop}` is {} in {} and {ty} in {owner} — a type cannot implement both", r.ty, r.inherited.as_deref().unwrap_or("?")),
                )),
                Some(_) => {}
                None => rows.push(Row { name: prop, ty, note: None, inherited: Some(owner), group: None, open: None }),
            }
        }
    }
    let from_query = spec.query.is_some() && spec.properties.iter().any(|p| !p.column.is_empty());
    let mut seen: BTreeSet<(Option<String>, String)> = BTreeSet::new();
    for p in spec.properties.iter().filter(|p| p.include) {
        let ty = if p.type_text.trim().is_empty() { "Object".to_string() } else { p.type_text.trim().to_string() };
        let name = p.name.trim();
        let grouped = spec.shape == Shape::Interface && p.path.contains('.');
        let (group, name) = if grouped {
            let mut it = p.path.split('.');
            let rel = it.next().unwrap_or_default().to_string();
            (Some(rel), p.path.rsplit('.').next().unwrap_or(name).to_string())
        } else {
            (None, name.to_string())
        };
        if name.is_empty() {
            checks.push(check("error", format!("`{}` has no property name", p.source)));
            continue;
        }
        if !is_identifier(&name) || is_java_keyword(&name) {
            checks.push(check("error", format!("`{name}` is not a name a Java member can have")));
            continue;
        }
        match rows.iter().find(|r| r.name == name && r.group.is_none() && group.is_none()) {
            Some(r) if r.inherited.is_some() && r.ty == ty => {
                checks.push(check("info", format!("`{name}` is already declared by {} — it is not written again", r.inherited.as_deref().unwrap_or("?"))));
                continue;
            }
            Some(r) if r.inherited.is_some() => {
                checks.push(check("error", format!("`{name}` is {} in {} but {ty} here", r.ty, r.inherited.as_deref().unwrap_or("?"))));
                continue;
            }
            _ => {}
        }
        if !seen.insert((group.clone(), name.clone())) {
            checks.push(check("error", format!("two properties are called `{name}` — rename one")));
            continue;
        }
        let open = (from_query && spec.shape == Shape::Interface && !spec.rewrite_aliases && !p.column.is_empty() && p.column != name)
            .then(|| p.column.clone());
        rows.push(Row { name, note: (ty == "Object" && !p.note.is_empty()).then(|| p.note.clone()), ty, inherited: None, group, open });
    }
    rows
}

/// Every type the plan writes names, so a clash is reported before a file is overwritten.
fn taken_names(model: &JpaModel) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    out.extend(model.projections.iter().map(|p| (p.simple.clone(), p.file.clone())));
    out.extend(model.entities.iter().map(|e| (e.simple.clone(), e.file.clone())));
    out.extend(model.repositories.iter().map(|r| (r.simple.clone(), r.file.clone())));
    out
}

fn file_path(source_root: &str, package: &str, name: &str) -> String {
    format!("{}/{}/{name}.java", source_root.trim_end_matches('/'), package.replace('.', "/"))
}

fn indent(text: &str, pad: &str) -> String {
    text.lines().map(|l| if l.is_empty() { String::new() } else { format!("{pad}{l}") }).collect::<Vec<_>>().join("\n")
}

/// Make the plan.
///
/// `repo` is the repository the projection is nested in (and, with its text, where an alias rewrite is
/// applied) — `None` when nothing is open. Nothing is read from disk and nothing is written.
pub fn plan(model: &JpaModel, entity: &Entity, spec: &PlanSpec, repo: Option<(&Repository, &str)>, source_root: &str) -> Plan {
    let mut checks: Vec<PlanCheck> = Vec::new();
    let package = if spec.package.trim().is_empty() { package_of(&entity.fqcn) } else { spec.package.trim().to_string() };
    let name = spec.name.trim();
    let query = spec.query.as_ref();
    let native = query.is_some_and(|q| q.native);
    let nested = spec.nested && repo.is_some();
    let cx = Ctx { model, package: package.clone(), nested };

    if name.is_empty() || !is_identifier(name) || is_java_keyword(name) {
        checks.push(check("error", if name.is_empty() { "the projection needs a name".to_string() } else { format!("`{name}` is not a name a Java type can have") }));
    } else if let Some((_, file)) = taken_names(model).into_iter().find(|(n, _)| n == name) {
        checks.push(check("error", format!("`{name}` already exists ({})", file.rsplit(['/', '\\']).next().unwrap_or(&file))));
    }
    if spec.nested && repo.is_none() {
        checks.push(check("error", "nesting it needs a repository — none is open"));
    }

    let rows = rows_of(model, spec, &mut checks);
    if rows.is_empty() {
        checks.push(check("error", "no properties — tick at least one"));
    }

    let want_dto = spec.dto && spec.shape == Shape::Interface && spec.link.is_none();
    let companion_name = format!("{name}Projection");
    let companion = (native && spec.shape != Shape::Interface).then_some(companion_name.as_str());
    let dto_name = format!("{name}Dto");

    // — the checks that need a query —
    for p in spec.properties.iter().filter(|p| p.include) {
        if p.type_text.trim() == "Object" || p.type_text.trim().is_empty() {
            checks.push(check("warning", format!("`{}` has no type — pick the one it holds (an `Object` getter returns what the driver gives)", p.name)));
        } else if let (Some(a), Some(b)) = (family(&p.type_text), family(&p.column_type)) {
            if a != b {
                checks.push(check("warning", format!("`{}` is {} but the column is {} ({a} read as {b})", p.name, p.type_text, p.column_type)));
            }
        }
    }
    let renamed: Vec<(String, String)> = spec
        .properties
        .iter()
        .filter(|p| p.include && !p.column.is_empty() && p.column != p.name)
        .map(|p| (p.column.clone(), p.name.trim().to_string()))
        .collect();
    let aliases_matter = spec.shape == Shape::Interface || native;
    if query.is_some() && !renamed.is_empty() && aliases_matter && !spec.rewrite_aliases {
        if spec.shape == Shape::Interface {
            checks.push(check("warning", "Renamed columns use `@Value(\"#{target.…}\")`: that makes the projection open — the whole row is fetched. Rewrite the aliases to keep it closed."));
        } else {
            checks.push(check("warning", "The names differ from the query's aliases and the aliases are not rewritten — the DTO will be built with nulls."));
        }
    }
    if native && spec.shape != Shape::Interface {
        checks.push(check("info", format!("Spring Data cannot build a class from a native result: `{companion_name}` is written too, and `from({companion_name})` builds the DTO.")));
    }
    if !spec.extends.is_empty() && spec.shape != Shape::Interface {
        checks.push(check("info", "A DTO that implements a projection cannot be the return type of a method that declares the interface — Spring builds the proxy, not your class. Use it where the interface is the expected type."));
    }
    if spec.shape == Shape::Interface && spec.properties.iter().any(|p| p.include && p.path.contains('.')) {
        checks.push(check("info", "A relation path becomes a nested interface — the projection stays closed."));
    }

    // — the types —
    let mut decls: Vec<(String, String)> = Vec::new(); // (type name, text)
    let own_name = name.to_string();
    let main = match spec.shape {
        Shape::Interface => interface_decl(&cx, &own_name, &spec.extends, &rows, "", !nested),
        Shape::Record => record_decl(&cx, &own_name, &spec.extends, &rows, companion, "", !nested),
        Shape::Class => class_decl(&cx, &own_name, &spec.extends, &rows, spec.lombok, companion, "", !nested),
    };
    decls.push((own_name.clone(), main));
    if let Some(c) = companion {
        decls.push((c.to_string(), companion_decl(&cx, c, &rows, "", !nested)));
    }
    if want_dto {
        decls.push((dto_name.clone(), dto_decl(&cx, &dto_name, name, &rows, "", !nested)));
    }

    // — imports —
    let mut imports: BTreeSet<String> = BTreeSet::new();
    if !nested {
        for r in &rows {
            if let Some(i) = cx.import(&r.ty) {
                imports.insert(i);
            }
        }
        for e in &spec.extends {
            if let Some(p) = model.projection(e) {
                if package_of(&p.fqcn) != package {
                    imports.insert(p.fqcn.clone());
                }
            }
        }
        if rows.iter().any(|r| r.open.is_some()) {
            imports.insert(SPRING_VALUE.to_string());
        }
        if spec.shape == Shape::Class {
            match spec.lombok {
                Lombok::Value => {
                    imports.insert("lombok.Value".to_string());
                }
                Lombok::GetSet => {
                    imports.insert("lombok.Getter".to_string());
                    imports.insert("lombok.AllArgsConstructor".to_string());
                }
                Lombok::None => {}
            }
        }
    }
    let header = {
        let mut h = format!("package {package};\n\n");
        if !imports.is_empty() {
            h.push_str(&imports.iter().map(|i| format!("import {i};")).collect::<Vec<_>>().join("\n"));
            h.push_str("\n\n");
        }
        h
    };

    let mut files: Vec<PlanFile> = Vec::new();
    let mut insertion: Option<Insertion> = None;
    let java;
    if nested {
        let (r, text) = repo.expect("nested implies a repository");
        let body = decls.iter().map(|(_, t)| indent(t, "    ")).collect::<Vec<_>>().join("\n\n");
        java = format!("// inside {}\n{}", r.simple, decls.iter().map(|(_, t)| indent(t, "    ")).collect::<Vec<_>>().join("\n\n"));
        insertion = Some(Insertion { file: r.file.clone(), offset: body_end(text), text: format!("\n{body}\n") });
    } else {
        for (n, t) in &decls {
            files.push(PlanFile { path: file_path(source_root, &package, n), content: format!("{header}{t}\n") });
        }
        java = if files.len() == 1 {
            files[0].content.clone()
        } else {
            decls
                .iter()
                .zip(&files)
                .map(|((n, _), f)| format!("// — {n}.java —\n{}", f.content))
                .collect::<Vec<_>>()
                .join("\n")
        };
    }

    // — the query, and the aliases —
    let mut edits: Vec<PlanEdit> = Vec::new();
    let base_text = query.map(|q| unwrap_java(&q.text).0).unwrap_or_default();
    let rewrite = spec.rewrite_aliases && aliases_matter && !renamed.is_empty();
    let query_text = match query {
        Some(q) if spec.properties.iter().any(|p| !p.column.is_empty()) => {
            if !native && spec.shape != Shape::Interface {
                select_new(&base_text, &format!("{package}.{name}"), spec, &rows)
            } else if rewrite {
                apply_rename_edits(&base_text, &rename_edits(&base_text, 0, q.native, false, &renamed))
            } else {
                base_text.clone()
            }
        }
        _ => entity_query(entity, spec, &rows, &format!("{package}.{name}")),
    };
    if let (true, Some(q), Some((r, text))) = (rewrite, query, repo) {
        if let Some(def) = r.methods.iter().find(|m| m.name == q.method && !q.method.is_empty()).and_then(|m| m.query.as_ref()) {
            if text.get(def.start..def.end) == Some(def.text.as_str()) {
                let es = rename_edits(&def.text, def.start, def.native, literal_needs_escapes(text, def.start), &renamed);
                edits.extend(es.into_iter().map(|e| PlanEdit { file: r.file.clone(), start: e.start, end: e.end, text: e.text }));
            } else {
                checks.push(check("info", "The repository changed since it was indexed — the aliases are not rewritten in the file; copy them from the Query tab."));
            }
        } else if !q.method.is_empty() {
            checks.push(check("info", "The query could not be found in the repository — copy the rewritten aliases from the Query tab."));
        }
    }

    // — the link into an existing DTO —
    let alias_edits = edits.len();
    let mut java = java;
    let mut linked: Option<String> = None;
    if let Some(link) = &spec.link {
        if spec.shape != Shape::Interface {
            checks.push(check("error", "a DTO is linked to an interface — pick the interface shape"));
        } else {
            let qualified = match (nested, repo) {
                (true, Some((r, _))) => format!("{}.{name}", r.fqcn),
                _ => format!("{package}.{name}"),
            };
            let getters = rows
                .iter()
                .filter(|r| r.group.is_none())
                .map(|r| crate::projection_link::Getter { property: r.name.clone(), type_text: r.ty.clone(), method: getter(&r.name) })
                .collect();
            if rows.iter().any(|r| r.group.is_some()) {
                checks.push(check("info", "A relation path is a nested interface in the row — it is not offered to the DTO as a plain property."));
            }
            let w = crate::projection_link::write_link(
                &link.file,
                &link.text,
                &link.name,
                &crate::projection_link::LinkSource { fqcn: qualified, getters },
                "from",
            );
            checks.extend(w.problems.iter().map(|p| check(p.level, p.message.clone())));
            edits.extend(w.edits.iter().map(|e| PlanEdit { file: link.file.clone(), start: e.start, end: e.end, text: e.text.clone() }));
            if !w.method.is_empty() {
                let dto_file = link.file.rsplit(['/', '\\']).next().unwrap_or(&link.file);
                java.push_str(&format!("\n// — {dto_file} (adds) —\n{}", w.method));
                linked = Some(link.name.rsplit('.').next().unwrap_or(&link.name).to_string());
            }
        }
    }

    let repository_text = repository_tab(entity, spec, name, companion, repo.map(|(r, _)| r), query);

    if !checks.iter().any(|c| c.level == "error" || c.level == "warning") {
        checks.push(check("ok", "Nothing to fix."));
    }
    let blocked = checks.iter().any(|c| c.level == "error");
    let mut parts = Vec::new();
    match (&insertion, repo) {
        (Some(_), Some((r, _))) => parts.push(format!("Adds {name} to {}", r.simple)),
        _ => parts.push(format!("Creates {name}.java")),
    }
    if want_dto {
        parts.push(format!("{dto_name}{}", if nested { "" } else { ".java" }));
    }
    if companion.is_some() {
        parts.push(companion_name.clone());
    }
    if alias_edits > 0 {
        parts.push(format!("re-spells {alias_edits} alias{}", if alias_edits == 1 { "" } else { "es" }));
    }
    if let Some(dto) = &linked {
        parts.push(format!("adds from({name}) to {dto}"));
    }
    let summary = parts.join(" + ");
    Plan { files, insertion, edits, java, repository: repository_text, query: query_text, checks, summary, blocked }
}

/// `select new pkg.Name(a, b) from …` — a JPQL query that builds the DTO itself.
fn select_new(text: &str, fqcn: &str, spec: &PlanSpec, rows: &[Row]) -> String {
    let end = select_end(text);
    let args: Vec<String> = rows
        .iter()
        .map(|r| {
            spec.properties
                .iter()
                .find(|p| p.include && p.name.trim() == r.name)
                .map(|p| p.source.clone())
                .unwrap_or_else(|| r.name.clone())
        })
        .collect();
    format!("select new {fqcn}(\n  {}\n)\n  {}", args.join(",\n  "), text[end..].trim_start())
}

/// What the query is when it is derived from the entity rather than written.
fn entity_query(entity: &Entity, spec: &PlanSpec, rows: &[Row], fqcn: &str) -> String {
    let alias = entity.simple.chars().next().map(|c| c.to_ascii_lowercase()).unwrap_or('e');
    let paths: Vec<String> = spec.properties.iter().filter(|p| p.include && !p.path.is_empty()).map(|p| format!("{alias}.{}", p.path)).collect();
    if spec.shape == Shape::Interface {
        let mut flat: Vec<String> = Vec::new();
        for p in spec.properties.iter().filter(|p| p.include && !p.path.is_empty()) {
            let root = p.path.split('.').next().unwrap_or(&p.path);
            let item = if p.path.contains('.') { format!("{alias}.{root}") } else { format!("{alias}.{}", p.path) };
            if !flat.contains(&item) {
                flat.push(item);
            }
        }
        format!(
            "-- no query to write: Spring derives the select\n-- from the getters (closed projection).\n\nselect {}\n  from {} {alias}",
            if flat.is_empty() { format!("{alias}.id") } else { flat.join(", ") },
            entity.simple
        )
    } else {
        let _ = rows;
        format!("-- derived by constructor, or written out:\n\nselect new {fqcn}(\n  {}\n)\n  from {} {alias}", paths.join(",\n  "), entity.simple)
    }
}

#[cfg(test)]
mod tests;

/// The declaration a repository needs to hand the projection back.
fn repository_tab(entity: &Entity, spec: &PlanSpec, name: &str, companion: Option<&str>, repo: Option<&Repository>, query: Option<&PlanQuery>) -> String {
    let returned = companion.unwrap_or(name);
    let repo_name = repo.map(|r| r.simple.clone()).unwrap_or_else(|| format!("{}Repository", entity.simple));
    let caller = companion.map(|_| format!("\n\n// caller\nrepo.{{m}}().stream().map({name}::from).toList();")).unwrap_or_default();
    match query {
        Some(q) if spec.properties.iter().any(|p| !p.column.is_empty()) => {
            let text = unwrap_java(&q.text).0;
            let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let cut: String = one_line.chars().take(44).collect();
            let ann = format!(
                "@Query({}\"{cut}…\"{})",
                if q.native { "value = " } else { "" },
                if q.native { ", nativeQuery = true" } else { "" }
            );
            let method = if q.method.is_empty() { format!("findAll{}", entity.simple) } else { q.method.clone() };
            let intro = if q.method.is_empty() { format!("// new method in {repo_name}") } else { format!("// {repo_name}.{method}() — return the projection") };
            format!("{intro}\n{ann}\nList<{returned}> {method}();{}", caller.replace("{m}", &method))
        }
        _ => format!(
            "// {repo_name}\nList<{returned}> findAllBy();\nPage<{returned}> findAllBy(Pageable pageable);\n\n// or let the caller pick the shape:\n<T> List<T> findAllBy(Class<T> type);"
        ),
    }
}
