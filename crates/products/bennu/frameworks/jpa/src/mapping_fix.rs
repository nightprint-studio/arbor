//! The text edits behind the fixes `mapping_check` offers: an annotation to add or take away, an
//! import to bring in, a parameter to append, a type argument to correct.
//!
//! Everything here works on the buffer's text and the offsets the scan gave, and returns edits in the
//! **original** offsets — the host applies a fix's edits together, so none of them may be computed
//! against text another one has already changed.

use bennu_proto::prelude::Diagnostic;

use crate::index::JavaUnit;

/// One replacement, in the offsets of the text it was computed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl Edit {
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Self { start: at, end: at, text: text.into() }
    }
    pub fn replace(start: usize, end: usize, text: impl Into<String>) -> Self {
        Self { start, end, text: text.into() }
    }
    pub fn delete(start: usize, end: usize) -> Self {
        Self::replace(start, end, "")
    }
}

/// What Alt+Enter offers for a problem: a label and the edits that make it go away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub label: String,
    pub edits: Vec<Edit>,
}

/// A fix, and the problem it belongs to — `(code, start, end)` is how the editor ties them together.
#[derive(Debug, Clone)]
pub struct FixFor {
    pub code: String,
    pub start: usize,
    pub end: usize,
    pub fix: Fix,
}

/// A problem and the fixes for it.
#[derive(Debug, Clone)]
pub struct Finding {
    pub diagnostic: Diagnostic,
    pub fixes: Vec<Fix>,
}

impl Finding {
    pub fn new(start: usize, end: usize, severity: &str, code: &str, message: String) -> Self {
        Self {
            diagnostic: Diagnostic {
                start,
                end,
                severity: severity.into(),
                message,
                code: code.into(),
                ..Diagnostic::default()
            },
            fixes: Vec::new(),
        }
    }

    pub fn fix(mut self, label: impl Into<String>, edits: Vec<Edit>) -> Self {
        if !edits.is_empty() {
            self.fixes.push(Fix { label: label.into(), edits });
        }
        self
    }
}

/// The start of the line `at` is on.
pub fn line_start(text: &str, at: usize) -> usize {
    text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1)
}

/// The whitespace a line begins with.
pub fn indent_at(text: &str, at: usize) -> String {
    let start = line_start(text, at);
    text[start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

/// Whether nothing but whitespace stands between the start of the line and `at`.
fn first_on_its_line(text: &str, at: usize) -> bool {
    text[line_start(text, at)..at].trim().is_empty()
}

/// The edit that brings `fqcn` into scope, or `None` when it already is — imported by name, or by
/// the wildcard of its package.
pub fn import_edit(unit: &JavaUnit, fqcn: &str) -> Option<Edit> {
    let package = fqcn.rsplit_once('.').map(|(p, _)| p).unwrap_or("");
    let wildcard = format!("{package}.*");
    if unit.facts.imports.iter().any(|i| i == fqcn || *i == wildcard) {
        return None;
    }
    let text = &unit.text;
    // After the last import; else after the package line, with a blank line between.
    let mut offset = 0usize;
    let (mut after_import, mut after_package) = (None, None);
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("import ") {
            after_import = Some(offset + line.len());
        } else if t.starts_with("package ") && after_package.is_none() {
            after_package = Some(offset + line.len());
        }
        offset += line.len();
    }
    let line = format!("import {fqcn};\n");
    Some(match (after_import, after_package) {
        (Some(at), _) => Edit::insert(at, line),
        (None, Some(at)) => Edit::insert(at, format!("\n{line}")),
        (None, None) => Edit::insert(0, format!("{line}\n")),
    })
}

/// Take an annotation out, with the line it was alone on.
pub fn remove_annotation(text: &str, start: usize, end: usize) -> Edit {
    let mut stop = end;
    let bytes = text.as_bytes();
    while stop < bytes.len() && (bytes[stop] == b' ' || bytes[stop] == b'\t') {
        stop += 1;
    }
    if first_on_its_line(text, start) {
        let newline = if text[stop..].starts_with("\r\n") {
            2
        } else if text[stop..].starts_with('\n') {
            1
        } else {
            0
        };
        if newline > 0 {
            return Edit::delete(line_start(text, start), stop + newline);
        }
    }
    Edit::delete(start, stop)
}

/// Write `annotation` in front of the one at `before`, on its own line when that one is.
pub fn annotation_before(text: &str, before: usize, annotation: &str) -> Edit {
    if first_on_its_line(text, before) {
        let indent = indent_at(text, before);
        Edit::insert(before, format!("{annotation}\n{indent}"))
    } else {
        Edit::insert(before, format!("{annotation} "))
    }
}

/// The edit that appends `param` to the parameter list of the method whose name starts at `name_at`.
pub fn append_parameter(text: &str, name_at: usize, name_len: usize, param: &str) -> Option<Edit> {
    let bytes = text.as_bytes();
    let mut open = name_at + name_len;
    while open < bytes.len() && bytes[open].is_ascii_whitespace() {
        open += 1;
    }
    if bytes.get(open) != Some(&b'(') {
        return None;
    }
    let mut depth = 0usize;
    let mut close = None;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let inner = &text[open + 1..close];
    if inner.trim().is_empty() {
        return Some(Edit::replace(open + 1, close, param));
    }
    // Right after the last parameter, not after the line break the list may end with.
    let last = open + 1 + inner.trim_end().len();
    Some(Edit::insert(last, format!(", {param}")))
}

/// The span of the second type argument of the `<A, B>` that follows `name_at` — the id type of
/// `extends JpaRepository<Order, Long>`.
pub fn second_type_argument(text: &str, name_at: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let window_end = text[name_at..].find('{').map_or(text.len(), |i| name_at + i);
    let open = text[name_at..window_end].find('<')? + name_at;
    let (mut depth, mut arg_start, mut index) = (0usize, open + 1, 0usize);
    for i in open..window_end {
        match bytes[i] {
            b'<' => depth += 1,
            b'>' => {
                depth -= 1;
                if depth == 0 {
                    return (index == 1).then(|| trim_span(text, arg_start, i));
                }
            }
            b',' if depth == 1 => {
                if index == 1 {
                    return Some(trim_span(text, arg_start, i));
                }
                index += 1;
                arg_start = i + 1;
            }
            _ => {}
        }
    }
    None
}

fn trim_span(text: &str, start: usize, end: usize) -> (usize, usize) {
    let s = &text[start..end];
    let lead = s.len() - s.trim_start().len();
    (start + lead, start + lead + s.trim().len())
}

/// Just past the `{` that opens the body of the type whose name starts at `name_at`.
pub fn body_start(text: &str, name_at: usize) -> Option<usize> {
    text[name_at..].find('{').map(|i| name_at + i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::scan_java;

    fn unit(text: &str) -> JavaUnit {
        JavaUnit { facts: scan_java("/p/T.java", text).unwrap(), text: text.to_string() }
    }

    fn apply(text: &str, edits: &[Edit]) -> String {
        let mut sorted: Vec<&Edit> = edits.iter().collect();
        sorted.sort_by(|a, b| b.start.cmp(&a.start));
        let mut out = text.to_string();
        for e in sorted {
            out.replace_range(e.start..e.end, &e.text);
        }
        out
    }

    #[test]
    fn an_import_goes_after_the_last_one_and_is_not_repeated() {
        let t = "package p;\n\nimport a.A;\nimport b.B;\n\nclass X {}\n";
        let u = unit(t);
        let e = import_edit(&u, "c.C").unwrap();
        assert_eq!(apply(t, &[e]), "package p;\n\nimport a.A;\nimport b.B;\nimport c.C;\n\nclass X {}\n");
        assert!(import_edit(&u, "a.A").is_none());
        let wild = unit("package p;\nimport c.*;\nclass X {}\n");
        assert!(import_edit(&wild, "c.C").is_none());
        let none = unit("package p;\nclass X {}\n");
        assert_eq!(apply("package p;\nclass X {}\n", &[import_edit(&none, "c.C").unwrap()]), "package p;\n\nimport c.C;\nclass X {}\n");
    }

    #[test]
    fn an_annotation_alone_on_its_line_goes_with_the_line() {
        let t = "class X {\n    @Temporal(TemporalType.DATE)\n    LocalDate d;\n}\n";
        let (s, e) = (t.find("@Temporal").unwrap(), t.find("\n    LocalDate").unwrap());
        assert_eq!(apply(t, &[remove_annotation(t, s, e)]), "class X {\n    LocalDate d;\n}\n");
        let inline = "class X { @Temporal(x) LocalDate d; }";
        let (s, e) = (inline.find("@Temporal").unwrap(), inline.find(" LocalDate").unwrap());
        assert_eq!(apply(inline, &[remove_annotation(inline, s, e)]), "class X { LocalDate d; }");
    }

    #[test]
    fn an_annotation_is_written_before_another_on_its_line_or_inline() {
        let t = "interface R {\n    @Query(\"x\")\n    int a();\n    int c(); @Query(\"y\") int b();\n}\n";
        let a = t.find("@Query(\"x\")").unwrap();
        let b = t.find("@Query(\"y\")").unwrap();
        assert!(apply(t, &[annotation_before(t, a, "@Modifying")]).contains("    @Modifying\n    @Query(\"x\")"));
        assert!(apply(t, &[annotation_before(t, b, "@Modifying")]).contains("@Modifying @Query(\"y\") int b();"));
    }

    #[test]
    fn a_parameter_is_appended_after_the_last_one() {
        let t = "interface R { Page<A> a(); Page<A> b(String s,\n   int n\n); }";
        let (a, b) = (t.find("a()").unwrap(), t.find("b(").unwrap());
        assert_eq!(apply(t, &[append_parameter(t, a, 1, "Pageable pageable").unwrap()]), t.replace("a()", "a(Pageable pageable)"));
        let got = apply(t, &[append_parameter(t, b, 1, "Pageable pageable").unwrap()]);
        assert!(got.contains("int n, Pageable pageable\n);"), "{got}");
    }

    #[test]
    fn the_second_type_argument_is_found_through_nested_generics() {
        let t = "interface R extends JpaRepository<Order<X, Y>, String> { }";
        let (s, e) = second_type_argument(t, t.find('R').unwrap()).unwrap();
        assert_eq!(&t[s..e], "String");
        assert!(second_type_argument("interface R extends Foo<Order> { }", 10).is_none());
    }

    #[test]
    fn the_body_starts_after_its_brace() {
        let t = "class X extends Y<A> {\n  int a;\n}";
        assert_eq!(&t[body_start(t, 6).unwrap()..], "\n  int a;\n}");
    }
}
