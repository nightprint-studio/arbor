//! A command's answer: the best shape written as a step, or a question between the tied ones — and that step written
//! where the caret is.

use std::cmp::Ordering;

use super::fit::returns_many;
use super::found::{receiver, write, Found};
use super::site::Site;
use crate::catalog::render;
use crate::compose::imports_for;
use crate::decl::{subject_of, Decls};
use crate::expr::{silent, Ctx, Mode, Part, Step};
use crate::grammar::Action;
use crate::habits::Habits;
use crate::outcome::{confidence, fill, reason, slot, Ask, Code, Opt, Outcome, Placement, Reason, Silent};
use crate::scope::Scope;
use crate::templates::Templates;
use crate::words::{self, capital, lower_camel};

/// What a question between tied shapes is about.
enum Tie {
    Service,
    Method,
    Way,
}

impl Templates {
    /// The call a statement's words describe, as a step the statement and the method around it are written from.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn read(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, action: Action, site: Site) -> Part {
        let tuning = crate::tuning::current();
        let r = self.rank(decls, ctx, tokens, habits, mode, action, site, &tuning);
        if !r.any {
            if !r.named {
                // the word to correct, if one is unknown: a typo in the subject is the usual reason
                let vocab = crate::fuzzy::vocabulary(decls);
                let unknown = tokens.iter().position(|w| !vocab.contains(w.as_str()));
                return Part::Silent(Silent::plain("nessun service il cui nome dica quello che il comando nomina, con un metodo per quel verbo"), unknown);
            }
            return silent(if r.paged { "paginazione chiesta, e nessun metodo prende una pagina" } else { "nessun metodo per quel verbo che si possa chiamare da qui" });
        }
        if r.found.is_empty() {
            return r.failure.map_or_else(|| silent("nessun metodo accetta questi valori"), |f| f.1);
        }
        let found = r.found;
        let receivers: Vec<&str> = {
            let mut seen: Vec<&str> = Vec::new();
            for f in &found {
                if !seen.contains(&f.shape.receiver_type.as_str()) {
                    seen.push(&f.shape.receiver_type);
                }
            }
            seen
        };
        let tied: Vec<usize> = (0..found.len()).filter(|i| found[*i].order(&found[0], &tuning) == Ordering::Equal).collect();
        let many = receivers.len() > 1;
        self.step(decls, ctx, tokens, habits, action, found, tied, many)
    }

    /// The step of the best shape, or of a question between the tied ones.
    #[allow(clippy::too_many_arguments)]
    fn step(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, action: Action, mut found: Vec<Found>, tied: Vec<usize>, many_receivers: bool) -> Part {
        let _ = decls;
        let mut why = Vec::new();
        let (chosen, ask) = if tied.len() > 1 { ask_between(ctx, tokens, habits, &found, &tied, &mut why) } else { (0usize, None) };
        let f = found.swap_remove(chosen);
        let shape = f.shape;
        let mut b = f.b;
        let (recv, held) = receiver(ctx, habits, &shape.receiver_type);
        if shape.synthetic {
            why.push(reason(format!("nessun esempio nel progetto: forma presa dalla dichiarazione di {}.{}", shape.receiver_type, shape.method), 1.0));
        } else {
            why.push(reason(format!("scritto come il progetto lo scrive già ({}×, in {} file)", shape.count, shape.files.len()), if shape.count > 1 { 0.95 } else { 0.85 }));
        }
        if many_receivers && held && ask.is_none() {
            why.push(reason(format!("{} scelto perché è già un campo qui", shape.receiver_type), 0.9));
        }
        let (here, all) = habits.calls(&shape.receiver_type, &shape.method);
        if all > 0 {
            why.push(reason(format!("{} usato {all} volte nel progetto{}", shape.method, if here > 0 { format!(", {here} in questo file") } else { String::new() }), 1.0));
        }
        // a list asked for and only a call of one answering: written, but said, and less sure
        if action == Action::Find && words::asks_for_many(tokens) && returns_many(&shape.ret) == Some(false) {
            why.push(reason(format!("il comando chiede una lista, ma nessun metodo che ne dà una risponde: {} dà un solo risultato", shape.method), 0.6));
        }
        let danger = action == Action::Delete && b.told.is_empty();
        if danger {
            why.push(reason("elimina TUTTO: nessun valore restringe il filtro", 0.5));
        }
        if !held {
            why.push(reason(format!("{} non è un campo qui: va iniettato", shape.receiver_type), 0.85));
        }
        why.append(&mut b.why);
        let verb_said = match action {
            Action::Count => "conta",
            Action::Delete => "elimina",
            Action::Exists => "esiste",
            _ => "lista",
        };
        // the subject is what comes back when it is one of the project's types (`OrderLookup.getByCode` gives an `Order`),
        // else what the service's name says
        let element = shape.ret.rsplit('<').next().unwrap_or(&shape.ret).trim_end_matches('>').trim();
        let entity: String = match decls.class(element).filter(|c| !c.is_enum() && returns_many(&shape.ret).is_some()) {
            Some(c) => c.name.clone(),
            None => subject_of(&shape.receiver_type).iter().map(|w| capital(w)).collect(),
        };
        let mut understood = vec![format!("{verb_said} di {entity} da {recv}.{}", shape.method)];
        understood.append(&mut b.told);
        let (expr, asks, inject) = match ask {
            // the question is the whole call: the answers inside each option are already written
            Some(a) => (slot(0), vec![a], None),
            None => (write(shape, &b, &recv), b.asks, (!held).then(|| (shape.receiver_type.clone(), recv.clone()))),
        };
        Part::Code(Step { expr, asks, ret: shape.ret.clone(), action: Some(action), entity, values: b.values, params: b.params, inject, why, understood, danger, key: format!("{}.{}", shape.receiver_type, shape.method), ..Default::default() })
    }

    /// The call a command describes written where the caret is, from the templates alone. `None` when no shape takes the
    /// words completely.
    pub fn answer(&self, decls: &Decls, scope: &Scope, tokens: &[String], habits: &dyn Habits, site: Site) -> Option<Outcome> {
        let ctx = Ctx::of(&scope);
        let action = tokens.iter().find_map(|w| words::verb(w)).unwrap_or(Action::Find);
        let Part::Code(step) = self.read(decls, &ctx, tokens, habits, Mode::Expr, action, site) else { return None };
        let inject = step.inject.as_ref().map(|(t, _)| render("inject.final", &[("type", t), ("name", &lower_camel(t))]));
        let filled = format!("{} {}", step.expr, step.asks.iter().flat_map(|a| a.options.iter().map(|o| o.fragment.clone())).collect::<Vec<_>>().join(" "));
        let imports = imports_for(&filled, decls, scope);
        Some(Outcome::Code(Code {
            template: step.expr,
            asks: step.asks,
            placement: Placement::Here,
            member_at: scope.member_at,
            extra_edits: Vec::new(),
            extra_member: None,
            inject,
            inject_at: scope.field_at,
            imports,
            import_at: scope.import_at,
            danger: step.danger,
            understood: step.understood.join(", "),
            confidence: confidence(&step.why),
            why: step.why,
            learn_key: step.key,
        }))
    }
}

/// Of the tied shapes, the one to write and the question between them: one option per receiver, per method, or per way of
/// writing it — unless an answer remembered with «Ricorda» settles it.
fn ask_between(ctx: &Ctx, tokens: &[String], habits: &dyn Habits, found: &[Found], tied: &[usize], why: &mut Vec<Reason>) -> (usize, Option<Ask>) {
    let mut kinds: Vec<&str> = Vec::new();
    let mut methods: Vec<&str> = Vec::new();
    for i in tied {
        let s = found[*i].shape;
        if !kinds.contains(&s.receiver_type.as_str()) {
            kinds.push(&s.receiver_type);
        }
        if !methods.contains(&s.method.as_str()) {
            methods.push(&s.method);
        }
    }
    let tie = if kinds.len() > 1 {
        Tie::Service
    } else if methods.len() > 1 {
        Tie::Method
    } else {
        Tie::Way
    };
    // one option per receiver, per method, or per way of writing it: the best of each
    let mut options: Vec<(usize, String)> = Vec::new();
    for i in tied {
        let s = found[*i].shape;
        let label = match tie {
            Tie::Service => s.receiver_type.clone(),
            Tie::Method => s.method.clone(),
            Tie::Way => fill(&write(s, &found[*i].b, &receiver(ctx, habits, &s.receiver_type).0), &found[*i].b.asks, &[]),
        };
        if !options.iter().any(|o| o.1 == label) {
            options.push((*i, label));
        }
    }
    let labels: Vec<&str> = options.iter().map(|o| o.1.as_str()).collect();
    let key = match tie {
        Tie::Service => format!("service:{}@{}", labels.join("|"), ctx.class),
        Tie::Method => format!("method:{}.{}@{}", kinds[0], labels.join("|"), ctx.class),
        Tie::Way => format!("template:{}@{}", tokens.join(" "), ctx.class),
    };
    let remembered = habits.choice(&key).and_then(|(l, kept)| options.iter().position(|o| o.1 == l).map(|i| (i, kept)));
    match remembered {
        Some((i, true)) => {
            why.push(reason(format!("{} scelto come hai chiesto di ricordare", options[i].1), 0.95));
            (options[i].0, None)
        }
        _ => {
            let preselect = remembered.map_or(0, |(i, _)| i);
            let opts: Vec<Opt> = options
                .iter()
                .map(|(i, label)| {
                    let f = &found[*i];
                    let (recv, held) = receiver(ctx, habits, &f.shape.receiver_type);
                    let detail = match tie {
                        Tie::Service => if held { "campo".to_string() } else { "da iniettare".to_string() },
                        Tie::Method => f.shape.receiver_type.clone(),
                        Tie::Way => format!("{}×", f.shape.count),
                    };
                    Opt { label: label.clone(), detail, fragment: fill(&write(f.shape, &f.b, &recv), &f.b.asks, &[]) }
                })
                .collect();
            let (question, said) = match tie {
                Tie::Service => ("quale service?", "scelta tua fra due service"),
                Tie::Method => ("quale metodo?", "scelta tua fra due metodi"),
                Tie::Way => ("come lo scrive il progetto?", "più forme del progetto rispondono a queste parole"),
            };
            let chosen = options[preselect].0;
            why.push(reason(said, if matches!(tie, Tie::Way) { 0.85 } else { 0.9 }));
            (chosen, Some(Ask { key, question: question.into(), remember: format!("Ricorda: qui si usa {}", options[preselect].1), options: opts, preselect }))
        }
    }
}
