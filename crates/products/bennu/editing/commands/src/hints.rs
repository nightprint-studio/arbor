//! What the command field offers while it is typed in: the words that finish the one being written (a value of a field the
//! command already named, a field, a subject, a verb), and — with nothing typed yet — commands that fit what is around
//! the caret (`filtra messages per …` with a list in scope, `lista messaggi …` with a service at hand).

use serde::Serialize;

use crate::catalog::Catalog;
use crate::decl::{subject_of, Decls};
use crate::scope::Scope;
use crate::words::{self, names, subwords, VERBS};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hint {
    /// What goes in the field.
    pub text: String,
    /// value · field · subject · verb · command
    pub kind: String,
    /// What it is (`MessageStatus.DRAFT`, `MessageFilter.status`).
    pub detail: String,
}

fn hint(text: impl Into<String>, kind: &str, detail: impl Into<String>) -> Hint {
    Hint { text: text.into(), kind: kind.into(), detail: detail.into() }
}

/// The words that finish the last one of `text` (at least two letters typed), best first.
pub fn complete(decls: &Decls, scope: &Scope, text: &str) -> Vec<Hint> {
    // a question about the project (`endpoint con @…`) is finished with the project's names, not with code
    if let Some(hints) = crate::question_hints::complete(decls, text) {
        return hints;
    }
    let tokens = words::tokens(text);
    let ends_in_space = text.ends_with(char::is_whitespace);
    // the word as typed, not as the tokens expand it (`tt` is being typed, not `tutti`)
    let typed = text.split(|c: char| !c.is_alphanumeric()).last().unwrap_or("").to_lowercase();
    let Some(prefix) = Some(typed).filter(|p| !ends_in_space && p.chars().count() >= 2 && !tokens.is_empty()) else { return Vec::new() };
    let said = &tokens[..tokens.len() - 1];
    let mut out: Vec<Hint> = Vec::new();
    // every candidate, in the order the classes in play give; ranked at the end by how well it matches what is typed
    let push = |h: Hint, out: &mut Vec<Hint>| {
        if h.text != prefix && !out.iter().any(|x| x.text == h.text) && match_tier(&prefix, &h.text).is_some() {
            out.push(h);
        }
    };
    // a constant offered by its name, by the Italian words for it (`bozza` for `DRAFT`) and by the value it carries (`xxx`)
    let push_constant = |e: &crate::decl::Class, k: &str, out: &mut Vec<Hint>| {
        let detail = format!("{}.{k}", e.name);
        push(hint(k.to_lowercase().replace('_', ""), "value", detail.clone()), out);
        for it in words::italian_for(&k.to_lowercase()) {
            push(hint(it, "value", detail.clone()), out);
        }
        for v in e.values.get(k).into_iter().flatten().filter(|v| !v.contains(char::is_whitespace)) {
            push(hint(v.to_lowercase(), "value", format!("{detail} = \"{v}\"")), out);
        }
    };
    // the classes in play, closest first: the element of a list at hand the command names (by its name, or by the call that
    // filled it), an object at hand it names, a service at hand it names; then a class whose whole name it says
    let said_any = |ws: &[String]| ws.iter().any(|w| w.chars().count() > 3 && said.iter().any(|t| names(t, w)));
    let mut named: Vec<&crate::decl::Class> = Vec::new();
    fn add<'d>(c: Option<&'d crate::decl::Class>, named: &mut Vec<&'d crate::decl::Class>) {
        if let Some(c) = c.filter(|c| !c.is_enum()) {
            if !named.iter().any(|x| x.name == c.name) {
                named.push(c);
            }
        }
    }
    for (t, n) in scope.vars.iter().chain(&scope.fields) {
        let filled: Vec<String> = scope.var_words.iter().filter(|(v, _)| v == n).flat_map(|(_, ws)| ws.clone()).collect();
        if said_any(&subwords(n)) || said_any(&filled) {
            let element = crate::constructs::element_of(t).unwrap_or(t);
            add(decls.class(element), &mut named);
        }
    }
    for (t, _) in &scope.fields {
        if said_any(&subject_of(t)) {
            add(decls.class(t), &mut named);
        }
    }
    let whole: Vec<&crate::decl::Class> = decls.all().filter(|c| !c.is_enum() && { let sw = subject_of(&c.name); !sw.is_empty() && sw.iter().all(|s| said.iter().any(|w| names(w, s))) }).collect();
    for c in whole {
        add(Some(c), &mut named);
    }
    for c in &named {
        let filters = c.methods.iter().flat_map(|m| m.params.iter().map(|p| p.0.clone())).filter(|p| decls.builder_setters(p).is_some()).collect::<Vec<_>>();
        for f in filters.iter().chain(std::iter::once(&c.name)) {
            for (name, ty) in decls.builder_setters(f).unwrap_or_default().into_iter().chain(decls.class(f).map(|x| x.fields.iter().map(|(t, n)| (n.clone(), t.clone())).collect::<Vec<_>>()).unwrap_or_default()) {
                if let Some(e) = decls.class(&ty).filter(|e| e.is_enum()) {
                    for k in &e.constants {
                        push_constant(e, k, &mut out);
                    }
                }
                push(hint(name.to_lowercase(), "field", format!("{f}.{name}")), &mut out);
            }
        }
    }
    // then the variables, the verbs, the subjects; any constant of the project only when nothing in play has one
    for (t, n) in scope.vars.iter().chain(&scope.fields) {
        push(hint(n.to_lowercase(), "var", t.clone()), &mut out);
    }
    // the verbs only for the first word: later a word is a subject, a field or a value
    if said.is_empty() {
        for (v, _) in VERBS {
            push(hint(*v, "verb", ""), &mut out);
        }
        push(hint("tutte le", "verb", "= lista"), &mut out);
    }
    if out.is_empty() {
        for c in decls.all().filter(|c| c.is_enum()) {
            for k in &c.constants {
                push_constant(c, k, &mut out);
            }
        }
    }
    for c in decls.all().filter(|c| !c.is_enum() && c.methods.iter().any(|m| crate::grammar::action_of(&m.name).is_some())) {
        for s in subject_of(&c.name) {
            push(hint(s, "subject", c.name.clone()), &mut out);
        }
    }
    for w in Catalog::bennu().family("stream").chain(Catalog::bennu().family("object")).flat_map(|e| e.words.iter()) {
        push(hint(w.clone(), "verb", ""), &mut out);
    }
    // the ones starting with what is typed first, then a letter off; in each, the order of the classes in play
    out.sort_by_key(|h| match_tier(&prefix, &h.text).unwrap_or(u8::MAX));
    out.truncate(8);
    out
}

/// How a hint matches the word being typed: `0` it starts with it, `1` it starts with it one letter off (`bzoz` → `bozza`,
/// four letters typed at least). `None`: no match.
fn match_tier(prefix: &str, text: &str) -> Option<u8> {
    if text.starts_with(prefix) {
        return Some(0);
    }
    let n = prefix.chars().count();
    if n < 4 {
        return None;
    }
    let head: String = text.chars().take(n).collect();
    let head_longer: String = text.chars().take(n + 1).collect();
    (crate::fuzzy::distance(prefix, &head) <= 1 || crate::fuzzy::distance(prefix, &head_longer) <= 1).then_some(1)
}

/// Commands that fit where the caret is, for a field with nothing typed yet.
pub fn suggest(decls: &Decls, scope: &Scope) -> Vec<Hint> {
    let mut out: Vec<Hint> = Vec::new();
    if crate::jpa::repository_entity(scope).is_some() && !scope.in_body {
        out.push(hint("trova per … ordinati per …", "command", "un metodo di query del repository"));
        return out;
    }
    if !scope.in_body {
        out.push(hint("metodo che …", "command", "un metodo nuovo"));
        return out;
    }
    // a list in scope: what is done with a list
    for (t, n) in scope.vars.iter().rev() {
        let Some(elem) = crate::constructs::element_of(t) else { continue };
        let Some(c) = decls.class(elem).filter(|c| !c.fields.is_empty()) else { continue };
        let field = c.fields.iter().find(|(t, _)| decls.class(t).is_some_and(|e| e.is_enum())).or(c.fields.first()).map(|f| f.1.clone()).unwrap_or_default();
        out.push(hint(format!("filtra {n} {field} …"), "command", format!("{n}: {t}")));
        out.push(hint(format!("raggruppa {n} per {field}"), "command", format!("{n}: {t}")));
        out.push(hint(format!("ordina {n} per …"), "command", format!("{n}: {t}")));
        break;
    }
    // a service at hand: what its first finding method does
    for (t, _) in &scope.fields {
        let Some(c) = decls.class(t) else { continue };
        if c.methods.iter().any(|m| crate::grammar::action_of(&m.name) == Some(crate::grammar::Action::Find)) {
            let subject = subject_of(t).join(" ");
            if !subject.is_empty() {
                out.push(hint(format!("lista {subject} …"), "command", t.clone()));
                out.push(hint(format!("conta {subject} …"), "command", t.clone()));
            }
        }
        if out.len() >= 6 {
            break;
        }
    }
    // an object in scope: its fields set
    if let Some((t, n)) = scope.vars.iter().rev().find(|(t, _)| decls.class(t).is_some_and(|c| !c.fields.is_empty() && !c.is_enum() && subwords(t).len() <= 3)) {
        out.push(hint(format!("imposta … su {n}"), "command", t.clone()));
    }
    out.push(hint("apri …", "command", "un’azione dell’IDE"));
    out.truncate(6);
    out.push(hint("come …", "command", "una domanda: risponde la documentazione"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;
    use crate::scope::scope_at;

    const HERE: &str = "package demo;\npublic class Desk {\n    private final MessageService messageService;\n    void show(List<Message> messages) {\n        CARET\n    }\n}\n";

    fn scope() -> Scope {
        scope_at(&HERE.replace("CARET", ""), HERE.find("CARET").unwrap())
    }

    #[test]
    fn the_value_being_typed_of_what_the_command_names() {
        let h = complete(&sandbox(), &scope(), "lista messaggi dr");
        assert_eq!(h.first().map(|h| (h.text.as_str(), h.kind.as_str())), Some(("draft", "value")));
        assert!(complete(&sandbox(), &scope(), "lista messaggi st").iter().any(|h| h.text == "status" && h.kind == "field"));
        assert!(complete(&sandbox(), &scope(), "lis").iter().any(|h| h.text == "lista" && h.kind == "verb"));
        assert!(complete(&sandbox(), &scope(), "lista messaggi ").is_empty(), "nothing is being typed");
    }

    #[test]
    fn a_constant_is_offered_by_its_italian_word_and_its_value() {
        let h = complete(&sandbox(), &scope(), "lista messaggi boz");
        assert!(h.iter().any(|h| h.text == "bozza" && h.detail == "MessageStatus.DRAFT"), "{h:?}");
        let mut d = sandbox();
        d.add_source("Tipo.java", "package demo;\npublic enum Tipo { AMMINISTRATIVA(\"XQZ\") }");
        d.add_source("TipoFilter.java", "package demo;\nimport lombok.Builder;\n@Builder\npublic class TipoFilter { private Tipo tipologia; }");
        d.add_source("PraticaService.java", "package demo;\npublic interface PraticaService { java.util.List<Pratica> list(TipoFilter f); }");
        let here = "package demo;\npublic class Desk {\n    private final PraticaService praticaService;\n    void show() {\n        CARET\n    }\n}\n";
        let sc = scope_at(&here.replace("CARET", ""), here.find("CARET").unwrap());
        let h = complete(&d, &sc, "lista pratiche xq");
        assert!(h.iter().any(|h| h.text == "xqz" && h.detail.contains("Tipo.AMMINISTRATIVA")), "{h:?}");
    }

    #[test]
    fn a_word_one_letter_off_is_still_completed_after_the_exact_ones() {
        let h = complete(&sandbox(), &scope(), "lista messaggi stauts");
        assert!(h.iter().any(|h| h.text == "status"), "{h:?}");
        assert!(complete(&sandbox(), &scope(), "lista messaggi stx").is_empty(), "three letters are never corrected");
    }

    #[test]
    fn verbs_are_offered_only_for_the_first_word() {
        assert!(complete(&sandbox(), &scope(), "tut").iter().any(|h| h.text == "tutte le"));
        assert!(!complete(&sandbox(), &scope(), "lista messaggi co").iter().any(|h| h.kind == "verb" && h.text == "conta"));    }

    #[test]
    fn commands_that_fit_the_caret() {
        let s = suggest(&sandbox(), &scope());
        assert!(s.iter().any(|h| h.text.starts_with("filtra messages")), "{s:?}");
        assert!(s.iter().any(|h| h.text.starts_with("lista message")), "{s:?}");
    }

    #[test]
    fn the_list_at_hand_comes_before_other_classes_sharing_a_word() {
        let mut d = sandbox();
        d.add_source("WInvOrdEntity.java", "package demo;\npublic class WInvOrdEntity { private Long idord; private String code; }");
        d.add_source("OrdiniRicevutiDto.java", "package demo;\npublic class OrdiniRicevutiDto { private Long idorddes; }");
        let here = "package demo;\npublic class Desk {\n    private OrdiniService ordiniService;\n    void show() {\n        List<WInvOrdEntity> ordini = ordiniService.lista_ordini();\n        CARET\n    }\n}\n";
        let sc = scope_at(&here.replace("CARET", ""), here.find("CARET").unwrap());
        let h = complete(&d, &sc, "ordina ordini x idor");
        assert_eq!(h.first().map(|h| h.detail.as_str()), Some("WInvOrdEntity.idord"), "{h:?}");
    }
}
