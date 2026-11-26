//! **Extract interface** — a class or record gives some of its public methods to a new interface,
//! and implements it.
//!
//! ```java
//! public class Order {                      public interface IOrder {
//!     public String getId() {…}        →        String getId();
//!     public void ship() {…}                    void ship();
//!     private int secret() {…}               }
//! }
//!                                           public class Order implements IOrder {
//!                                               @Override public String getId() {…}
//! ```
//!
//! ## What is read, and what is written
//!
//! The **model** ([`interface_model`]) is the list the dialog shows: every `public`, non-`static`
//! method of the type under the caret, and — for a record — each component as the accessor the
//! record already has. Whatever the caret is on inside the type, the type is the answer: the dialog
//! is about the class, not about the method the caret happened to sit in.
//!
//! The **plan** ([`extract_interface`]) takes the user's choices and writes two things: the text of
//! the new file, and the edits to the type's own — an `implements` clause and, when the file already
//! uses `@Override`, one on each method that now overrides something. The file itself is not placed
//! here (a package is a directory and only the caller knows the source root), the same split
//! [`crate::plan::NewSource`] makes for *move class*.
//!
//! ## Rules worth knowing
//!
//! - A method already marked `@Override`, and the three `Object` methods, are listed but not
//!   preselected: they override something already, and an interface that re-declares `toString()` is
//!   rarely what was meant.
//! - A method whose signature names a **type nested in the class** is listed blocked, with the
//!   reason: from another file that name stops resolving, and qualifying it would make the interface
//!   depend on the class it abstracts.
//! - A generic type carries its type parameters over (`Box<T>` → `IBox<T>`), because the extracted
//!   signatures may use them.
//! - Imports are the file's own, filtered to the names the extracted signatures use. A name the file
//!   reaches through its own package is the caller's to resolve — see the `same_package` argument.
//! - The new type is `public` when the class is, and always when it lands in another package: a
//!   package-private interface there could not be implemented.

use serde::Serialize;
use tree_sitter::Node;

use crate::body::{
    body_of, has_modifier, imports_of, member_name, members_of, package_of, supertypes_of,
    type_parameters,
};
use crate::plan::{NewSource, Plan, RefactorEdit};
use crate::selection::{descendants_any, enclosing, indent_at, newline, node_at, text, TYPE_DECLS};

/// The id the editor sends back, and the label the menu shows.
pub const ID: &str = "extract-interface";
pub const LABEL: &str = "Extract interface…";

const INDENT: &str = "    ";

/// The `java.lang` types a signature mentions without importing — not worth an import and not worth
/// a wildcard being dragged in for.
const IMPLICIT: &[&str] = &[
    "Object", "String", "Integer", "Long", "Short", "Byte", "Double", "Float", "Boolean", "Character",
    "Number", "Void", "Class", "Iterable", "Comparable", "Runnable", "CharSequence", "Throwable",
    "Exception", "RuntimeException", "Error", "Enum", "Record", "AutoCloseable", "Thread",
    "StringBuilder", "Math",
];

/// One row of the dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InterfaceMethod {
    /// Stable within one source text: `name(ParamType,ParamType)`. What the plan is asked for.
    pub id: String,
    /// The signature as the interface will carry it, on one line and without the `;`.
    pub signature: String,
    /// `"method"`, `"getter"` (a `get…`/`is…` with no parameters) or `"component"` (a record's).
    pub kind: String,
    /// Whether the dialog starts with it ticked.
    pub selected: bool,
    /// Why it cannot be extracted, empty when it can.
    pub blocked: String,
}

/// What the dialog opens on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InterfaceModel {
    pub type_name: String,
    /// `"class"` or `"record"`.
    pub kind: String,
    /// The package the type is in, empty for the default package.
    pub package: String,
    /// `I<Name>`.
    pub default_name: String,
    pub methods: Vec<InterfaceMethod>,
}

/// What the user chose.
#[derive(Debug, Clone, Copy)]
pub struct InterfaceSpec<'a> {
    pub name: &'a str,
    /// Where the interface goes, empty for the default package.
    pub package: &'a str,
    /// The ids ([`InterfaceMethod::id`]) to extract.
    pub methods: &'a [String],
}

/// A planned extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedInterface {
    /// The edits to the type's file, and the new file as its [`Plan::new_source`].
    pub plan: Plan,
    /// The interface's package differs from the type's, so the type's file needs
    /// `import <package>.<name>;` — added by the caller, which owns the import rules.
    pub needs_import: bool,
}

/// One extractable member, before the user chose.
struct Candidate {
    id: String,
    signature: String,
    kind: &'static str,
    selected: bool,
    blocked: String,
    /// The interface's text for it, `;` and docs included, not yet indented.
    declaration: String,
    /// Where `@Override` goes, when the member is a method written in the type.
    method_start: Option<usize>,
    already_override: bool,
    /// Type names the signature writes.
    names: Vec<String>,
}

/// The type the caret is in, as a model for the dialog. `None` when the caret is in no class or
/// record — an interface, an enum, or no type at all offers nothing to extract.
pub fn interface_model(root: Node<'_>, source: &str, caret: usize) -> Option<InterfaceModel> {
    let decl = type_at(root, caret)?;
    let name = text(&decl.child_by_field_name("name")?, source).to_string();
    let candidates = candidates_of(&decl, source);
    Some(InterfaceModel {
        default_name: format!("I{name}"),
        kind: kind_of(&decl).to_string(),
        package: package_of(root, source).unwrap_or_default(),
        methods: candidates
            .into_iter()
            .map(|c| InterfaceMethod {
                id: c.id,
                signature: c.signature,
                kind: c.kind.to_string(),
                selected: c.selected,
                blocked: c.blocked,
            })
            .collect(),
        type_name: name,
    })
}

/// Plan the extraction of `spec.methods` from the type at `caret`.
///
/// `same_package(name)` answers whether the type's own package declares a type of that name — the
/// one thing a parse of this file cannot say, and the difference between a signature that still
/// resolves in the interface's package and one that needs an import to.
pub fn extract_interface(
    root: Node<'_>,
    source: &str,
    caret: usize,
    spec: InterfaceSpec<'_>,
    same_package: &dyn Fn(&str) -> bool,
) -> Result<ExtractedInterface, String> {
    let decl = type_at(root, caret).ok_or("the caret is not inside a class or a record")?;
    let type_name = text(&decl.child_by_field_name("name").ok_or("the type has no name")?, source);
    check_names(&decl, source, type_name, &spec)?;

    let candidates = candidates_of(&decl, source);
    let mut chosen: Vec<&Candidate> = Vec::new();
    for id in spec.methods {
        let found = candidates
            .iter()
            .find(|c| &c.id == id)
            .ok_or_else(|| format!("`{id}` is not a method of `{type_name}` any more"))?;
        if !found.blocked.is_empty() {
            return Err(format!("`{}` cannot be extracted: {}", found.id, found.blocked));
        }
        if !chosen.iter().any(|c| c.id == found.id) {
            chosen.push(found);
        }
    }
    if chosen.is_empty() {
        return Err("tick at least one method".to_string());
    }
    // Source order, whatever order the ids came in.
    chosen.sort_by_key(|c| candidates.iter().position(|o| o.id == c.id));

    let class_package = package_of(root, source).unwrap_or_default();
    let params = decl.child_by_field_name("type_parameters");
    let type_vars = type_parameters(&decl, source);
    let nl = newline(source);

    let text = interface_text(
        root,
        source,
        &decl,
        &spec,
        &chosen,
        &type_vars,
        params.map(|p| text_of(&p, source)),
        &class_package,
        same_package,
        nl,
    );

    let mut edits = vec![implements_edit(&decl, spec.name, &type_vars)?];
    if uses_override(source) {
        for c in &chosen {
            if let (Some(at), false) = (c.method_start, c.already_override) {
                let indent = indent_at(source, at);
                edits.push(RefactorEdit::new(at, at, format!("@Override{nl}{indent}"), "override"));
            }
        }
    }

    let plan = Plan::new(ID, LABEL, edits).named(spec.name).creating(NewSource {
        name: spec.name.to_string(),
        text,
        name_at: 0,
        was_nested: false,
    });
    Ok(ExtractedInterface { plan, needs_import: spec.package != class_package })
}

// ── reading the type ────────────────────────────────────────────────────────────────────

/// The innermost class or record around the caret.
fn type_at<'t>(root: Node<'t>, caret: usize) -> Option<Node<'t>> {
    let at = node_at(root, caret)?;
    enclosing(at, TYPE_DECLS).filter(|t| matches!(t.kind(), "class_declaration" | "record_declaration")).or_else(|| {
        // A caret inside a nested interface or enum belongs to the class around it: walk up.
        let mut up = enclosing(at, TYPE_DECLS);
        while let Some(t) = up {
            if matches!(t.kind(), "class_declaration" | "record_declaration") {
                return Some(t);
            }
            up = t.parent().and_then(|p| enclosing(p, TYPE_DECLS));
        }
        None
    })
}

fn kind_of(decl: &Node<'_>) -> &'static str {
    if decl.kind() == "record_declaration" {
        "record"
    } else {
        "class"
    }
}

fn text_of(node: &Node<'_>, source: &str) -> String {
    text(node, source).to_string()
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every method the dialog lists, in source order, record components first.
fn candidates_of(decl: &Node<'_>, source: &str) -> Vec<Candidate> {
    let Some(body) = body_of(decl) else { return Vec::new() };
    let class_vars = type_parameters(decl, source);
    let nested: Vec<String> = members_of(&body)
        .iter()
        .filter(|m| TYPE_DECLS.contains(&m.kind()))
        .filter_map(|m| member_name(m, source).map(str::to_string))
        .collect();

    let mut methods: Vec<Candidate> = members_of(&body)
        .into_iter()
        .filter(|m| m.kind() == "method_declaration")
        .filter(|m| has_modifier(m, source, "public") && !has_modifier(m, source, "static"))
        .filter_map(|m| method_candidate(&m, source, &class_vars, &nested))
        .collect();

    let mut out: Vec<Candidate> = Vec::new();
    if decl.kind() == "record_declaration" {
        for component in record_components(decl, source) {
            // A component with an explicit accessor is that method's, listed below.
            if methods.iter().any(|m| m.id == format!("{}()", component.0)) {
                continue;
            }
            out.push(component_candidate(&component.0, &component.1, &component.2, &class_vars, &nested));
        }
    }
    out.append(&mut methods);
    out
}

/// `(name, type, names the type writes)` per component of a record header.
fn record_components(decl: &Node<'_>, source: &str) -> Vec<(String, String, Vec<String>)> {
    let Some(params) = decl.child_by_field_name("parameters") else { return Vec::new() };
    let mut cursor = params.walk();
    let found: Vec<_> = params
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "formal_parameter")
        .filter_map(|c| {
            let name = text_of(&c.child_by_field_name("name")?, source);
            let ty = c.child_by_field_name("type")?;
            Some((name, collapse(text(&ty, source)), type_names(&ty, source)))
        })
        .collect();
    found
}

fn component_candidate(
    name: &str,
    ty: &str,
    names: &[String],
    class_vars: &[String],
    nested: &[String],
) -> Candidate {
    let signature = format!("{ty} {name}()");
    Candidate {
        id: format!("{name}()"),
        declaration: format!("{signature};"),
        signature,
        kind: "component",
        selected: true,
        blocked: nested_reason(names, class_vars, nested),
        method_start: None,
        already_override: false,
        names: names.to_vec(),
    }
}

fn method_candidate(
    method: &Node<'_>,
    source: &str,
    class_vars: &[String],
    nested: &[String],
) -> Option<Candidate> {
    let name = text_of(&method.child_by_field_name("name")?, source);
    let params = method.child_by_field_name("parameters")?;
    let first = (0..method.child_count())
        .filter_map(|i| method.child(i))
        .find(|c| c.kind() != "modifiers")?;
    let end = method.child_by_field_name("body").map(|b| b.start_byte()).unwrap_or(method.end_byte());
    let signature = collapse(source.get(first.start_byte()..end)?.trim().trim_end_matches(';'));

    let mut cursor = params.walk();
    let param_types: Vec<String> = params
        .named_children(&mut cursor)
        .filter_map(|p| p.child_by_field_name("type").map(|t| collapse(text(&t, source)).replace(' ', "")))
        .collect();
    let id = format!("{name}({})", param_types.join(","));

    let modifiers = (0..method.child_count())
        .filter_map(|i| method.child(i))
        .find(|c| c.kind() == "modifiers")
        .map(|m| text_of(&m, source))
        .unwrap_or_default();
    let already_override = modifiers.contains("@Override");

    // The signature's own names only (the body's are not the interface's business), minus the
    // method's own type variables, which are not names to look up.
    let own_vars = type_parameters(method, source);
    let mut names = signature_names(method, source);
    names.retain(|n| !own_vars.contains(n));
    let blocked = nested_reason(&names, class_vars, nested);

    let object_method = matches!(
        id.as_str(),
        "toString()" | "hashCode()" | "equals(Object)" | "equals(java.lang.Object)"
    );
    let kind = if params.named_child_count() == 0
        && !signature.starts_with("void ")
        && (name.starts_with("get") && name.len() > 3 || name.starts_with("is") && name.len() > 2)
    {
        "getter"
    } else {
        "method"
    };

    Some(Candidate {
        declaration: declaration_of(method, source, &signature, &modifiers),
        id,
        signature,
        kind,
        selected: !already_override && !object_method,
        blocked,
        method_start: Some(method.start_byte()),
        already_override,
        names,
    })
}

/// The interface's text for a method: its Javadoc, `@Deprecated` if it had it, and the signature.
fn declaration_of(method: &Node<'_>, source: &str, signature: &str, modifiers: &str) -> String {
    let mut out = String::new();
    if let Some(doc) = method.prev_sibling().filter(|p| p.kind() == "block_comment") {
        let doc = text(&doc, source);
        if doc.starts_with("/**") {
            for (i, line) in doc.lines().enumerate() {
                let line = line.trim();
                out.push_str(&if i == 0 { line.to_string() } else { format!(" {line}") });
                out.push('\n');
            }
        }
    }
    if modifiers.contains("@Deprecated") {
        out.push_str("@Deprecated\n");
    }
    out.push_str(signature);
    out.push(';');
    out
}

/// The `type_identifier`s written anywhere under `node`.
fn type_names(node: &Node<'_>, source: &str) -> Vec<String> {
    let mut names: Vec<String> =
        descendants_any(*node, &["type_identifier"]).iter().map(|n| text_of(n, source)).collect();
    names.sort();
    names.dedup();
    names
}

/// The type names inside a method's signature only — everything before its body.
fn signature_names(method: &Node<'_>, source: &str) -> Vec<String> {
    let end = method.child_by_field_name("body").map(|b| b.start_byte()).unwrap_or(method.end_byte());
    let mut names: Vec<String> = descendants_any(*method, &["type_identifier"])
        .iter()
        .filter(|n| n.end_byte() <= end)
        .map(|n| text_of(n, source))
        .collect();
    names.sort();
    names.dedup();
    names
}

fn nested_reason(names: &[String], class_vars: &[String], nested: &[String]) -> String {
    names
        .iter()
        .find(|n| nested.contains(n) && !class_vars.contains(n))
        .map(|n| format!("its signature uses `{n}`, which is nested in the class and would not resolve from the interface"))
        .unwrap_or_default()
}

// ── writing ─────────────────────────────────────────────────────────────────────────────

fn is_identifier(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

fn check_names(decl: &Node<'_>, source: &str, type_name: &str, spec: &InterfaceSpec<'_>) -> Result<(), String> {
    if !is_identifier(spec.name) {
        return Err(format!("`{}` is not a valid Java name", spec.name));
    }
    if spec.name == type_name {
        return Err("the interface cannot have the class's own name".to_string());
    }
    if !spec.package.is_empty() && !spec.package.split('.').all(is_identifier) {
        return Err(format!("`{}` is not a valid package", spec.package));
    }
    if supertypes_of(decl, source).iter().any(|s| s == spec.name) {
        return Err(format!("`{type_name}` already implements `{}`", spec.name));
    }
    Ok(())
}

/// Whether the file writes `@Override` anywhere — the project's convention, as far as one file can
/// say it. A file that never uses it is not given a first one.
fn uses_override(source: &str) -> bool {
    source.contains("@Override")
}

/// The one edit the type's own declaration needs: `implements Name<…>`, or `, Name<…>` after the
/// interfaces it already has.
fn implements_edit(
    decl: &Node<'_>,
    name: &str,
    type_vars: &[String],
) -> Result<RefactorEdit, String> {
    let written = if type_vars.is_empty() { name.to_string() } else { format!("{name}<{}>", type_vars.join(", ")) };
    let interfaces = decl
        .child_by_field_name("interfaces")
        .or_else(|| (0..decl.child_count()).filter_map(|i| decl.child(i)).find(|c| c.kind() == "super_interfaces"));
    if let Some(existing) = interfaces {
        return Ok(RefactorEdit::new(existing.end_byte(), existing.end_byte(), format!(", {written}"), "implements"));
    }
    // After the last thing the header says before its body: `permits` follows `implements`, so it
    // is not an anchor, and a record's components are.
    let anchor = ["superclass", "parameters", "type_parameters", "name"]
        .iter()
        .filter_map(|f| decl.child_by_field_name(f))
        .map(|n| n.end_byte())
        .max()
        .ok_or("the type has no header to extend")?;
    Ok(RefactorEdit::new(anchor, anchor, format!(" implements {written}"), "implements"))
}

#[allow(clippy::too_many_arguments)]
fn interface_text(
    root: Node<'_>,
    source: &str,
    decl: &Node<'_>,
    spec: &InterfaceSpec<'_>,
    chosen: &[&Candidate],
    class_vars: &[String],
    type_params: Option<String>,
    class_package: &str,
    same_package: &dyn Fn(&str) -> bool,
    nl: &str,
) -> String {
    let mut out = String::new();
    if !spec.package.is_empty() {
        out.push_str(&format!("package {};{nl}{nl}", spec.package));
    }
    let imports = imports_for(root, source, chosen, class_vars, spec.package, class_package, same_package);
    if !imports.is_empty() {
        out.push_str(&imports.join(nl));
        out.push_str(nl);
        out.push_str(nl);
    }
    let public = spec.package != class_package || has_modifier(decl, source, "public");
    out.push_str(&format!(
        "{}interface {}{} {{{nl}",
        if public { "public " } else { "" },
        spec.name,
        type_params.unwrap_or_default()
    ));
    for c in chosen {
        out.push_str(nl);
        for line in c.declaration.lines() {
            out.push_str(&format!("{INDENT}{line}{nl}"));
        }
    }
    out.push('}');
    out.push_str(nl);
    out
}

/// The import lines the extracted signatures need.
///
/// The type's file's own imports narrowed to the names used; wildcard ones kept whole when a name
/// is left that nothing explicit, nothing implicit and nothing in the type's package accounts for;
/// and — only when the interface lands in **another package** — an import for each name the type
/// reached through its own.
fn imports_for(
    root: Node<'_>,
    source: &str,
    chosen: &[&Candidate],
    class_vars: &[String],
    package: &str,
    class_package: &str,
    same_package: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut used: Vec<String> = chosen.iter().flat_map(|c| c.names.iter().cloned()).collect();
    used.retain(|n| !class_vars.contains(n));
    used.sort();
    used.dedup();

    let imports = imports_of(root, source);
    let explicit = |what: &str| what.rsplit('.').next().unwrap_or(what).to_string();
    let plain = |whole: &str| !whole.contains("import static");

    let mut lines: Vec<String> = Vec::new();
    let mut unresolved: Vec<&String> = Vec::new();
    for name in &used {
        let hit = imports.iter().find(|(what, whole)| plain(whole) && !what.ends_with('*') && &explicit(what) == name);
        match hit {
            Some((_, whole)) => lines.push(whole.clone()),
            None => unresolved.push(name),
        }
    }
    let mut still: Vec<&String> = Vec::new();
    for name in unresolved {
        if package != class_package && same_package(name) {
            lines.push(format!("import {class_package}.{name};"));
        } else if !IMPLICIT.contains(&name.as_str()) && !(package == class_package && same_package(name)) {
            still.push(name);
        }
    }
    if !still.is_empty() {
        lines.extend(imports.iter().filter(|(what, whole)| plain(whole) && what.ends_with('*')).map(|(_, w)| w.clone()));
    }
    lines.sort();
    lines.dedup();
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::parse_java;

    const ORDER: &str = r#"package com.acme.order;

import java.util.List;
import java.io.IOException;

public class Order {
    private String id;

    /** The order's id. */
    public String getId() {
        return id;
    }

    public boolean isShipped() {
        return false;
    }

    @Override
    public String toString() {
        return id;
    }

    public <T extends Number> List<T> convert(List<T> in) throws IOException {
        return in;
    }

    public static Order empty() {
        return new Order();
    }

    private int secret() {
        return 1;
    }

    public Line first() {
        return null;
    }

    public static class Line {}
}
"#;

    fn model(source: &str) -> InterfaceModel {
        let tree = parse_java(source).unwrap();
        let at = source.find("class ").unwrap() + 8;
        interface_model(tree.root_node(), source, at).expect("a model")
    }

    fn extract(source: &str, name: &str, package: &str, ids: &[&str]) -> Result<(ExtractedInterface, String), String> {
        let tree = parse_java(source).unwrap();
        let at = source.find("class ").or_else(|| source.find("record ")).unwrap() + 8;
        let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        let done = extract_interface(
            tree.root_node(),
            source,
            at,
            InterfaceSpec { name, package, methods: &ids },
            &|n| n == "Money",
        )?;
        let edited = done.plan.apply(source);
        Ok((done, edited))
    }

    #[test]
    fn the_model_lists_public_instance_methods_only() {
        let m = model(ORDER);
        let ids: Vec<&str> = m.methods.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["getId()", "isShipped()", "toString()", "convert(List<T>)", "first()"]);
        assert_eq!(m.default_name, "IOrder");
        assert_eq!(m.kind, "class");
        assert_eq!(m.package, "com.acme.order");
    }

    #[test]
    fn getters_are_marked_and_overriding_methods_are_not_preselected() {
        let m = model(ORDER);
        let by = |id: &str| m.methods.iter().find(|x| x.id == id).unwrap();
        assert_eq!(by("getId()").kind, "getter");
        assert_eq!(by("isShipped()").kind, "getter");
        assert_eq!(by("convert(List<T>)").kind, "method");
        assert!(by("getId()").selected);
        assert!(!by("toString()").selected, "already an override");
    }

    #[test]
    fn a_method_naming_a_nested_type_is_blocked_with_the_reason() {
        let m = model(ORDER);
        let first = m.methods.iter().find(|x| x.id == "first()").unwrap();
        assert!(first.blocked.contains("Line"), "{}", first.blocked);
        assert!(extract(ORDER, "IOrder", "com.acme.order", &["first()"]).is_err());
    }

    #[test]
    fn the_interface_carries_generics_throws_docs_and_only_the_imports_it_uses() {
        let (done, _) = extract(ORDER, "IOrder", "com.acme.order", &["getId()", "convert(List<T>)"]).unwrap();
        let file = done.plan.new_source.unwrap().text;
        assert!(file.starts_with("package com.acme.order;\n\nimport java.io.IOException;\nimport java.util.List;\n\npublic interface IOrder {"), "{file}");
        assert!(file.contains("    /** The order's id. */\n    String getId();"), "{file}");
        assert!(file.contains("    <T extends Number> List<T> convert(List<T> in) throws IOException;"), "{file}");
        assert!(!file.contains("isShipped"));
    }

    #[test]
    fn the_class_gets_an_implements_clause_and_override_on_the_extracted_methods_only() {
        let (_, edited) = extract(ORDER, "IOrder", "com.acme.order", &["getId()", "isShipped()"]).unwrap();
        assert!(edited.contains("public class Order implements IOrder {"), "{edited}");
        assert!(edited.contains("    @Override\n    public String getId()"), "{edited}");
        assert!(edited.contains("    @Override\n    public boolean isShipped()"), "{edited}");
        // `toString` already had one and was not extracted; `convert` was not extracted.
        assert_eq!(edited.matches("@Override").count(), 3);
    }

    #[test]
    fn a_file_that_never_uses_override_is_not_given_one() {
        let src = "public class A {\n    public int f() { return 1; }\n}\n";
        let (_, edited) = extract(src, "IA", "", &["f()"]).unwrap();
        assert!(!edited.contains("@Override"));
        assert!(edited.contains("class A implements IA {"));
    }

    #[test]
    fn an_existing_implements_list_is_extended() {
        let src = "public class A implements Runnable, Cloneable {\n    public int f() { return 1; }\n}\n";
        let (_, edited) = extract(src, "IA", "", &["f()"]).unwrap();
        assert!(edited.contains("implements Runnable, Cloneable, IA {"), "{edited}");
    }

    #[test]
    fn extends_and_implements_compose() {
        let src = "public class A extends B {\n    public int f() { return 1; }\n}\n";
        let (_, edited) = extract(src, "IA", "", &["f()"]).unwrap();
        assert!(edited.contains("class A extends B implements IA {"), "{edited}");
    }

    #[test]
    fn a_generic_class_hands_its_type_parameters_over() {
        let src = "public class Box<T extends Comparable<T>> {\n    public T get() { return null; }\n}\n";
        let (done, edited) = extract(src, "IBox", "", &["get()"]).unwrap();
        assert!(edited.contains("class Box<T extends Comparable<T>> implements IBox<T> {"), "{edited}");
        let file = done.plan.new_source.unwrap().text;
        assert!(file.contains("public interface IBox<T extends Comparable<T>> {"), "{file}");
        assert!(file.contains("T get();"));
    }

    #[test]
    fn a_record_offers_its_components_as_accessors() {
        let src = "package p;\n\npublic record Point(int x, List<String> tags) {\n    public double norm() { return 0; }\n}\n";
        let tree = parse_java(src).unwrap();
        let m = interface_model(tree.root_node(), src, src.find("record").unwrap() + 8).unwrap();
        assert_eq!(m.kind, "record");
        let ids: Vec<&str> = m.methods.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["x()", "tags()", "norm()"]);
        assert_eq!(m.methods[0].kind, "component");
    }

    #[test]
    fn a_record_implements_the_interface_after_its_components() {
        let src = "public record Point(int x, int y) {\n}\n";
        let (done, edited) = extract(src, "IPoint", "", &["x()", "y()"]).unwrap();
        assert!(edited.contains("record Point(int x, int y) implements IPoint {"), "{edited}");
        let file = done.plan.new_source.unwrap().text;
        assert!(file.contains("    int x();\n\n    int y();\n"), "{file}");
    }

    #[test]
    fn an_explicit_record_accessor_is_listed_once_and_gets_its_override() {
        let src = "public record P(int x) {\n    @Override\n    public int x() { return x; }\n}\n";
        let tree = parse_java(src).unwrap();
        let m = interface_model(tree.root_node(), src, src.find("record").unwrap() + 8).unwrap();
        assert_eq!(m.methods.len(), 1);
    }

    #[test]
    fn another_package_makes_it_public_and_imports_what_the_class_reached_in_its_own() {
        let src = "package a;\n\nclass A {\n    public Money total() { return null; }\n}\n";
        let (done, _) = extract(src, "IA", "b.api", &["total()"]).unwrap();
        assert!(done.needs_import);
        let file = done.plan.new_source.unwrap().text;
        assert!(file.starts_with("package b.api;\n\nimport a.Money;\n\npublic interface IA {"), "{file}");
    }

    #[test]
    fn a_wildcard_import_is_kept_when_a_name_is_left_unexplained() {
        let src = "import java.util.*;\n\npublic class A {\n    public Map<String, Foo> m() { return null; }\n}\n";
        let (done, _) = extract(src, "IA", "", &["m()"]).unwrap();
        assert!(done.plan.new_source.unwrap().text.contains("import java.util.*;"));
    }

    #[test]
    fn bad_names_and_empty_choices_are_refused_by_name() {
        let src = "public class A {\n    public int f() { return 1; }\n}\n";
        assert!(extract(src, "1A", "", &["f()"]).unwrap_err().contains("valid"));
        assert!(extract(src, "A", "", &["f()"]).unwrap_err().contains("own name"));
        assert!(extract(src, "IA", "", &[]).unwrap_err().contains("at least one"));
        assert!(extract(src, "IA", "", &["g()"]).unwrap_err().contains("g()"));
        let already = "public class A implements IA {\n    public int f() { return 1; }\n}\n";
        assert!(extract(already, "IA", "", &["f()"]).unwrap_err().contains("already"));
    }

    #[test]
    fn an_interface_or_an_enum_has_nothing_to_extract() {
        let src = "public interface I {\n    int f();\n}\n";
        let tree = parse_java(src).unwrap();
        assert!(interface_model(tree.root_node(), src, 20).is_none());
    }

    #[test]
    fn crlf_files_keep_their_line_endings() {
        let src = "public class A {\r\n    @Override\r\n    public int g() { return 1; }\r\n    public int f() { return 1; }\r\n}\r\n";
        let (done, edited) = extract(src, "IA", "", &["f()"]).unwrap();
        assert!(done.plan.new_source.unwrap().text.contains("\r\n    int f();\r\n"));
        assert!(edited.contains("@Override\r\n    public int f()"), "{edited:?}");
    }
}
