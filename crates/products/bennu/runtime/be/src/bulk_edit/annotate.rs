//! An annotation added to every declaration that fits, or taken off: `aggiungi @Transactional(readOnly = true) ai metodi
//! find dei service`, `togli @Deprecated da OrderService`.
//!
//! A declaration that already carries it is left alone (adding twice does not compile); the annotation's import comes
//! along when Bennu knows where it lives, or when the command wrote it qualified.

use std::sync::Arc;

use bennu_commands::prelude::{BulkEdit, BulkTarget};
use bennu_java::prelude::Annotation;

use super::{admits, annotation_removal_end, import_insertion, indent_at, Plan};
use crate::code_lookup::model::{carries, visibility_word, JavaFile};

/// Where the annotations a command usually names live — what an added one is imported from.
const KNOWN: &[(&str, &str)] = &[
    ("Transactional", "org.springframework.transaction.annotation.Transactional"),
    ("Autowired", "org.springframework.beans.factory.annotation.Autowired"),
    ("Service", "org.springframework.stereotype.Service"),
    ("Component", "org.springframework.stereotype.Component"),
    ("Repository", "org.springframework.stereotype.Repository"),
    ("Cacheable", "org.springframework.cache.annotation.Cacheable"),
    ("Async", "org.springframework.scheduling.annotation.Async"),
    ("PreAuthorize", "org.springframework.security.access.prepost.PreAuthorize"),
    ("Slf4j", "lombok.extern.slf4j.Slf4j"),
    ("Getter", "lombok.Getter"),
    ("Setter", "lombok.Setter"),
    ("Data", "lombok.Data"),
    ("Builder", "lombok.Builder"),
    ("RequiredArgsConstructor", "lombok.RequiredArgsConstructor"),
    ("NonNull", "lombok.NonNull"),
    ("Nullable", "org.springframework.lang.Nullable"),
    ("Valid", "jakarta.validation.Valid"),
    ("JsonIgnore", "com.fasterxml.jackson.annotation.JsonIgnore"),
];

pub(super) fn plan(files: &[Arc<JavaFile>], here: &str, edit: &BulkEdit) -> Plan {
    let BulkEdit::Annotate { annotation, remove, target, name, visibility, place } = edit else { return Plan::default() };
    let written = annotation.trim_start_matches('@');
    let qualified = written.split('(').next().unwrap_or(written).trim();
    let simple = qualified.rsplit('.').next().unwrap_or(qualified);
    let import = if qualified.contains('.') { None } else { KNOWN.iter().find(|(n, _)| *n == simple).map(|(_, f)| *f) };
    let mut plan = Plan::default();
    let mut count = 0usize;
    for file in files {
        if !admits(place.as_ref(), here, file, None) {
            continue;
        }
        let before = count;
        for t in file.types() {
            if !admits(place.as_ref(), here, file, Some(t)) {
                continue;
            }
            let mut sites: Vec<(usize, &[Annotation])> = Vec::new();
            if matches!(target, BulkTarget::Classes | BulkTarget::Any) {
                if let Some(s) = t.span {
                    sites.push((s.start, &t.annotations));
                }
            }
            if matches!(target, BulkTarget::Methods | BulkTarget::Any) {
                for m in &t.methods {
                    let fits = m.name != "<init>"
                        && name.as_deref().is_none_or(|n| m.name.starts_with(n))
                        && visibility.as_deref().is_none_or(|v| visibility_word(m.visibility) == v);
                    if let (true, Some(s)) = (fits, m.span) {
                        sites.push((s.start, &m.annotations));
                    }
                }
            }
            if matches!(target, BulkTarget::Fields | BulkTarget::Any) {
                for f in &t.fields {
                    let fits = name.as_deref().is_none_or(|n| f.name.starts_with(n)) && visibility.as_deref().is_none_or(|v| visibility_word(f.visibility) == v);
                    if let (true, Some(s)) = (fits, f.span) {
                        sites.push((s.start, &f.annotations));
                    }
                }
            }
            for (at, annotations) in sites {
                if *remove {
                    for a in annotations.iter().filter(|a| a.name == simple) {
                        plan.edit(&file.path, &file.source, a.start, annotation_removal_end(&file.source, a.end), "", "removal", false);
                        count += 1;
                    }
                } else if !carries(annotations, simple) {
                    let indent = indent_at(&file.source, at);
                    let newline = if file.source.contains("\r\n") { "\r\n" } else { "\n" };
                    plan.edit(&file.path, &file.source, at, at, format!("@{written}{newline}{indent}"), "declaration", false);
                    count += 1;
                }
            }
        }
        if count > before && !*remove {
            if let Some((at, text)) = import.and_then(|fqn| import_insertion(file, fqn)) {
                plan.edit(&file.path, &file.source, at, at, text, "import", false);
            }
        }
    }
    plan.label = format!("{count} dichiarazion{}", if count == 1 { "e" } else { "i" });
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bulk_edit::{applied, parsed};
    use bennu_commands::prelude::Place;

    const SERVICE: &str = "package it.app;\n\nimport java.util.List;\n\n@Service\npublic class OrderService {\n    public List<Order> findAll() {\n        return null;\n    }\n\n    @Transactional\n    public Order findOne(long id) {\n        return null;\n    }\n\n    public void save(Order o) {\n    }\n}\n";
    const DAO: &str = "package it.app;\n\npublic class OrderDao {\n    @Deprecated\n    public void findOld() {\n    }\n}\n";
    const S: &str = "C:/p/src/main/java/it/app/OrderService.java";
    const D: &str = "C:/p/src/main/java/it/app/OrderDao.java";

    fn annotate(annotation: &str, remove: bool, target: BulkTarget, name: Option<&str>, place: Option<Place>) -> BulkEdit {
        BulkEdit::Annotate { annotation: annotation.into(), remove, target, name: name.map(String::from), visibility: None, place }
    }

    #[test]
    fn added_to_the_methods_that_fit_once() {
        let files = parsed(&[(S, SERVICE), (D, DAO)]);
        let edit = annotate("@Transactional(readOnly = true)", false, BulkTarget::Methods, Some("find"), Some(Place::Role { role: "service".into() }));
        let p = plan(&files, "", &edit);
        let out = applied(&p, S, SERVICE);
        assert!(out.contains("    @Transactional(readOnly = true)\n    public List<Order> findAll()"), "{out}");
        assert!(!out.contains("@Transactional(readOnly = true)\n    @Transactional"), "the one already annotated is left alone");
        assert!(!out.contains("readOnly = true)\n    public void save"), "a name that does not fit");
        assert!(out.contains("import java.util.List;\nimport org.springframework.transaction.annotation.Transactional;"), "{out}");
        assert!(p.files.get(D).is_none(), "a dao is not a service");
    }

    #[test]
    fn taken_off_without_a_blank_line() {
        let files = parsed(&[(S, SERVICE), (D, DAO)]);
        let p = plan(&files, "", &annotate("@Deprecated", true, BulkTarget::Any, None, Some(Place::Type { name: "OrderDao".into() })));
        assert_eq!(applied(&p, D, DAO), "package it.app;\n\npublic class OrderDao {\n    public void findOld() {\n    }\n}\n");
    }
}
