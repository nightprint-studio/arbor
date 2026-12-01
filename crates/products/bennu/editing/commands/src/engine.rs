//! The door: a command, the file it is typed in and where, the project's declarations, the IDE's actions and the habits — one
//! reply. Which reading applies is decided here: an action verb first is an action; inside a Spring Data repository it is a query
//! method; otherwise code, and an action after all when code finds nothing and an action fits.

use crate::actions::{asks_for_action, match_actions, ActionItem, ACTION_VERBS};
use crate::compose;
use crate::decl::Decls;
use crate::expr::Ctx;
use crate::habits::Habits;
use crate::jpa;
use crate::outcome::{Outcome, Reply, Silent, Word};
use crate::scope::{scope_at, Scope};
use crate::templates::{Site, Templates};
use crate::words;

/// Whether the caret starts a statement: nothing but indentation before it on its line.
fn at_statement_start(src: &str, offset: usize) -> bool {
    let offset = offset.min(src.len());
    let line_start = src[..offset].rfind('\n').map_or(0, |i| i + 1);
    src[line_start..offset].trim().is_empty()
}

fn action_words(tokens: &[String]) -> Vec<Word> {
    tokens.iter().map(|w| Word::new(w, if ACTION_VERBS.contains(&w.as_str()) { "verb" } else if words::is_filler(w) { "filler" } else { "action" }, "")).collect()
}

/// A command typed outside an editor — the field any window opens (Corvus, Picus, the launcher): what waits for
/// something, several actions in a row, a question about the project or its history, git in words, the manual, the
/// window's own actions. Never code: there is no caret to write it at, and saying so is the answer.
pub fn answer_outside(decls: &Decls, text: &str, actions: &[ActionItem], habits: &dyn Habits) -> Option<Reply> {
    if crate::steps::is_repeat(text) {
        return Some(Reply { words: Vec::new(), outcome: Outcome::Repeat { why: vec![crate::outcome::reason("di nuovo l’ultimo comando", 1.0)] } });
    }
    let rephrased = crate::corrections::rephrased(habits, text);
    let expanded = crate::steps::expand(rephrased.as_deref().unwrap_or(text));
    let text = expanded.as_deref().unwrap_or(rephrased.as_deref().unwrap_or(text));
    let tokens = words::request_words(words::tokens(text));
    if tokens.is_empty() {
        return None;
    }
    let words = action_words(&tokens);
    let outcome = crate::capabilities::read(decls, text)
        .or_else(|| ask(decls, &Templates::default(), &tokens, text, actions))
        .or_else(|| crate::action_args::read(text))
        .or_else(|| manual(&tokens, text))
        .or_else(|| match_actions(&tokens, actions))
        .unwrap_or_else(|| Outcome::Silent(Silent::plain("qui il codice non si scrive: osservazioni, sequenze, domande sul progetto, git e azioni di questa finestra")));
    // any silence — the actions' too — says what the sentence looks like, as in the editor
    let outcome = learned_fallback(&tokens, text, actions, outcome);
    Some(Reply { words, outcome: crate::corrections::prefer_picked(outcome, habits, text) })
}

/// The readers that need no caret, in the order they are asked — the same in the editor and outside it: something to
/// wait for and what to do then (`avvisami quando finisce la clean install`), several actions in a row (`formatta, ottimizza
/// gli import e poi esegui i test`), a question for the project's index (its structure — `quante interfacce nel package
/// service` —, its history, its wiring), a question about the project answered in words (`cos'è X`, `statistiche`, a word
/// taught: `pratica è Fascicolo`).
fn ask(decls: &Decls, templates: &Templates, tokens: &[String], text: &str, actions: &[ActionItem]) -> Option<Outcome> {
    crate::watches::read(text, actions)
        .or_else(|| crate::steps::read(text, actions))
        .or_else(|| crate::lookups::read(text))
        .or_else(|| crate::questions::read(decls, templates, tokens, text))
}

/// A question about the IDE (`come rinomino un metodo?`, `help formatter`, and what the learned reading takes for one):
/// the manual's sections that answer it.
fn manual(tokens: &[String], text: &str) -> Option<Outcome> {
    if !(crate::docs::is_question(tokens, text) || learned_docs_question(text)) {
        return None;
    }
    let hits = crate::docs::search(tokens, 3);
    let why = vec![crate::outcome::reason("una domanda sull’IDE: rispondono le pagine della documentazione", 0.9)];
    (!hits.is_empty()).then_some(Outcome::Docs { hits, why })
}

/// [`answer_in`] with only the templates the declarations give: a project whose calls are not read yet, and the tests.
pub fn answer(decls: &Decls, src: &str, offset: usize, text: &str, actions: &[ActionItem], habits: &dyn Habits) -> Option<Reply> {
    answer_in(decls, &Templates::synthesized(decls), src, offset, text, actions, habits, Site::default())
}

/// The reply to a command typed at `offset` of `src`: the templates (the project's calls, then the declared ones, then
/// Bennu's catalog) read with the habits; `site` is the file it is typed in.
///
/// What the user corrected before counts: words said again after not being understood are read as they were said the
/// second time, and of several actions the one picked last time for the same words comes first.
#[allow(clippy::too_many_arguments)]
pub fn answer_in(decls: &Decls, templates: &Templates, src: &str, offset: usize, text: &str, actions: &[ActionItem], habits: &dyn Habits, site: Site) -> Option<Reply> {
    let rephrased = crate::corrections::rephrased(habits, text);
    let mut reply = read_command(decls, templates, src, offset, rephrased.as_deref().unwrap_or(text), actions, habits, site)?;
    reply.outcome = crate::corrections::prefer_picked(reply.outcome, habits, text);
    Some(reply)
}

#[allow(clippy::too_many_arguments)]
fn read_command(decls: &Decls, templates: &Templates, src: &str, offset: usize, text: &str, actions: &[ActionItem], habits: &dyn Habits, site: Site) -> Option<Reply> {
    // `ancora`: the window has the last command, and runs it again
    if crate::steps::is_repeat(text) {
        return Some(Reply { words: Vec::new(), outcome: Outcome::Repeat { why: vec![crate::outcome::reason("di nuovo l’ultimo comando", 1.0)] } });
    }
    // `cosa puoi fare?`: examples with the project's names, each typed into the field when picked
    if let Some(outcome) = crate::capabilities::read(decls, text) {
        return Some(Reply { words: Vec::new(), outcome });
    }
    // a macro of the rules (`rilascia`) is the commands it stands for
    let expanded = crate::steps::expand(text);
    let text = expanded.as_deref().unwrap_or(text);
    let text = &crate::rules::without_ignored(decls, text);
    words::remember_case(text);
    let tokens = words::request_words(words::tokens(text));
    if tokens.is_empty() {
        return None;
    }
    // what needs no caret: a watch, a sequence, a question about the project
    if let Some(outcome) = ask(decls, templates, &tokens, text, actions) {
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    // a refactoring in words (`estrai le righe 40-60 in un metodo x`, `sposta il metodo y in Z`) or a change to many
    // declarations at once (`aggiungi @Transactional ai metodi find dei service`, `migra i test a JUnit 5`), or a build
    // with its goals and where (`clean install di geneweb-repo`)
    if let Some(outcome) = crate::refactor_words::read(text).or_else(|| crate::bulk::read(text)).or_else(|| crate::build_goals::read(text)) {
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    // an action with what it acts on (`rinomina in x`, `trova usi di y`, `dove si usa X`): before the manual, which a
    // `dove …` would reach too
    if let Some(outcome) = crate::action_args::read(text) {
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    // a question about the class at the caret (`quali getter mancano?`): the file answers, not the manual
    if let Some(outcome) = crate::accessors::read(&tokens, src, offset) {
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    // a question about the IDE: the manual
    if let Some(outcome) = manual(&tokens, text) {
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    // a refactoring or a generator the IDE has, said in words (`converti i field dell'interfaccia in getter`, `genera entity
    // da tabella ORDINI`)
    if let Some(outcome) = crate::intents::read(&tokens, text) {
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    if asks_for_action(&tokens) {
        let outcome = match_actions(&tokens, actions).unwrap_or_else(|| Outcome::Silent(Silent::plain("cosa devo aprire? Nomina l’azione o il pannello")));
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    // «genera …» is a generator first, code only if no generator answers
    let generate_first = matches!(tokens[0].as_str(), "genera" | "generate");
    if generate_first {
        if let Some(o @ Outcome::Actions { .. }) = match_actions(&tokens, actions) {
            return Some(Reply { words: action_words(&tokens), outcome: o });
        }
    }
    let mut scope = scope_at(src, offset);
    scope.infer_locals(decls);
    scope.style = site.style;
    let ctx = Ctx::of(&scope);
    // between members: a field, a constant
    // what Java writes the same way everywhere, asked by name: `crea metodo fibonacci`, `nome classe corrente`
    if let Some(o) = crate::standard::read(&tokens, &scope) {
        return Some(Reply { words: action_words(&tokens), outcome: o });
    }
    if let Some(o) = crate::members::read(decls, &scope, &tokens, text) {
        return Some(Reply { words: compose::annotate(decls, &ctx, &tokens, &[]), outcome: o });
    }
    if !scope.in_body && jpa::repository_entity(&scope).is_some() {
        if let Some(o) = jpa::query(decls, &scope, &tokens) {
            return Some(Reply { words: compose::annotate(decls, &ctx, &tokens, &[]), outcome: o });
        }
    }
    let statement = scope.in_body && at_statement_start(src, offset);
    // sorting: a comparator from the entity's accessors, or a sorting algorithm written as a generic helper
    // …unless the order is one part of a whole request on a list (`clienti attivi ordinati per nome`): the pipeline's
    if crate::sort::asks_for_sorting(&tokens) && !crate::constructs::pipeline::claims(&compose::method_request(&tokens).1) {
        let (method, rest) = compose::method_request(&tokens);
        let outcome = crate::sort::sort(decls, &scope, &rest, method || !scope.in_body, habits, statement);
        // nothing here to sort, and the words before the order make a call: the call, then what it gives sorted
        let outcome = match outcome {
            Outcome::Silent(s) if statement && !method => call_then_sorted(decls, templates, &scope, &rest, habits, site).unwrap_or(Outcome::Silent(s)),
            other => other,
        };
        return Some(Reply { words: compose::annotate(decls, &ctx, &tokens, &[]), outcome });
    }
    let (outcome, fixes) = compose::code(decls, templates, &scope, &tokens, habits, statement, site);
    if matches!(outcome, Outcome::Silent(_)) {
        if let Some(o @ Outcome::Actions { .. }) = match_actions(&tokens, actions).filter(|o| matches!(o, Outcome::Actions { confidence, .. } if *confidence >= 0.8)) {
            return Some(Reply { words: action_words(&tokens), outcome: o });
        }
    }
    let outcome = learned_fallback(&tokens, text, actions, outcome);
    if !matches!(outcome, Outcome::Silent(_) | Outcome::Code(_)) {
        return Some(Reply { words: action_words(&tokens), outcome });
    }
    Some(Reply { words: compose::annotate(decls, &ctx, &tokens, &fixes), outcome: unsure(outcome) })
}

/// `lista messaggi bozza ordinati per data` with no list of messages at hand: the call the words before the order make,
/// declared, then that list sorted in place — two statements, one command.
fn call_then_sorted(decls: &Decls, templates: &Templates, scope: &Scope, tokens: &[String], habits: &dyn Habits, site: Site) -> Option<Outcome> {
    let at = crate::sort::sorting_at(tokens).filter(|at| *at > 0)?;
    let (Outcome::Code(call), _) = compose::code(decls, templates, scope, &tokens[..at], habits, true, site) else { return None };
    // the call declared one list: `List<Message> draftMessages = …;`
    let (declared, _) = call.template.split_once(" = ").filter(|_| call.asks.is_empty() && !call.template.contains('\n'))?;
    let (ty, name) = declared.trim().rsplit_once(' ')?;
    let ty = ty.trim().trim_start_matches("final ").to_string();
    if !ty.starts_with("List<") {
        return None;
    }
    let mut with_it = scope.clone();
    with_it.vars.push((ty, name.to_string()));
    let Outcome::Code(sorted) = crate::sort::sort(decls, &with_it, tokens, false, habits, true) else { return None };
    let mut code = call;
    code.template = format!("{}\n{}", code.template, sorted.template);
    for i in sorted.imports {
        if !code.imports.contains(&i) {
            code.imports.push(i);
        }
    }
    code.why.extend(sorted.why);
    code.confidence = crate::outcome::confidence(&code.why);
    code.understood = format!("{} · {}", code.understood, sorted.understood);
    Some(Outcome::Code(code))
}

/// How sure the learned reading must be to send a question to the manual when no word of the docs gate said so.
const LEARNED_DOCS: f32 = 0.8;
/// How sure it must be to change what an unread sentence becomes.
const LEARNED_FALLBACK: f32 = 0.55;

/// A question for the manual the docs gate's words missed (`non capisco le macro`, `cm faccio a vedere gli errori`),
/// read as one by the learned classifier.
fn learned_docs_question(text: &str) -> bool {
    let p = crate::intent::classify(text);
    p.intent == crate::intent::Intent::Docs && p.confidence >= LEARNED_DOCS
}

/// What a sentence no reader understood becomes, by the kind of request it looks like: the manual for a question about
/// the IDE, the actions for an action, otherwise the same silence saying what it looks like.
fn learned_fallback(tokens: &[String], text: &str, actions: &[ActionItem], outcome: Outcome) -> Outcome {
    let Outcome::Silent(mut silent) = outcome else { return outcome };
    let p = crate::intent::classify(text);
    if p.confidence < LEARNED_FALLBACK {
        return Outcome::Silent(silent);
    }
    let because = |what: &str| vec![crate::outcome::reason(format!("sembra {}: {what}", p.intent.said()), p.confidence)];
    match p.intent {
        crate::intent::Intent::Docs => {
            let hits = crate::docs::search(tokens, 3);
            if !hits.is_empty() {
                return Outcome::Docs { hits, why: because("rispondono le pagine della documentazione") };
            }
        }
        crate::intent::Intent::Action => {
            if let Some(o @ Outcome::Actions { .. }) = match_actions(tokens, actions) {
                return o;
            }
        }
        // a question about the structure the layer read all of but a few words: those are what to say again
        crate::intent::Intent::Project if silent.hint.is_empty() => {
            let unread = crate::project_query::unread(text);
            if !unread.is_empty() {
                let words = unread.iter().map(|w| format!("«{w}»")).collect::<Vec<_>>().join(", ");
                silent.hint = format!("Sembra {} ({:.0}%), ma non so leggere {words}.", p.intent.said(), p.confidence * 100.0);
            }
        }
        _ => {}
    }
    if silent.hint.is_empty() && p.intent != crate::intent::Intent::Code {
        silent.hint = format!("Sembra {} ({:.0}%).", p.intent.said(), p.confidence * 100.0);
    }
    Outcome::Silent(silent)
}

/// A code answer less sure than the tuning's minimum is not shown as code: the command says so instead.
fn unsure(outcome: Outcome) -> Outcome {
    let min = crate::tuning::current().min_confidence;
    match outcome {
        Outcome::Code(c) if min > 0.0 && c.asks.is_empty() && c.confidence < min => {
            Outcome::Silent(Silent::plain(format!("poco sicuro ({:.0}%, il minimo impostato è {:.0}%): «{}»", c.confidence * 100.0, min * 100.0, c.understood)))
        }
        other => other,
    }
}

/// What the templates read a command as, at `offset` of `src`: the statement's words, its verb, how it is written.
fn reading(decls: &Decls, src: &str, offset: usize, text: &str) -> (Scope, Ctx, Vec<String>, crate::expr::Mode, crate::grammar::Action) {
    let mut scope = scope_at(src, offset);
    scope.infer_locals(decls);
    let ctx = Ctx::of(&scope);
    let (asked, words) = compose::method_request(&words::request_words(words::tokens(text)));
    // the last statement is the one a question is about
    let words = compose::statements_of(&words).pop().unwrap_or(words);
    let mode = if asked || !scope.in_body { crate::expr::Mode::Method } else { crate::expr::Mode::Expr };
    let action = words.iter().find_map(|w| words::verb(w)).unwrap_or(crate::grammar::Action::Find);
    (scope, ctx, words, mode, action)
}

/// «Perché?»: every call the command could be, with its score and features, and the ones set aside with why.
#[allow(clippy::too_many_arguments)]
pub fn explain_in(decls: &Decls, templates: &Templates, src: &str, offset: usize, text: &str, habits: &dyn Habits, site: Site) -> crate::templates::Explanation {
    let kept = crate::rules::without_ignored(decls, text);
    words::remember_case(&kept);
    let (_, ctx, words, mode, action) = reading(decls, src, offset, &kept);
    let mut e = templates.explain(decls, &ctx, &words, habits, mode, action, site);
    // the reading shows every word typed, the ones a rule ignores too
    e.reading = crate::compose::annotate(decls, &ctx, &reading(decls, src, offset, text).2, &[]);
    e
}

/// A correction: the features of the call the user says was meant (`Type.method`) and of the one ranked first.
#[allow(clippy::too_many_arguments)]
pub fn correction_in(decls: &Decls, templates: &Templates, src: &str, offset: usize, text: &str, habits: &dyn Habits, site: Site, label: &str) -> Option<(Vec<f32>, Vec<f32>)> {
    let (_, ctx, words, mode, action) = reading(decls, src, offset, &crate::rules::without_ignored(decls, text));
    templates.correction(decls, &ctx, &words, habits, mode, action, site, label)
}

/// The scope the engine reads, for callers that want it (the backend's habits are per class).
pub fn scope(src: &str, offset: usize) -> Scope {
    scope_at(src, offset)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod field_words;
#[cfg(test)]
mod inference;
