//! M12 — short commands that write code, without a model: a grammar, a generic dictionary and the project's index.
//!
//! Three families, each checked against code that exists. The command is **generated from the code** (the inverse of what the
//! parser does), in two forms: **clean** (the words in order) and **noisy** (Italian or English synonyms, the values shuffled,
//! filler words, a plural, odd case) — the noisy form is the one closer to what a person types, and still more regular than a
//! person. The parser reads the command back with a generic dictionary (verbs, conditions, actions, fillers — nothing taken from
//! a project) and anchors every value in the project (its enum constants, its variables, its call shapes, its exceptions), the
//! file of the code being rebuilt left out of everything it learns from. Numbers only.
//!
//! 1. **Filtered search** (`lista fs11 bozza`): a call whose argument is a builder (`X.builder().a(T.K)…build()`). The values are
//!    matched to enum constants, each constant to the setter that takes its type, the call shape to the project's most frequent
//!    one with those setters. Measured: every value in the right setter, and the whole call as written.
//! 2. **Spring Data names** (`cerca ordini per cliente e stato`): the method name rebuilt from the command — action, subject,
//!    conditions, ordering — with the project's own prefix for the action (`find`, `search`, `get`…).
//! 3. **Guards** (`se la lista è vuota lancia eccezione`): an `if` that throws or returns, rebuilt as condition + action, with
//!    the variable found among the method's own and the exception the project usually throws.
//!
//! `BENNU_MLB_PROJECTS=/a:/b cargo test --release -p bennu-be mlbench::m12_commands -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use super::common::*;
use super::m10_templates::{flat, java_files, kids, load, text, Method};
use super::m4_methods::subwords;
use super::m9_grammar::{parse_name, Action};

// ---- the generic dictionary --------------------------------------------------------------------------------------------------

const FIND_WORDS: &[&str] = &["lista", "elenca", "cerca", "trova", "recupera", "list", "find", "search", "get", "fetch"];
const COUNT_WORDS: &[&str] = &["conta", "count", "quanti", "quante"];
const DELETE_WORDS: &[&str] = &["elimina", "cancella", "rimuovi", "delete", "remove"];
const EXISTS_WORDS: &[&str] = &["esiste", "esistono", "exists", "check"];
const FILLERS: &[&str] = &["il", "lo", "la", "i", "gli", "le", "di", "del", "della", "dei", "delle", "in", "con", "per", "a", "da", "un", "una", "tutti", "tutte", "the", "all", "with", "of", "in", "for", "a", "an", "e", "and", "che", "sono", "is", "are"];

pub(super) fn bucket_of_verb(w: &str) -> Option<Action> {
    if FIND_WORDS.contains(&w) {
        Some(Action::Find)
    } else if COUNT_WORDS.contains(&w) {
        Some(Action::Count)
    } else if DELETE_WORDS.contains(&w) {
        Some(Action::Delete)
    } else if EXISTS_WORDS.contains(&w) {
        Some(Action::Exists)
    } else {
        None
    }
}

pub(super) fn words_for(action: Action) -> &'static [&'static str] {
    match action {
        Action::Count => COUNT_WORDS,
        Action::Delete => DELETE_WORDS,
        Action::Exists => EXISTS_WORDS,
        _ => FIND_WORDS,
    }
}

/// A small deterministic generator for the noisy form.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.next() as usize % of.len()]
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

pub(super) fn words(sentence: &str) -> Vec<String> {
    sentence.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// The lexical stem used to compare a word of the command with a word of the code: `comunicazioni` and `comunicazione`, `orders`
/// and `order` meet.
pub(super) fn stem(w: &str) -> String {
    let w = w.to_lowercase();
    for suffix in ["ioni", "ione", "ies", "es", "s", "i", "e", "a", "o"] {
        if w.len() > suffix.len() + 3 {
            if let Some(s) = w.strip_suffix(suffix) {
                return s.to_string();
            }
        }
    }
    w
}

const ROLE_WORDS: &[&str] = &["service", "impl", "controller", "repository", "repo", "dao", "client", "manager", "api", "facade", "adapter", "helper"];

pub(super) fn entity_words(receiver: &str) -> Vec<String> {
    subwords(receiver.rsplit('.').next().unwrap_or(receiver)).into_iter().filter(|w| !ROLE_WORDS.contains(&w.as_str()) && w != "this").collect()
}

// ---- 1. filtered search ------------------------------------------------------------------------------------------------------

struct Call {
    file: usize,
    receiver: String,
    method: String,
    builder: String,
    /// (setter, argument as written)
    setters: Vec<(String, String)>,
    whole: String,
}

/// `T.K` with both an upper-case type and an upper-case constant: an enum value.
pub(super) fn constant(arg: &str) -> Option<(&str, &str)> {
    let (t, k) = arg.trim().rsplit_once('.')?;
    let t = t.rsplit('.').next().unwrap_or(t);
    (t.starts_with(|c: char| c.is_ascii_uppercase()) && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') && !k.is_empty())
        .then_some((t, k))
}

pub(super) fn builder_args(n: &Node, src: &str) -> Option<(String, Vec<(String, String)>)> {
    // `X.builder().a(1).b(2).build()`, read from the outside in
    if n.kind() != "method_invocation" || n.child_by_field_name("name").map(|m| text(src, &m)) != Some("build") {
        return None;
    }
    let mut steps = Vec::new();
    let mut cur = n.child_by_field_name("object")?;
    while cur.kind() == "method_invocation" {
        let name = text(src, &cur.child_by_field_name("name")?).to_string();
        if name == "builder" {
            let owner = text(src, &cur.child_by_field_name("object")?).to_string();
            steps.reverse();
            return Some((owner, steps));
        }
        let args = cur.child_by_field_name("arguments")?;
        let inner = text(src, &args);
        steps.push((name, inner[1..inner.len().saturating_sub(1)].trim().to_string()));
        cur = cur.child_by_field_name("object")?;
    }
    None
}

fn calls_and_enums(root: &str) -> (Vec<Call>, HashMap<String, HashSet<String>>) {
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    files.sort();
    let (mut calls, mut enums): (Vec<Call>, HashMap<String, HashSet<String>>) = Default::default();
    for (fi, f) in files.iter().enumerate() {
        let Ok(src) = std::fs::read_to_string(f) else { continue };
        let Some(tree) = parse_java(&src) else { continue };
        let mut stack = vec![tree.root_node()];
        while let Some(n) = stack.pop() {
            if n.kind() == "enum_declaration" {
                if let (Some(name), Some(body)) = (n.child_by_field_name("name"), n.child_by_field_name("body")) {
                    let set = enums.entry(text(&src, &name).to_string()).or_default();
                    for c in kids(&body).into_iter().filter(|c| c.kind() == "enum_constant") {
                        if let Some(cn) = c.child_by_field_name("name") {
                            set.insert(text(&src, &cn).to_string());
                        }
                    }
                }
            }
            if n.kind() == "method_invocation" {
                if let (Some(name), Some(args)) = (n.child_by_field_name("name"), n.child_by_field_name("arguments")) {
                    for a in kids(&args).into_iter().filter(|a| a.is_named()) {
                        if let Some((builder, setters)) = builder_args(&a, &src) {
                            if setters.iter().any(|(_, v)| constant(v).is_some()) {
                                calls.push(Call {
                                    file: fi,
                                    receiver: n.child_by_field_name("object").map_or(String::new(), |o| text(&src, &o).to_string()),
                                    method: text(&src, &name).to_string(),
                                    builder,
                                    setters: setters.clone(),
                                    whole: flat(text(&src, &n)),
                                });
                            }
                        }
                    }
                }
            }
            stack.extend(kids(&n));
        }
    }
    // constants seen in use count as known values too
    for c in &calls {
        for (_, v) in &c.setters {
            if let Some((t, k)) = constant(v) {
                enums.entry(t.to_string()).or_default().insert(k.to_string());
            }
        }
    }
    (calls, enums)
}

#[derive(Default)]
struct SearchTally {
    n: usize,
    anchored: usize,
    ambiguous: usize,
    slots_right: usize,
    exact: usize,
}

fn family_search(root: &str, rng: &mut Rng, noisy: bool) -> SearchTally {
    let (calls, enums) = calls_and_enums(root);
    // a value's words → the (type, constant) it can be
    let mut values: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (t, ks) in &enums {
        for k in ks {
            values.entry(k.to_lowercase().replace('_', " ")).or_default().push((t.clone(), k.clone()));
        }
    }
    let longest = values.keys().map(|k| k.split(' ').count()).max().unwrap_or(1);
    let mut t = SearchTally::default();
    for target in &calls {
        let others: Vec<&Call> = calls.iter().filter(|c| c.file != target.file).collect();
        // the setter that takes each type, learned from the other files
        let mut setter_of: HashMap<(&str, &str), HashMap<&str, usize>> = HashMap::new();
        for c in &others {
            for (s, v) in &c.setters {
                if let Some((ty, _)) = constant(v) {
                    *setter_of.entry((c.builder.as_str(), ty)).or_default().entry(s.as_str()).or_default() += 1;
                }
            }
        }
        // the command
        let action = parse_name(&target.method).map(|p| p.action).unwrap_or(Action::Find);
        let mut parts: Vec<String> = vec![if noisy { rng.pick(words_for(action)).to_string() } else { words_for(action)[0].to_string() }];
        let entity = entity_words(&target.receiver);
        if !noisy || rng.chance(70) {
            parts.extend(entity.iter().map(|w| if noisy && rng.chance(30) { format!("{w}s") } else { w.clone() }));
        }
        let mut vals: Vec<String> = target.setters.iter().filter_map(|(_, v)| constant(v)).map(|(_, k)| k.to_lowercase().replace('_', " ")).collect();
        if noisy {
            for i in (1..vals.len()).rev() {
                vals.swap(i, rng.next() as usize % (i + 1));
            }
        }
        for v in vals {
            if noisy && rng.chance(40) {
                parts.push(rng.pick(&["in", "con", "di", "with", "of"]).to_string());
            }
            parts.push(if noisy && rng.chance(20) { v.to_uppercase() } else { v });
        }
        let command = parts.join(" ");
        // the parser
        let ws = words(&command);
        let verb = ws.first().and_then(|w| bucket_of_verb(w));
        let mut matched: Vec<Vec<(String, String)>> = Vec::new();
        let mut used = vec![false; ws.len()];
        used[0] = verb.is_some();
        let mut i = 1;
        while i < ws.len() {
            let hit = (1..=longest.min(ws.len() - i)).rev().find_map(|len| values.get(&ws[i..i + len].join(" ")).map(|v| (len, v.clone())));
            match hit {
                Some((len, v)) => {
                    matched.push(v);
                    used[i..i + len].iter_mut().for_each(|u| *u = true);
                    i += len;
                }
                None => i += 1,
            }
        }
        let known_entities: HashSet<String> = others.iter().flat_map(|c| entity_words(&c.receiver)).map(|w| stem(&w)).collect();
        let named_entity: Vec<String> = ws.iter().enumerate().filter(|(k, w)| !used[*k] && known_entities.contains(&stem(w))).map(|(_, w)| stem(w)).collect();
        for (k, w) in ws.iter().enumerate() {
            if !used[k] && (FILLERS.contains(&w.as_str()) || known_entities.contains(&stem(w))) {
                used[k] = true;
            }
        }
        t.n += 1;
        t.anchored += used.iter().all(|u| *u) as usize;
        t.ambiguous += matched.iter().any(|m| m.len() > 1) as usize;
        // the shape: the other files' calls of the same action (and entity, when named) whose setters take the values' types
        let shapes: Vec<&&Call> = others
            .iter()
            .filter(|c| parse_name(&c.method).map(|p| p.action).unwrap_or(Action::Find) == verb.unwrap_or(Action::Find))
            .filter(|c| named_entity.is_empty() || entity_words(&c.receiver).iter().any(|w| named_entity.contains(&stem(w))))
            .collect();
        // (setters the command did not name, how often the shape is written, call, builder, setters filled)
        let mut best: Option<(usize, usize, String, String, Vec<(String, String)>)> = None;
        let mut by_shape: BTreeMap<String, (usize, &Call)> = BTreeMap::new();
        for c in &shapes {
            let key = format!("{}|{}|{}|{}", c.receiver, c.method, c.builder, c.setters.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(","));
            by_shape.entry(key).or_insert((0, c)).0 += 1;
        }
        for (_, (count, c)) in &by_shape {
            // every value to a setter of this shape that takes its type; a value no setter takes rules the shape out
            let mut filled: Vec<(String, String)> = c.setters.clone();
            let mut ok = true;
            for cands in &matched {
                let place = cands.iter().find_map(|(ty, k)| {
                    let setter = setter_of.get(&(c.builder.as_str(), ty.as_str()))?.iter().max_by_key(|(_, n)| **n)?.0;
                    filled.iter().position(|(s, _)| s == setter).map(|p| (p, format!("{ty}.{k}")))
                });
                match place {
                    Some((p, v)) => filled[p].1 = v,
                    None => ok = false,
                }
            }
            let extra = c.setters.len().saturating_sub(matched.len());
            if ok && best.as_ref().is_none_or(|b| extra < b.0 || (extra == b.0 && *count > b.1)) {
                best = Some((extra, *count, c.receiver.clone() + "." + &c.method, c.builder.clone(), filled));
            }
        }
        if let Some((_, _, call, builder, filled)) = best {
            let want: HashSet<(String, String)> = target.setters.iter().filter(|(_, v)| constant(v).is_some()).map(|(s, v)| (s.clone(), flat(v))).collect();
            let got: HashSet<(String, String)> = filled.iter().filter(|(_, v)| constant(v).is_some()).map(|(s, v)| (s.clone(), flat(v))).collect();
            t.slots_right += want.is_subset(&got) as usize;
            let text = format!("{call}({builder}.builder(){}.build())", filled.iter().map(|(s, v)| format!(".{s}({v})")).collect::<String>());
            t.exact += (flat(&text) == target.whole) as usize;
        }
    }
    t
}

// ---- 2. Spring Data names ----------------------------------------------------------------------------------------------------

fn capital(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[derive(Default)]
struct NameTally {
    readable: usize,
    n: usize,
    exact: usize,
    exact_ignoring_case: usize,
}

fn family_names(methods: &[Method], rng: &mut Rng, noisy: bool) -> NameTally {
    let mut t = NameTally::default();
    for m in methods {
        let Some(p) = parse_name(&m.name) else { continue };
        if p.conds.is_empty() || !matches!(p.action, Action::Find | Action::Count | Action::Exists | Action::Delete) || !p.modifiers.is_empty() {
            continue;
        }
        t.readable += 1;
        // only names the grammar can say back exactly: `prefix Subject By A And B OrderBy C`
        let prefix = subwords(&m.name)[0].clone();
        let rebuild = |prefix: &str, subject: &[String], conds: &[Vec<String>], order: &[String]| {
            let cap = |ws: &[String]| ws.iter().map(|w| capital(w)).collect::<String>();
            let mut s = format!("{prefix}{}By{}", cap(subject), conds.iter().map(|c| cap(c)).collect::<Vec<_>>().join("And"));
            if !order.is_empty() {
                s.push_str(&format!("OrderBy{}", cap(order)));
            }
            s
        };
        if rebuild(&prefix, &p.subject, &p.conds, &p.order) != m.name {
            continue;
        }
        t.n += 1;
        // the command
        let verb = if noisy { rng.pick(words_for(p.action)) } else { words_for(p.action)[0] };
        let by = if noisy { rng.pick(&["per", "by", "con"]) } else { "per" };
        let and = if noisy { rng.pick(&["e", "and"]) } else { "e" };
        let mut command = format!("{verb} {}", p.subject.join(" "));
        if noisy && rng.chance(30) {
            command = format!("{verb} tutti i {}", p.subject.join(" "));
        }
        command.push_str(&format!(" {by} {}", p.conds.iter().map(|c| c.join(" ")).collect::<Vec<_>>().join(&format!(" {and} "))));
        if !p.order.is_empty() {
            command.push_str(&format!(" {} {}", if noisy { rng.pick(&["ordinati per", "order by", "ordered by"]) } else { "ordinati per" }, p.order.join(" ")));
        }
        // the parser
        let ws = words(&command);
        let Some(action) = ws.first().and_then(|w| bucket_of_verb(w)) else { continue };
        let rest: Vec<&str> = ws[1..].iter().map(String::as_str).filter(|w| !["tutti", "tutte", "i", "le", "gli", "all", "the"].contains(w)).collect();
        let by_at = rest.iter().position(|w| ["per", "by", "con"].contains(w)).unwrap_or(rest.len());
        let order_at = rest.windows(2).position(|p| (p[0] == "ordinati" || p[0] == "ordered" || p[0] == "order") && (p[1] == "per" || p[1] == "by")).unwrap_or(rest.len());
        let subject: Vec<String> = rest[..by_at].iter().map(|w| w.to_string()).collect();
        let cond_words = &rest[(by_at + 1).min(order_at)..order_at];
        let conds: Vec<Vec<String>> = cond_words.split(|w| *w == "e" || *w == "and").filter(|c| !c.is_empty()).map(|c| c.iter().map(|w| w.to_string()).collect()).collect();
        let order: Vec<String> = rest.get(order_at + 2..).unwrap_or(&[]).iter().map(|w| w.to_string()).collect();
        // the project's own prefix for that action, from the other files
        let mut prefixes: HashMap<String, usize> = HashMap::new();
        for o in methods.iter().filter(|o| o.file != m.file) {
            if parse_name(&o.name).is_some_and(|q| q.action == action && !q.conds.is_empty()) {
                *prefixes.entry(subwords(&o.name)[0].clone()).or_default() += 1;
            }
        }
        let prefix = prefixes.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))).map(|p| p.0).unwrap_or_else(|| "find".into());
        let got = rebuild(&prefix, &subject, &conds, &order);
        t.exact += (got == m.name) as usize;
        t.exact_ignoring_case += (got.to_lowercase() == m.name.to_lowercase()) as usize;
    }
    t
}

// ---- 3. guards ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Cond {
    Null(String),
    NotNull(String),
    Empty(String),
    NotEmpty(String),
    SizeGt(String, String),
}

fn cond_of(stmt: &str) -> Option<(Cond, Option<String>)> {
    let s = stmt.trim();
    let open = s.strip_prefix("if")?.trim_start().strip_prefix('(')?;
    let mut depth = 1;
    let end = open.char_indices().find(|(_, c)| {
        depth += match c { '(' => 1, ')' => -1, _ => 0 };
        depth == 0
    })?.0;
    let c = open[..end].replace(' ', "");
    let rest = &open[end + 1..];
    let var = |v: &str| v.chars().all(|ch| ch.is_alphanumeric() || ch == '_') && v.starts_with(|ch: char| ch.is_ascii_lowercase());
    let cond = if let Some(v) = c.strip_suffix("==null").filter(|v| var(v)) {
        Cond::Null(v.into())
    } else if let Some(v) = c.strip_suffix("!=null").filter(|v| var(v)) {
        Cond::NotNull(v.into())
    } else if let Some(v) = c.strip_prefix('!').and_then(|x| x.strip_suffix(".isEmpty()")).filter(|v| var(v)) {
        Cond::NotEmpty(v.into())
    } else if let Some(v) = c.strip_suffix(".isEmpty()").filter(|v| var(v)) {
        Cond::Empty(v.into())
    } else if let Some((v, n)) = c.split_once(".size()>").filter(|(v, n)| var(v) && n.chars().all(|ch| ch.is_ascii_digit()) && !n.is_empty()) {
        Cond::SizeGt(v.into(), n.into())
    } else {
        return None;
    };
    let throws = rest.split_once("throw new ").map(|(_, t)| t.chars().take_while(|ch| ch.is_alphanumeric() || *ch == '_').collect::<String>());
    if throws.is_none() && !rest.contains("return") {
        return None;
    }
    Some((cond, throws))
}

fn render(c: &Cond) -> String {
    match c {
        Cond::Null(v) => format!("{v}==null"),
        Cond::NotNull(v) => format!("{v}!=null"),
        Cond::Empty(v) => format!("{v}.isEmpty()"),
        Cond::NotEmpty(v) => format!("!{v}.isEmpty()"),
        Cond::SizeGt(v, n) => format!("{v}.size()>{n}"),
    }
}

#[derive(Default)]
struct GuardTally {
    n: usize,
    cond: usize,
    variable_ambiguous: usize,
    throws: usize,
    exception: usize,
}

fn family_guards(methods: &[Method], rng: &mut Rng, noisy: bool) -> GuardTally {
    let mut t = GuardTally::default();
    // the exceptions guards throw, by file, to leave one out
    let mut thrown: Vec<(usize, String)> = Vec::new();
    for m in methods {
        for s in &m.statements {
            if let Some((_, Some(e))) = cond_of(s) {
                thrown.push((m.file, e));
            }
        }
    }
    for m in methods {
        let scope: Vec<String> = m.params.iter().map(|p| p.1.clone()).chain(m.statements.iter().filter_map(|s| super::m78_shared::declaration(s).map(|d| d.1))).collect();
        for s in &m.statements {
            let Some((cond, exc)) = cond_of(s) else { continue };
            t.n += 1;
            // the command
            let (v, what) = match &cond {
                Cond::Null(v) => (v, if noisy { rng.pick(&["è null", "è nullo", "is null", "manca"]).to_string() } else { "è null".into() }),
                Cond::NotNull(v) => (v, if noisy { rng.pick(&["non è null", "is not null", "c'è"]).to_string() } else { "non è null".into() }),
                Cond::Empty(v) => (v, if noisy { rng.pick(&["è vuota", "è vuoto", "is empty", "non ha elementi"]).to_string() } else { "è vuota".into() }),
                Cond::NotEmpty(v) => (v, if noisy { rng.pick(&["non è vuota", "is not empty", "ha elementi"]).to_string() } else { "non è vuota".into() }),
                Cond::SizeGt(v, n) => (v, format!("{} {n}", if noisy { rng.pick(&["ha più di", "sono più di", "has more than", "supera"]) } else { "ha più di" })),
            };
            let mut vwords = subwords(v);
            if noisy && vwords.len() > 1 && rng.chance(40) {
                vwords = vec![vwords.last().cloned().unwrap_or_default()];
            }
            let action = if exc.is_some() { if noisy { rng.pick(&["lancia eccezione", "throw", "errore"]) } else { "lancia eccezione" } } else if noisy { rng.pick(&["ritorna", "return", "esci"]) } else { "ritorna" };
            let command = format!("{} {} {what} {action}", if noisy { rng.pick(&["se", "if", "quando"]) } else { "se" }, vwords.join(" "));
            // the parser: the condition from the dictionary, the variable among the method's, the action
            let ws = words(&command);
            let has = |p: &[&str]| ws.windows(p.len()).any(|w| w.iter().map(String::as_str).eq(p.iter().copied()));
            let negated = has(&["non"]) || has(&["not"]) || has(&["c"]) || has(&["ha", "elementi"]);
            let number = ws.iter().find(|w| w.chars().all(|c| c.is_ascii_digit())).cloned();
            let candidates: Vec<&String> = scope.iter().filter(|name| {
                let sw: Vec<String> = subwords(name).iter().map(|w| stem(w)).collect();
                ws.iter().filter(|w| sw.contains(&stem(w))).count() > 0
            }).collect();
            if candidates.len() > 1 {
                t.variable_ambiguous += 1;
            }
            let Some(var) = candidates.iter().max_by_key(|n| subwords(n).len()).map(|v| v.to_string()) else { continue };
            let got = if number.is_some() && (has(&["più"]) || has(&["more"]) || has(&["supera"])) {
                Cond::SizeGt(var, number.unwrap_or_default())
            } else if has(&["null"]) || has(&["nullo"]) || has(&["manca"]) || has(&["c"]) {
                if negated { Cond::NotNull(var) } else { Cond::Null(var) }
            } else if negated {
                Cond::NotEmpty(var)
            } else {
                Cond::Empty(var)
            };
            t.cond += (render(&got) == render(&cond)) as usize;
            let throws = has(&["lancia"]) || has(&["throw"]) || has(&["errore"]);
            t.throws += (throws == exc.is_some()) as usize;
            if let Some(e) = &exc {
                let mut freq: HashMap<&str, usize> = HashMap::new();
                for (f, x) in thrown.iter().filter(|(f, _)| *f != m.file) {
                    let _ = f;
                    *freq.entry(x.as_str()).or_default() += 1;
                }
                let usual = freq.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0))).map(|x| x.0.to_string());
                t.exception += (usual.as_deref() == Some(e.as_str())) as usize;
            }
        }
    }
    t
}

fn pct(x: usize, n: usize) -> f64 {
    if n == 0 { 0.0 } else { 100.0 * x as f64 / n as f64 }
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m12_short_commands() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    for root in projects.split(':').filter(|r| !r.is_empty()) {
        let label = Path::new(root).file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        let methods = load(root);
        eprintln!("\n================ {label}");
        for noisy in [false, true] {
            let form = if noisy { "noisy" } else { "clean" };
            let mut rng = Rng(7);
            let s = family_search(root, &mut rng, noisy);
            eprintln!(
                "  1 search [{form}]  calls {:>5} | every word anchored {:>5.1}% | a value of two types {:>5.1}% | values in the right setters {:>5.1}% | whole call exact {:>5.1}%",
                s.n, pct(s.anchored, s.n), pct(s.ambiguous, s.n), pct(s.slots_right, s.n), pct(s.exact, s.n)
            );
            let n = family_names(&methods, &mut rng, noisy);
            eprintln!(
                "  2 names  [{form}]  names {:>5} (of {} readable) | name exact {:>5.1}% | ignoring case {:>5.1}%",
                n.n, n.readable, pct(n.exact, n.n), pct(n.exact_ignoring_case, n.n)
            );
            let g = family_guards(&methods, &mut rng, noisy);
            eprintln!(
                "  3 guards [{form}]  guards {:>5} | condition exact {:>5.1}% | variable ambiguous {:>5.1}% | throw/return right {:>5.1}% | usual exception right {:>5.1}%",
                g.n, pct(g.cond, g.n), pct(g.variable_ambiguous, g.n), pct(g.throws, g.n), pct(g.exception, g.n)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guard_is_read_into_its_condition_and_what_it_throws() {
        let (c, e) = cond_of("if (items.size() > 10) {\n throw new TooMany(\"x\");\n}").unwrap();
        assert_eq!(c, Cond::SizeGt("items".into(), "10".into()));
        assert_eq!(e.as_deref(), Some("TooMany"));
        assert_eq!(cond_of("if (order == null) return;").unwrap().0, Cond::Null("order".into()));
        assert!(cond_of("if (a.b().c()) return;").is_none());
    }

    #[test]
    fn an_enum_constant_is_told_from_a_plain_argument() {
        assert_eq!(constant("Status.DRAFT"), Some(("Status", "DRAFT")));
        assert_eq!(constant("com.x.Status.IN_PROGRESS"), Some(("Status", "IN_PROGRESS")));
        assert!(constant("status").is_none());
        assert!(constant("Status.draft()").is_none());
    }

    #[test]
    fn the_words_of_a_command_meet_the_words_of_the_code() {
        assert_eq!(stem("orders"), stem("order"));
        assert_eq!(bucket_of_verb("lista"), Some(Action::Find));
        assert_eq!(entity_words("orderService"), vec!["order".to_string()]);
    }
}
