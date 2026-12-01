//! From field injection to constructor injection: every `@Autowired` field loses the annotation and becomes `final`, and
//! the class gets the constructor that sets them — `@Qualifier`s moving onto its parameters. A class Lombok already gives
//! a constructor (`@RequiredArgsConstructor`, `@AllArgsConstructor`) only needs the fields `final`.
//!
//! A class that writes a constructor of its own is left as it is and named in the preview: merging the injected fields
//! into it is a decision about its callers, not a rewrite.

use std::sync::Arc;

use bennu_commands::prelude::Place;
use bennu_java::prelude::{FieldDecl, TypeDecl};

use super::{admits, annotation_removal_end, find_word, import_removal_end, indent_at, Plan};
use crate::code_lookup::model::{carries, JavaFile};

const AUTOWIRED_IMPORT: &str = "org.springframework.beans.factory.annotation.Autowired";

pub(super) fn plan(files: &[Arc<JavaFile>], here: &str, place: Option<&Place>) -> Plan {
    let mut plan = Plan::default();
    let (mut classes, mut skipped) = (0usize, Vec::new());
    for file in files.iter().filter(|f| !f.test) {
        let mut removed = 0usize;
        for t in file.types() {
            let injected: Vec<&FieldDecl> = t.fields.iter().filter(|f| !f.is_static && f.span.is_some() && carries(&f.annotations, "Autowired")).collect();
            if injected.is_empty() || !admits(place, here, file, Some(t)) {
                continue;
            }
            let lombok = carries(&t.annotations, "RequiredArgsConstructor") || carries(&t.annotations, "AllArgsConstructor");
            if !lombok && t.methods.iter().any(|m| m.name == "<init>" && m.span.is_some()) {
                skipped.push(t.name.clone());
                continue;
            }
            for f in &injected {
                removed += rewrite_field(&mut plan, file, f);
            }
            if !lombok {
                add_constructor(&mut plan, file, t, &injected);
            }
            classes += 1;
        }
        // the import goes when no `@Autowired` is left in the file
        if removed > 0 && file.source.matches("@Autowired").count() == removed {
            if let Some(span) = file.symbols.imports.iter().find(|i| i.path == AUTOWIRED_IMPORT).and_then(|i| i.span) {
                plan.edit(&file.path, &file.source, span.start, import_removal_end(&file.source, span.start, span.end), "", "import", false);
            }
        }
    }
    plan.label = format!("{classes} class{}", if classes == 1 { "e" } else { "i" });
    if !skipped.is_empty() {
        plan.label.push_str(&format!("; lasciate com’erano perché hanno già un costruttore: {}", skipped.join(", ")));
    }
    plan
}

/// The field without `@Autowired` (and `@Qualifier`, which moves to the constructor), and `final`. The edits it made.
fn rewrite_field(plan: &mut Plan, file: &JavaFile, f: &FieldDecl) -> usize {
    let mut removed = 0;
    for a in f.annotations.iter().filter(|a| a.name == "Autowired" || (a.name == "Qualifier")) {
        plan.edit(&file.path, &file.source, a.start, annotation_removal_end(&file.source, a.end), "", "removal", false);
        removed += usize::from(a.name == "Autowired");
    }
    if !f.is_final {
        if let Some(at) = type_start(file, f) {
            plan.edit(&file.path, &file.source, at, at, "final ", "declaration", false);
        }
    }
    removed
}

/// Where the field's type is written: the last occurrence of it before the name, after its annotations (or the start of
/// its line). The field's span is its name, so the type is looked for before it.
fn type_start(file: &JavaFile, f: &FieldDecl) -> Option<usize> {
    let span = f.span?;
    let name_at = find_word(&file.source, &f.name, span.start)?;
    let line_start = file.source[..name_at].rfind('\n').map_or(0, |i| i + 1);
    let from = f.annotations.iter().map(|a| a.end).filter(|e| *e <= name_at).max().unwrap_or(line_start).max(line_start.min(name_at));
    let head = file.source.get(from..name_at)?;
    let first = f.type_text.split(['<', '[']).next().unwrap_or(&f.type_text).trim();
    head.rfind(first).map(|i| from + i)
}

/// Where a field's statement ends: past its `;`.
fn statement_end(source: &str, from: usize) -> usize {
    source[from..].find(';').map_or(from, |i| from + i + 1)
}

/// The constructor setting every injected field, after the last field of the class.
fn add_constructor(plan: &mut Plan, file: &JavaFile, t: &TypeDecl, injected: &[&FieldDecl]) {
    let Some(after) = t.fields.iter().filter_map(|f| f.span).map(|s| statement_end(&file.source, s.end)).max() else { return };
    let first = injected[0].span.map_or(after, |s| s.start);
    let indent = indent_at(&file.source, first);
    let nl = if file.source.contains("\r\n") { "\r\n" } else { "\n" };
    let params: Vec<String> = injected
        .iter()
        .map(|f| {
            let qualifier = f.annotations.iter().find(|a| a.name == "Qualifier").map(|a| format!("{} ", file.text(a.start, a.end))).unwrap_or_default();
            format!("{qualifier}{} {}", f.type_text, f.name)
        })
        .collect();
    let mut text = format!("{nl}{nl}{indent}public {}({}) {{", t.name, params.join(", "));
    for f in injected {
        text.push_str(&format!("{nl}{indent}    this.{0} = {0};", f.name));
    }
    text.push_str(&format!("{nl}{indent}}}"));
    plan.edit(&file.path, &file.source, after, after, text, "declaration", false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bulk_edit::{applied, parsed};

    const SERVICE: &str = "package it.app;\n\nimport org.springframework.beans.factory.annotation.Autowired;\n\n@Service\npublic class OrderService {\n    @Autowired\n    private OrderRepository repo;\n\n    @Autowired\n    @Qualifier(\"fast\")\n    private Mailer mailer;\n\n    public void save() {\n    }\n}\n";
    const S: &str = "C:/p/src/main/java/it/app/OrderService.java";

    #[test]
    fn fields_become_final_and_a_constructor_sets_them() {
        let files = parsed(&[(S, SERVICE)]);
        let out = applied(&plan(&files, "", None), S, SERVICE);
        assert_eq!(
            out,
            "package it.app;\n\n@Service\npublic class OrderService {\n    private final OrderRepository repo;\n\n    private final Mailer mailer;\n\n    public OrderService(OrderRepository repo, @Qualifier(\"fast\") Mailer mailer) {\n        this.repo = repo;\n        this.mailer = mailer;\n    }\n\n    public void save() {\n    }\n}\n"
        );
    }

    #[test]
    fn a_class_with_its_own_constructor_is_named_not_rewritten() {
        let src = "class A {\n    @Autowired\n    private B b;\n    A() {}\n}\n";
        let files = parsed(&[("C:/p/src/main/java/A.java", src)]);
        let p = plan(&files, "", None);
        assert!(p.files.is_empty());
        assert!(p.label.contains(": A"), "{}", p.label);
    }

    #[test]
    fn lombok_gives_the_constructor() {
        let src = "@RequiredArgsConstructor\nclass A {\n    @Autowired\n    private B b;\n}\n";
        let files = parsed(&[("C:/p/src/main/java/A.java", src)]);
        assert_eq!(applied(&plan(&files, "", None), "C:/p/src/main/java/A.java", src), "@RequiredArgsConstructor\nclass A {\n    private final B b;\n}\n");
    }
}
