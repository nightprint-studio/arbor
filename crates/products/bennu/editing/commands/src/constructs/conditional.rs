//! A condition on an object in scope, said in words: `se l'ordine è evaso e l'importo supera 100 applica lo sconto` → `if
//! (ordine.getStato() == StatoOrdine.EVASO && ordine.getImporto().compareTo(new BigDecimal("100")) > 0) { … }`, and the guard
//! it makes when it must hold: `valida che l'email del cliente non sia vuota e l'età sia almeno 18`.
//!
//! The condition is read clause by clause with `arbor-phrase` and bound by the same binder a request on a list uses
//! ([`super::pipeline::cond`]) — on the variable instead of a lambda's element. The action after it is read as any other
//! command (`lancia …`, a call), so whatever a command can write, a condition can guard.

use arbor_phrase::prelude::{is_article, is_copula, is_having, joins_all, joins_any, Cond};

use super::pipeline::cond::Conditions;
use super::{entity, field_named, Here};
use crate::catalog::{render, Catalog};
use crate::decl::{simple_type, Class};
use crate::expr::{run, silent, Part, Step};
use crate::outcome::reason;
use crate::words::{self, names, subwords};

const IF: &[&str] = &["se", "if", "qualora", "quando"];
const THEN: &[&str] = &["allora", "then"];
const ELSE: &[&str] = &["altrimenti", "else", "otherwise"];
/// Verbs that compare, not act: they stay in the condition.
const COMPARING: &[&str] = &["supera", "superano", "vale", "valgono", "contiene", "contengono", "inizia", "iniziano", "finisce", "finiscono", "ha", "hanno", "has", "have", "exceeds"];

/// `se … [allora] …[altrimenti …]`.
pub(super) fn conditional(here: &Here, words: &[String]) -> Option<Part> {
    let start = words.iter().position(|w| !words::is_filler(w))?;
    if !IF.contains(&words[start].as_str()) {
        return None;
    }
    let rest = &words[start + 1..];
    let (cond_words, action, other) = split_action(rest)?;
    let (var, class) = object_of(here, cond_words)?;
    let cond = match condition(here, class, &var, cond_words) {
        Ok(c) => c,
        Err(why) => return Some(silent(why)),
    };
    let body = match statements(here, action) {
        Ok(b) => b,
        Err(p) => return Some(p),
    };
    let expr = match other {
        Some(other) => match statements(here, other) {
            Ok(o) => render("flow.if.else", &[("cond", &cond), ("body", &body), ("other", &o)]),
            Err(p) => return Some(p),
        },
        None => render("flow.if", &[("cond", &cond), ("body", &body)]),
    };
    Some(Part::Code(Step {
        key: "flow.if".into(),
        expr,
        block: true,
        why: vec![reason(format!("la condizione è su «{var}»"), 0.9)],
        understood: vec![format!("se {}", cond_words.join(" "))],
        ..Default::default()
    }))
}

/// `valida che … [altrimenti lancia …]`: the condition must hold, or the project's exception is thrown.
pub(super) fn validate(here: &Here, words: &[String]) -> Option<Part> {
    let start = words.iter().position(|w| !words::is_filler(w))?;
    if !super::flow::CHECK.contains(&words[start].as_str()) || words.get(start + 1).is_none_or(|w| !matches!(w.as_str(), "che" | "that")) {
        return None;
    }
    let rest = &words[start + 2..];
    let until = rest.iter().position(|w| ELSE.contains(&w.as_str())).unwrap_or(rest.len());
    let cond_words = &rest[..until];
    let (var, class) = object_of(here, cond_words)?;
    // a field of the object must be said: a check on the variable itself is the plain guard's (`controlla che id non sia nullo`)
    if !cond_words.iter().any(|w| field_named(class, w).is_some()) {
        return None;
    }
    let cond = match condition(here, class, &var, cond_words) {
        Ok(c) => c,
        Err(why) => return Some(silent(why)),
    };
    // `altrimenti lancia DatiNonValidiException`: the exception named; else the one the project's guards throw
    let named = (until < rest.len()).then(|| &rest[until + 1..]).and_then(|w| exception_named(here, w));
    let exception = named
        .or_else(|| here.templates.project_tally(&["guard.null.if", "guard.null.if.bare", "guard.empty", "guard.blank"], "exception").into_iter().next().map(|(e, _)| e))
        .unwrap_or_else(|| "IllegalArgumentException".into());
    let message = format!("\"{} non valido\"", var);
    Some(Part::Code(Step {
        key: "flow.validate".into(),
        expr: render("flow.validate", &[("cond", &cond), ("exception", &exception), ("message", &message)]),
        block: true,
        why: vec![reason(format!("controlla «{var}», altrimenti {exception}"), 0.9)],
        understood: vec![format!("valida {}", cond_words.join(" "))],
        ..Default::default()
    }))
}

/// The condition's words, the action's, and the one after `altrimenti`. The action starts at `allora`, or at the first verb
/// that acts (not one that compares: `supera`, `contiene`), two words into the condition at least.
fn split_action(rest: &[String]) -> Option<(&[String], &[String], Option<&[String]>)> {
    let then = rest.iter().position(|w| THEN.contains(&w.as_str()));
    // a joining word or a short one is never the action's start (`e` is also `è` to a dictionary that folds accents)
    let joins = |w: &str| joins_all(w) || joins_any(w) || ELSE.contains(&w) || is_article(w) || w.chars().count() < 3;
    let acts = |w: &str| !joins(w) && !COMPARING.contains(&w) && !is_copula(w) && (words::is_verb(w) || Catalog::bennu().knows(w) || imperative(w));
    let at = then.or_else(|| rest.iter().enumerate().skip(2).find(|(_, w)| acts(w)).map(|(i, _)| i))?;
    let action_from = if then == Some(at) { at + 1 } else { at };
    let (cond, action) = (&rest[..at], &rest[action_from..]);
    let other = action.iter().position(|w| ELSE.contains(&w.as_str()));
    let (action, other) = match other {
        Some(i) => (&action[..i], Some(&action[i + 1..])),
        None => (action, None),
    };
    (!cond.is_empty() && !action.is_empty()).then_some((cond, action, other))
}

/// A verb in the imperative (`applica`, `imposta`, `invia`): the dictionary reads it as a verb, and it is no participle.
fn imperative(w: &str) -> bool {
    let lx = arbor_phrase::prelude::lexicon();
    let participle = ["ato", "ata", "ati", "ate", "ito", "ita", "iti", "ite", "uto", "uta", "uti", "ute"].iter().any(|e| w.ends_with(e));
    !participle && lx.dictionary_readings(w).iter().any(|a| a.pos == arbor_phrase::prelude::Pos::Verb && a.lemma != w) && !lx.is(w, arbor_phrase::prelude::Pos::Noun)
}

/// The variable the condition is about: the first word that names one in scope (by name, else by type) and holds a class
/// with fields.
fn object_of<'a>(here: &'a Here, cond_words: &[String]) -> Option<(String, &'a Class)> {
    let scope: Vec<&(String, String)> = here.ctx.vars.iter().chain(&here.ctx.fields).collect();
    for w in cond_words.iter().filter(|w| !is_article(w)) {
        let by_name = scope.iter().find(|(_, n)| names(w, n));
        let by_type = || scope.iter().find(|(t, _)| subwords(&simple_type(t)).last().is_some_and(|l| names(w, l)));
        if let Some((ty, name)) = by_name.copied().or_else(|| by_type().copied()) {
            if let Some(class) = entity(here.decls, &simple_type(ty)) {
                return Some((name.clone(), class));
            }
        }
    }
    None
}

/// The condition, clause by clause: `l'ordine è evaso` (a state), `l'importo supera 100` (a field compared), joined by `e`
/// (all) or `o` (any) — not both: which binds tighter is a question, and a guessed answer is a wrong `if`.
fn condition(here: &Here, class: &Class, var: &str, cond_words: &[String]) -> Result<String, String> {
    let mut clauses: Vec<Vec<String>> = vec![Vec::new()];
    let (mut all, mut any) = (false, false);
    for w in cond_words {
        if joins_all(w) {
            all = true;
            clauses.push(Vec::new());
        } else if joins_any(w) {
            any = true;
            clauses.push(Vec::new());
        } else {
            clauses.last_mut().expect("one").push(w.clone());
        }
    }
    if all && any {
        return Err("«e» e «o» nella stessa condizione: scrivile in due condizioni, o usa le parentesi a mano".into());
    }
    let binder = Conditions { decls: here.decls, entity: class, item: var.to_string() };
    let mut out: Vec<String> = Vec::new();
    for clause in clauses.iter().filter(|c| !c.is_empty()) {
        let cond = clause_cond(class, var, clause)?;
        out.push(binder.cond(&cond)?);
    }
    let joiner = if any { "cond.or" } else { "cond.and" };
    Ok(out.join(&render(joiner, &[])))
}

/// One clause as a condition: read as `oggetti <stato>` or `oggetti con <campo …>`, so the frame reads it as it reads a request.
fn clause_cond(class: &Class, var: &str, clause: &[String]) -> Result<Cond, String> {
    let mut ws: Vec<String> = Vec::new();
    let mut i = 0;
    while i < clause.len() {
        let w = clause[i].as_str();
        let next = clause.get(i + 1).map(String::as_str).unwrap_or("");
        let empty_after = matches!(next, "vuoto" | "vuota" | "vuoti" | "vuote" | "nullo" | "nulla" | "null" | "empty");
        // `abbia importo maggiore di 0` is `con importo maggiore di 0`: the having is the reading's own `con`
        if is_article(w) || names(w, var) || is_having(w) || (is_copula(w) && !empty_after) {
            i += 1;
            continue;
        }
        // `non sia vuota`: the reader knows `è vuota`
        if is_copula(w) {
            ws.push("è".to_string());
            i += 1;
            continue;
        }
        // `supera 100` is `maggiore di 100`
        if matches!(w, "supera" | "superano" | "exceeds") {
            ws.extend(["maggiore".to_string(), "di".to_string()]);
            i += 1;
            continue;
        }
        ws.push(clause[i].clone());
        i += 1;
    }
    // a yes/no field is a state (`non è attivo`), any other field is compared (`l'importo supera 100`)
    let field_first = ws.iter().find(|w| *w != "non").and_then(|w| field_named(class, w)).is_some_and(|(t, _)| t != "boolean" && t != "Boolean");
    let text = if field_first { format!("oggetti con {}", ws.join(" ")) } else { format!("oggetti {}", ws.join(" ")) };
    let q = arbor_phrase::prelude::read(&text);
    match (q.filter, q.unread.is_empty()) {
        (Some(c), true) => Ok(c),
        (_, false) => Err(format!("non capito: «{}» in «{}»", q.unread.join(" "), clause.join(" "))),
        (None, true) => Err(format!("«{}» non dice una condizione su {var}", clause.join(" "))),
    }
}

/// The action's statements, read as any command, indented for the block.
fn statements(here: &Here, words: &[String]) -> Result<String, Part> {
    match run(here.decls, here.templates, here.ctx, words, here.habits, here.mode, here.site) {
        Part::Code(step) => {
            let text = if step.block { step.expr } else { render("statement.expr", &[("expr", &step.expr)]) };
            Ok(text.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n"))
        }
        Part::Silent(mut s, at) => {
            s.why = format!("l’azione «{}»: {}", words.join(" "), s.why);
            Err(Part::Silent(s, at))
        }
    }
}

/// An exception the words after `altrimenti` name (`lancia DatiNonValidiException`).
fn exception_named(here: &Here, words: &[String]) -> Option<String> {
    let said: Vec<&String> = words.iter().filter(|w| !matches!(w.as_str(), "lancia" | "throw" | "solleva" | "eccezione" | "exception")).collect();
    here.decls
        .all()
        .filter(|c| c.name.ends_with("Exception") || c.name.ends_with("Error"))
        .find(|c| !said.is_empty() && said.iter().all(|w| subwords(&c.name).iter().any(|p| names(w, p))))
        .map(|c| c.name.clone())
}

#[cfg(test)]
mod tests {
    use crate::constructs::pipeline::tests::decls;
    use crate::engine::answer;
    use crate::habits::NoHabits;
    use crate::outcome::{fill, Outcome};

    const HERE: &str = "package shop;\n\npublic class Checkout {\n    void check(Ordine ordine, Cliente cliente) {\n        CARET\n    }\n}\n";

    fn outcome(cmd: &str) -> Outcome {
        let d = {
            let mut d = decls();
            d.add_source("ClienteNonAttivoException.java", "package shop;\npublic class ClienteNonAttivoException extends RuntimeException { }");
            d
        };
        let offset = HERE.find("CARET").unwrap();
        answer(&d, &HERE.replace("CARET", ""), offset, cmd, &[], &NoHabits).expect("a reply").outcome
    }

    fn written(cmd: &str) -> String {
        match outcome(cmd) {
            Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
            other => panic!("«{cmd}» gave {other:?}"),
        }
    }

    #[test]
    fn a_state_and_a_comparison_guard_an_action() {
        let w = written("se l'ordine è evaso e l'importo supera 100 lancia ClienteNonAttivoException");
        assert!(w.contains("if (ordine.getStato() == StatoOrdine.EVASO && ordine.getImporto().compareTo(new BigDecimal(\"100\")) > 0) {"), "{w}");
        assert!(w.contains("throw new ClienteNonAttivoException("), "{w}");
    }

    #[test]
    fn a_negated_flag_and_an_else() {
        let w = written("se il cliente non è attivo lancia ClienteNonAttivoException altrimenti lancia ClienteNonAttivoException");
        assert!(w.contains("if (!(cliente.isAttivo())) {"), "{w}");
        assert!(w.contains("} else {"), "{w}");
    }

    #[test]
    fn a_validation_throws_when_it_does_not_hold() {
        let w = written("valida che il cliente sia attivo e la citta non sia vuota");
        assert!(w.contains("if (!(cliente.isAttivo() && "), "{w}");
        assert!(w.contains("throw new IllegalArgumentException(\"cliente non valido\");"), "{w}");
        let w = written("valida che l'ordine abbia importo maggiore di 0 altrimenti lancia ClienteNonAttivoException");
        assert!(w.contains("throw new ClienteNonAttivoException("), "{w}");
    }

    #[test]
    fn and_with_or_is_a_question_not_a_guess() {
        match outcome("se l'ordine è evaso e l'importo supera 100 o il cliente è attivo lancia ClienteNonAttivoException") {
            Outcome::Silent(s) => assert!(s.why.contains("«e» e «o»"), "{}", s.why),
            other => panic!("{other:?}"),
        }
    }
}
