//! A command read into a template: the shapes whose receiver it names and whose verb it says, each filled with its words;
//! the ones every word fits are ranked, and what is still a tie becomes a question instead of a guess.
//!
//! The rank, in order: the receiver already at hand; the values the words put somewhere; the values whose constant names
//! their field; the fields named; the method's own words said; how the project writes it (how often, in how many files, how near — a declared
//! shape under every written one); how often the method is called; the fields bound that the method's name says; the fewest
//! arguments.

#![allow(clippy::result_large_err)] // a refusal is the `Err` of filling: built once per shape, its size costs nothing

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use super::synth::{BUILDER, PAGE};
use super::{Shape, Templates};
use crate::catalog::render;
use crate::compose::imports_for;
use crate::decl::{subject_of, Decls};
use crate::expr::{bind_builder, bind_slots, silent, Binding, Ctx, Mode, Part, Step, TEXT_ONLY};
use crate::grammar::{action_of, Action};
use crate::habits::Habits;
use crate::outcome::{confidence, fill, reason, slot, Ask, Code, Opt, Outcome, Placement, Silent};
use crate::scope::Scope;
use crate::tuning::{Features, Tuning, FEATURES};
use crate::words::{self, capital, lower_camel, names, subwords, PAGED};

/// Where a command is written: its file, and whether that file is held out (a measurement: the shapes written only there
/// do not exist, and the file does not make a shape local).
#[derive(Debug, Clone, Copy, Default)]
pub struct Site<'a> {
    pub file: Option<&'a str>,
    pub held_out: bool,
}

impl<'a> Site<'a> {
    /// The command written in `file`.
    pub fn at(file: &'a str) -> Self {
        Site { file: Some(file), held_out: false }
    }

    /// The command written in `file`, with the file's own shapes left out.
    pub fn held_out(file: &'a str) -> Self {
        Site { file: Some(file), held_out: true }
    }

    /// Whether the command is typed in a test: there the tests' own ways count too.
    pub fn in_test(&self) -> bool {
        self.file.is_some_and(super::is_test_path)
    }

    fn hides(&self, shape: &Shape) -> bool {
        // a call only tests write is not offered to the code under test
        if !shape.synthetic && !self.in_test() && !shape.files.is_empty() && shape.files.keys().all(|f| super::is_test_path(f)) {
            return true;
        }
        self.held_out && self.file.is_some_and(|f| !shape.files.is_empty() && shape.files.keys().all(|x| x == f))
    }

    /// How the project writes a shape: how often, in how many files, how near; a declared shape under every written one. A
    /// file held out does not count.
    fn weight(&self, shape: &Shape) -> f32 {
        if shape.synthetic {
            return -1.0;
        }
        // what does not count: the file held out, and — for the code under test — the tests
        let counted = |f: &String| !(self.held_out && self.file == Some(f.as_str())) && (self.in_test() || !super::is_test_path(f));
        let files = shape.files.keys().filter(|f| counted(f)).count();
        let count = shape.files.iter().filter(|(f, _)| counted(f)).map(|(_, n)| *n).sum::<usize>() as f32;
        count.ln_1p() * 0.5 + files.min(5) as f32 * 0.2 + self.closeness(shape)
    }

    /// How near the command a shape is written: in this very file, or in its package (the same folder).
    fn closeness(&self, shape: &Shape) -> f32 {
        let Some(here) = self.file else { return 0.0 };
        let folder = |f: &str| f.rsplit_once(['/', '\\']).map_or(String::new(), |x| x.0.to_string());
        shape
            .files
            .keys()
            .filter(|f| !(self.held_out && f.as_str() == here))
            .map(|f| if f == here { 0.6 } else if folder(f) == folder(here) { 0.3 } else { 0.0 })
            .fold(0.0, f32::max)
    }
}

fn is_test_path_of(file: &str) -> bool {
    super::is_test_path(file)
}

/// A method whose name or slots speak of a page without taking one: `getPage`, `int page`.
fn names_page(shape: &Shape) -> bool {
    let paging = |name: &str| subwords(name).iter().any(|w| PAGED.contains(&w.as_str()));
    paging(&shape.method) || shape.slots.iter().any(|s| s.1 != PAGE && paging(&s.0))
}

/// A call that gives a page: its name or slots speak of one ([`names_page`]), or its result is a page (`Page<…>`,
/// `PagedResult<…>`).
fn says_page(shape: &Shape) -> bool {
    let head = shape.ret.split('<').next().unwrap_or(&shape.ret);
    names_page(shape) || subwords(head).iter().any(|w| PAGED.contains(&w.as_str()) || w == "paged")
}

/// The command's words that are a method's own: not a verb (`lista` does not say `list` over `search`), not the receiver's
/// subject (`messaggi` names the service, not `findMessages` over `list`).
/// And the words the project says the method with (its javadoc, the tests that call it) count the same.
fn method_words_said(shape: &Shape, decls: &Decls, tokens: &[String]) -> usize {
    let subject = subject_of(&shape.receiver_type);
    let own = subwords(&shape.method)
        .iter()
        .filter(|m| !subject.iter().any(|s| words::same(s, m)))
        .filter(|m| tokens.iter().any(|t| words::verb(t).is_none() && names(t, m)))
        .count();
    let aliases = decls
        .aliases_of(&shape.receiver_type, &shape.method)
        .iter()
        .chain(&shape.aliases)
        .filter(|a| !subject.iter().any(|s| words::same(s, a)))
        .filter(|a| tokens.iter().any(|t| words::verb(t).is_none() && names(t, a)))
        .count();
    own + aliases.min(3)
}

/// The command's words on a shape's slots. A library constant takes the word that names one of the values the project
/// passes it; a builder takes the words on its setters; the page is the one in scope (a parameter, in a new method); the other
/// slots go through the binder, the shape's subject and method words skipped unless they name a slot. A constant comes back
/// qualified as the project writes it (`Snake.Direction.SOUTH`). `Err` unless every slot is filled.
#[allow(clippy::too_many_arguments)]
pub(super) fn fill_shape(shape: &Shape, decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, tokens: &[String], in_test: bool) -> Result<Binding, Part> {
    let mut words: Vec<String> = tokens.to_vec();
    let mut library: Vec<(usize, String)> = Vec::new();
    for (i, (_, ty)) in shape.slots.iter().enumerate() {
        let Some(owner) = ty.strip_prefix('§') else { continue };
        let plain = |k: &str| k.to_lowercase().replace('_', "");
        // the values the code passes it; in a test, the tests' too
        let values: Vec<&String> = shape.seen[i].iter().chain(shape.seen_tests[i].iter().filter(|_| in_test)).collect();
        let hit = values.iter().find_map(|k| {
            let p = plain(k);
            (0..words.len()).find_map(|j| {
                if words[j] == p {
                    Some((j, 1, k))
                } else if j + 1 < words.len() && format!("{}{}", words[j], words[j + 1]) == p {
                    Some((j, 2, k))
                } else {
                    None
                }
            })
        });
        let Some((j, n, k)) = hit else { return Err(silent(format!("nessuna costante di {owner} che il progetto passa qui è detta nel comando"))) };
        library.push((i, format!("{owner}.{k}")));
        words.drain(j..j + n);
        // and the words that named this slot (`key etag`): they were for it
        let name = subwords(&shape.slots[i].0);
        words.retain(|w| !name.iter().any(|p| names(w, p)));
    }
    // a variable the project passes (`.id(orderId)`): the variable at hand the words name, else one called like the field
    for (i, (slot_name, ty)) in shape.slots.iter().enumerate() {
        if ty != super::VAR {
            continue;
        }
        let field = slot_name.rsplit('.').next().unwrap_or(slot_name);
        let at_hand: Vec<&String> = ctx.vars.iter().chain(&ctx.fields).map(|(_, n)| n).collect();
        let by_word = words.iter().position(|w| at_hand.iter().any(|n| n.to_lowercase() == *w));
        let chosen = match by_word {
            Some(j) => {
                let w = words.remove(j);
                at_hand.into_iter().find(|n| n.to_lowercase() == w).cloned()
            }
            None => at_hand.into_iter().find(|n| n.eq_ignore_ascii_case(field) || n.to_lowercase().starts_with(&field.to_lowercase()) || n.to_lowercase().ends_with(&field.to_lowercase())).cloned(),
        };
        let Some(v) = chosen else { return Err(silent(format!("«{slot_name}» vuole una variabile: nominala (qui non ce n’è una che si chiami come il campo)"))) };
        library.push((i, v));
        // and the words that named this slot (`dove id`): they were for it
        let name = subwords(slot_name);
        words.retain(|w| !name.iter().any(|p| names(w, p)));
    }
    let builder = shape.slots.iter().position(|s| s.1.starts_with(BUILDER));
    let pages: Vec<usize> = (0..shape.slots.len()).filter(|i| shape.slots[*i].1 == PAGE).collect();
    let others: Vec<usize> = (0..shape.slots.len()).filter(|i| !shape.slots[*i].1.starts_with('§') && shape.slots[*i].1 != super::VAR && Some(*i) != builder && !pages.contains(i)).collect();
    let slot_words: HashSet<String> = others.iter().flat_map(|i| subwords(&shape.slots[*i].0)).collect();
    // the words of the method's name and the ones the project says it with: they say which call, not which value
    let method_words = subwords(&shape.method).into_iter().chain(decls.aliases_of(&shape.receiver_type, &shape.method).iter().cloned()).chain(shape.aliases.iter().cloned());
    // a word of the method that also starts a slot's name (`user` of `…_for_user` and `username`) may name that slot
    let slot_names: Vec<String> = others
        .iter()
        .map(|i| shape.slots[*i].0.to_lowercase())
        .chain(builder.into_iter().flat_map(|k| decls.builder_setters(&shape.slots[k].1[BUILDER.len()..]).unwrap_or_default().into_iter().map(|(n, _)| n.to_lowercase())))
        .collect();
    let starts_a_slot = |w: &str| w.chars().count() >= 4 && slot_names.iter().any(|n| n.starts_with(w));
    // and the thing that comes back (`comunicazione` for an `Optional<Comunicazione>`): it says what is asked for, it is no
    // value of a filter — a label of a constant saying it too would otherwise put a filter nobody asked for
    let returned: Vec<String> = returned_element(&shape.ret).filter(|e| decls.class(e).is_some_and(|c| !c.is_enum())).map(subject_of).unwrap_or_default();
    let skipped: HashSet<String> = subject_of(&shape.receiver_type).into_iter().chain(returned).chain(method_words.filter(|w| !slot_words.contains(w) && !starts_a_slot(w))).collect();
    let mut b = match builder {
        Some(k) => {
            if !others.is_empty() {
                return Err(silent(format!("{}.{} vuole anche altri argomenti oltre al filtro", shape.receiver_type, shape.method)));
            }
            let ty = &shape.slots[k].1[BUILDER.len()..];
            // an object of that type at hand — the one the words name, else the only one — before a builder the command
            // gives nothing to (`download doc` with a `DocRequest doc` in scope is `download(doc)`)
            let at_hand: Vec<&(String, String)> = ctx.vars.iter().chain(&ctx.fields).filter(|(t, _)| t == ty).collect();
            let named = at_hand.iter().find(|(_, n)| words.iter().any(|w| names(w, n) || subwords(n).iter().any(|p| p.chars().count() > 2 && names(w, p))));
            let pick = named.or(if at_hand.len() == 1 { at_hand.first() } else { None }).map(|(_, n)| n.clone());
            match (bind_builder(decls, ctx, habits, mode, ty, &words, &skipped), pick) {
                (Ok((arg, mut b)), _) if b.used > 0 => {
                    b.set = BTreeMap::from([(k, arg)]);
                    b
                }
                (_, Some(v)) => Binding {
                    set: BTreeMap::from([(k, v.clone())]),
                    asks: Vec::new(),
                    why: vec![reason(format!("{} preso da «{v}», che hai in mano: il comando non dice cosa metterci", shape.slots[k].0), 0.9)],
                    told: vec![format!("{} = {v}", shape.slots[k].0)],
                    values: Vec::new(),
                    params: Vec::new(),
                    used: 1,
                    related: 0,
                },
                (Ok((arg, mut b)), None) => {
                    b.set = BTreeMap::from([(k, arg)]);
                    b
                }
                (Err(e), None) => return Err(e),
            }
        }
        None => {
            let defs: Vec<(String, String)> = others.iter().map(|i| shape.slots[*i].clone()).collect();
            // a text slot of the project's that never took a constant takes the words as text
            let hints: Vec<String> = others
                .iter()
                .map(|i| if !shape.synthetic && shape.slots[*i].1 == "String" && shape.seen[*i].is_empty() { TEXT_ONLY.to_string() } else { shape.qualifiers[*i].clone() })
                .collect();
            let mut b = bind_slots(decls, ctx, habits, mode, &defs, &hints, &words, &skipped)?;
            // an object nobody said (`isExpired(Tender)`): the one of its type at hand, a variable or a field, when there is
            // only one — or the one of its name
            for (local, (name, ty)) in defs.iter().enumerate() {
                if b.set.contains_key(&local) || is_value_type(decls, ty) {
                    continue;
                }
                let at_hand: Vec<&(String, String)> = ctx.vars.iter().chain(&ctx.fields).filter(|(t, _)| t == ty).collect();
                let pick = at_hand.iter().find(|v| words::same(&v.1, name)).or(if at_hand.len() == 1 { at_hand.first() } else { None });
                if let Some(v) = pick {
                    b.set.insert(local, v.1.clone());
                    b.why.push(reason(format!("{name} preso da «{}», l’unico {ty} qui", v.1), 0.9));
                }
            }
            // a value of an enum nobody said (`count(stato, tipo)` and only the state said): the question, its constants as
            // the options — the ones the project passes there first
            // (a declared signature only: the project's own shapes come in the forms it writes, one of them may need fewer)
            for (local, (name, ty)) in defs.iter().enumerate().filter(|_| shape.synthetic) {
                if b.set.contains_key(&local) {
                    continue;
                }
                let Some(e) = decls.class(ty).filter(|c| c.is_enum() && !c.constants.is_empty()) else { continue };
                let owner = crate::expr::written_owner(e);
                let seen = &shape.seen[others[local]];
                let mut constants: Vec<&String> = e.constants.iter().filter(|k| seen.contains(k)).collect();
                constants.extend(e.constants.iter().filter(|k| !seen.contains(k)));
                let key = format!("value:{name}@{}.{}", shape.receiver_type, shape.method);
                let preselect = habits.choice(&key).and_then(|(l, _)| constants.iter().position(|k| **k == l)).unwrap_or(0);
                b.asks.push(Ask {
                    key,
                    question: format!("«{name}»: quale {}?", e.name),
                    options: constants.iter().map(|k| Opt { label: k.to_string(), detail: String::new(), fragment: format!("{owner}.{k}") }).collect(),
                    preselect,
                    remember: format!("Ricorda: qui «{name}» è {}", constants[preselect]),
                });
                b.set.insert(local, slot(b.asks.len() - 1));
                b.why.push(reason(format!("{name} non detto: lo chiedo"), 0.8));
            }
            if b.set.len() != defs.len() {
                return Err(silent(format!("{}.{} vuole {} argomenti", shape.receiver_type, shape.method, shape.arity)));
            }
            let mut set = BTreeMap::new();
            for (local, value) in std::mem::take(&mut b.set) {
                let i = others[local];
                // the project's qualification of the owner (`Snake.Direction` where the binder says `Direction`)
                let q = &shape.qualifiers[i];
                // and the same simple name of another package's type (`Transport` here, `Netty.Transport` found) is the project's
                let value = match value.rsplit_once('.') {
                    Some((owner, k)) if !q.is_empty() && q != owner && q.rsplit('.').next() == owner.rsplit('.').next() => format!("{q}.{k}"),
                    _ => value,
                };
                set.insert(i, value);
            }
            b.set = set;
            b
        }
    };
    for k in pages {
        let page = ctx.vars.iter().chain(&ctx.fields).find(|(t, _)| t == PAGE).map(|(_, n)| n.clone());
        let page = match (page, mode) {
            (Some(v), _) => v,
            (None, Mode::Method) => {
                b.params.push((PAGE.into(), "page".into()));
                "page".to_string()
            }
            // none at hand: the page type's own «everything» when it has one (`Pageable.unpaged()`), else nothing to pass
            (None, Mode::Expr) => match decls.class(PAGE).and_then(|c| c.methods.iter().find(|m| m.is_static && m.params.is_empty() && m.ret == PAGE && !m.name.starts_with('<'))) {
                Some(m) => format!("{PAGE}.{}()", m.name),
                None => return Err(silent("paginazione chiesta, e qui non c’è nessuna pagina")),
            },
        };
        b.set.insert(k, page);
    }
    for (i, v) in library {
        b.set.insert(i, v);
    }
    Ok(b)
}

/// A filled shape and its rank.
struct Found<'a> {
    shape: &'a Shape,
    b: Binding,
    /// The user's rules put it first for these words (`per messaggi usa MessageArchiveService`).
    preferred: bool,
    at_hand: bool,
    /// The fields the command names among the ones it fills: a shape whose fields are the ones said fits better.
    named: usize,
    method_said: usize,
    /// How the project writes it: how often, in how many files, how near (0 for a declared shape).
    project: f32,
    /// What the user did with this kind of answer before (positive: kept).
    kept: f32,
    calls: u32,
    name_fit: usize,
    /// The weighted score, with weights in use.
    score: f32,
}

/// What the ranking read: the candidates filled and ranked, the ones set aside, the most telling failure.
struct Ranked<'a> {
    found: Vec<Found<'a>>,
    rejected: Vec<(String, String)>,
    failure: Option<(bool, Part)>,
    /// A receiver the command names has a method for the verb.
    named: bool,
    paged: bool,
    /// Some shape got as far as being filled.
    any: bool,
}

impl Found<'_> {
    /// The features the ranking reads, in the order of [`FEATURES`].
    fn features(&self) -> Features {
        let b = |x: bool| if x { 1.0 } else { 0.0 };
        [
            b(self.preferred),
            b(self.at_hand),
            self.b.used as f32,
            self.b.related as f32,
            self.named as f32,
            self.method_said as f32,
            self.project,
            b(self.shape.synthetic),
            self.kept,
            (self.calls as f32).ln_1p(),
            self.name_fit as f32,
            self.shape.arity as f32,
        ]
    }

    /// The project's weight as one number, for Bennu's own order: how it writes it, a declared shape under every written
    /// one, what the user kept.
    fn weight(&self) -> f32 {
        self.project - if self.shape.synthetic { 1.0 } else { 0.0 } + self.kept
    }

    fn order(&self, o: &Found, tuning: &Tuning) -> Ordering {
        // weights set: the scores decide, closer than the margin is a tie
        if tuning.weights.is_some() {
            let margin = tuning.tie_margin.max(0.001);
            return if (o.score - self.score).abs() < margin { Ordering::Equal } else { o.score.total_cmp(&self.score) };
        }
        // two ways of writing the same call: how the project writes it decides first
        let same_call = self.shape.receiver_type == o.shape.receiver_type && self.shape.method == o.shape.method;
        let by_weight = || if (o.weight() - self.weight()).abs() < 0.01 { Ordering::Equal } else { o.weight().total_cmp(&self.weight()) };
        o.preferred
            .cmp(&self.preferred)
            .then(o.at_hand.cmp(&self.at_hand))
            .then(if same_call { by_weight() } else { Ordering::Equal })
            .then(o.b.used.cmp(&self.b.used))
            .then(o.b.related.cmp(&self.b.related))
            .then(o.named.cmp(&self.named))
            .then(o.method_said.cmp(&self.method_said))
            .then(by_weight())
            .then(o.calls.cmp(&self.calls))
            .then(o.name_fit.cmp(&self.name_fit))
            .then(self.shape.arity.cmp(&o.shape.arity))
    }
}

/// «Perché?»: the candidates of a command, best first, and the ones set aside.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Explanation {
    pub candidates: Vec<Candidate>,
    pub rejected: Vec<Rejected>,
    /// The weights in use, in the order of [`FEATURES`].
    pub weights: Vec<f32>,
    /// Whether they are the user's (or learned) rather than Bennu's order.
    pub custom: bool,
    /// How each word of the command was read (set by the caller, which has the whole sentence).
    pub reading: Vec<crate::outcome::Word>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Candidate {
    /// `Type.method`
    pub label: String,
    pub code: String,
    pub score: f32,
    /// Its share among the candidates, from how far ahead it is.
    pub confidence: f32,
    pub features: Vec<Feature>,
    /// The project writes it (not only declared).
    pub written: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Feature {
    pub name: String,
    pub value: f32,
    /// What it adds to the score, with the weights in use.
    pub contribution: f32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Rejected {
    pub label: String,
    pub why: String,
}

/// How many of the fields a binding fills the command names (`stato bozza` names `stato`).
fn fields_said(b: &Binding, tokens: &[String]) -> usize {
    b.told
        .iter()
        .filter_map(|t| t.split([' ', '=', '≠']).next())
        .map(|f| f.rsplit('.').next().unwrap_or(f))
        .filter(|f| {
            let parts = subwords(f);
            !parts.is_empty() && parts.iter().all(|p| tokens.iter().any(|t| names(t, p)))
        })
        .count()
}

/// The variable a receiver is reached through: the field or variable holding it, else the name it would get injected.
fn receiver(ctx: &Ctx, habits: &dyn Habits, ty: &str) -> (String, bool) {
    match ctx.fields.iter().chain(&ctx.vars).find(|(t, _)| t == ty) {
        Some((_, n)) => (n.clone(), true),
        None => (habits.name_for(ty).unwrap_or_else(|| lower_camel(ty)), false),
    }
}

/// The call written: the receiver and every slot's value.
fn write(shape: &Shape, b: &Binding, recv: &str) -> String {
    let mut code = shape.text.replace("⦃r⦄", recv);
    for i in (0..shape.slots.len()).rev() {
        code = code.replace(&format!("⦃{i}⦄"), b.set.get(&i).map_or("", String::as_str));
    }
    code
}

/// What a question between tied shapes is about.
enum Tie {
    Service,
    Method,
    Way,
}

impl Templates {
    /// The call a statement's words describe, as a step the statement and the method around it are written from.
    #[allow(clippy::too_many_arguments)]
    /// Every shape the command could mean, filled and ranked, and the ones set aside with why — what [`Templates::read`]
    /// answers from, and what «Perché?» shows.
    #[allow(clippy::too_many_arguments)]
    fn rank<'s>(&'s self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, action: Action, site: Site, tuning: &Tuning) -> Ranked<'s> {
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
        let label = |s: &Shape| format!("{}.{}", s.receiver_type, s.method);
        let mut cands: Vec<(usize, &Shape)> = Vec::new();
        for shape in ids.into_iter().map(|i| &self.shapes[i]) {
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
            let said = if receiver_said == 0 && method_named(&shape.method, tokens) { 1 } else { receiver_said };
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
        r.any = !cands.is_empty();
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
                Ok(b) => {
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
                    r.found.push(Found { shape, preferred, at_hand, named, method_said, project, kept, calls: here * 3 + all, name_fit, b, score: 0.0 });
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
        self.keep_by_number(&mut r, tokens, action);
        // no page asked for: a call whose name or result says a page (`ricercaPaginata`, a `PagedResult<…>`) steps aside for
        // one that gives everything — kept only when it is all there is
        if !r.paged && r.found.iter().any(|f| !says_page(f.shape)) {
            let (keep, off): (Vec<Found>, Vec<Found>) = r.found.drain(..).partition(|f| !says_page(f.shape));
            r.rejected.extend(off.iter().map(|f| (label(f.shape), "dà una pagina, e il comando non la chiede".to_string())));
            r.found = keep;
        }
        for f in r.found.iter_mut() {
            f.score = tuning.score(&f.features());
        }
        r.found.sort_by(|a, b| a.order(b, tuning).then(a.shape.text.cmp(&b.shape.text)));
        // two shapes that write the same code are one answer: the better ranked
        let mut codes: HashSet<String> = HashSet::new();
        r.found.retain(|f| codes.insert(fill(&write(f.shape, &f.b, &receiver(ctx, habits, &f.shape.receiver_type).0), &f.b.asks, &[])));
        r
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

    /// «Perché?»: every candidate with its score, its features and its confidence, best first, and the ones set aside
    /// with why.
    #[allow(clippy::too_many_arguments)]
    pub fn explain(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, action: Action, site: Site) -> Explanation {
        let tuning = crate::tuning::current();
        let r = self.rank(decls, ctx, tokens, habits, mode, action, site, &tuning);
        let weights = tuning.weights();
        let scores: Vec<f32> = r.found.iter().map(|f| f.score).collect();
        // a confidence from the scores: how far ahead of the others each one is
        let top = scores.iter().copied().fold(f32::MIN, f32::max);
        let exp: Vec<f32> = scores.iter().map(|s| ((s - top) / 2.0).exp()).collect();
        let sum: f32 = exp.iter().sum();
        let candidates = r
            .found
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let feats = f.features();
                Candidate {
                    label: format!("{}.{}", f.shape.receiver_type, f.shape.method),
                    code: fill(&write(f.shape, &f.b, &receiver(ctx, habits, &f.shape.receiver_type).0), &f.b.asks, &[]),
                    score: f.score,
                    confidence: if sum > 0.0 { exp[i] / sum } else { 0.0 },
                    features: FEATURES.iter().zip(feats.iter().zip(&weights)).map(|(n, (x, w))| Feature { name: n.to_string(), value: *x, contribution: x * w }).collect(),
                    written: !f.shape.synthetic,
                }
            })
            .collect();
        Explanation { candidates, rejected: {
            // one row per call and reason: overloads and shapes of one method set aside for the same reason are one
            let mut seen = HashSet::new();
            r.rejected.into_iter().filter(|r| seen.insert(r.clone())).map(|(label, why)| Rejected { label, why }).collect()
        }, weights: weights.to_vec(), custom: tuning.weights.is_some(), reading: Vec::new() }
    }

    /// The features of the candidate `label` (`Type.method`) and of the one ranked first, for a correction.
    #[allow(clippy::too_many_arguments)]
    pub fn correction(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, action: Action, site: Site, label: &str) -> Option<(Vec<f32>, Vec<f32>)> {
        let tuning = crate::tuning::current();
        let r = self.rank(decls, ctx, tokens, habits, mode, action, site, &tuning);
        let first = r.found.first()?;
        let chosen = r.found.iter().find(|f| format!("{}.{}", f.shape.receiver_type, f.shape.method) == label)?;
        Some((chosen.features().to_vec(), first.features().to_vec()))
    }

    /// The step of the best shape, or of a question between the tied ones.
    #[allow(clippy::too_many_arguments)]
    fn step(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, action: Action, mut found: Vec<Found>, tied: Vec<usize>, many_receivers: bool) -> Part {
        let _ = decls;
        let mut why = Vec::new();
        let mut ask: Option<Ask> = None;
        let mut chosen = 0usize;
        if tied.len() > 1 {
            let mut kinds: Vec<&str> = Vec::new();
            let mut methods: Vec<&str> = Vec::new();
            for i in &tied {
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
            for i in &tied {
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
                    chosen = options[i].0;
                    why.push(reason(format!("{} scelto come hai chiesto di ricordare", options[i].1), 0.95));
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
                    chosen = options[preselect].0;
                    why.push(reason(said, if matches!(tie, Tie::Way) { 0.85 } else { 0.9 }));
                    ask = Some(Ask { key, question: question.into(), remember: format!("Ricorda: qui si usa {}", options[preselect].1), options: opts, preselect });
                }
            }
        }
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
        let ctx = Ctx { class: scope.class.clone(), fields: scope.fields.clone(), vars: scope.vars.clone(), var_words: scope.var_words.clone() };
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

    /// Why the command does not come back as the call it describes — a cause in a few words, for measuring. `receiver_type` and
    /// `method` are the call's; its own shape is the one of that receiver and method written in `file` with `values` slots.
    #[allow(clippy::too_many_arguments)]
    pub fn diagnose(&self, decls: &Decls, scope: &Scope, tokens: &[String], habits: &dyn Habits, receiver_type: &str, method: &str, values: usize, file: &str) -> &'static str {
        let own: Vec<&Shape> = self.shapes.iter().filter(|s| s.receiver_type == receiver_type && s.method == method && s.files.contains_key(file) && s.slots.len() == values).collect();
        let Some(shape) = own.iter().find(|s| s.files.len() > 1).or(own.first()) else {
            let same_call = self.shapes.iter().filter(|s| s.receiver_type == receiver_type && s.method == method).collect::<Vec<_>>();
            return if same_call.is_empty() {
                "its call is no template (no shape of that receiver and method)"
            } else if same_call.iter().any(|s| s.files.contains_key(file)) {
                "its call is no template (a shape with other slots)"
            } else {
                "its call is no template (shapes of it only elsewhere)"
            };
        };
        if shape.files.len() == 1 {
            return "written only in this file";
        }
        let subject = subject_of(&shape.receiver_type);
        if !subject.iter().any(|s| tokens.iter().any(|t| names(t, s))) {
            return "the receiver is not said";
        }
        let verb = tokens.iter().find_map(|w| words::verb(w));
        match (verb, action_of(&shape.method)) {
            (Some(v), Some(a)) if v != a => return "the verb says another action",
            (None, Some(a)) if a != Action::Find => return "no verb, and the method is not a search",
            (_, None) if method_words_said(shape, decls, tokens) == 0 => return "the method has no verb and its words are not said",
            _ => {}
        }
        let ctx = Ctx { class: scope.class.clone(), fields: scope.fields.clone(), vars: scope.vars.clone(), var_words: scope.var_words.clone() };
        let why = match fill_shape(shape, decls, &ctx, habits, Mode::Expr, tokens, is_test_path_of(file)) {
            Ok(_) => return "another shape answered first",
            Err(Part::Silent(s, _)) => s.why,
            Err(Part::Code(_)) => String::new(),
        };
        match why.as_str() {
            w if w.contains("che il progetto passa qui") => "a library constant not said as the project writes it",
            w if w.starts_with("non capito") => "a word fits no slot of its shape",
            w if w.contains("non è un valore") => "a value is not of its slot's type",
            w if w.contains("non ha un valore") => "a slot named without a value",
            w if w.contains("due valori") => "two values for one slot",
            w if w.contains("esclud") || w.contains("negazione") => "a negation",
            w if w.contains("pagin") => "a paging word",
            w if w.contains("nomina il campo") || w.contains("più parametri") => "a value for several slots",
            w if w.contains("argomenti") => "the arguments do not add up",
            "" => "the binder wrote a call, not values",
            _ => "the words do not fit (other)",
        }
    }
}

/// The command's word that names what the shape gives back (`messaggi` for a `List<Message>`): the number is the thing's,
/// not the service's — a service is often named in the plural whatever its methods return.
fn subject_word(shape: &Shape, tokens: &[String]) -> Option<String> {
    let subject = subject_of(returned_element(&shape.ret)?);
    tokens.iter().find(|t| subject.iter().any(|s| names(t, s))).cloned()
}

/// The type a call gives back, inside its wrapper (`Comunicazione` of `Optional<Comunicazione>`, `PagedResult<Pratica>`, an
/// array): `None` for a primitive or a lower-case name.
fn returned_element(ret: &str) -> Option<&str> {
    let element = ret.rsplit('<').next().unwrap_or(ret).trim_end_matches(['>', ']', '[']).trim();
    element.starts_with(|c: char| c.is_ascii_uppercase()).then_some(element)
}

/// Whether the receiver is said in the plural.
fn subject_number(shape: &Shape, tokens: &[String]) -> Option<bool> {
    subject_word(shape, tokens).and_then(|w| words::number(&w))
}

/// Whether a return type is several things (`List<…>`, a page, an array), one (`Optional<…>`, an entity), or neither
/// (a count, a flag, nothing).
pub fn returns_many(ret: &str) -> Option<bool> {
    let head = ret.split('<').next().unwrap_or(ret).trim();
    const MANY: &[&str] = &["List", "Set", "Collection", "Page", "Slice", "Stream", "Iterable", "Flux", "Iterator", "SortedSet", "Queue", "Deque"];
    if ret.ends_with("[]") || MANY.contains(&head) {
        return Some(true);
    }
    // a project's own wrapper of several (`PagedResult<T>`, `PageDto<T>`, `ResultList<T>`, `ListaRisultati<T>`): generic, and
    // its name says a page or a list
    const MANY_WORDS: &[&str] = &["page", "paged", "pages", "pagina", "paginata", "paginato", "paginati", "list", "lista", "elenco", "slice", "collection", "results", "risultati", "items", "rows"];
    if ret.contains('<') && subwords(head).iter().any(|w| MANY_WORDS.contains(&w.as_str())) {
        return Some(true);
    }
    if head == "Optional" || head == "Mono" {
        return Some(false);
    }
    let scalar = matches!(head, "" | "void" | "Void" | "boolean" | "Boolean" | "int" | "Integer" | "long" | "Long" | "String" | "double" | "Double" | "BigDecimal" | "Map");
    (!scalar && head.starts_with(|c: char| c.is_ascii_uppercase())).then_some(false)
}

/// Whether a slot's type is a value a command says (text, a number, a flag, an enum's constant, a date) rather than an
/// object at hand.
fn is_value_type(decls: &Decls, ty: &str) -> bool {
    matches!(ty, "String" | "int" | "Integer" | "long" | "Long" | "boolean" | "Boolean" | "double" | "Double" | "float" | "Float" | "short" | "Short" | "BigDecimal" | "LocalDate" | "LocalDateTime" | "Date" | "Instant")
        || ty.starts_with('§')
        || ty.starts_with(BUILDER)
        || ty == PAGE
        || decls.class(ty).is_some_and(|c| c.is_enum())
}

/// Whether the command says a method's whole name: typed as it is (`isTenderExpired`, `is_tender_expired`), or every word
/// of it (`is tender expired`) — a name of two words at least, or of one long word typed exactly.
fn method_named(method: &str, tokens: &[String]) -> bool {
    let mut parts = subwords(method);
    // `is_ordine_scaduto` is said `ordine scaduto` too: the question word is the call's form, not its content
    if parts.len() > 2 && matches!(parts[0].as_str(), "is" | "has" | "can") && !tokens.iter().any(|t| *t == parts[0]) {
        parts.remove(0);
    }
    match parts.as_slice() {
        [one] => one.chars().count() >= 5 && tokens.iter().any(|t| t == one),
        _ => parts.iter().all(|p| tokens.iter().any(|t| names(t, p))),
    }
}

/// Whether a shape writes one of its values through a call that says «not» (`not_value(⦃0⦄)`, `Filters.ne(⦃1⦄)`).
fn wraps_with_not(text: &str) -> bool {
    text.match_indices("(⦃").any(|(at, _)| {
        let name: String = text[..at].chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().chars().rev().collect();
        subwords(&name).iter().any(|w| matches!(w.as_str(), "not" | "ne" | "neq" | "exclude" | "excluding"))
    })
}

/// Whether a method's name says something beyond a verb and its service's subject (`is_ordine_scaduto` says «scaduto»;
/// `lista_comunicazioni` on a `ComunicazioniService` says nothing more): only then does naming it in full single it out.
fn says_more_than_its_service(shape: &Shape) -> bool {
    let subject = subject_of(&shape.receiver_type);
    subwords(&shape.method)
        .iter()
        .any(|w| w.chars().count() > 2 && !matches!(w.as_str(), "is" | "has" | "can" | "by" | "for" | "all") && words::verb(w).is_none() && action_of(w).is_none() && !subject.iter().any(|s| names(w, s)))
}
