//! What the field offers while a question about the project is typed: after `endpoint con` / `metodi senza` the kinds of
//! thing that can follow (an annotation, a parameter, a type), and once one is started the project's own names — its
//! annotations after `@`, its classes after `di tipo` or `in`.

use crate::decl::Decls;
use crate::hints::Hint;

/// The words after which a property of the subject follows.
const PROPERTY: &[&str] = &["con", "senza", "with", "without", "annotati", "annotate", "annotated"];
/// The words after which a type follows.
const OF_TYPE: &[&str] = &["tipo", "type", "restituiscono", "ritornano", "returning", "return", "estendono", "extends", "implementano", "implements"];
/// The words after which a place follows.
const PLACE: &[&str] = &["in", "nei", "nel", "nelle", "dei", "delle"];
/// Annotations a question usually asks about, offered even when no class of the project carries them at class level.
const USUAL: &[&str] = &["PreAuthorize", "Secured", "Valid", "Validated", "Transactional", "Deprecated", "Override", "Autowired", "RequestBody", "PathVariable", "RequestParam", "Cacheable", "Async", "Scheduled", "Nullable"];

fn hint(text: &str, kind: &str, detail: &str) -> Hint {
    Hint { text: text.into(), kind: kind.into(), detail: detail.into() }
}

/// The hints for `text`, when it is a question about the project; `None` when it is not one (the code's own completion
/// answers then).
pub fn complete(decls: &Decls, text: &str) -> Option<Vec<Hint>> {
    let words: Vec<String> = text.split_whitespace().map(|w| w.to_lowercase()).collect();
    // a question about the project names what it is about with a word of its structure (the same words its reader knows)
    if !words.iter().any(|w| crate::project_query::names_structure(&arbor_phrase::prelude::fold(w))) {
        return None;
    }
    let ends_in_space = text.ends_with(char::is_whitespace);
    let (before, typed) = if ends_in_space { (words.last()?.as_str(), "") } else { (words.get(words.len().checked_sub(2)?)?.as_str(), words.last()?.as_str()) };
    // `nel package …`: the project's packages
    if matches!(before, "package" | "pacchetto" | "pkg") {
        return Some(packages(decls, typed));
    }
    let at_sign = text.trim_end().rsplit(char::is_whitespace).next().is_some_and(|w| w.starts_with('@'));
    if PROPERTY.contains(&before) && (at_sign || !typed.is_empty()) || at_sign {
        let prefix = typed.trim_start_matches('@');
        return Some(annotations(decls, prefix));
    }
    if PROPERTY.contains(&before) {
        return Some(vec![hint("@", "word", "un’annotazione"), hint("parametro", "word", "un parametro di un tipo"), hint("body", "word", "il corpo della richiesta"), hint("tipo", "word", "un tipo restituito")]);
    }
    if OF_TYPE.contains(&before) || PLACE.contains(&before) {
        let mut out = Vec::new();
        if PLACE.contains(&before) {
            out.extend(["service", "controller", "repository", "test"].iter().filter(|r| r.starts_with(typed)).map(|r| hint(r, "word", "un ruolo")));
        }
        if !typed.is_empty() || OF_TYPE.contains(&before) {
            out.extend(classes(decls, typed));
        }
        return Some(out);
    }
    None
}

/// The project's annotations (on its classes) and the usual ones, starting with `prefix`.
fn annotations(decls: &Decls, prefix: &str) -> Vec<Hint> {
    let mut names: Vec<String> = decls.all().filter(|c| !c.library).flat_map(|c| c.annotations.iter().map(|a| a.trim_start_matches('@').split('(').next().unwrap_or("").to_string())).collect();
    names.extend(USUAL.iter().map(|s| s.to_string()));
    let mut seen = std::collections::HashSet::new();
    names
        .into_iter()
        .filter(|n| !n.is_empty() && n.to_lowercase().starts_with(prefix) && seen.insert(n.clone()))
        .take(12)
        .map(|n| hint(&format!("@{n}"), "annotation", &n))
        .collect()
}

/// The project's packages whose name, or last part, starts with `prefix`: the last part is what a question says
/// (`nel package service`), the whole name what it may (`nel package it.app.service`).
fn packages(decls: &Decls, prefix: &str) -> Vec<Hint> {
    let mut found: Vec<String> = decls
        .all()
        .filter(|c| !c.library && c.outer.is_none())
        .filter_map(|c| c.fqcn.rsplit_once('.').map(|(p, _)| p.to_string()))
        .filter(|p| p.to_lowercase().starts_with(prefix) || p.rsplit('.').next().is_some_and(|last| last.to_lowercase().starts_with(prefix)))
        .collect();
    found.sort();
    found.dedup();
    found
        .into_iter()
        .take(12)
        .map(|p| {
            let last = p.rsplit('.').next().unwrap_or(&p).to_string();
            hint(&last, "place", &p)
        })
        .collect()
}

/// The project's classes starting with `prefix` (case aside), shortest first.
fn classes(decls: &Decls, prefix: &str) -> Vec<Hint> {
    let mut found: Vec<&crate::decl::Class> = decls.all().filter(|c| !c.library && c.name.to_lowercase().starts_with(prefix)).collect();
    found.sort_by_key(|c| c.name.len());
    found.into_iter().take(10).map(|c| hint(&c.name, "subject", &c.fqcn)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decls() -> Decls {
        Decls::from_sources([
            ("OrderService.java", "package a;\n@Service public class OrderService {}"),
            ("OrderController.java", "package a;\n@RestController public class OrderController {}"),
            ("OrderDto.java", "package a;\npublic class OrderDto {}"),
        ])
    }

    fn texts(text: &str) -> Option<Vec<String>> {
        complete(&decls(), text).map(|h| h.into_iter().map(|h| h.text).collect())
    }

    #[test]
    fn after_with_the_kinds_of_thing_then_the_projects_names() {
        assert_eq!(texts("endpoint con ").unwrap(), ["@", "parametro", "body", "tipo"]);
        let ann = texts("endpoint senza @Pre").unwrap();
        assert_eq!(ann, ["@PreAuthorize"]);
        assert!(texts("metodi con @").unwrap().contains(&"@Transactional".to_string()));
        assert!(texts("classi con @Res").unwrap().contains(&"@RestController".to_string()), "the project's own");
    }

    #[test]
    fn types_and_places() {
        assert_eq!(texts("metodi che restituiscono ord").unwrap(), ["OrderDto", "OrderService", "OrderController"]);
        assert_eq!(texts("endpoint nei con").unwrap(), ["controller"]);
        assert!(texts("lista ordini con").is_none(), "code, not a question");
    }

    #[test]
    fn every_noun_of_the_structure_opens_a_question_and_packages_follow_package() {
        let d = Decls::from_sources([
            ("a/OrderService.java", "package it.app.service;\n@Service public class OrderService {}"),
            ("a/Order.java", "package it.app.model;\npublic class Order {}"),
        ]);
        let hints = complete(&d, "quante interfacce nel package ").unwrap();
        assert_eq!(hints.iter().map(|h| (h.text.as_str(), h.detail.as_str())).collect::<Vec<_>>(), [("model", "it.app.model"), ("service", "it.app.service")]);
        assert_eq!(complete(&d, "classi nel package ser").unwrap()[0].text, "service");
        assert!(complete(&d, "conta le cartelle con @").is_some(), "a folder is a noun of the structure too");
        assert!(complete(&d, "quante entità senza @Tab").is_some());
    }
}
