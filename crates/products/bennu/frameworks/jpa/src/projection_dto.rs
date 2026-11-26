//! "Add a DTO with `from(…)`" — Alt+Enter on a projection interface.
//!
//! A projection is what a query returns; a DTO is what the rest of the code should hold. The interface
//! is a Spring-built proxy over a row, so it cannot be a plain value (no `equals`, no serialization to
//! speak of), and it stays tied to the query it came from. This writes the plain value next to it — a
//! member type of the interface itself, so the offer is one edit to one file — and the one method that
//! converts: `Dto.from(row)`.
//!
//! Two offers, because the project's Java level is not known here: a `record` (Java 16+) and a `final
//! class` that compiles anywhere.
//!
//! **Not offered** when it cannot be certain the text compiles: an interface that extends others (their
//! getters' types may need imports this file does not have), one with no abstract getter, one that
//! already has a member called `Dto`, a one-line declaration.

use bennu_ext::prelude::{ExtEdit, ExtIntention};

use crate::index::JavaUnit;
use crate::model::{JpaModel, ProjectionGetter};
use crate::scan::scan_java;

const REPOSITORY_HINT: &str = "Repository";

/// The offers at `offset` of a buffer.
pub fn intentions(model: &JpaModel, path: &str, source: &str, offset: usize) -> Vec<ExtIntention> {
    // A cheap gate before a parse: an interface with abstract `get…()` methods.
    if !source.contains("interface") || !source.contains("get") && !source.contains("is") {
        return Vec::new();
    }
    let Some(facts) = scan_java(path, source) else { return Vec::new() };
    let unit = JavaUnit { facts, text: source.to_string() };
    for t in &unit.facts.types {
        if t.kind != "interface" || t.name.ends_with(REPOSITORY_HINT) {
            continue;
        }
        if !caret_on_header(source, t.name_offset, offset) || !t.extends.is_empty() || !t.implements.is_empty() {
            continue;
        }
        // A repository is recognised by what it extends, which the line above already excluded; a
        // type some repository returns is a projection even when no repository is open.
        if model.repositories.iter().any(|r| r.fqcn == t.fqcn) {
            continue;
        }
        let getters = crate::index::getters_of(t);
        if getters.is_empty() {
            continue;
        }
        if unit.facts.types.iter().any(|n| n.fqcn == format!("{}.Dto", t.fqcn)) {
            continue;
        }
        let Some(close) = closing_brace(source, t.name_offset) else { continue };
        let line_start = source[..close].rfind('\n').map_or(0, |i| i + 1);
        // The brace must open its own line, or inserting a block "before the line" would land inside
        // the declaration.
        if !source[line_start..close].trim().is_empty() {
            continue;
        }
        let base = &source[line_start..close];
        let unit_indent = indent_unit(source, &getters, base);
        let inner = format!("{base}{unit_indent}");
        let make = |text: String| vec![ExtEdit::insert(line_start, text)];
        return vec![
            ExtIntention {
                id: "jpa.projection.dto-record".into(),
                label: format!("Add a DTO record to {} with from(…)", t.name),
                edits: make(record_text(&t.name, &getters, &inner, &unit_indent)),
            },
            ExtIntention {
                id: "jpa.projection.dto-class".into(),
                label: format!("Add a DTO class to {} with from(…)", t.name),
                edits: make(class_text(&t.name, &getters, &inner, &unit_indent)),
            },
        ];
    }
    Vec::new()
}

/// Whether the caret is on the line that names the type — the one place a type-level offer is made,
/// so it does not follow the caret through the whole body.
pub(crate) fn caret_on_header(source: &str, name_offset: usize, offset: usize) -> bool {
    let line_start = source[..name_offset].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[name_offset..].find('\n').map_or(source.len(), |i| name_offset + i);
    (line_start..=line_end).contains(&offset)
}

/// One step of indentation, read from how the getters are indented relative to the closing brace.
fn indent_unit(source: &str, getters: &[ProjectionGetter], base: &str) -> String {
    let first = getters[0].offset;
    let line_start = source[..first].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = source[line_start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    match indent.strip_prefix(base) {
        Some(step) if !step.is_empty() => step.to_string(),
        _ => "    ".to_string(),
    }
}

/// The type a component is declared with, as the getter wrote it.
fn components(getters: &[ProjectionGetter]) -> String {
    getters.iter().map(|g| format!("{} {}", g.type_text, g.property)).collect::<Vec<_>>().join(", ")
}

fn from_method(owner: &str, dto: &str, getters: &[ProjectionGetter], pad: &str, step: &str) -> String {
    let args = getters.iter().map(|g| format!("row.{}()", g.method)).collect::<Vec<_>>().join(", ");
    format!(
        "{pad}static {dto} from({owner} row) {{\n{pad}{step}return new {dto}({args});\n{pad}}}\n"
    )
}

fn record_text(owner: &str, getters: &[ProjectionGetter], inner: &str, step: &str) -> String {
    let pad = format!("{inner}{step}");
    format!(
        "\n{inner}/** A plain copy of a row of this projection — what the rest of the code should hold. */\n{inner}record Dto({}) {{\n{}{inner}}}\n",
        components(getters),
        from_method(owner, "Dto", getters, &pad, step),
    )
}

fn class_text(owner: &str, getters: &[ProjectionGetter], inner: &str, step: &str) -> String {
    let pad = format!("{inner}{step}");
    let mut out = format!("\n{inner}/** A plain copy of a row of this projection — what the rest of the code should hold. */\n{inner}final class Dto {{\n");
    for g in getters {
        out.push_str(&format!("{pad}private final {} {};\n", g.type_text, g.property));
    }
    out.push_str(&format!("\n{pad}Dto({}) {{\n", components(getters)));
    for g in getters {
        out.push_str(&format!("{pad}{step}this.{0} = {0};\n", g.property));
    }
    out.push_str(&format!("{pad}}}\n\n"));
    out.push_str(&from_method(owner, "Dto", getters, &pad, step));
    for g in getters {
        out.push_str(&format!("\n{pad}public {} {}() {{\n{pad}{step}return {};\n{pad}}}\n", g.type_text, g.method, g.property));
    }
    out.push_str(&format!("{inner}}}\n"));
    out
}

/// The byte index of the `}` that closes the type whose name is at `name_offset`, skipping what the
/// brace-counting must not see: comments, string and char literals, text blocks.
pub(crate) fn closing_brace(source: &str, name_offset: usize) -> Option<usize> {
    let b = source.as_bytes();
    let mut i = name_offset + source.get(name_offset..)?.find('{')?;
    let mut depth = 0usize;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            b'"' if source[i..].starts_with("\"\"\"") => {
                i += 3;
                while i < b.len() && !source[i..].starts_with("\"\"\"") {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 3;
                continue;
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(src: &str, caret_on: &str) -> Vec<ExtIntention> {
        let at = src.find(caret_on).unwrap() + 1;
        intentions(&JpaModel::default(), "/p/Row.java", src, at)
    }

    fn apply(src: &str, i: &ExtIntention) -> String {
        let mut out = src.to_string();
        for e in i.edits.iter().rev() {
            out.replace_range(e.start..e.end, &e.text);
        }
        out
    }

    const ROW: &str = "package p;\n\npublic interface Row {\n    Long getId();\n    String getName();\n}\n";

    #[test]
    fn a_projection_interface_is_offered_a_record_and_a_class() {
        let o = offer(ROW, "Row {");
        assert_eq!(o.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["jpa.projection.dto-record", "jpa.projection.dto-class"]);
    }

    #[test]
    fn the_record_goes_inside_the_interface_with_a_from_method() {
        let o = offer(ROW, "Row {");
        let out = apply(ROW, &o[0]);
        assert!(out.contains("    record Dto(Long id, String name) {"), "{out}");
        assert!(out.contains("        static Dto from(Row row) {\n            return new Dto(row.getId(), row.getName());"), "{out}");
        assert!(out.trim_end().ends_with("}\n}"), "the interface still closes last: {out}");
    }

    #[test]
    fn the_class_has_fields_a_constructor_from_and_getters() {
        let out = apply(ROW, &offer(ROW, "Row {")[1]);
        for needle in [
            "final class Dto {",
            "private final Long id;",
            "Dto(Long id, String name) {",
            "this.id = id;",
            "static Dto from(Row row)",
            "public Long getId() {",
            "return name;",
        ] {
            assert!(out.contains(needle), "{needle} in\n{out}");
        }
    }

    #[test]
    fn it_is_offered_on_the_header_line_only() {
        assert!(offer(ROW, "getName").is_empty());
        assert!(!offer(ROW, "interface Row").is_empty());
    }

    #[test]
    fn what_could_not_be_written_with_certainty_is_not_offered() {
        // Extends another: its getters' types may need imports this file does not have.
        assert!(offer("package p;\npublic interface Row extends Base {\n    Long getId();\n}\n", "Row ext").is_empty());
        // No abstract getter.
        assert!(offer("package p;\npublic interface Row {\n    void run();\n}\n", "Row {").is_empty());
        // Already has a Dto.
        assert!(offer("package p;\npublic interface Row {\n    Long getId();\n    record Dto(Long id) {}\n}\n", "Row {").is_empty());
        // One-line declaration: there is no line of its own to insert before.
        assert!(offer("package p;\npublic interface Row { Long getId(); }\n", "Row {").is_empty());
    }

    #[test]
    fn braces_in_strings_and_comments_do_not_end_the_interface_early() {
        let src = "package p;\npublic interface Row {\n    // } not the end\n    String NAME = \"}\";\n    Long getId();\n}\n";
        let out = apply(src, &offer(src, "Row {")[0]);
        assert!(out.contains("record Dto(Long id)"), "{out}");
    }

    #[test]
    fn a_boolean_getter_keeps_its_is_name_in_from() {
        let src = "package p;\npublic interface Row {\n    boolean isActive();\n}\n";
        let out = apply(src, &offer(src, "Row {")[0]);
        assert!(out.contains("record Dto(boolean active)") && out.contains("row.isActive()"), "{out}");
    }
}
