//! How well the commands give back what the project writes: every call the project makes (a sample of them) is held out,
//! the command a user would type for it is read, and the answer is compared with the call — right, asked, silent, wrong.
//! What the *Reasoning* tab runs to show whether a tuning helps.

use serde::Serialize;

use crate::decl::{subject_of, Decls};
use crate::expr::{Ctx, Mode};
use crate::grammar::{action_of, Action};
use crate::habits::NoHabits;
use crate::outcome::{fill, Outcome};
use crate::scope::scope_at;
use crate::templates::{Shape, Site, Templates};
use crate::tuning::learn::{weights_with_project, Example};
use crate::tuning::{current, with_tuning, Tuning};
use crate::words::{self, lower_camel, subwords};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Measure {
    pub n: usize,
    pub right: usize,
    pub asked: usize,
    pub silent: usize,
    pub wrong: usize,
    /// Some of the ones not right: the command, the call wanted, what came.
    pub misses: Vec<Miss>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Miss {
    pub command: String,
    pub want: String,
    pub got: String,
}

fn verb(action: Option<Action>) -> Option<&'static str> {
    Some(match action? {
        Action::Find => "lista",
        Action::Count => "conta",
        Action::Exists => "esiste",
        Action::Delete => "elimina",
        Action::Save => "salva",
        Action::Convert => "mappa",
    })
}

/// The command for a shape and the call it should give: `None` when a slot has no value to say.
pub(crate) fn probe(shape: &Shape) -> Option<(String, String)> {
    let mut words: Vec<String> = match verb(action_of(&shape.method)) {
        Some(v) => vec![v.to_string()],
        None => subwords(&shape.method),
    };
    words.extend(subject_of(&shape.receiver_type));
    let mut code = shape.text.replace("⦃r⦄", &lower_camel(&shape.receiver_type));
    for (i, (name, ty)) in shape.slots.iter().enumerate() {
        let (said, written) = if ty == "String" {
            ("prova".to_string(), "\"prova\"".to_string())
        } else if ty == "boolean" {
            (String::new(), "true".to_string())
        } else {
            let k = shape.seen[i].first()?;
            let owner = if let Some(o) = ty.strip_prefix('§') { o.to_string() } else if shape.qualifiers[i].is_empty() { ty.clone() } else { shape.qualifiers[i].clone() };
            (k.to_lowercase().replace('_', ""), format!("{owner}.{k}"))
        };
        words.extend(subwords(name));
        if !said.is_empty() {
            words.push(said);
        }
        code = code.replace(&format!("⦃{i}⦄"), &written);
    }
    Some((words.join(" "), code))
}

fn flat(s: &str) -> String {
    s.split_whitespace().collect()
}

/// The class a probe is typed in — one field of `shape`'s receiver type, an empty method — and where the caret is in it.
fn probe_class(shape: &Shape) -> (String, usize) {
    let field = lower_camel(&shape.receiver_type);
    let src = format!("package probe;\npublic class MeasureProbe {{\n    private final {} {field};\n    void probe() {{\n        \n    }}\n}}\n", shape.receiver_type);
    let offset = src.find("        \n").map_or(0, |i| i + 8);
    (src, offset)
}

/// One shape tried: the command for it read in a class that holds its receiver, `held_out` leaving its own file out.
/// `None` when the shape has no command (a slot with no value to say). The class: 0 right, 1 asked, 2 silent, 3 wrong.
pub(crate) fn check(decls: &Decls, templates: &Templates, shape: &Shape, held_out: bool) -> Option<(usize, Miss)> {
    let (command, want) = probe(shape)?;
    let file = shape.files.keys().next().cloned().unwrap_or_default();
    let (src, offset) = probe_class(shape);
    let scope = scope_at(&src, offset);
    let site = if held_out && !file.is_empty() { Site::held_out(&file) } else { Site::default() };
    let got = templates.answer(decls, &scope, &words::tokens(&command), &NoHabits, site);
    let (class, got) = match got {
        Some(Outcome::Code(c)) if c.asks.is_empty() => {
            let g = fill(&c.template, &c.asks, &[]);
            (if flat(&g) == flat(&want) { 0 } else { 3 }, g)
        }
        Some(Outcome::Code(_)) => (1, "una domanda".to_string()),
        _ => (2, "niente".to_string()),
    };
    Some((class, Miss { command, want, got }))
}

/// At most `limit` of the project's written shapes, evenly spread.
fn sample(templates: &Templates, limit: usize) -> Vec<&Shape> {
    let shapes: Vec<&Shape> = templates.shapes.iter().filter(|s| !s.synthetic && !s.files.is_empty()).collect();
    let stride = (shapes.len() / limit.max(1)).max(1);
    shapes.into_iter().step_by(stride).take(limit).collect()
}

/// Measures at most `limit` of the project's shapes (evenly spread), each with its own file held out.
pub fn measure(decls: &Decls, templates: &Templates, limit: usize) -> Measure {
    measure_shapes(decls, templates, &sample(templates, limit))
}

fn measure_shapes(decls: &Decls, templates: &Templates, shapes: &[&Shape]) -> Measure {
    let mut m = Measure::default();
    for &shape in shapes {
        let Some((class, miss)) = check(decls, templates, shape, true) else { continue };
        m.n += 1;
        match class {
            0 => m.right += 1,
            1 => m.asked += 1,
            2 => m.silent += 1,
            _ => m.wrong += 1,
        }
        if class != 0 && m.misses.len() < 40 {
            m.misses.push(miss);
        }
    }
    m
}

// ── learning from the project's own calls ───────────────────────────────────────────────────────────

/// What learning the ranking from the project's own calls gave: the examples it drew, the weights they lead to, and the
/// measure before and after — on calls **not** learned from, so a gain is one the weights carry to calls they never saw.
#[derive(Debug, Clone, Serialize)]
pub struct SelfLearned {
    pub examples: Vec<Example>,
    pub weights: Vec<f32>,
    pub before: Measure,
    pub after: Measure,
}

impl SelfLearned {
    /// The learned weights do better than the ones in use: more right, and no more wrong.
    pub fn improves(&self) -> bool {
        self.after.right > self.before.right && self.after.wrong <= self.before.wrong
    }
}

/// The ranking learned from the project: of at most `limit` held-out calls, half teach and the other half judge. Each call is
/// asked several ways — the command made from it, the same said otherwise ([`variants`]), and what the project's own comments
/// above it say it does — and every way that brings the call among the candidates teaches: «this one, not the one first», or,
/// already first, «keep it above the next». `corrections` are the user's own, learned together with these and counting double.
pub fn learn_from_project(decls: &Decls, templates: &Templates, limit: usize, corrections: &[Example]) -> SelfLearned {
    let shapes = sample(templates, limit);
    let (teach, judge): (Vec<(usize, &Shape)>, Vec<(usize, &Shape)>) = shapes.into_iter().enumerate().partition(|(i, _)| i % 2 == 0);
    let examples: Vec<Example> = teach
        .iter()
        .flat_map(|(_, s)| questions(s).into_iter().filter_map(move |q| example_in(&ask(decls, templates, s, &q), &label(s), q)))
        .collect();
    let weights = weights_with_project(corrections, &examples).to_vec();
    let judge: Vec<&Shape> = judge.into_iter().map(|(_, s)| s).collect();
    let before = judge_all(decls, templates, &judge);
    let after = with_tuning(Tuning { weights: Some(weights.clone()), ..current() }, || judge_all(decls, templates, &judge));
    SelfLearned { examples, weights, before, after }
}

fn label(shape: &Shape) -> String {
    format!("{}.{}", shape.receiver_type, shape.method)
}

/// The questions a call is asked: the command made from it, the same said otherwise, and the project's comments above it.
fn questions(shape: &Shape) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some((command, _)) = probe(shape) {
        out.extend(variants(&command));
        out.insert(0, command);
    }
    out.extend(shape.comments.iter().cloned());
    let mut seen = std::collections::HashSet::new();
    out.retain(|q| seen.insert(q.clone()));
    out
}

/// A command said otherwise, the way people do: another verb for the same thing (`elenca` for `lista`), in English (each word
/// through its translation), and with a typing error — two letters swapped in its longest word but the last (a value, usually).
/// The ranking that only answers the exact words it was made from is a ranking that learned the probe, not the project.
pub(crate) fn variants(command: &str) -> Vec<String> {
    let words: Vec<String> = command.split_whitespace().map(str::to_string).collect();
    let mut out: Vec<Vec<String>> = Vec::new();
    // the next verb of the same action in the list (`lista` → `elenca`, `conta` → `quanti`)
    if let Some(action) = words.first().and_then(|w| words::verb(w)) {
        let same: Vec<&str> = words::VERBS.iter().filter(|(_, a)| *a == action).map(|(v, _)| *v).collect();
        if let Some(at) = same.iter().position(|v| *v == words[0]) {
            let mut w = words.clone();
            w[0] = same[(at + 1) % same.len()].to_string();
            out.push(w);
        }
    }
    let english: Vec<String> = words.iter().map(|w| words::translations(w).first().map_or_else(|| w.clone(), |t| t.to_string())).collect();
    out.push(english);
    let longest = words
        .iter()
        .enumerate()
        .take(words.len().saturating_sub(1))
        .filter(|(_, w)| w.chars().count() >= 6 && w.chars().all(char::is_alphabetic))
        .max_by_key(|(_, w)| w.chars().count());
    if let Some((i, w)) = longest {
        let mut chars: Vec<char> = w.chars().collect();
        let k = chars.len() / 2;
        if chars[k - 1] != chars[k] {
            chars.swap(k - 1, k);
            let mut typo = words.clone();
            typo[i] = chars.into_iter().collect();
            out.push(typo);
        }
    }
    let mut variants: Vec<String> = out.into_iter().map(|w| w.join(" ")).filter(|v| v != command).collect();
    variants.dedup();
    variants
}

/// The candidates the ranking gives `command`, typed in a class that holds `shape`'s receiver, its own file held out.
fn ask(decls: &Decls, templates: &Templates, shape: &Shape, command: &str) -> crate::templates::Explanation {
    let file = shape.files.keys().next().cloned().unwrap_or_default();
    let (src, offset) = probe_class(shape);
    let scope = scope_at(&src, offset);
    let tokens = words::tokens(command);
    let action = tokens.iter().find_map(|w| words::verb(w)).unwrap_or(Action::Find);
    let site = if file.is_empty() { Site::default() } else { Site::held_out(&file) };
    templates.explain(decls, &Ctx::of(&scope), &tokens, &NoHabits, Mode::Expr, action, site)
}

/// The example an answer teaches about the call `label`: it against the one ranked first, or — already first — against the
/// one right behind it. `None` when the call is not among the candidates: no weight could bring it, and pretending otherwise
/// teaches noise.
fn example_in(e: &crate::templates::Explanation, label: &str, command: String) -> Option<Example> {
    let features = |i: usize| -> Vec<f32> { e.candidates[i].features.iter().map(|f| f.value).collect() };
    let at = e.candidates.iter().position(|c| c.label == label)?;
    let (chosen, beaten) = match at {
        0 if e.candidates.len() > 1 => (0, 1),
        0 => return None,
        n => (n, 0),
    };
    Some(Example { command, chosen: features(chosen), ranked_first: features(beaten) })
}

/// Every question of every shape, judged by the call that comes first: right when it is the shape's, silent when nothing came.
fn judge_all(decls: &Decls, templates: &Templates, shapes: &[&Shape]) -> Measure {
    let mut m = Measure::default();
    for &shape in shapes {
        let want = label(shape);
        for q in questions(shape) {
            let e = ask(decls, templates, shape, &q);
            m.n += 1;
            let got = e.candidates.first().map(|c| c.label.clone());
            match got.as_deref() {
                Some(g) if g == want => m.right += 1,
                None => m.silent += 1,
                Some(_) => m.wrong += 1,
            }
            if got.as_deref() != Some(want.as_str()) && m.misses.len() < 40 {
                m.misses.push(Miss { command: q, want: want.clone(), got: got.unwrap_or_else(|| "niente".to_string()) });
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;

    #[test]
    fn the_projects_own_calls_come_back() {
        let uses = "package demo;\npublic class Uses {\n    private MessageService messageService;\n    void a() {\n        messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\n    }\n}\n";
        let other = "package demo;\npublic class Other {\n    private MessageService messageService;\n    void b() {\n        messageService.list(MessageFilter.builder().status(MessageStatus.SENT).build());\n    }\n}\n";
        let mut d = sandbox();
        d.add_source("Uses.java", uses);
        d.add_source("Other.java", other);
        let t = Templates::from_sources(&d, [("Uses.java", uses), ("Other.java", other)]);
        let m = measure(&d, &t, 50);
        assert_eq!(m.n, 1);
        assert_eq!(m.right, 1, "{:?}", m.misses);
    }

    fn two_screens() -> (Decls, Templates) {
        let uses = "package demo;\npublic class Uses {\n    private MessageService messageService;\n    void a() {\n        messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\n    }\n}\n";
        let other = "package demo;\npublic class Other {\n    private MessageService messageService;\n    void b() {\n        messageService.count(MessageFilter.builder().status(MessageStatus.SENT).build());\n    }\n}\n";
        let mut d = sandbox();
        d.add_source("Uses.java", uses);
        d.add_source("Other.java", other);
        let t = Templates::from_sources(&d, [("Uses.java", uses), ("Other.java", other)]);
        (d, t)
    }

    #[test]
    fn what_is_judged_is_never_what_was_learned_from() {
        let (d, t) = two_screens();
        let all = measure(&d, &t, 50);
        let learned = learn_from_project(&d, &t, 50, &[]);
        // two calls: the first teaches, the second judges — asked every way it can be asked
        assert_eq!(all.n, 2);
        let judged = sample(&t, 50)[1];
        assert_eq!(learned.before.n, questions(judged).len(), "{learned:?}");
        assert!(learned.before.n >= 2, "the probe and at least one way of saying it otherwise");
    }

    #[test]
    fn with_nothing_to_learn_the_weights_are_bennus_and_nothing_changes() {
        let (d, t) = two_screens();
        let learned = learn_from_project(&d, &t, 50, &[]);
        if learned.examples.is_empty() {
            assert_eq!(learned.weights, crate::tuning::BENNU_WEIGHTS.to_vec());
        }
        assert_eq!(learned.weights.len(), crate::tuning::FEATURES.len());
        assert_eq!((learned.after.right, learned.after.wrong), (learned.before.right, learned.before.wrong));
        assert!(!learned.improves());
    }

    #[test]
    fn the_users_corrections_are_learned_with_the_projects() {
        let (d, t) = two_screens();
        // the user keeps choosing what the project writes more over what is at hand
        let mut chosen = vec![0.0; 12];
        chosen[6] = 3.0;
        let mut first = vec![0.0; 12];
        first[1] = 1.0;
        let corrections = vec![Example { command: "x".into(), chosen, ranked_first: first }];
        let learned = learn_from_project(&d, &t, 50, &corrections);
        assert_ne!(learned.weights, crate::tuning::BENNU_WEIGHTS.to_vec());
        assert!(crate::tuning::learn::agreement(&crate::tuning::learn::weights_for(&corrections), &corrections) == 1);
    }

    #[test]
    fn a_command_is_said_otherwise_three_ways() {
        let v = variants("lista messaggi status bozza");
        assert!(v.contains(&"elenca messaggi status bozza".to_string()), "another verb: {v:?}");
        assert!(v.iter().any(|x| x.starts_with("lista mesasggi") || x.contains("mesasggi")), "a typo in the longest word but the last: {v:?}");
        assert!(v.iter().any(|x| x.contains("messages") || x.contains("draft")), "in English: {v:?}");
        assert!(!v.contains(&"lista messaggi status bozza".to_string()));
    }

    #[test]
    fn the_projects_comments_are_asked_too() {
        let uses = "package demo;
public class Uses {
    private MessageService messageService;
    void a() {
        // recupera i messaggi in bozza
        messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());
        // messageService.count(x);
        messageService.count(MessageFilter.builder().status(MessageStatus.SENT).build());
    }
}
";
        let mut d = sandbox();
        d.add_source("Uses.java", uses);
        let t = Templates::from_sources(&d, [("Uses.java", uses)]);
        let list = t.shapes.iter().find(|s| s.method == "list" && !s.synthetic).expect("the written list");
        assert_eq!(list.comments, ["recupera i messaggi in bozza"]);
        assert!(questions(list).contains(&"recupera i messaggi in bozza".to_string()));
        // commented-out code is no comment of what a call does
        let count = t.shapes.iter().find(|s| s.method == "count" && !s.synthetic).expect("the written count");
        assert!(count.comments.is_empty(), "{:?}", count.comments);
    }

    #[test]
    fn improving_means_more_right_and_no_more_wrong() {
        let m = |right, wrong| Measure { n: 10, right, wrong, ..Default::default() };
        let learned = |before, after| SelfLearned { examples: Vec::new(), weights: Vec::new(), before, after };
        assert!(learned(m(5, 2), m(6, 2)).improves());
        assert!(learned(m(5, 2), m(7, 1)).improves());
        assert!(!learned(m(5, 2), m(5, 1)).improves(), "fewer wrong but no more right: asks more, says no more");
        assert!(!learned(m(5, 2), m(7, 3)).improves(), "more right bought with more wrong");
    }
}
