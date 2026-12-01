//! Every shape a command could mean, filled and ranked: the ones whose receiver it names and whose verb it says, narrowed
//! by what the command asks (a number, a page, a verb), scored, best first.

use std::collections::HashSet;

use super::fill::fill_shape;
use super::fit::{fields_said, lemma_words_said, method_named, method_words_said, names_page, number_fit, returns_many, says_more_than_its_service, says_page, subject_number, subject_word, type_fit, verb_fit, wraps_with_not};
use super::found::{receiver, write, Found, Ranked};
use super::site::Site;
use crate::decl::{subject_of, Decls};
use crate::expr::{Ctx, Mode, Part};
use crate::grammar::{action_of, Action};
use crate::habits::Habits;
use crate::outcome::{fill, reason};
use crate::templates::synth::{BUILDER, PAGE};
use crate::templates::{Shape, Templates};
use crate::tuning::Tuning;
use crate::words::{self, names, subwords, PAGED};

/// `Type.method`: how a rejection names a shape.
fn label(s: &Shape) -> String {
    format!("{}.{}", s.receiver_type, s.method)
}

impl Templates {
    /// Every shape the command could mean, filled and ranked, and the ones set aside with why — what [`Templates::read`]
    /// answers from, and what «Perché?» shows.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn rank<'s>(&'s self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, action: Action, site: Site, tuning: &Tuning) -> Ranked<'s> {
        let paged = tokens.iter().any(|w| PAGED.contains(&w.as_str()));
        let said_not = tokens.iter().any(|w| words::NEGATIONS.contains(&w.as_str()));
        // a word that only glues the sentence (`in`) names no service, even one called `InMemory…`
        let content: Vec<String> = tokens.iter().filter(|t| !words::is_filler(t)).cloned().collect();
        let mut ids: Vec<usize> = self.by_subject.iter().filter(|(w, _)| content.iter().any(|t| names(t, w))).flat_map(|(_, v)| v.iter().copied()).collect();
        // and the methods whose whole name the command says, whatever their service
        ids.extend(self.by_method.iter().filter(|(w, _)| tokens.iter().any(|t| names(t, w))).flat_map(|(_, v)| v.iter().copied()).filter(|i| method_named(&self.shapes[*i].method, tokens)));
        ids.sort_unstable();
        ids.dedup();
        let mut r = Ranked { found: Vec::new(), rejected: Vec::new(), failure: None, named: false, paged, any: false };
        // the services the command names; when it names none, the ones that take a value it said (`elimina le bozze`: the
        // service that takes a `MessageStatus`) — what the values are values of says what the command is about
        let (sources, implied): (Vec<usize>, bool) = if ids.is_empty() { (self.by_value(decls, tokens), true) } else { (ids, false) };
        let cands = self.candidates(decls, tokens, action, site, sources, implied, said_not, &mut r);
        r.any = !cands.is_empty();
        fill_candidates(decls, ctx, tokens, habits, mode, site, cands, implied, &mut r);
        self.narrow(&mut r, tokens, action);
        for f in r.found.iter_mut() {
            f.score = tuning.score(&f.features());
        }
        r.found.sort_by(|a, b| a.order(b, tuning).then(a.shape.text.cmp(&b.shape.text)));
        // two shapes that write the same code are one answer: the better ranked
        let mut codes: HashSet<String> = HashSet::new();
        r.found.retain(|f| codes.insert(fill(&write(f.shape, &f.b, &receiver(ctx, habits, &f.shape.receiver_type).0), &f.b.asks, &[])));
        r
    }

    /// The shapes of `sources` the command can mean, with how much of their service it says: the ones it hides, the ones of
    /// another action, the ones a rule or a page excludes go to `r.rejected`.
    #[allow(clippy::too_many_arguments)]
    fn candidates<'s>(&'s self, decls: &Decls, tokens: &[String], action: Action, site: Site, sources: Vec<usize>, implied: bool, said_not: bool, r: &mut Ranked<'s>) -> Vec<(usize, &'s Shape)> {
        let paged = r.paged;
        let mut cands: Vec<(usize, &Shape)> = Vec::new();
        for shape in sources.into_iter().map(|i| &self.shapes[i]) {
            if site.hides(shape) {
                continue;
            }
            // a class of the tests answers only in the tests
            if !site.in_test() && decls.class(&shape.receiver_type).is_some_and(|c| !c.file.is_empty() && crate::templates::is_test_path(&c.file)) {
                continue;
            }
            // the service's words said
            // (the whole name only reaches a call whose service is not said: it does not outweigh the services named)
            // every word counts here, the gluing ones too: `…DaSa…` and `…Sa…` are told apart by «da» (a filler alone reaches no
            // service: see the lookup above)
            let receiver_said = subject_of(&shape.receiver_type).iter().filter(|s| tokens.iter().any(|t| names(t, s))).count();
            let said = if implied { 1 } else if receiver_said == 0 && method_named(&shape.method, tokens) { 1 } else { receiver_said };
            if said == 0 {
                continue;
            }
            // the method's own verb said (`contains`) is its action, whatever the dictionary makes of the word; with no verb
            // said at all the action is only a guess, and the method's words decide (`bando expired` → `isGaraExpired`)
            let own_verb = subwords(&shape.method).first().is_some_and(|v| tokens.iter().any(|t| t == v));
            let verb_said = tokens.iter().any(|t| words::verb(t).is_some());
            match action_of(&shape.method) {
                Some(_) if !verb_said && method_words_said(shape, decls, tokens) > 0 => {}
                Some(a) if a != action && !own_verb => {
                    r.rejected.push((label(shape), "il verbo del comando dice un’altra azione".into()));
                    continue;
                }
                None if method_words_said(shape, decls, tokens) == 0 => {
                    r.rejected.push((label(shape), "il metodo non ha un verbo e le sue parole non sono dette".into()));
                    continue;
                }
                _ => {}
            }
            r.named = true;
            // the user's rules: a call offered only when the command says a word too
            if !crate::rules::allows(&shape.receiver_type, &shape.method, tokens) {
                r.rejected.push((label(shape), "esclusa da una tua regola «solo con …»".into()));
                continue;
            }
            // a shape that wraps a value in a call saying «not» (`not_value(⦃0⦄)`) excludes it: only for a command that does
            if !said_not && wraps_with_not(&shape.text) {
                r.rejected.push((label(shape), "il progetto qui esclude il valore (il suo «not»): il comando non dice «non»".into()));
                continue;
            }
            if crate::rules::avoids(&shape.receiver_type, &shape.method, tokens) {
                r.rejected.push((label(shape), "esclusa da una tua regola «per … non usare …»".into()));
                continue;
            }
            let takes_page = shape.slots.iter().any(|s| s.1 == PAGE);
            if takes_page != paged && !(paged && names_page(shape)) {
                r.rejected.push((label(shape), if paged { "non prende una pagina".into() } else { "prende una pagina, e il comando non la chiede".into() }));
                continue;
            }
            cands.push((said, shape));
        }
        cands
    }

    /// The filled shapes narrowed by what the command asks: the project's own way over a declaration, a method that does the
    /// verb said, one that leaves a missing value to the caller, the number asked for, no page unless asked.
    fn narrow(&self, r: &mut Ranked, tokens: &[String], action: Action) {
        // a shape made from a declaration steps aside when the project's own shape of that method answers too
        let written: HashSet<(String, String)> = r.found.iter().filter(|f| !f.shape.synthetic).map(|f| (f.shape.receiver_type.clone(), f.shape.method.clone())).collect();
        let (kept, aside): (Vec<Found>, Vec<Found>) = r.found.drain(..).partition(|f| !f.shape.synthetic || !written.contains(&(f.shape.receiver_type.clone(), f.shape.method.clone())));
        r.rejected.extend(aside.iter().map(|f| (label(f.shape), "il progetto lo scrive già in un altro modo: vale il suo".to_string())));
        r.found = kept;
        // a verb said (`conta`) and a method that does it: the methods whose name says no action step aside
        let verb_said = tokens.iter().find_map(|w| words::verb(w));
        if let Some(v) = verb_said.filter(|v| r.found.iter().any(|f| action_of(&f.shape.method) == Some(*v))) {
            let (keep, off): (Vec<Found>, Vec<Found>) = r.found.drain(..).partition(|f| action_of(&f.shape.method).is_some());
            r.rejected.extend(off.iter().map(|f| (label(f.shape), format!("il comando dice «{}», e c’è un metodo che lo fa", format!("{v:?}").to_lowercase()))));
            r.found = keep;
        }
        // a method whose body already fails when the value is missing (its `orElseThrow`) steps aside for one that leaves it
        // to the caller: the command did not ask to fail (`… o errore` is read around the call, not in it)
        if r.found.iter().any(|f| !self.fails_when_absent(f.shape)) {
            let (keep, off): (Vec<Found>, Vec<Found>) = r.found.drain(..).partition(|f| !self.fails_when_absent(f.shape));
            r.rejected.extend(off.iter().map(|f| (label(f.shape), "lancia un’eccezione se il valore manca, e il comando non lo chiede".to_string())));
            r.found = keep;
        }
        self.keep_by_number(r, tokens, action);
        // no page asked for: a call whose name or result says a page (`ricercaPaginata`, a `PagedResult<…>`) steps aside for
        // one that gives everything — kept only when it is all there is
        if !r.paged && r.found.iter().any(|f| !says_page(f.shape)) {
            let (keep, off): (Vec<Found>, Vec<Found>) = r.found.drain(..).partition(|f| !says_page(f.shape));
            r.rejected.extend(off.iter().map(|f| (label(f.shape), "dà una pagina, e il comando non la chiede".to_string())));
            r.found = keep;
        }
    }

    /// The shapes that can take an enum value the command names in full, when it names no service: a slot of that type, or
    /// a builder with a setter of it. `elimina le bozze` → the calls that take a `MessageStatus`.
    fn by_value(&self, decls: &Decls, tokens: &[String]) -> Vec<usize> {
        let mut types: Vec<String> = (0..tokens.len())
            .flat_map(|i| crate::expr::constants_for(decls, tokens, i).1)
            .filter(|(c, _, _, full)| *full && c.is_enum())
            .map(|(c, _, _, _)| c.name.clone())
            .collect();
        types.sort();
        types.dedup();
        if types.is_empty() {
            return Vec::new();
        }
        let takes = |ty: &str| {
            types.iter().any(|t| t == ty) || ty.strip_prefix(BUILDER).is_some_and(|b| decls.builder_setters(b).is_some_and(|s| s.iter().any(|(_, st)| types.contains(st))))
        };
        (0..self.shapes.len()).filter(|i| self.shapes[*i].slots.iter().any(|(_, ty)| takes(ty))).collect()
    }

    /// The number the command asks for, for a search: a list verb (`lista`, `elenca`, `tutte le …`) or a plural subject wants
    /// several — a list or a page, never the `Optional` of one; a singular subject with no list verb wants one. Only when
    /// both kinds answer: a single kind is kept whatever the number (its doubt is the ranking's).
    fn keep_by_number(&self, r: &mut Ranked, tokens: &[String], action: Action) {
        let only_finding = tokens.iter().all(|w| !matches!(words::verb(w), Some(v) if v != Action::Find));
        if action != Action::Find || !only_finding {
            return;
        }
        let list_verb = words::asks_for_many(tokens);
        let said = r.found.iter().find_map(|f| subject_number(f.shape, tokens));
        let Some(plural) = (if list_verb { Some(true) } else { said }) else { return };
        let many: Vec<Option<bool>> = r.found.iter().map(|f| returns_many(&f.shape.ret)).collect();
        if !(many.contains(&Some(plural)) && many.contains(&Some(!plural))) {
            return;
        }
        let word = r.found.iter().find_map(|f| subject_word(f.shape, tokens)).unwrap_or_default();
        let why = match (list_verb, plural) {
            (true, _) => "il comando chiede una lista: questa dà un solo risultato".to_string(),
            (false, true) => format!("«{word}» è plurale: questa dà un solo risultato"),
            (false, false) => format!("«{word}» è singolare: questa dà più risultati"),
        };
        let (keep, off): (Vec<Found>, Vec<Found>) = r.found.drain(..).partition(|f| returns_many(&f.shape.ret) != Some(!plural));
        r.rejected.extend(off.iter().map(|f| (format!("{}.{}", f.shape.receiver_type, f.shape.method), why.clone())));
        r.found = keep;
    }
}

/// Each candidate filled with the command's words — only the receivers whose name says the most of the command, unless
/// the command says a word of the method too — measured into a [`Found`]; a shape that does not fill goes to the rejected,
/// its failure kept when it is the most telling.
#[allow(clippy::too_many_arguments)]
fn fill_candidates<'s>(decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, site: Site, cands: Vec<(usize, &'s Shape)>, implied: bool, r: &mut Ranked<'s>) {
    // only the receivers whose name says the most of the command — unless the command says a word of the method too:
    // «bando expired» is the bando's expired check, even beside a service whose name says more of «bando»
    let top = cands.iter().map(|c| c.0).max().unwrap_or(0);
    // a service at hand is not set aside for one the class does not hold that matches a word more (`clienti attivi`:
    // `customerService` at hand, a class `ActiveCustomers` elsewhere)
    let at_hand = |shape: &Shape| receiver(ctx, habits, &shape.receiver_type).1;
    let top_at_hand = cands.iter().filter(|c| at_hand(c.1)).map(|c| c.0).max().unwrap_or(0);
    // only when what says the most is held by nobody here
    let top_held = cands.iter().any(|c| c.0 == top && at_hand(c.1));
    for (said, shape) in cands {
        if said < top && !(!top_held && at_hand(shape) && said == top_at_hand) && !(action_of(&shape.method) != Some(Action::Find) && method_words_said(shape, decls, tokens) > 0) {
            r.rejected.push((label(shape), "il comando nomina di più un altro service".into()));
            continue;
        }
        match fill_shape(shape, decls, ctx, habits, mode, tokens, site.in_test()) {
            Ok(mut b) => {
                if implied {
                    b.why.push(reason(format!("il comando non nomina un servizio: {} è quello che prende il valore detto", shape.receiver_type), 0.85));
                }
                let (here, all) = habits.calls(&shape.receiver_type, &shape.method);
                let name_fit = b.set.keys().filter(|k| shape.slots[**k].1 != PAGE && subwords(&shape.method).iter().any(|w| words::same(w, &shape.slots[**k].0))).count();
                // what the user did with this kind of answer before: kept it, or changed and threw it away
                let kept = habits.useful(&format!("{}.{}", shape.receiver_type, shape.method)).map_or(0.0, |r| (r - 0.5) * 1.2);
                let project = if shape.synthetic { 0.0 } else { site.weight(shape) };
                // a rule that puts it first, or its whole name said (`is_ordine_scaduto`, `ordine scaduto` for it)
                let preferred = crate::rules::preference(&shape.receiver_type, &shape.method, tokens) > 0.0 || (method_named(&shape.method, tokens) && says_more_than_its_service(shape));
                let named = fields_said(&b, tokens);
                let at_hand = receiver(ctx, habits, &shape.receiver_type).1;
                let method_said = method_words_said(shape, decls, tokens);
                let (lemma_said, verb_fit, number_fit) = (lemma_words_said(shape, tokens), verb_fit(shape, tokens), number_fit(shape, tokens));
                let type_fit = type_fit(&shape.ret, ctx.expected.as_deref());
                r.found.push(Found { shape, preferred, at_hand, named, method_said, lemma_said, verb_fit, number_fit, project, kept, calls: here * 3 + all, name_fit, type_fit, b, score: 0.0 });
            }
            Err(p) => {
                if let Part::Silent(s, _) = &p {
                    r.rejected.push((label(shape), s.why.clone()));
                }
                // a failure on a builder speaks first: it is the more telling one
                let on_builder = shape.slots.iter().any(|s| s.1.starts_with(BUILDER));
                if r.failure.as_ref().map_or(true, |(b, _)| on_builder && !b) {
                    r.failure = Some((on_builder, p));
                }
            }
        }
    }
}
