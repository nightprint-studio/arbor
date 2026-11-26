//! One statement: a verb, what it acts on, and values — turned into a call on a service at hand.
//!
//! A method is a candidate when its name does what the verb says and its arguments can be written from the command: a filter
//! with a builder (`list(MessageFilter)`: every setter is a slot) or plain parameters (`findByStatus(MessageStatus)`: every
//! parameter is a slot). The command's words are bound to the slots of every candidate; the ones that bind are ranked, and what
//! is still a tie becomes a question instead of a guess.

#![allow(clippy::result_large_err)] // a refusal is the `Err` of binding: built once per command, its size costs nothing

use std::collections::{BTreeMap, HashSet};

use crate::catalog::render;
use crate::decl::{Class, Decls};
use crate::grammar::Action;
use crate::habits::Habits;
use crate::outcome::{reason, slot, Ask, Opt, Reason, Silent};
use crate::words::{self, camel_of_constant, capital, names, same, subwords, NEGATIONS, PAGED};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// An expression where the caret is: a field without a value takes a variable in scope.
    Expr,
    /// The body of a new method: a field without a value becomes a parameter.
    Method,
}

/// What is around the command.
#[derive(Debug, Clone, Default)]
pub struct Ctx {
    pub class: String,
    pub fields: Vec<(String, String)>,
    pub vars: Vec<(String, String)>,
    /// A local's other words: those of the call that fills it (see `Scope::var_words`).
    pub var_words: Vec<(String, Vec<String>)>,
}

/// What one statement computes, with what the next statement or the method around it needs to know.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    /// The call, with `⟦n⟧` for this step's own questions.
    pub expr: String,
    pub asks: Vec<Ask>,
    /// The type it returns as written (`List<Message>`, `long`, `void`).
    pub ret: String,
    pub action: Option<Action>,
    /// The subject, for names: `Message`.
    pub entity: String,
    /// The values fixed by the command, for names: `Draft`, `NotDraft`, `Active`.
    pub values: Vec<String>,
    /// Fields named without a value, in a method: its parameters, `(type, name)`.
    pub params: Vec<(String, String)>,
    /// A service the class does not hold: `(type, name)` of the field to add.
    pub inject: Option<(String, String)>,
    pub why: Vec<Reason>,
    pub understood: Vec<String>,
    pub danger: bool,
    /// Whole statements (a loop, a guard, an object built field by field): written as they are, never assigned.
    pub block: bool,
    /// The name of the variable that holds it, when the construct knows better than the verb (`messagesBySender`).
    pub name: Option<String>,
    /// A member the class needs for it (a helper), written once.
    pub extra_member: Option<String>,
    /// What kind of answer it is, for learning: the call (`MessageService.list`) or the construct (`stream.filter`).
    pub key: String,
    /// Imports it needs that its names alone do not find: a library class the project's own code imports (`Assert`).
    pub imports: Vec<String>,
}

// a `Part` lives for one command and is matched at once: boxing the step would cost an allocation for nothing
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum Part {
    Code(Step),
    /// Why nothing was written, and the word that stopped it when one did (the word a correction is tried on).
    Silent(Silent, Option<usize>),
}

pub(crate) fn silent(why: impl Into<String>) -> Part {
    Part::Silent(Silent::plain(why), None)
}

/// A value word (or two adjacent words, `a 11`) read as a constant: how many words, and the `(owner, constant, value type,
/// named in full)` it can be. A constant named in full comes first; then, for one word, the constants whose name ends with it
/// (`bozza` for `STATO_BOZZA`) — the caller keeps those only when no constant named in full fits.
pub fn constants_for<'a>(decls: &'a Decls, words: &[String], at: usize) -> (usize, Vec<(&'a Class, String, String, bool)>) {
    for len in [2usize, 1] {
        if at + len > words.len() {
            continue;
        }
        let joined: String = words[at..at + len].concat();
        let first = &words[at];
        let full = |k: &str| {
            let plain = k.to_lowercase().replace('_', "");
            plain == joined || (len == 1 && (words::meanings(first).iter().any(|m| m.replace(' ', "") == plain) || plain.len() > 4 && same(&plain, first)))
        };
        // the candidates by key (the word, its meanings, its singular and stem), then the exact rule on each
        let ix = decls.constants();
        let mut keys: Vec<String> = vec![joined.clone()];
        if len == 1 {
            keys.extend(words::meanings(first).iter().map(|m| m.replace(' ', "")));
            keys.push(words::singular(first));
            keys.push(words::stem_it(first).to_string());
        }
        let mut ids: Vec<usize> = keys.iter().filter_map(|k| ix.by_key.get(k)).flatten().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let mut hits: Vec<(&Class, String, String, bool)> = ids
            .into_iter()
            .map(|i| &ix.entries[i])
            .filter(|(_, k, _)| full(k))
            .filter_map(|(o, k, t)| decls.class(o).map(|c| (c, k.clone(), t.clone(), true)))
            .collect();
        // the value an enum constant carries (`AMMINISTRATIVA("XXX")` for `xxx`): named in full as much as its name
        for i in ix.by_value.get(&crate::decl::value_key(&joined)).into_iter().flatten() {
            let (o, k, t) = &ix.entries[*i];
            if let Some(c) = decls.class(o).filter(|c| !hits.iter().any(|h| h.0.name == c.name && h.1 == *k)) {
                hits.push((c, k.clone(), t.clone(), true));
            }
        }
        if len == 1 || hits.is_empty() {
            hits.extend(tail_constants(decls, words, at, len));
        }
        if !hits.is_empty() {
            return (len, hits);
        }
    }
    (0, Vec::new())
}

/// The constants whose name ends with the word: `STATO_BOZZA`, `TIPO_FS11`.
fn tail_constants<'a>(decls: &'a Decls, words: &[String], at: usize, len: usize) -> Vec<(&'a Class, String, String, bool)> {
    let Some(first) = words.get(at).filter(|w| len == 1 && w.chars().count() > 2 && !words::is_filler(w)) else { return Vec::new() };
    let ix = decls.constants();
    let mut keys = words::meanings(first);
    keys.push(words::stem_it(first).to_string());
    let mut ids: Vec<usize> = keys.iter().filter_map(|m| ix.by_tail.get(m)).flatten().copied().collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().map(|i| &ix.entries[i]).filter_map(|(o, k, t)| decls.class(o).map(|c| (c, k.clone(), t.clone(), false))).collect()
}

/// How an owner is written to reach its constant: `Outer.Inner` for a nested type.
pub(crate) fn written_owner(c: &Class) -> String {
    match &c.outer {
        Some(o) => format!("{o}.{}", c.name),
        None => c.name.clone(),
    }
}

/// The date types a date said in words can be written for.
fn is_date(ty: &str) -> bool {
    matches!(ty, "LocalDate" | "LocalDateTime" | "ZonedDateTime" | "OffsetDateTime")
}

/// The words of a field's name that say a range starts there.
const RANGE_START: &[&str] = &["from", "after", "since", "start", "begin", "min", "dal", "da", "inizio", "dopo"];
/// The words that open a span back from today.
const LAST: &[&str] = &["ultimi", "ultime", "ultimo", "ultima", "last", "past"];

/// A date at `at`: `oggi`, `ieri`, `ultimi 7 giorni`, `ultima settimana` — how many words, the catalog's entry, the number.
fn date_said(words: &[String], at: usize) -> Option<(usize, &'static crate::catalog::Entry, String)> {
    let catalog = crate::catalog::Catalog::bennu();
    let one = catalog.for_word("date", &words[at]).filter(|e| e.id == "date.today" || e.id == "date.yesterday");
    if let Some(e) = one {
        return Some((1, e, String::new()));
    }
    if !LAST.contains(&words[at].as_str()) {
        return None;
    }
    let (n, unit_at) = match words.get(at + 1).and_then(|w| w.parse::<u32>().ok()) {
        Some(n) => (n.to_string(), at + 2),
        None => ("1".to_string(), at + 1),
    };
    let unit = catalog.for_word("date", words.get(unit_at)?).filter(|e| e.id != "date.today" && e.id != "date.yesterday")?;
    Some((unit_at + 1 - at, unit, n))
}

fn is_bool(ty: &str) -> bool {
    ty == "boolean" || ty == "Boolean"
}

/// A setter that excludes rather than selects: `statusNot`, `notStatus`, `excludeStatus`, `statusNotIn`.
pub fn negating(setter: &str) -> bool {
    let s = setter.to_lowercase();
    s.starts_with("not") || s.starts_with("exclud") || s.ends_with("not") || s.ends_with("notin")
}

fn collection_of(t: &str, el: &str) -> Option<&'static str> {
    ["List", "Set", "Collection", "Iterable"].into_iter().find(|c| t == format!("{c}<{el}>")).map(|c| if c == "Set" { "Set" } else { "List" })
}

/// A slot a command word fills: a setter of a builder, or a parameter.
#[derive(Debug, Clone)]
struct SlotDef {
    name: String,
    ty: String,
    /// The slot this one sits inside: a setter of the builder of that slot's type (`customer(CustomerRef.builder().city(…))`).
    parent: Option<usize>,
    /// The words the project says this field with beside its name (its javadoc, its column).
    aliases: Vec<String>,
    /// The factory a value goes through to fit (`PredicateFilters.exact_value` for a `PredicateFilter<OrderState>` setter,
    /// whose slot then takes an `OrderState`).
    wrap: Option<String>,
    /// The factory that makes the wrapper exclude a value (`NotFilter.not_value`), for `non in bozza`.
    wrap_not: Option<String>,
    /// The factory that makes it match a part of a text (`LikeFilter.like_value`), for `codice like A1`.
    wrap_like: Option<String>,
}

impl SlotDef {
    /// `city`, or `customer.city` inside another slot: how the reasons name it.
    fn label(&self, slots: &[SlotDef]) -> String {
        match self.parent {
            Some(p) => format!("{}.{}", slots[p].name, self.name),
            None => self.name.clone(),
        }
    }
}

/// How many command words starting at `at` name `slot`: its whole name in one word (`stato` → `status`), or each word of a
/// name of several (`data creazione` → `dataCreazione`, `partial name` → `partialName`). `0` when they do not.
/// [`naming`] on a slot, its aliases included: one of them said names it.
fn named_by(words: &[String], at: usize, slot: &SlotDef) -> usize {
    let by_name = naming(words, at, &slot.name);
    if by_name == 0 && slot.aliases.iter().any(|a| names(&words[at], a)) {
        1
    } else {
        by_name
    }
}

fn naming(words: &[String], at: usize, slot: &str) -> usize {
    let parts = subwords(slot);
    if parts.len() > 1 && at + parts.len() <= words.len() && parts.iter().zip(&words[at..]).all(|(p, w)| names(w, p)) {
        return parts.len();
    }
    // Italian puts the head first: `data creazione` for `creationDate`
    if parts.len() == 2 && at + 2 <= words.len() && names(&words[at], &parts[1]) && names(&words[at + 1], &parts[0]) {
        return 2;
    }
    if names(&words[at], slot) {
        return 1;
    }
    // a name written as one word (`username`) is named by its head (`user`, `utente`): the word or what it means starts it
    let lower = slot.to_lowercase();
    let w = &words[at];
    usize::from(parts.len() == 1 && lower.chars().count() >= 6 && words::meanings(w).iter().any(|m| m.chars().count() >= 4 && lower.starts_with(m.as_str()) && lower.len() > m.len()))
}

/// Of several slots a word fits, the ones it most likely means: inside the object just named, else on the first level,
/// else all of them.
fn preferred(slots: &[SlotDef], cands: Vec<usize>, inside: Option<usize>) -> Vec<usize> {
    if let Some(p) = inside {
        let within: Vec<usize> = cands.iter().copied().filter(|k| slots[*k].parent == Some(p)).collect();
        if !within.is_empty() {
            return within;
        }
    }
    let top: Vec<usize> = cands.iter().copied().filter(|k| slots[*k].parent.is_none()).collect();
    if top.is_empty() { cands } else { top }
}

/// The words bound to one candidate's slots.
#[derive(Debug, Default)]
struct Bound {
    /// slot index → argument (may hold `⟦n⟧`)
    set: BTreeMap<usize, String>,
    asks: Vec<Ask>,
    why: Vec<Reason>,
    values: Vec<String>,
    params: Vec<(String, String)>,
    told: Vec<String>,
    /// value words used
    used: usize,
    /// values put in a field their constant's name or class names (`STATO_BOZZA` in `stato`): how surely this is the call
    related: usize,
}

struct Binder<'a> {
    decls: &'a Decls,
    ctx: &'a Ctx,
    habits: &'a dyn Habits,
    mode: Mode,
    /// The builder's type, for the keys of remembered answers; empty for plain parameters.
    owner: &'a str,
    builder: bool,
    /// Per slot, the owner the project writes its constants with (`Frame` for `Frame.ITEM_OBJECT`): of several constants of
    /// that name, the one of this owner. Empty when nothing is known; [`TEXT_ONLY`] for a text slot the project never passes
    /// a constant.
    hints: &'a [String],
    /// A negated value is kept as the value marked [`NOT`] (a condition), instead of needing a setter that excludes.
    negatable: bool,
}

/// The fields a word names only roughly.
enum Rough {
    None,
    One(usize),
    /// Several, by name: the chips to choose from.
    Many(Vec<String>),
}

impl Binder<'_> {
    /// The field the word at `at` names roughly ([`words::names_roughly`]): a synonym, a start, one letter off. Never a word
    /// that is a value (a constant, a flag's adjective), never while a text is being read, never a field already filled.
    fn roughly_named(&self, slots: &[SlotDef], words: &[String], at: usize, inside: Option<usize>, b: &Bound) -> Rough {
        let w = &words[at];
        if w.chars().count() < 2 || w.chars().any(|c| c.is_ascii_digit()) || constants_for(self.decls, words, at).0 > 0 {
            return Rough::None;
        }
        if slots.iter().any(|s| is_bool(&s.ty) && names(w, &s.name)) {
            return Rough::None;
        }
        let cands: Vec<usize> = (0..slots.len())
            .filter(|k| !negating(&slots[*k].name) && !b.set.contains_key(k))
            .filter(|k| subwords(&slots[*k].name).iter().chain(&slots[*k].aliases).any(|p| words::names_roughly(w, p)))
            .collect();
        let cands = preferred(slots, cands, inside);
        match cands.as_slice() {
            [] => Rough::None,
            [one] => Rough::One(*one),
            many => Rough::Many(many.iter().map(|k| slots[*k].name.clone()).collect()),
        }
    }


    /// A field the command names without a value: a parameter in a method; in an expression the variable of its type — the
    /// one named like the field, else the only one, else a question.
    fn fill_missing(&self, s: &SlotDef, b: &mut Bound) -> Result<String, Part> {
        if self.mode == Mode::Method {
            b.params.push((s.ty.clone(), s.name.clone()));
            b.told.push(format!("{} = parametro", s.name));
            return Ok(s.name.clone());
        }
        let vars: Vec<&(String, String)> = self.ctx.vars.iter().chain(&self.ctx.fields).filter(|(t, _)| *t == s.ty).collect();
        if let Some(v) = vars.iter().find(|v| same(&v.1, &s.name)) {
            b.why.push(reason(format!("{} preso dalla variabile «{}», che ha il suo nome", s.name, v.1), 0.95));
            b.told.push(format!("{} = {}", s.name, v.1));
            return Ok(v.1.clone());
        }
        match vars.as_slice() {
            [one] => {
                b.why.push(reason(format!("{} preso dalla variabile «{}»", s.name, one.1), 0.9));
                b.told.push(format!("{} = {}", s.name, one.1));
                Ok(one.1.clone())
            }
            [] => Err(silent(format!("«{}» non ha un valore, e qui non c’è nessun {}", s.name, s.ty))),
            many => {
                let key = format!("var:{}:{}@{}", s.name, s.ty, self.ctx.class);
                let names: Vec<&str> = many.iter().map(|v| v.1.as_str()).collect();
                if let Some(arg) = self.remembered(&key, &names, b, &format!("{} preso dalla variabile", s.name)) {
                    return Ok(arg);
                }
                let preselect = self.habits.choice(&key).and_then(|(l, _)| names.iter().position(|n| *n == l)).unwrap_or(0);
                b.asks.push(Ask {
                    key,
                    question: format!("«{}»: quale {}?", s.name, s.ty),
                    options: many.iter().map(|v| Opt { label: v.1.clone(), detail: if self.ctx.fields.contains(v) { "campo".into() } else { "variabile".into() }, fragment: v.1.clone() }).collect(),
                    preselect,
                    remember: format!("Ricorda: qui «{}» è «{}»", s.name, names[preselect]),
                });
                b.why.push(reason(format!("{} presa dalla variabile scelta", s.name), 0.9));
                b.told.push(format!("{} = ?", s.name));
                Ok(slot(b.asks.len() - 1))
            }
        }
    }

    /// An answer remembered with «Ricorda»: applied without asking.
    fn remembered(&self, key: &str, labels: &[&str], b: &mut Bound, said: &str) -> Option<String> {
        let (label, sticky) = self.habits.choice(key)?;
        if !sticky || !labels.contains(&label.as_str()) {
            return None;
        }
        b.why.push(reason(format!("{said} «{label}», come hai chiesto di ricordare"), 0.95));
        Some(label)
    }

    /// `field ≠ value`, written with what the filter offers. A setter that excludes (`statusNot(DRAFT)`, or one taking several:
    /// `statusNotIn(List.of(DRAFT))`); else one that selects several of the enum (`statusIn`), given every other value. Neither:
    /// silent, with the values to name instead — loading everything to filter it in memory is left to the user.
    fn exclusion(&self, slots: &[SlotDef], k: usize, value: &str) -> Result<(usize, String, Option<Reason>), Part> {
        if self.negatable {
            return Ok((k, format!("{NOT}{value}"), None));
        }
        let (field, ty) = (&slots[k].name, &slots[k].ty);
        let f = field.to_lowercase();
        let parent = slots[k].parent;
        let owns = |s: &str| s.to_lowercase().contains(&f);
        let slots: Vec<&SlotDef> = slots.iter().collect();
        let same = |s: &&SlotDef| s.parent == parent;
        if let Some(n) = slots.iter().position(|s| same(s) && negating(&s.name) && owns(&s.name) && s.ty == *ty) {
            return Ok((n, value.to_string(), None));
        }
        if let Some((n, c)) = slots.iter().enumerate().find_map(|(n, s)| collection_of(&s.ty, ty).filter(|_| same(s) && negating(&s.name) && owns(&s.name)).map(|c| (n, c))) {
            return Ok((n, render("value.collection", &[("collection", c), ("values", value)]), None));
        }
        let constant = value.rsplit('.').next().unwrap_or(value);
        let others: Vec<&String> = self.decls.class(ty).map(|c| c.constants.iter().filter(|x| *x != constant).collect()).unwrap_or_default();
        if let Some((n, c)) = slots.iter().enumerate().find_map(|(n, s)| collection_of(&s.ty, ty).filter(|_| same(s) && !negating(&s.name) && owns(&s.name)).map(|c| (n, c))) {
            let list = others.iter().map(|o| format!("{ty}.{o}")).collect::<Vec<_>>().join(", ");
            let all = render("value.collection", &[("collection", c), ("values", &list)]);
            let why = reason(format!("«non {}» scritto come tutti gli altri {ty}: un valore aggiunto dopo a {ty} resta fuori", constant.to_lowercase()), 0.85);
            return Ok((n, all, Some(why)));
        }
        // a wrapper that has a factory for «not» (`not_value(OrderState.BOZZA)`): that, already wrapped
        if let Some(f) = &slots[k].wrap_not {
            let why = reason(format!("«non {}» scritto con {f}", constant.to_lowercase()), 0.9);
            return Ok((k, format!("{WRAPPED}{f}({value})"), Some(why)));
        }
        let names = others.iter().map(|o| o.to_lowercase()).collect::<Vec<_>>();
        let filter = if self.owner.is_empty() { "il metodo".to_string() } else { self.owner.to_string() };
        Err(Part::Silent(
            Silent::with_chips(format!("{filter} non sa escludere un {ty}: nessun setter che escluda, nessuno che ne accetti più d’uno"), "Nomina i valori che vuoi:", names, ""),
            None,
        ))
    }

    /// Binds the command's words to `slots`. `subject` words name the service and are skipped.
    fn bind(&self, slots: &[SlotDef], words: &[String], subject: &HashSet<String>) -> Result<Bound, Part> {
        let mut b = Bound::default();
        let mut pending: Option<usize> = None;
        let mut pending_not = false;
        // the object a word named (`cliente` for a `customer` slot that has its own builder): the next words look inside it first
        let mut inside: Option<usize> = None;
        // a negation applies to the word after it, fillers skipped
        let mut negated: HashSet<usize> = HashSet::new();
        for at in (0..words.len()).filter(|&i| NEGATIONS.contains(&words[i].as_str())) {
            match (at + 1..words.len()).find(|&j| !words::is_filler(&words[j])) {
                Some(j) => {
                    negated.insert(j);
                }
                None => return Err(silent(format!("«{}» non esclude niente: manca il valore dopo", words[at]))),
            }
        }
        let mut excluded = 0usize;
        let skip = |w: &str| words::is_verb(w) || words::is_filler(w) || NEGATIONS.contains(&w);
        let mut i = 0;
        while i < words.len() {
            let w = &words[i];
            // a date said in words (`ultimi 7 giorni`, `oggi`) goes to the date field it fits: the one just named, else the one
            // that says where a range starts (`createdFrom`), else the only one
            if let Some((len, entry, n)) = date_said(words, i) {
                let dates: Vec<usize> = (0..slots.len()).filter(|k| is_date(&slots[*k].ty) && !b.set.contains_key(k)).collect();
                let k = pending
                    .filter(|k| is_date(&slots[*k].ty))
                    .or_else(|| dates.iter().copied().find(|k| subwords(&slots[*k].name).iter().any(|p| RANGE_START.contains(&p.as_str()))))
                    .or_else(|| (dates.len() == 1).then(|| dates[0]));
                if let Some(k) = k {
                    if pending == Some(k) {
                        pending = None;
                    }
                    let value = entry.render(&[("type", &slots[k].ty), ("n", &n)]);
                    b.told.push(format!("{} = {}", slots[k].label(slots), words[i..i + len].join(" ")));
                    b.why.push(reason(format!("«{}» è una data per {}", words[i..i + len].join(" "), slots[k].name), 0.9));
                    b.set.insert(k, if self.negatable { format!("{AFTER}{value}") } else { value });
                    b.used += 1;
                    i += len;
                    continue;
                }
            }
            let starts_value = constants_for(self.decls, words, i).0 == 2;
            // a paging word is the request for a page, unless it names a slot (`int page`)
            let paging = PAGED.contains(&w.as_str()) && !slots.iter().any(|x| named_by(words, i, x) > 0);
            // a subject word that starts a field's name (`header name` on `HttpHeaders`) names the field
            let starts_name = slots.iter().any(|x| named_by(words, i, x) > 1);
            if !starts_value && (skip(w) || paging || (!starts_name && subject.iter().any(|s| names(w, s)))) {
                i += 1;
                continue;
            }
            // a field word: what follows is its value
            let lens: Vec<usize> = slots.iter().map(|x| if negating(&x.name) { 0 } else { named_by(words, i, x) }).collect();
            // the longest name said wins (`data creazione` over a slot called `data`)
            let mut longest = lens.iter().copied().max().unwrap_or(0);
            let mut named: Vec<usize> = (0..slots.len()).filter(|&k| longest > 0 && lens[k] == longest).collect();
            // no field named exactly: one named roughly (`tipo` for `tipologia`), when the word is no value and only one fits
            if named.is_empty() && !pending.is_some_and(|k| slots[k].ty == "String") {
                match self.roughly_named(slots, words, i, inside, &b) {
                    Rough::One(k) => {
                        b.why.push(reason(format!("«{w}» letto come il campo {}", slots[k].label(slots)), 0.85));
                        named = vec![k];
                        longest = 1;
                    }
                    Rough::Many(names) => {
                        return Err(Part::Silent(Silent::with_chips(format!("«{w}» può essere più campi: nominane uno"), "Quale campo?", names, w.clone()), None));
                    }
                    Rough::None => {}
                }
            }
            if let Some(&k) = preferred(slots, named, inside).first() {
                let consumed = longest;
                // a field named again (`direction snake direction south`, `message test message`): the same field
                if b.set.contains_key(&k) && !slots.iter().any(|x| x.parent == Some(k)) {
                    i += consumed;
                    continue;
                }
                if let Some(p) = pending.take().filter(|p| *p != k) {
                    let v = self.fill_missing(&slots[p], &mut b)?;
                    b.set.insert(p, v);
                }
                // an object with fields of its own: not a value to wait for, a place to look in
                if slots.iter().any(|x| x.parent == Some(k)) {
                    inside = Some(k);
                    i += consumed;
                    continue;
                }
                if is_bool(&slots[k].ty) {
                    let not = negated.contains(&i);
                    excluded += usize::from(not);
                    b.values.push(format!("{}{}", if not { "Not" } else { "" }, capital(&slots[k].name)));
                    b.told.push(format!("{} = {}", slots[k].name, !not));
                    b.set.insert(k, (!not).to_string());
                    b.used += 1;
                } else {
                    pending = Some(k);
                    pending_not = negated.contains(&i);
                }
                i += consumed;
                continue;
            }
            // a string slot waits for its words: they run to the next word the engine knows
            // (unless the word is a String constant: `stato bozza` with `Costanti.STATO_BOZZA` is that constant, not the text)
            // — when the constant names the field, or nothing but it follows; a constant word inside a longer text is text)
            let string_constant = {
                let (len, hits) = constants_for(self.decls, words, i);
                let named_field = |k: usize| hits.iter().any(|h| h.2 == "String" && subwords(&slots[k].name).iter().all(|p| subwords(&h.1).iter().any(|w| same(w, p))));
                // what follows it, fillers aside (`natale a tutti` is a text: `a` is a filler, `tutti` is not)
                let next = (i + len..words.len()).find(|&j| !words::is_filler(&words[j]));
                let alone = next.map_or(true, |j| words::is_verb(&words[j]) || slots.iter().any(|s| named_by(words, j, s) > 0) || constants_for(self.decls, words, j).0 > 0);
                let text_only = pending.is_some_and(|k| self.hints.get(k).is_some_and(|h| h == TEXT_ONLY));
                !text_only && hits.iter().any(|h| h.2 == "String") && (pending.map_or(true, named_field) || alone)
            };
            if let Some(k) = pending.filter(|&k| slots[k].ty == "String" && !string_constant) {
                if pending_not {
                    return Err(silent(format!("escludere un testo da «{}» non si può", slots[k].name)));
                }
                // `codice like A1`, `codice contiene A1`: a part of the text, through the wrapper's «like» factory
                let like = slots[k].wrap_like.clone().filter(|_| matches!(words[i].as_str(), "like" | "contiene" | "contenente" | "simile" | "contains" | "containing"));
                if like.is_some() {
                    i += 1;
                }
                let mut j = i;
                // the first word after the field is its text even if it is also a constant elsewhere (`text promemoria`); the
                // next ones until a word that means something else
                // a constant ends the text only when another free slot can take it
                let takes_constant = |j: usize| {
                    let hits = constants_for(self.decls, words, j).1;
                    (0..slots.len()).any(|o| o != k && !b.set.contains_key(&o) && hits.iter().any(|h| h.2 == slots[o].ty))
                };
                while j < words.len() && !skip(&words[j]) && (j == i || !takes_constant(j)) && !slots.iter().any(|s| named_by(words, j, s) > 0) {
                    j += 1;
                }
                if j == i {
                    let v = self.fill_missing(&slots[k], &mut b)?;
                    b.set.insert(k, v);
                    pending = None;
                    continue;
                }
                let txt = words[i..j].iter().map(|w| words::cased(w)).collect::<Vec<_>>().join(" ");
                b.why.push(reason(format!("«{txt}» preso come testo per {}", slots[k].name), 0.9));
                b.told.push(format!("{} = \"{txt}\"", slots[k].label(slots)));
                b.set.insert(k, match &like {
                    Some(f) => format!("{WRAPPED}{f}(\"{txt}\")"),
                    None => format!("\"{txt}\""),
                });
                b.used += 1;
                pending = None;
                i = j;
                continue;
            }
            let (len, hits) = constants_for(self.decls, words, i);
            // of several constants the words name, the ones the project writes: a constant nobody uses is rarely meant
            let used = |h: &(&Class, String, String, bool)| self.habits.uses(&h.0.name, &h.1) > 0;
            let hits = if hits.iter().any(used) && !hits.iter().all(used) { hits.into_iter().filter(used).collect() } else { hits };
            // a word of a field's name (`byte` of `byteValue`) is no value when only a constant ending with it would take it
            let part_of_a_name = hits.iter().all(|h| !h.3) && slots.iter().any(|x| subwords(&x.name).len() > 1 && subwords(&x.name).iter().any(|p| names(w, p)));
            if len > 0 && part_of_a_name {
                i += 1;
                continue;
            }
            if len > 0 {
                let said = words[i..i + len].join(" ");
                // an enum's constant is a value of its type wherever it goes; a text or a number kept in a constant
                // (`Labels.EXPIRED = "Scaduto"`) only of a field it speaks of, of the field the command named, or of a slot
                // the project already passes that owner's constants to — anywhere else it is a guess said with confidence
                let named_now = pending;
                let speaks_of = |k: usize, h: &(&Class, String, String, bool)| {
                    if h.0.is_enum() {
                        return true;
                    }
                    // a slot the project fills with texts only, never with a constant: a text it stays
                    if self.hints.get(k).is_some_and(|q| q == TEXT_ONLY) {
                        return false;
                    }
                    if named_now == Some(k) {
                        return true;
                    }
                    // the field named anywhere in the command (`tipo … edilizia`), by its name or the words it is said with
                    let named_anywhere = subwords(&slots[k].name).iter().all(|p| words.iter().any(|w| names(w, p)))
                        || slots[k].aliases.iter().any(|a| words.iter().any(|w| same(w, &a.to_lowercase())));
                    if named_anywhere {
                        return true;
                    }
                    if self.hints.get(k).is_some_and(|q| !q.is_empty() && q.rsplit('.').next() == Some(h.0.name.as_str())) {
                        return true;
                    }
                    let field = subwords(&slots[k].name);
                    let mut about: Vec<String> = subwords(&h.1);
                    about.extend(self.decls.aliases_of(&h.0.name, &h.1).iter().flat_map(|a| a.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase)));
                    // its class's name says what it is a value of (`StatiCliente.ATTIVO` is a state), unless it is a bag of
                    // constants by its name (`Constants`, `Costanti`, `Labels`)
                    about.extend(subwords(&h.0.name).into_iter().filter(|w| !matches!(w.as_str(), "constants" | "costanti" | "constant" | "costante" | "labels" | "label" | "values" | "valori" | "keys" | "codes" | "codici" | "util" | "utils" | "messages" | "messaggi")));
                    about.retain(|w| w.chars().count() > 2);
                    field.iter().any(|f| about.iter().any(|w| same(w, f)))
                };
                let all_fits: Vec<(usize, String, bool)> = slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| !negating(&s.name))
                    .flat_map(|(k, s)| hits.iter().filter(move |h| h.2 == s.ty && speaks_of(k, h)).map(move |h| (k, format!("{}.{}", written_owner(h.0), h.1), h.3)))
                    .collect();
                // constants named in full win over the ones only ending with the word
                let any_full = all_fits.iter().any(|f| f.2);
                let all_fits: Vec<(usize, String)> = all_fits.into_iter().filter(|f| f.2 || !any_full).map(|f| (f.0, f.1)).collect();
                // a constant whose name or class names the field goes there (`STATO_BOZZA`, `StatoPratica.BOZZA` → `stato`)
                let related = |f: &(usize, String)| {
                    let said: Vec<String> = subwords(&f.1);
                    subwords(&slots[f.0].name).iter().all(|p| said.iter().any(|w| same(w, p)))
                };
                let is_related = all_fits.iter().any(related);
                let all_fits: Vec<(usize, String)> = if is_related { all_fits.into_iter().filter(related).collect() } else { all_fits };
                b.related += usize::from(is_related);
                let keep = preferred(slots, all_fits.iter().map(|f| f.0).collect(), inside);
                let fits: Vec<(usize, String)> = all_fits.into_iter().filter(|f| keep.contains(&f.0)).collect();
                let not = negated.contains(&i) || std::mem::take(&mut pending_not);
                // a field named before the value: only its own constants (several of them are still a question)
                let named_field = pending.take();
                let fits: Vec<(usize, String)> = match named_field {
                    Some(k) => {
                        let own: Vec<(usize, String)> = fits.into_iter().filter(|(f, _)| *f == k).collect();
                        if own.is_empty() {
                            // a wrapper no factory is known for: say so, it is what to fix
                            let why = match slots[k].ty.split_once('<') {
                                Some((w, inner)) if slots[k].wrap.is_none() => format!(
                                    "«{said}» non è un valore di «{}»: prende un {w}<{inner}, e nessuna factory statica nota costruisce un {w} da un valore (cercata nelle classi del progetto, negli import static e nel package di {w})",
                                    slots[k].name
                                ),
                                _ => format!("«{said}» non è un valore di «{}»", slots[k].name),
                            };
                            return Err(silent(why));
                        }
                        own
                    }
                    None => fits,
                };
                // of several constants of that name in one slot, the owner the project writes there
                let fits: Vec<(usize, String)> = match fits.first().map(|f| f.0) {
                    Some(k) if fits.len() > 1 && fits.iter().all(|f| f.0 == k) && self.hints.get(k).is_some_and(|h| !h.is_empty()) => {
                        let hint = self.hints[k].rsplit('.').next().unwrap_or("");
                        let own: Vec<(usize, String)> = fits.iter().filter(|f| f.1.rsplit('.').nth(1) == Some(hint)).cloned().collect();
                        if own.is_empty() { fits } else { own }
                    }
                    _ => fits,
                };
                let one_slot = fits.iter().all(|f| f.0 == fits[0].0);
                let chosen = {
                    match fits.as_slice() {
                        [one] => {
                            if named_field.is_none() {
                                b.why.push(reason(format!("«{said}» messo in {} per il suo tipo", slots[one.0].label(slots)), 0.95));
                            }
                            one.clone()
                        }
                        [] => return Err(silent(format!("«{said}» non è un valore di questo filtro"))),
                        many if many.iter().any(|(k, _)| slots[*k].parent.is_some()) => {
                            let where_: Vec<String> = many.iter().map(|(k, _)| slots[*k].label(slots)).collect();
                            return Err(silent(format!("«{said}» vale per {}: nomina il campo", where_.join(" / "))));
                        }
                        many if self.builder && !not => {
                            let key = format!("value:{said}@{}", self.owner);
                            // two fields: the field is the choice; one field and several constants: the constant is
                            let label_of = |k: usize, v: &str| if one_slot { v.to_string() } else { slots[k].name.clone() };
                            let labels: Vec<String> = many.iter().map(|(k, v)| label_of(*k, v)).collect();
                            let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                            let opts: Vec<Opt> = many
                                .iter()
                                .map(|(k, v)| Opt { label: label_of(*k, v), detail: format!("{} = {}", slots[*k].name, v.rsplit('.').next().unwrap_or("")), fragment: format!("{}({v})", slots[*k].name) })
                                .collect();
                            let first = many[0].0;
                            if let Some(label) = self.remembered(&key, &label_refs, &mut b, &format!("«{said}» messo in")) {
                                let (k, v) = many.iter().find(|(k, v)| label_of(*k, v) == label).cloned().unwrap_or_else(|| many[0].clone());
                                b.set.insert(k, v.clone());
                                b.told.push(format!("{} = {}", slots[k].name, v.rsplit('.').next().unwrap_or("")));
                            } else {
                                let preselect = self.habits.choice(&key).and_then(|(l, _)| labels.iter().position(|x| *x == l)).unwrap_or(0);
                                let question = if one_slot { format!("«{said}»: quale costante?") } else { format!("«{said}» vale per più campi del filtro") };
                                b.asks.push(Ask { key, question, options: opts, preselect, remember: format!("Ricorda: «{said}» è {}", labels[preselect]) });
                                // the whole `setter(value)` is the slot: the setter changes with the answer
                                b.set.insert(first, format!("\u{0}{}", slot(b.asks.len() - 1)));
                                b.why.push(reason("scelta tua fra due campi", 0.9));
                                b.told.push(format!("{said} = ?"));
                            }
                            b.values.push(camel_of_constant(&hits[0].1));
                            let _ = named_field;
                            b.used += 1;
                            i += len;
                            continue;
                        }
                        many if one_slot => {
                            // one parameter, several constants of that name: which one is the question
                            let key = format!("value:{said}@{}", slots[many[0].0].name);
                            let labels: Vec<&str> = many.iter().map(|f| f.1.as_str()).collect();
                            let k = many[0].0;
                            let v = match self.remembered(&key, &labels, &mut b, &format!("«{said}» è")) {
                                Some(v) => v,
                                None => {
                                    let preselect = self.habits.choice(&key).and_then(|(l, _)| labels.iter().position(|x| *x == l)).unwrap_or(0);
                                    let opts: Vec<Opt> = many.iter().map(|(_, v)| Opt { label: v.clone(), detail: String::new(), fragment: v.clone() }).collect();
                                    b.asks.push(Ask { key, question: format!("«{said}»: quale costante?"), options: opts, preselect, remember: format!("Ricorda: «{said}» è {}", labels[preselect]) });
                                    slot(b.asks.len() - 1)
                                }
                            };
                            b.told.push(format!("{} = {said}", slots[k].name));
                            b.values.push(camel_of_constant(&hits[0].1));
                            if b.set.insert(k, v).is_some() {
                                return Err(silent(format!("due valori per «{}»: uno per campo", slots[k].name)));
                            }
                            b.used += 1;
                            i += len;
                            continue;
                        }
                        _ => return Err(silent(format!("«{said}» vale per più parametri"))),
                    }
                };
                let constant = chosen.1.rsplit('.').next().unwrap_or("").to_string();
                let chosen = if not {
                    excluded += 1;
                    let (k, arg, why) = self.exclusion(slots, chosen.0, &chosen.1).map_err(|p| match p {
                        Part::Silent(mut s, at) => {
                            // the chips replace the negated words
                            let from = (0..i).rev().find(|&j| NEGATIONS.contains(&words[j].as_str())).unwrap_or(i);
                            s.replace = words[from..i + len].join(" ");
                            let between = (from + 1..i).find(|&j| slots.iter().any(|x| names(&words[j], &x.name)));
                            s.into = between.map_or("{chip}".to_string(), |j| format!("{} {{chip}}", words[j]));
                            Part::Silent(s, at)
                        }
                        other => other,
                    })?;
                    b.why.extend(why);
                    b.values.push(format!("Not{}", camel_of_constant(&constant)));
                    b.told.push(format!("{} ≠ {constant}", slots[chosen.0].name));
                    (k, arg)
                } else {
                    b.values.push(camel_of_constant(&constant));
                    b.told.push(format!("{} = {constant}", slots[chosen.0].label(slots)));
                    chosen
                };
                if b.set.insert(chosen.0, chosen.1).is_some() {
                    return Err(silent(format!("due valori per «{}»: uno per campo", slots[chosen.0].name)));
                }
                b.used += 1;
                i += len;
                continue;
            }
            // a boolean slot by its adjective (`attivi`)
            let flags: Vec<usize> = (0..slots.len()).filter(|&k| is_bool(&slots[k].ty) && names(w, &slots[k].name)).collect();
            if let Some(&k) = preferred(slots, flags, inside).first() {
                let not = negated.contains(&i);
                excluded += usize::from(not);
                b.why.push(reason(format!("«{w}» letto come {} = {}", slots[k].name, !not), 0.95));
                b.values.push(format!("{}{}", if not { "Not" } else { "" }, capital(&slots[k].name)));
                b.told.push(format!("{} = {}", slots[k].name, !not));
                b.set.insert(k, (!not).to_string());
                b.used += 1;
                i += 1;
                continue;
            }
            let hint = pending.and_then(|k| self.decls.class(&slots[k].ty)).filter(|c| c.is_enum()).map(|c| (c.name.clone(), c.constants.iter().map(|k| k.to_lowercase()).collect::<Vec<_>>()));
            return Err(match hint {
                Some((e, values)) => Part::Silent(Silent::with_chips(format!("«{w}» non è un valore di {e}"), format!("{e} accetta:"), values, w.clone()), Some(i)),
                None => Part::Silent(Silent::plain(format!("non capito: «{w}»")), Some(i)),
            });
        }
        if let Some(k) = pending {
            if pending_not {
                return Err(silent(format!("«{}» è negato, ma non c’è un valore da escludere", slots[k].name)));
            }
            let v = self.fill_missing(&slots[k], &mut b)?;
            b.set.insert(k, v);
            b.used += 1;
        }
        if excluded < negated.len() {
            return Err(silent("una negazione che non esclude nessun valore"));
        }
        Ok(b)
    }
}

/// A value negated in a condition (`non bozza`): `NOT` + the value.
pub(crate) const NOT: char = '\u{1}';
/// A date a condition starts from (`ultimi 7 giorni`): `AFTER` + the date.
pub(crate) const AFTER: char = '\u{2}';

/// The words on an entity's fields, for a condition or an object: what is set, negations kept as values marked [`NOT`], a
/// date said in words as one marked [`AFTER`]. Fields not said stay out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bind_fields(decls: &Decls, ctx: &Ctx, habits: &dyn Habits, owner: &str, fields: &[(String, String)], words: &[String], subject: &HashSet<String>) -> Result<Binding, Part> {
    let defs: Vec<SlotDef> = fields.iter().map(|(ty, name)| SlotDef { name: name.clone(), ty: ty.clone(), parent: None, aliases: decls.aliases_of(owner, name).to_vec(), wrap: None, wrap_not: None, wrap_like: None }).collect();
    let binder = Binder { decls, ctx, habits, mode: Mode::Expr, owner: "", builder: false, hints: &[], negatable: true };
    binder.bind(&defs, words, subject).map(Binding::from)
}

/// The hint of a text slot the project only ever fills with a literal.
pub(crate) const TEXT_ONLY: &str = "\"";

/// What the command's words come to on a set of slots.
#[derive(Debug, Default)]
pub(crate) struct Binding {
    /// slot index → argument (`⟦n⟧` for a question)
    pub set: BTreeMap<usize, String>,
    pub asks: Vec<Ask>,
    pub why: Vec<Reason>,
    pub told: Vec<String>,
    /// The values fixed, for names: `Draft`, `NotDraft`.
    pub values: Vec<String>,
    /// Fields named without a value, in a method: its parameters.
    pub params: Vec<(String, String)>,
    /// Value words used.
    pub used: usize,
    pub related: usize,
}

impl From<Bound> for Binding {
    fn from(b: Bound) -> Self {
        Binding { set: b.set, asks: b.asks, why: b.why, told: b.told, values: b.values, params: b.params, used: b.used, related: b.related }
    }
}

/// The binding on plain slots (`(name, type)`): values by type, fields by name, constants by the field they name, strings
/// after their field, flags, negations. `hints` is, per slot, the owner the project writes its constants with. `Err` is why
/// the words do not fit, with the word that stopped them when one did.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bind_slots(decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, slots: &[(String, String)], hints: &[String], words: &[String], subject: &HashSet<String>) -> Result<Binding, Part> {
    let defs: Vec<SlotDef> = slots.iter().map(|(name, ty)| SlotDef { name: name.clone(), ty: ty.clone(), parent: None, aliases: Vec::new(), wrap: None, wrap_not: None, wrap_like: None }).collect();
    let binder = Binder { decls, ctx, habits, mode, owner: "", builder: false, hints, negatable: false };
    binder.bind(&defs, words, subject).map(Binding::from)
}

/// A builder's setters as slots, and one level down the setters of a field that has a builder of its own.
fn builder_defs(decls: &Decls, habits: &dyn Habits, ty: &str) -> Vec<SlotDef> {
    let aliases = |owner: &str, name: &str| decls.aliases_of(owner, name).to_vec();
    let def = |owner: &str, name: String, t: String, parent: Option<usize>| {
        let (ty, wrap, wrap_not, wrap_like) = unwrapped(decls, habits, &t);
        SlotDef { aliases: aliases(owner, &name), name, ty, parent, wrap, wrap_not, wrap_like }
    };
    let mut slots: Vec<SlotDef> = decls.builder_setters(ty).unwrap_or_default().into_iter().map(|(name, t)| def(ty, name, t, None)).collect();
    let top = slots.len();
    for p in 0..top {
        let inner_ty = slots[p].ty.clone();
        if inner_ty == ty {
            continue;
        }
        if let Some(inner) = decls.builder_setters(&inner_ty) {
            slots.extend(inner.into_iter().map(|(name, t)| def(&inner_ty, name, t, Some(p))));
        }
    }
    slots
}

/// A value already written through its factory (the «not» one): not wrapped again.
const WRAPPED: char = '\u{2}';

/// Whether a method returning `ret` gives a `wrapper`: the wrapper itself, or a type that implements or extends it
/// (`ExactFilter<T> implements PredicateFilter<T>`).
pub fn gives_wrapper(decls: &Decls, ret: &str, wrapper: &str) -> bool {
    ret == wrapper || decls.class(ret).is_some_and(|c| c.supertypes.iter().any(|t| crate::decl::simple_type(t) == wrapper))
}

/// A setter's type that takes its value through a factory: `PredicateFilter<OrderState>` with a static
/// `<T> PredicateFilter<T> exactValue(T)` somewhere in the declarations (the project's or a jar's) is a slot of `OrderState`,
/// written `PredicateFilters.exactValue(OrderState.NEW)`. Of several factories, the one whose name says *equal*; with none
/// that does, the only one unless it says something else (`like`, `not`, `in`). Otherwise the type stays as it is.
#[allow(clippy::type_complexity)]
fn unwrapped(decls: &Decls, habits: &dyn Habits, ty: &str) -> (String, Option<String>, Option<String>, Option<String>) {
    let plain = || (ty.to_string(), None, None, None);
    let Some((outer, inner)) = ty.strip_suffix('>').and_then(|t| t.split_once('<')) else { return plain() };
    let inner = inner.trim();
    if inner.contains([',', '<', '?']) || inner.is_empty() {
        return plain();
    }
    // a type variable: a name no class has, short and upper case
    let generic = |t: &str| t.len() <= 2 && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && decls.class(t).is_none();
    let takes = |m: &crate::decl::Method| m.params.len() == 1 && (m.params[0].0 == inner || generic(&m.params[0].0));
    let written = |c: &Class| c.outer.as_ref().map_or(c.name.clone(), |o| format!("{o}.{}", c.name));
    // a static that gives one (`PredicateFilters.exactValue(v)`, `ExactFilter.exact_value(v)`): named by the method
    let factories: Vec<(String, String)> = decls
        .all()
        .flat_map(|c| c.methods.iter().map(move |m| (c, m)))
        .filter(|(_, m)| m.is_static && !m.name.starts_with('<') && gives_wrapper(decls, &m.ret, outer) && takes(m))
        .map(|(c, m)| (format!("{}.{}", written(c), m.name), m.name.clone()))
        .collect();
    // else a class that is one, made with its constructor of the value (`new ExactFilter<>(v)`): named by the class
    let constructors: Vec<(String, String)> = decls
        .all()
        .filter(|c| c.supertypes.iter().any(|t| crate::decl::simple_type(t) == outer))
        .flat_map(|c| c.methods.iter().filter(|m| m.name == "<init>" && takes(m)).map(move |m| (c, m)))
        .map(|(c, m)| (format!("new {}{}", written(c), if generic(&m.params[0].0) { "<>" } else { "" }), c.name.clone()))
        .collect();
    const EQUAL: &[&str] = &["exact", "eq", "equal", "equals", "is"];
    const OTHER: &[&str] = &["like", "not", "ne", "in", "gt", "lt", "ge", "le", "contains", "starts", "ends", "between", "null"];
    let says = |name: &str, list: &[&str]| subwords(name).iter().any(|w| list.contains(&w.as_str()));
    let pick = |ways: &[(String, String)]| {
        let equal: Vec<&(String, String)> = ways.iter().filter(|(_, n)| says(n, EQUAL)).collect();
        match (equal.as_slice(), ways) {
            ([one], _) => Some(one.0.clone()),
            ([], [only]) if !says(&only.1, OTHER) => Some(only.0.clone()),
            _ => None,
        }
    };
    // the way the project writes most, when it writes one; else by the names, a static first
    // how often the project writes a way: a constructor, or a static bare (`exact_value(`) and qualified (`ExactFilter.exact_value(`)
    let bare_and_qualified = |way: &str| {
        let (owner, name) = way.rsplit_once('.').unwrap_or(("", way));
        let owner = owner.rsplit('.').next().unwrap_or(owner);
        (habits.writes(name), habits.writes(&format!("{owner}.{name}")))
    };
    let used = |way: &(String, String)| match way.0.strip_prefix("new ") {
        Some(class) => habits.writes(&format!("new {}", class.trim_end_matches("<>").rsplit('.').next().unwrap_or(class))),
        None => {
            let (b, q) = bare_and_qualified(&way.0);
            b + q
        }
    };
    // a habit only among the ways that mean «equal»: the project writing `not_value` often is no reason to invert a value
    let habit = factories.iter().chain(&constructors).filter(|w| !says(&w.1, OTHER)).map(|w| (used(w), w)).filter(|(n, _)| *n > 0).max_by_key(|(n, _)| *n).map(|(_, w)| w.0.clone());
    let chosen = habit.or_else(|| pick(&factories)).or_else(|| pick(&constructors));
    // written as the project writes it: bare (with its static import) when it calls it bare more than qualified
    let form = |w: String| match w.rsplit_once('.') {
        Some((_, name)) if !w.starts_with("new ") => {
            let (b, q) = bare_and_qualified(&w);
            if b > q { name.to_string() } else { w }
        }
        _ => w,
    };
    let chosen = chosen.map(form);
    // and the one that excludes, for a value said with «non»
    const NOT: &[&str] = &["not", "ne", "neq", "different", "diverso"];
    let not = factories.iter().chain(&constructors).find(|w| says(&w.1, NOT)).map(|w| form(w.0.clone()));
    let like = factories.iter().chain(&constructors).find(|w| says(&w.1, &["like", "contains", "containing"])).map(|w| form(w.0.clone()));
    match chosen {
        Some(f) => (inner.to_string(), Some(f), not, like),
        None => plain(),
    }
}

/// The words on the setters of `ty`'s builder, written as the argument the catalog builds (`MessageFilter.builder()
/// .status(MessageStatus.DRAFT).build()`): an object whose own fields were given becomes its builder, in its place.
pub(crate) fn bind_builder(decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, ty: &str, words: &[String], subject: &HashSet<String>) -> Result<(String, Binding), Part> {
    let slots = builder_defs(decls, habits, ty);
    let binder = Binder { decls, ctx, habits, mode, owner: ty, builder: true, hints: &[], negatable: false };
    let mut b = binder.bind(&slots, words, subject)?;
    for (k, v) in b.set.iter_mut() {
        if let Some(done) = v.strip_prefix(WRAPPED) {
            *v = done.to_string();
        } else if let (Some(f), false) = (&slots[*k].wrap, v.starts_with('\u{0}')) {
            *v = format!("{f}({v})");
        }
    }
    let mut chain = String::new();
    for k in (0..slots.len()).filter(|&k| slots[k].parent.is_none()) {
        let inner: String = b.set.iter().filter(|(n, _)| slots[**n].parent == Some(k)).map(|(n, v)| render("call.setter", &[("name", &slots[*n].name), ("value", v)])).collect();
        match (b.set.get(&k), inner.is_empty()) {
            (Some(v), true) => chain.push_str(&match v.strip_prefix('\u{0}') {
                Some(whole) => format!(".{whole}"),
                None => render("call.setter", &[("name", &slots[k].name), ("value", v)]),
            }),
            (None, false) => chain.push_str(&render("call.setter", &[("name", &slots[k].name), ("value", &render("call.builder", &[("type", &slots[k].ty), ("setters", &inner)]))])),
            (Some(_), false) => return Err(silent(format!("«{}» ha già un valore: i suoi campi non si possono dare anche uno per uno", slots[k].name))),
            (None, true) => {}
        }
    }
    Ok((render("call.builder", &[("type", ty), ("setters", &chain)]), Binding::from(b)))
}

/// One statement: the constructs the catalog writes from what is in scope (a list counted, mapped), else a call — read by
/// the templates, the project's own and the ones made from the declarations.
pub fn run(decls: &Decls, templates: &crate::templates::Templates, ctx: &Ctx, words: &[String], habits: &dyn Habits, mode: Mode, site: crate::templates::Site) -> Part {
    let here = crate::constructs::Here { decls, templates, ctx, habits, mode, site };
    if let Some(part) = crate::constructs::read(&here, words) {
        return part;
    }
    let mut why: Vec<Reason> = Vec::new();
    if let Some(w) = words.iter().find(|w| words::DISJUNCTIONS.contains(&w.as_str())) {
        return silent(format!("le alternative («{w}») non si possono scrivere: un valore per campo"));
    }
    let verb = words.iter().find_map(|w| words::verb(w));
    if verb.is_none() {
        why.push(reason("nessun verbo: cerco", 0.85));
    }
    let action = verb.unwrap_or(Action::Find);
    if action == Action::Convert {
        // a list in scope mapped; else the words may be a call's own (`toDto`, `asMap`)
        match crate::compose::mapping(decls, ctx, words, habits) {
            Part::Silent(s, at) => {
                return match templates.read(decls, ctx, words, habits, mode, action, site) {
                    code @ Part::Code(_) => code,
                    _ => Part::Silent(s, at),
                }
            }
            code => return code,
        }
    }
    if action == Action::Count && words.iter().any(|w| crate::catalog::Catalog::bennu().get("list.count").words.contains(w)) {
        let list = ctx.vars.iter().rev().find(|(t, _)| t.starts_with("List<"));
        return match list {
            Some((t, n)) => {
                let entity = t.trim_start_matches("List<").trim_end_matches('>').to_string();
                Part::Code(Step { expr: render("list.count", &[("list", n)]), ret: "int".into(), action: Some(Action::Count), entity, why: vec![reason(format!("la lista contata è «{n}»"), 0.9)], understood: vec![format!("quanti in {n}")], ..Default::default() })
            }
            None => silent("nessuna lista qui da contare"),
        };
    }
    // two calls named: a pair of statements the project writes together, when it has one
    if let Some(p) = templates.read_pair(decls, ctx, words, habits) {
        return p;
    }
    match templates.read(decls, ctx, words, habits, mode, action, site) {
        Part::Code(mut step) => {
            why.append(&mut step.why);
            step.why = why;
            Part::Code(step)
        }
        silent => silent,
    }
}
