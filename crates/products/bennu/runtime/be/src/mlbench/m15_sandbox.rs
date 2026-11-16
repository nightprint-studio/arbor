//! M15 — the short-command engine on a project built for it, with prompts written to probe it.
//!
//! A sandbox project (`bennu-flc/sandbox_commands/`, neutral domain: messages, customers, orders) declares everything in its
//! sources: services with search, count and delete methods (one overloaded with paging), filters with a Lombok `@Builder` or an
//! explicit builder, enums (one constant name shared by two enums on purpose), a mapper, screens that hold some services and not
//! others. `prompts.tsv` lists commands — plain, values only, English, shuffled, upper case, paged, string values, booleans,
//! ambiguous values, two services, a service not at hand, a constructor without builder, mappings, typos, negations, unknown words
//! — each with what the engine should do: write an exact expression, say it is ambiguous, or stay silent.
//!
//! The engine is deterministic: a generic Italian/English dictionary (verbs, field words, values, fillers), the declarations, and
//! the class the command is written in (its fields; the variables in scope given with the prompt). The one thing taken from real
//! code is **anonymous**: how often a stream is closed with `.toList()` against `.collect(Collectors.toList())` across the
//! projects in `BENNU_MLB_PROJECTS` — counts, no text. Every prompt is printed with what came out: they are the sandbox's own.
//!
//! `cargo test --release -p bennu-be m15_sandbox_commands -- --ignored --nocapture` (`BENNU_MLB_SANDBOX` overrides the folder)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use bennu_java::prelude::parse_java;

use super::common::*;
use super::m10_templates::{flat, java_files, kids};
use super::m14_decl_commands::{class_of, subject_of, Class, Decls};
use super::m4_methods::subwords;
use super::m9_grammar::{parse_name, Action};

// ---- the dictionary (generic) ------------------------------------------------------------------------------------------------

const VERBS: &[(&str, Action)] = &[
    ("lista", Action::Find), ("elenca", Action::Find), ("cerca", Action::Find), ("trova", Action::Find), ("recupera", Action::Find),
    ("list", Action::Find), ("find", Action::Find), ("search", Action::Find), ("get", Action::Find), ("fetch", Action::Find),
    ("conta", Action::Count), ("quanti", Action::Count), ("quante", Action::Count), ("count", Action::Count),
    ("elimina", Action::Delete), ("cancella", Action::Delete), ("rimuovi", Action::Delete), ("delete", Action::Delete), ("remove", Action::Delete),
    ("mappa", Action::Convert), ("converti", Action::Convert), ("trasforma", Action::Convert), ("map", Action::Convert), ("convert", Action::Convert),
    ("salva", Action::Save), ("save", Action::Save),
    // with the pronoun attached: «mappali», «contali» — what they act on is the list just computed
    ("mappali", Action::Convert), ("mappale", Action::Convert), ("convertili", Action::Convert), ("contali", Action::Count), ("eliminali", Action::Delete),
    ("restituisce", Action::Find), ("restituisci", Action::Find), ("ritorna", Action::Find), ("returns", Action::Find), ("return", Action::Find),
    ("lists", Action::Find), ("finds", Action::Find), ("counts", Action::Count), ("deletes", Action::Delete), ("maps", Action::Convert),
];
/// Words that open a request for a whole method, and the words around them that say nothing more.
const METHOD_WORDS: &[&str] = &["metodo", "method", "funzione", "function"];
const METHOD_FILLERS: &[&str] = &["crea", "un", "una", "che", "create", "a", "that", "which"];
/// Words that end one statement and start the next.
const THEN_WORDS: &[&str] = &["poi", "quindi", "then", "dopodiche"];
/// Italian (or inflected) word → the English word the code would use.
const WORDS: &[(&str, &str)] = &[
    ("bozza", "draft"), ("bozze", "draft"), ("inviato", "sent"), ("inviati", "sent"), ("inviata", "sent"), ("inviate", "sent"),
    ("archiviato", "archived"), ("archiviati", "archived"), ("archiviata", "archived"), ("archiviate", "archived"),
    ("fallito", "failed"), ("falliti", "failed"), ("fallita", "failed"), ("fallite", "failed"),
    ("pubblico", "public"), ("pubblici", "public"), ("pubblica", "public"), ("pubbliche", "public"),
    ("privato", "private"), ("privati", "private"), ("privata", "private"), ("private", "private"),
    ("alta", "high"), ("alto", "high"), ("normale", "normal"), ("bassa", "low"), ("basso", "low"),
    ("promemoria", "reminder"), ("avviso", "notice"), ("avvisi", "notice"),
    ("attivo", "active"), ("attivi", "active"), ("attiva", "active"), ("attive", "active"),
    ("stato", "status"), ("tipo", "kind"), ("visibilità", "visibility"), ("visibilita", "visibility"), ("priorità", "priority"), ("priorita", "priority"),
    ("mittente", "sender"), ("città", "city"), ("citta", "city"), ("segmento", "segment"),
    ("messaggi", "message"), ("messaggio", "message"), ("messages", "message"), ("clienti", "customer"), ("cliente", "customer"), ("customers", "customer"),
    ("ordini", "order"), ("ordine", "order"), ("orders", "order"), ("archivio", "archive"), ("entità", "entity"), ("entita", "entity"),
];
const PAGED: &[&str] = &["paginati", "paginata", "paginato", "paginate", "pagina", "paged", "page", "pageable"];
const FILLERS: &[&str] = &[
    "il", "lo", "la", "i", "gli", "le", "di", "del", "della", "dei", "delle", "in", "con", "per", "a", "da", "un", "una", "tutti", "tutte", "nell", "nella", "l",
    "the", "all", "with", "of", "for", "and", "e", "to", "dello", "degli", "sui", "li", "them", "per",
];
const NEGATIONS: &[&str] = &["non", "not", "no", "tranne", "except"];
const DISJUNCTIONS: &[&str] = &["o", "or", "oppure"];

fn english(w: &str) -> String {
    WORDS.iter().find(|(it, _)| *it == w).map_or_else(|| w.to_string(), |(_, en)| en.to_string())
}

fn same(a: &str, b: &str) -> bool {
    let s = |w: &str| w.to_lowercase().trim_end_matches('s').to_string();
    s(a) == s(b)
}

// ---- the engine --------------------------------------------------------------------------------------------------------------

/// What one statement computes, with what the next statement or the method around it needs to know.
#[derive(Debug, PartialEq, Clone, Default)]
struct Step {
    expr: String,
    /// The type it returns as written (`List<Message>`, `long`, `void`).
    ret: String,
    action: Option<Action>,
    /// The subject, for names: `Message`.
    entity: String,
    /// The values fixed by the command, for names: `Draft`, `A11`, `Active`.
    values: Vec<String>,
    /// Fields named without a value, in a method: its parameters, `(type, name)`.
    params: Vec<(String, String)>,
    inject: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// An expression for where the caret is: a field without a value takes a variable in scope.
    Expr,
    /// The body of a new method: a field without a value becomes a parameter.
    Method,
}

#[derive(Debug, PartialEq)]
enum Outcome {
    /// What was written, and every reason it is less than certain with how much each one costs (a factor ≤ 1).
    Expr(Step, Vec<(String, f32)>),
    Ambiguous(String),
    /// Why it said nothing, and the word that stopped it when one did (the word a correction may be tried on).
    Silent(String, Option<usize>),
}

struct Ctx {
    fields: Vec<(String, String)>,
    vars: Vec<(String, String)>,
}

fn action_of(method: &str) -> Option<Action> {
    parse_name(method).map(|p| p.action)
}

fn lower_camel(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A value word (or two adjacent words, `b 20`) read as an enum constant: the (enum, constant) pairs it can be.
fn constants_for<'a>(decls: &'a Decls, words: &[String], at: usize) -> (usize, Vec<(&'a Class, String)>) {
    for len in [2usize, 1] {
        if at + len > words.len() {
            continue;
        }
        let joined: String = words[at..at + len].iter().map(|w| english(w)).collect::<String>();
        let hits: Vec<(&Class, String)> = decls
            .classes
            .values()
            .flatten()
            .flat_map(|c| c.constants.iter().filter(|k| k.to_lowercase().replace('_', "") == joined).map(move |k| (c, k.clone())))
            .collect();
        if !hits.is_empty() {
            return (len, hits);
        }
    }
    (0, Vec::new())
}

/// A field the command names and gives no value: a parameter in a method; in an expression, the one variable in scope of its type.
fn fill_missing(ctx: &Ctx, mode: Mode, setter: &(String, String), why: &mut Vec<(String, f32)>, params: &mut Vec<(String, String)>) -> Result<String, Outcome> {
    let (name, ty) = setter;
    if mode == Mode::Method {
        params.push((ty.clone(), name.clone()));
        return Ok(name.clone());
    }
    let vars: Vec<&(String, String)> = ctx.vars.iter().filter(|(t, _)| t == ty).collect();
    match vars.as_slice() {
        [one] => {
            why.push((format!("{name} taken from the variable «{}»", one.1), 0.9));
            Ok(one.1.clone())
        }
        [] => Err(Outcome::Silent(format!("«{name}» has no value, and no {ty} is in scope"), None)),
        many => Err(Outcome::Ambiguous(format!("«{name}»: which {ty}? {}", many.iter().map(|v| v.1.as_str()).collect::<Vec<_>>().join(" / ")))),
    }
}

fn capital(w: &str) -> String {
    let lower = w.to_lowercase();
    let mut c = lower.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A setter that excludes rather than selects: `statusNot`, `notStatus`, `excludeStatus`, `statusNotIn`.
fn negating(setter: &str) -> bool {
    let s = setter.to_lowercase();
    s.starts_with("not") || s.starts_with("exclud") || s.ends_with("not") || s.ends_with("notin")
}

/// `field ≠ value`, written with what the filter offers. A setter that excludes (`statusNot(DRAFT)`, or one taking several:
/// `statusNotIn(List.of(DRAFT))`); else one that selects several of the enum (`statusIn`, `statuses`), given every other value.
/// Neither: silent, with the values to name instead — loading everything to filter it in memory is left to the user.
fn exclusion(decls: &Decls, setters: &[(String, String)], filter: &str, k: usize, value: &str) -> Result<(usize, String, Option<(String, f32)>), Outcome> {
    let (field, ty) = &setters[k];
    let f = field.to_lowercase();
    let several = |t: &str| ["List", "Set", "Collection", "Iterable"].iter().find(|c| t == format!("{c}<{ty}>")).map(|c| if *c == "Set" { "Set" } else { "List" });
    let owns = |s: &str| s.to_lowercase().contains(&f);
    if let Some(n) = setters.iter().position(|(s, t)| negating(s) && owns(s) && t == ty) {
        return Ok((n, value.to_string(), None));
    }
    if let Some((n, c)) = setters.iter().enumerate().find_map(|(n, (s, t))| several(t).filter(|_| negating(s) && owns(s)).map(|c| (n, c))) {
        return Ok((n, format!("{c}.of({value})"), None));
    }
    let constant = value.rsplit('.').next().unwrap_or(value);
    let others: Vec<&String> = decls.class(ty).map(|c| c.constants.iter().filter(|x| *x != constant).collect()).unwrap_or_default();
    if let Some((n, c)) = setters.iter().enumerate().find_map(|(n, (s, t))| several(t).filter(|_| !negating(s) && owns(s)).map(|c| (n, c))) {
        let list = others.iter().map(|o| format!("{ty}.{o}")).collect::<Vec<_>>().join(", ");
        let reason = format!("«not {}» written as every other {ty}: a value added to {ty} later stays out", constant.to_lowercase());
        return Ok((n, format!("{c}.of({list})"), Some((reason, 0.85))));
    }
    let names = others.iter().map(|o| o.to_lowercase()).collect::<Vec<_>>().join(", ");
    Err(Outcome::Silent(format!("{filter} cannot exclude a {ty}: no setter that excludes, none that takes several; name the values you want: {names}"), None))
}

fn run(decls: &Decls, ctx: &Ctx, words: &[String], stream_close: &str, mode: Mode) -> Outcome {
    let mut params: Vec<(String, String)> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    let mut why: Vec<(String, f32)> = Vec::new();
    // a negation applies to the word after it, fillers skipped: a value (`non in bozza`), a field whose value follows (`non
    // priorità alta`), a boolean (`non attivi`); the value loop reads that word and writes the exclusion the filter can express
    let mut negated: HashSet<usize> = HashSet::new();
    for at in (0..words.len()).filter(|&i| NEGATIONS.contains(&words[i].as_str())) {
        let target = (at + 1..words.len()).find(|&j| !FILLERS.contains(&words[j].as_str()));
        match target {
            Some(j) => {
                negated.insert(j);
            }
            None => return Outcome::Silent(format!("«{}» excludes nothing: no value after it", words[at]), None),
        }
    }
    let mut excluded = 0usize;
    if let Some(w) = words.iter().find(|w| DISJUNCTIONS.contains(&w.as_str())) {
        return Outcome::Silent(format!("alternatives («{w}») are not supported: one value per field"), None);
    }
    let verb = words.iter().find_map(|w| VERBS.iter().find(|(v, _)| v == w).map(|(_, a)| *a));
    if verb.is_none() {
        why.push(("no verb: a search is assumed".into(), 0.85));
    }
    let action = verb.unwrap_or(Action::Find);
    let paged = words.iter().any(|w| PAGED.contains(&w.as_str()));
    let used_by_verb = |w: &str| VERBS.iter().any(|(v, _)| *v == w) || PAGED.contains(&w) || FILLERS.contains(&w);
    if action == Action::Convert {
        return mapping(decls, ctx, words, stream_close);
    }
    if action == Action::Count && words.iter().any(|w| w == "contali") {
        return Outcome::Silent("counting a list already computed is not supported".into(), None);
    }
    // the service: the most of the command's words in its subject; then one at hand; more than one left is a question
    let entity: Vec<String> = words.iter().map(|w| english(w)).collect();
    let mut services: Vec<(usize, bool, &Class)> = decls
        .classes
        .values()
        .flatten()
        .filter(|c| c.methods.iter().any(|m| action_of(&m.0) == Some(action) && m.1.iter().any(|p| decls.builder_setters(p).is_some())))
        .map(|c| (subject_of(&c.name).iter().filter(|s| entity.iter().any(|e| same(e, s))).count(), ctx.fields.iter().any(|(t, _)| *t == c.name), c))
        .filter(|s| s.0 > 0)
        .collect();
    if services.is_empty() {
        let unknown = words.iter().position(|w| !known(decls, w));
        return Outcome::Silent("no service whose name says what the command names, with a method for that verb".into(), unknown);
    }
    let top = services.iter().map(|s| s.0).max().unwrap_or(0);
    services.retain(|s| s.0 == top);
    if services.iter().any(|s| s.1) {
        let before = services.len();
        services.retain(|s| s.1);
        if services.len() == 1 && before > 1 {
            why.push((format!("{} chosen because it is already a field here", services[0].2.name), 0.9));
        }
    }
    if services.len() > 1 {
        let names: Vec<&str> = services.iter().map(|s| s.2.name.as_str()).collect();
        return Outcome::Ambiguous(format!("which service: {}", names.join(" / ")));
    }
    let (_, at_hand, svc) = services[0];
    // the method: of the verb, taking a builder's type; with paging asked, the overload that takes a page
    let page_var = ctx.vars.iter().chain(&ctx.fields).find(|(t, _)| t == "Pageable").map(|(_, n)| n.clone());
    let mut methods: Vec<&(String, Vec<String>, String, bool)> =
        svc.methods.iter().filter(|m| action_of(&m.0) == Some(action) && m.1.iter().any(|p| decls.builder_setters(p).is_some())).collect();
    methods.sort_by_key(|m| (if paged { usize::from(!m.1.iter().any(|p| p == "Pageable")) } else { 0 }, m.1.len()));
    let m = methods[0];
    let m_index = svc.methods.iter().position(|x| std::ptr::eq(x, m)).unwrap_or(0);
    if paged && !m.1.iter().any(|p| p == "Pageable") {
        return Outcome::Silent("paging asked, and no method takes a page".into(), None);
    }
    let page_var = match (paged, page_var, mode) {
        (true, None, Mode::Method) => {
            params.push(("Pageable".into(), "page".into()));
            Some("page".to_string())
        }
        (true, None, Mode::Expr) => return Outcome::Silent("paging asked, and no page at hand".into(), None),
        (_, v, _) => v,
    };
    let filter_type = m.1.iter().find(|p| decls.builder_setters(p).is_some()).cloned().unwrap_or_default();
    let setters = decls.builder_setters(&filter_type).unwrap_or_default();
    let subject: HashSet<String> = subject_of(&svc.name).into_iter().collect();
    // the values
    let mut set: BTreeMap<usize, String> = BTreeMap::new(); // setter index → argument
    let mut pending: Option<usize> = None;
    // the field waiting for its value was negated: the value is excluded, not asked for
    let mut pending_not = false;
    let mut i = 0;
    while i < words.len() {
        let w = &words[i];
        let en = english(w);
        // a value split in two words (`a 11`) is read before its first word is taken for a filler
        let starts_value = constants_for(decls, words, i).0 == 2;
        if NEGATIONS.contains(&w.as_str()) {
            i += 1;
            continue;
        }
        if !starts_value && (used_by_verb(w) || subject.iter().any(|s| same(s, &en))) {
            i += 1;
            continue;
        }
        // a field word: what follows is its value
        if let Some(k) = setters.iter().position(|(s, _)| same(s, &en) && subwords(s).len() == 1 || same(s, &en)) {
            if let Some(p) = pending.take() {
                match fill_missing(ctx, mode, &setters[p], &mut why, &mut params) {
                    Ok(v) => {
                        set.insert(p, v);
                    }
                    Err(o) => return o,
                }
            }
            // a boolean field named is set to true, or to false after a negation
            if setters[k].1 == "boolean" || setters[k].1 == "Boolean" {
                let not = negated.contains(&i);
                excluded += usize::from(not);
                values.push(format!("{}{}", if not { "Not" } else { "" }, capital(&setters[k].0)));
                set.insert(k, (!not).to_string());
            } else {
                pending = Some(k);
                pending_not = negated.contains(&i);
            }
            i += 1;
            continue;
        }
        // a string field waits for its words: they run to the next word the engine knows
        if let Some(k) = pending.filter(|&k| setters[k].1 == "String") {
            if pending_not {
                return Outcome::Silent(format!("excluding a text from «{}» is not supported", setters[k].0), None);
            }
            let mut j = i;
            while j < words.len() && !used_by_verb(&words[j]) && constants_for(decls, words, j).0 == 0 && !setters.iter().any(|(s, _)| same(s, &english(&words[j]))) {
                j += 1;
            }
            if j == i {
                // no text before the next known word: the field has no value
                match fill_missing(ctx, mode, &setters[k], &mut why, &mut params) {
                    Ok(v) => {
                        set.insert(k, v);
                    }
                    Err(o) => return o,
                }
                pending = None;
                continue;
            }
            why.push((format!("«{}» taken as text for {}", words[i..j].join(" "), setters[k].0), 0.9));
            set.insert(k, format!("\"{}\"", words[i..j].join(" ")));
            pending = None;
            i = j;
            continue;
        }
        let (len, hits) = constants_for(decls, words, i);
        if len > 0 {
            // the setters whose type holds that constant
            let fits: Vec<(usize, String)> = setters
                .iter()
                .enumerate()
                .filter(|(_, (s, _))| !negating(s))
                .filter_map(|(k, (_, ty))| hits.iter().find(|(c, _)| c.name == *ty).map(|(c, kname)| (k, format!("{}.{kname}", c.name))))
                .collect();
            let not = negated.contains(&i) || std::mem::take(&mut pending_not);
            let chosen = match pending.take() {
                Some(k) => match fits.iter().find(|(f, _)| *f == k) {
                    Some(c) => c.clone(),
                    None => return Outcome::Ambiguous(format!("«{}» is not a value of «{}»", words[i..i + len].join(" "), setters[k].0)),
                },
                None => match fits.as_slice() {
                    [one] => {
                        why.push((format!("«{}» put in {} by its type", words[i..i + len].join(" "), setters[one.0].0), 0.95));
                        one.clone()
                    }
                    [] => return Outcome::Silent(format!("«{}» is not a value of this filter", words[i..i + len].join(" ")), None),
                    many => return Outcome::Ambiguous(format!("«{}» fits {}", words[i..i + len].join(" "), many.iter().map(|(k, _)| setters[*k].0.as_str()).collect::<Vec<_>>().join(" / "))),
                },
            };
            let chosen = if not {
                excluded += 1;
                match exclusion(decls, &setters, &filter_type, chosen.0, &chosen.1) {
                    Ok((k, arg, reason)) => {
                        why.extend(reason);
                        values.push(format!("Not{}", capital(chosen.1.rsplit('.').next().unwrap_or(""))));
                        (k, arg)
                    }
                    Err(o) => return o,
                }
            } else {
                values.push(capital(chosen.1.rsplit('.').next().unwrap_or("")));
                chosen
            };
            if set.insert(chosen.0, chosen.1).is_some() {
                return Outcome::Ambiguous(format!("two values for «{}»", setters[chosen.0].0));
            }
            i += len;
            continue;
        }
        // a boolean field by its adjective (`attivi`)
        if let Some(k) = setters.iter().position(|(s, ty)| (ty == "boolean" || ty == "Boolean") && same(s, &en)) {
            let not = negated.contains(&i);
            excluded += usize::from(not);
            why.push((format!("«{w}» read as {} = {}", setters[k].0, !not), 0.95));
            values.push(format!("{}{}", if not { "Not" } else { "" }, capital(&setters[k].0)));
            set.insert(k, (!not).to_string());
            i += 1;
            continue;
        }
        // a word after a field: the values that field takes are the hint
        let hint = pending
            .and_then(|k| decls.class(&setters[k].1))
            .filter(|c| !c.constants.is_empty())
            .map(|c| format!("; {} takes: {}", c.name, c.constants.iter().map(|k| k.to_lowercase()).collect::<Vec<_>>().join(", ")))
            .unwrap_or_default();
        return Outcome::Silent(format!("not understood: «{w}»{hint}"), Some(i));
    }
    if let Some(k) = pending.filter(|_| pending_not) {
        return Outcome::Silent(format!("«{}» is negated and given no value to exclude", setters[k].0), None);
    }
    if excluded < negated.len() {
        return Outcome::Silent("a negation that applies to no value of the filter".into(), None);
    }
    if let Some(k) = pending {
        match fill_missing(ctx, mode, &setters[k], &mut why, &mut params) {
            Ok(v) => {
                set.insert(k, v);
            }
            Err(o) => return o,
        }
    }
    let receiver = ctx.fields.iter().find(|(t, _)| *t == svc.name).map(|(_, n)| n.clone()).unwrap_or_else(|| lower_camel(&svc.name));
    let chain: String = set.iter().map(|(k, v)| format!(".{}({v})", setters[*k].0)).collect();
    let page = if paged { format!(", {}", page_var.unwrap_or_default()) } else { String::new() };
    let call = format!("{receiver}.{}({filter_type}.builder(){chain}.build(){page})", m.0);
    // a delete with nothing to narrow it deletes everything: said, and never offered as sure
    if action == Action::Delete && set.is_empty() {
        why.push(("deletes EVERYTHING: no value narrows it".into(), 0.5));
    }
    if !at_hand {
        why.push((format!("{} is not a field here: it has to be injected", svc.name), 0.85));
    }
    let step = Step {
        expr: call,
        ret: svc.full_returns.get(m_index).cloned().unwrap_or_default(),
        action: Some(action),
        entity: subject_of(&svc.name).iter().map(|w| capital(w)).collect(),
        values,
        params,
        inject: !at_hand,
    };
    Outcome::Expr(step, why)
}

// ---- reading a word that is not quite right ----------------------------------------------------------------------------------

/// Whether the engine knows `w` as written: a verb, a dictionary word, a filler, a word of a class's name, a field, a value.
fn known(decls: &Decls, w: &str) -> bool {
    vocabulary(decls).contains(w)
}

fn vocabulary(decls: &Decls) -> HashSet<String> {
    let mut v: HashSet<String> = HashSet::new();
    v.extend(VERBS.iter().map(|(w, _)| w.to_string()));
    v.extend(WORDS.iter().flat_map(|(a, b)| [a.to_string(), b.to_string()]));
    v.extend(PAGED.iter().chain(FILLERS).chain(NEGATIONS).chain(DISJUNCTIONS).map(|w| w.to_string()));
    for c in decls.classes.values().flatten() {
        v.extend(subwords(&c.name));
        v.extend(c.constants.iter().map(|k| k.to_lowercase().replace('_', "")));
        v.extend(c.fields.iter().map(|f| f.1.to_lowercase()));
        v.extend(c.methods.iter().map(|m| m.0.to_lowercase()));
    }
    v
}

/// Edit distance with adjacent swaps (`lsita` → `lista` is one).
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

enum Fix {
    /// One word it surely is, and how far it was.
    One(String, usize),
    /// Words with different meanings, equally near.
    Many(Vec<String>),
    /// A code (it has digits): never corrected, only suggested.
    Code(Vec<String>),
    None,
}

/// The known word `w` most likely is. Short words are not corrected (too many neighbours), codes are never corrected — `a12`
/// may be a code nobody declared yet, and turning it into `a11` would write the wrong filter without a word of warning.
fn fuzzy(decls: &Decls, w: &str) -> Fix {
    let vocab = vocabulary(decls);
    if w.chars().any(|c| c.is_ascii_digit()) {
        let near: Vec<String> = vocab.iter().filter(|v| v.chars().any(|c| c.is_ascii_digit()) && distance(w, v) == 1).cloned().collect();
        return if near.is_empty() { Fix::None } else { Fix::Code(near) };
    }
    let reach = match w.chars().count() {
        0..=3 => return Fix::None,
        4..=6 => 1,
        _ => 2,
    };
    let mut best: Vec<(usize, &String)> = vocab.iter().filter(|v| v.chars().count() > 3).map(|v| (distance(w, v), v)).filter(|(d, _)| *d <= reach).collect();
    let Some(min) = best.iter().map(|b| b.0).min() else { return Fix::None };
    best.retain(|b| b.0 == min);
    best.sort_by(|a, b| a.1.cmp(b.1));
    // equally near words that mean the same (`inviati`, `inviato` → sent) are one answer
    let meanings: HashSet<String> = best.iter().map(|(_, v)| english(v).trim_end_matches('s').to_string()).collect();
    if meanings.len() == 1 {
        Fix::One(best[0].1.clone(), min)
    } else {
        Fix::Many(best.into_iter().map(|(_, v)| v.clone()).collect())
    }
}

/// The command read as written; when a word stops it, the word it most likely is, at most three times — each correction said
/// and paid for in the confidence.
fn engine_part(decls: &Decls, ctx: &Ctx, words: &[String], stream_close: &str, mode: Mode) -> Outcome {
    let mut words = words.to_vec();
    let mut fixes: Vec<(String, f32)> = Vec::new();
    for _ in 0..4 {
        match run(decls, ctx, &words, stream_close, mode) {
            Outcome::Silent(why, Some(at)) if fixes.len() < 3 => match fuzzy(decls, &words[at]) {
                Fix::One(to, d) => {
                    fixes.push((format!("«{}» read as «{to}»", words[at]), if d == 1 { 0.8 } else { 0.65 }));
                    words[at] = to;
                }
                Fix::Many(options) => return Outcome::Ambiguous(format!("«{}» could be {}", words[at], options.join(" / "))),
                Fix::Code(options) => return Outcome::Silent(format!("{why}; codes are not corrected — did you mean {}?", options.join(" / ")), None),
                Fix::None => return Outcome::Silent(why, None),
            },
            Outcome::Expr(text, mut why) => {
                fixes.extend(why.drain(..));
                return Outcome::Expr(text, fixes);
            }
            other => return other,
        }
    }
    Outcome::Silent("too many words to correct".into(), None)
}

/// A command: one expression, several statements, or a whole method.
fn engine(decls: &Decls, ctx: &Ctx, prompt: &str, stream_close: &str) -> Outcome {
    let mut words: Vec<String> = prompt.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    let method = words.iter().take(3).any(|w| METHOD_WORDS.contains(&w.as_str()));
    if method {
        while words.first().is_some_and(|w| METHOD_WORDS.contains(&w.as_str()) || METHOD_FILLERS.contains(&w.as_str())) {
            words.remove(0);
        }
        if words.is_empty() {
            return Outcome::Silent("a method, but nothing says what it does".into(), None);
        }
    }
    let mode = if method { Mode::Method } else { Mode::Expr };
    let parts = statements_of(&words);
    let mut scope = Ctx { fields: ctx.fields.clone(), vars: ctx.vars.clone() };
    let (mut steps, mut why, mut lines): (Vec<Step>, Vec<(String, f32)>, Vec<String>) = (Vec::new(), Vec::new(), Vec::new());
    let many = parts.len() > 1;
    for (n, part) in parts.iter().enumerate() {
        let label = |what: String| if many { format!("statement {} («{}»): {what}", n + 1, part.join(" ")) } else { what };
        let step = match engine_part(decls, &scope, part, stream_close, mode) {
            Outcome::Expr(step, w) => {
                why.extend(w);
                step
            }
            Outcome::Ambiguous(w) => return Outcome::Ambiguous(label(w)),
            Outcome::Silent(w, _) => return Outcome::Silent(label(w), None),
        };
        let last = n + 1 == parts.len();
        if last && method {
            lines.push(if step.ret == "void" { format!("{};", step.expr) } else { format!("return {};", step.expr) });
        } else if last && !many {
            lines.push(step.expr.clone());
        } else if step.ret == "void" {
            lines.push(format!("{};", step.expr));
        } else {
            let name = variable_for(&step, &scope.vars);
            lines.push(format!("{} {name} = {};", step.ret, step.expr));
            scope.vars.push((step.ret.clone(), name));
        }
        steps.push(step);
    }
    let inject = steps.iter().any(|s| s.inject);
    let mut code = if method {
        let params: Vec<String> = steps.iter().flat_map(|s| s.params.iter()).map(|(t, n)| format!("{t} {n}")).collect();
        let ret = steps.last().map_or(String::new(), |s| s.ret.clone());
        format!("public {ret} {}({}) {{ {} }}", method_name(&steps), params.join(", "), lines.join(" "))
    } else {
        lines.join(" ")
    };
    if inject {
        code.push_str(" [inject]");
    }
    Outcome::Expr(Step { expr: code, ..Default::default() }, why)
}

fn confidence(why: &[(String, f32)]) -> f32 {
    why.iter().map(|w| w.1).product::<f32>() * 100.0
}

/// `mappa messaggi in dto`: a list in scope of the type the words name (or, with no word for it, the list computed last), mapped by
/// a mapper's method to the type the target word names.
fn mapping(decls: &Decls, ctx: &Ctx, words: &[String], stream_close: &str) -> Outcome {
    let mut why: Vec<(String, f32)> = Vec::new();
    let en: Vec<String> = words.iter().map(|w| english(w)).filter(|w| !FILLERS.contains(&w.as_str()) && !VERBS.iter().any(|(v, _)| v == w)).collect();
    let lists: Vec<(String, String)> = ctx.vars.iter().filter_map(|(t, n)| Some((t.strip_prefix("List<")?.strip_suffix('>')?.to_string(), n.clone()))).collect();
    // a list the words name: by its element type or by its own name
    let named: Vec<&(String, String)> = lists
        .iter()
        .filter(|(elem, var)| en.iter().any(|w| same(w, &subwords(elem).join("")) || subwords(var).iter().any(|v| same(v, w))))
        .collect();
    let (elem, var) = match named.as_slice() {
        [one] => (*one).clone(),
        [] => match lists.last() {
            Some(last) if lists.len() == 1 || words.iter().any(|w| w.ends_with("li") || w == "them") => {
                why.push((format!("the list mapped is «{}»", last.1), 0.9));
                last.clone()
            }
            Some(_) => return Outcome::Ambiguous(format!("which list: {}", lists.iter().map(|l| l.1.as_str()).collect::<Vec<_>>().join(" / "))),
            None => return Outcome::Silent("no list in scope to map".into(), None),
        },
        many => {
            // the element type named and one list of it named by its own name decide; otherwise ask
            let by_name: Vec<&&(String, String)> = many.iter().filter(|(_, v)| subwords(v).iter().any(|x| en.iter().any(|w| same(w, x)))).collect();
            match by_name.as_slice() {
                [one] if many.len() > 1 && by_name.len() == 1 && !en.iter().all(|w| subwords(&one.0).iter().any(|e| same(e, w))) => (**one).clone(),
                _ => return Outcome::Ambiguous(format!("which list: {}", many.iter().map(|l| l.1.as_str()).collect::<Vec<_>>().join(" / "))),
            }
        }
    };
    let target: Vec<&String> = en.iter().filter(|w| !same(w, &elem.to_lowercase()) && !subwords(&var).iter().any(|v| same(v, w))).collect();
    let found = decls.classes.values().flatten().find_map(|c| {
        c.methods.iter().find(|m| m.1 == [elem.clone()] && target.iter().any(|t| m.2.to_lowercase().contains(t.as_str()) && m.2 != elem)).map(|m| (c, m))
    });
    let Some((mapper, m)) = found else { return Outcome::Silent("no method turns it into what the command names".into(), None) };
    let Some(field) = ctx.fields.iter().find(|(t, _)| *t == mapper.name).map(|(_, n)| n.clone()) else {
        return Outcome::Silent(format!("{} is not at hand", mapper.name), None);
    };
    let step = Step {
        expr: format!("{var}.stream().map({field}::{}){stream_close}", m.0),
        ret: format!("List<{}>", m.2),
        action: Some(Action::Convert),
        entity: m.2.clone(),
        ..Default::default()
    };
    Outcome::Expr(step, why)
}

// ---- statements and methods --------------------------------------------------------------------------------------------------

/// The name of the variable that holds what `step` returns: `draftMessages`, `sentMessageCount`, `messageDtos`.
fn variable_for(step: &Step, taken: &[(String, String)]) -> String {
    let values: String = step.values.concat();
    let base = if step.action == Some(Action::Convert) {
        format!("{}s", lower_camel(&step.entity))
    } else if step.ret == "long" || step.ret == "int" {
        lower_camel(&format!("{values}{}Count", step.entity))
    } else if step.ret.starts_with("Page<") {
        lower_camel(&format!("{values}{}Page", step.entity))
    } else {
        lower_camel(&format!("{values}{}s", step.entity))
    };
    let mut name = base.clone();
    let mut n = 2;
    while taken.iter().any(|(_, v)| *v == name) {
        name = format!("{base}{n}");
        n += 1;
    }
    name
}

/// The method's name: the verb, the values, the subject, the fields it takes, and what it maps to.
fn method_name(steps: &[Step]) -> String {
    let first = &steps[0];
    let verb = match first.action {
        Some(Action::Count) => "count",
        Some(Action::Delete) => "delete",
        _ => "find",
    };
    let by: Vec<String> = first.params.iter().filter(|(t, _)| t != "Pageable").map(|(_, n)| capital(n)).collect();
    let mut name = format!("{verb}{}{}s", first.values.concat(), first.entity);
    if !by.is_empty() {
        name.push_str(&format!("By{}", by.join("And")));
    }
    if let Some(last) = steps.last().filter(|s| s.action == Some(Action::Convert) && steps.len() > 1) {
        let suffix = last.entity.strip_prefix(&first.entity).filter(|s| !s.is_empty()).unwrap_or(&last.entity);
        name.push_str(&format!("As{suffix}"));
    }
    name
}

/// Splits a command into the commands of its statements: at «poi», «quindi», «then», and at «e»/«and» before a verb; «come X» /
/// «as X» at the end of a request is a mapping to X.
fn statements_of(words: &[String]) -> Vec<Vec<String>> {
    let mut parts: Vec<Vec<String>> = vec![Vec::new()];
    let is_verb = |w: &str| VERBS.iter().any(|(v, _)| *v == w);
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let next_is_verb = words.get(i + 1).is_some_and(|n| is_verb(n));
        if THEN_WORDS.contains(&w) || ((w == "e" || w == "and") && next_is_verb) {
            parts.push(Vec::new());
        } else if (w == "come" || w == "as") && i + 1 < words.len() {
            parts.push(vec!["mappali".to_string(), "in".to_string(), words[i + 1].clone()]);
            i += 1;
        } else {
            parts.last_mut().expect("one part at least").push(words[i].clone());
        }
        i += 1;
    }
    parts.retain(|p| !p.is_empty());
    parts
}

// ---- the run -----------------------------------------------------------------------------------------------------------------

fn sandbox_decls(root: &str) -> Decls {
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    let mut d = Decls::default();
    for f in files {
        let Ok(src) = std::fs::read_to_string(&f) else { continue };
        let Some(tree) = parse_java(&src) else { continue };
        let mut stack = vec![tree.root_node()];
        while let Some(n) = stack.pop() {
            if matches!(n.kind(), "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration") {
                let c = class_of(&n, &src);
                d.classes.entry(c.name.clone()).or_default().push(c);
            }
            stack.extend(kids(&n));
        }
    }
    d
}

/// How the projects close a stream into a list: counts of `.toList()` and of `.collect(Collectors.toList())`, nothing else.
fn stream_close_from(projects: &str) -> (String, usize, usize) {
    let (mut to_list, mut collect) = (0usize, 0usize);
    for root in projects.split(':').filter(|r| !r.is_empty()) {
        let mut files = Vec::new();
        java_files(Path::new(root), &mut files);
        for f in files {
            if let Ok(src) = std::fs::read_to_string(&f) {
                let flat_src = flat(&src);
                to_list += flat_src.matches(").toList()").count();
                collect += flat_src.matches(".collect(Collectors.toList())").count();
            }
        }
    }
    (if collect > to_list { ".collect(Collectors.toList())".into() } else { ".toList()".into() }, to_list, collect)
}

#[test]
#[ignore = "needs the sandbox: see the module docs"]
fn m15_sandbox_commands() {
    let root = env("BENNU_MLB_SANDBOX").unwrap_or_else(|| lab().join("sandbox_commands").to_string_lossy().into_owned());
    let decls = sandbox_decls(&root);
    let (close, to_list, collect) = stream_close_from(&env("BENNU_MLB_PROJECTS").unwrap_or_default());
    eprintln!("stream closing from the projects (counts only): .toList() {to_list}, .collect(Collectors.toList()) {collect} → {close}");
    let prompts = std::fs::read_to_string(Path::new(&root).join("prompts.tsv")).expect("prompts.tsv");
    let mut by_cat: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for line in prompts.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        let (context, prompt, expected, cat) = (cols[0], cols[1], cols[2], cols.get(3).copied().unwrap_or(""));
        let (class, vars) = context.split_once('|').unwrap_or((context, ""));
        let ctx = Ctx {
            fields: decls.class(class).map(|c| c.fields.clone()).unwrap_or_default(),
            vars: vars.split(',').filter(|v| !v.is_empty()).filter_map(|v| v.split_once(':').map(|(n, t)| (t.to_string(), n.to_string()))).collect(),
        };
        let got = engine(&decls, &ctx, prompt, &close);
        let (ok, kind) = match (&got, expected) {
            (Outcome::Expr(e, _), x) if flat(&e.expr) == flat(x) => (true, "right"),
            (Outcome::Ambiguous(_), "AMBIGUOUS") => (true, "asked, as it should"),
            (Outcome::Silent(..), "SILENT") => (true, "silent, as it should"),
            (Outcome::Expr(..), "AMBIGUOUS") | (Outcome::Expr(..), "SILENT") => (false, "WROTE where it should not"),
            (Outcome::Expr(..), _) => (false, "WROTE something else"),
            (Outcome::Ambiguous(_), _) => (false, "asked, needlessly"),
            (Outcome::Silent(..), _) => (false, "silent, missed it"),
        };
        *kinds.entry(kind).or_default() += 1;
        let e = by_cat.entry(cat.to_string()).or_default();
        e.0 += 1;
        e.1 += ok as usize;
        let shown = match &got {
            Outcome::Expr(e, why) if why.is_empty() => format!("{}   [confidence 100%]", e.expr),
            Outcome::Expr(e, why) => format!(
                "{}   [confidence {:.0}%: {}]",
                e.expr,
                confidence(why),
                why.iter().map(|(w, _)| w.as_str()).collect::<Vec<_>>().join("; ")
            ),
            Outcome::Ambiguous(why) => format!("AMBIGUOUS — {why}"),
            Outcome::Silent(why, _) => format!("SILENT — {why}"),
        };
        eprintln!("{} [{cat}] {prompt}\n      → {shown}{}", if ok { "ok  " } else { "MISS" }, if ok { String::new() } else { format!("\n      expected {expected}") });
    }
    eprintln!("\n== outcomes");
    for (k, n) in &kinds {
        eprintln!("  {k:<28} {n}");
    }
    eprintln!("== by category (right / prompts)");
    for (c, (n, ok)) in &by_cat {
        eprintln!("  {c:<30} {ok}/{n}");
    }
    let _ = HashMap::<u8, u8>::new();
}
