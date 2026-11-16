//! M13 — an index of the project's own expressions, searched with a short command: worth building?
//!
//! **The index.** Every significant expression of the project (a call chain of two steps or more, a call with a builder, an
//! expression with three calls or more; logging and `this.` left out) becomes a template: variables → `V`, strings → `S`, numbers
//! → `N`, enum constants → `K` (their type kept). **Strict** keeps the members called and the types; **loose** turns them into `M`
//! and `T`. Each expression gets tags computed from it, nothing written by hand: the words of the members it calls, of the types
//! it names, of the variable it starts from, the values of its constants.
//!
//! **The merger.** Expressions with the same strict template are one entry: their count adds up, their tags are united, the
//! values seen in each constant slot are kept. Entries with the same loose template are **variants** of each other: the same
//! shape with other members — "this one, done another way".
//!
//! **The command.** For a held-out expression (its file left out of the index) a short command is made from **part** of its tags
//! (two to four words; when it has constants, at least one of their values), each word possibly given in Italian through a
//! generic dictionary, with filler words. The command is read back to tags (dictionary, stems), the entries are ranked by the
//! tags they share weighted by rarity, and by how often they are written; the values of the command go into the constant slots
//! of their type.
//!
//! **Three indexes compared:** raw (every occurrence on its own), merged, merged with variants (the best entry, then its
//! variants, then the next entries). Measured: the right entry among the first 3 (shape right, variables aside), the same with
//! the command's values in the right slots, the right loose shape among the first 3 (members to change), and, with a floor on
//! the score, how often the index stays silent and how often what it offers is right. Numbers only.
//!
//! `BENNU_MLB_PROJECTS=/a:/b cargo test --release -p bennu-be m13_expression_index -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use super::common::*;
use super::m10_templates::{java_files, kids, text};
use super::m4_methods::subwords;

// ---- expressions -------------------------------------------------------------------------------------------------------------

struct Expr {
    file: usize,
    strict: String,
    loose: String,
    /// The constants in order: (type, constant).
    constants: Vec<(String, String)>,
    tags: Vec<String>,
}

fn toks(s: &str) -> Vec<&str> {
    crate::flc_ngram::tokens(s)
}

const KEYWORDS: &[&str] = &["new", "this", "super", "null", "true", "false", "return", "instanceof", "var", "final", "class"];

/// The template of an expression, and its constants. `loose` also forgets members and types.
pub(super) fn template(expr: &str, loose: bool) -> (String, Vec<(String, String)>) {
    let t = toks(expr);
    let (mut out, mut constants) = (Vec::with_capacity(t.len()), Vec::new());
    let mut i = 0;
    while i < t.len() {
        let w = t[i];
        let b = w.as_bytes()[0];
        // after `this.` the name is a field: a variable for the template, not a member
        let after_dot = i > 0 && t[i - 1] == "." && !(i >= 2 && t[i - 2] == "this");
        let call = t.get(i + 1) == Some(&"(");
        // `this.` is noise: the same expression is written with and without it
        if w == "this" && t.get(i + 1) == Some(&".") {
            i += 2;
            continue;
        }
        let word = if b == b'"' || b == b'\'' {
            "S".to_string()
        } else if b.is_ascii_digit() {
            "N".to_string()
        } else if !(b.is_ascii_alphabetic() || b == b'_' || b == b'$') || KEYWORDS.contains(&w) {
            w.to_string()
        } else if after_dot && w.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') && w.len() > 1 && i >= 2 && t[i - 2].starts_with(|c: char| c.is_ascii_uppercase()) {
            constants.push((t[i - 2].to_string(), w.to_string()));
            "K".to_string()
        } else if after_dot || call {
            if loose && !call { "M".into() } else if loose { "M".into() } else { w.to_string() }
        } else if b.is_ascii_uppercase() {
            if loose { "T".into() } else { w.to_string() }
        } else {
            "V".to_string()
        };
        out.push(word);
        i += 1;
    }
    (out.join(" "), constants)
}

/// Tags of an expression: what it calls, the types it names, the variable it starts from, the values of its constants.
pub(super) fn tags_of(expr: &str, constants: &[(String, String)]) -> Vec<String> {
    let t = toks(expr);
    let mut out: Vec<String> = Vec::new();
    for (i, w) in t.iter().enumerate() {
        let b = w.as_bytes()[0];
        if !(b.is_ascii_alphabetic()) || KEYWORDS.contains(w) {
            continue;
        }
        let after_dot = i > 0 && t[i - 1] == ".";
        let is_const = w.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if is_const && after_dot {
            continue;
        }
        let first = i == 0 || (!after_dot && b.is_ascii_lowercase());
        if after_dot || b.is_ascii_uppercase() || first {
            out.extend(subwords(w));
        }
    }
    for (_, k) in constants {
        out.push(k.to_lowercase().replace('_', ""));
    }
    out.sort();
    out.dedup();
    out
}

/// The calls of an expression, outside any parentheses or inside: how much it does.
pub(super) fn calls(expr: &str) -> usize {
    let t = toks(expr);
    (0..t.len()).filter(|&i| t.get(i + 1) == Some(&"(") && t[i].as_bytes()[0].is_ascii_alphabetic() && !KEYWORDS.contains(&t[i])).count()
}

pub(super) fn is_logging(expr: &str) -> bool {
    let root = expr.trim_start_matches("this.").split(['.', '(']).next().unwrap_or("");
    ["log", "logger", "LOG", "LOGGER", "Log", "System"].contains(&root)
}

fn expressions_in(src: &str, file: usize, out: &mut Vec<Expr>) {
    let Some(tree) = parse_java(src) else { return };
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let expr: Option<Node> = match n.kind() {
            "expression_statement" | "return_statement" => kids(&n).into_iter().find(|k| k.is_named()),
            "variable_declarator" => n.child_by_field_name("value"),
            _ => None,
        };
        if let Some(e) = expr {
            let s = text(src, &e);
            if s.len() >= 25 && s.len() <= 400 && calls(s) >= 2 && !is_logging(s) && !s.contains('{') {
                let (strict, constants) = template(s, false);
                let (loose, _) = template(s, true);
                let tags = tags_of(s, &constants);
                out.push(Expr { file, strict, loose, constants, tags });
            }
        }
        stack.extend(kids(&n));
    }
}

fn load_exprs(root: &str) -> Vec<Expr> {
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    files.sort();
    let mut out = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if let Ok(src) = std::fs::read_to_string(f) {
            expressions_in(&src, i, &mut out);
        }
    }
    out
}

// ---- the command's words -----------------------------------------------------------------------------------------------------

/// English word of the code → Italian words a person might type for it. Generic, nothing from a project.
const ITALIAN: &[(&str, &[&str])] = &[
    ("find", &["trova", "cerca"]), ("search", &["cerca", "ricerca"]), ("list", &["lista", "elenco"]), ("get", &["prendi", "recupera"]),
    ("save", &["salva"]), ("delete", &["elimina", "cancella"]), ("remove", &["rimuovi"]), ("count", &["conta"]), ("map", &["mappa", "converti"]),
    ("filter", &["filtra"]), ("build", &["costruisci"]), ("create", &["crea"]), ("update", &["aggiorna"]), ("send", &["invia"]),
    ("validate", &["valida"]), ("sort", &["ordina"]), ("group", &["raggruppa"]), ("collect", &["raccogli"]), ("page", &["pagina", "paginata"]),
    ("all", &["tutti"]), ("first", &["primo"]), ("by", &["per"]), ("status", &["stato"]), ("type", &["tipo"]), ("date", &["data"]),
    ("user", &["utente"]), ("order", &["ordine"]), ("name", &["nome"]), ("code", &["codice"]), ("value", &["valore"]), ("check", &["controlla"]),
    ("load", &["carica"]), ("read", &["leggi"]), ("write", &["scrivi"]), ("add", &["aggiungi"]), ("set", &["imposta"]), ("to", &["a", "in"]),
];
pub(super) const FILLERS: &[&str] = &["il", "la", "le", "i", "di", "del", "della", "in", "con", "per", "the", "a", "of", "with", "e", "and", "tutte", "che"];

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

/// A command word read back to the stems of code words it can stand for.
pub(super) fn read_word(w: &str) -> Vec<String> {
    let w = w.to_lowercase();
    let mut out: Vec<String> = ITALIAN.iter().filter(|(_, it)| it.contains(&w.as_str())).map(|(en, _)| stem(en)).collect();
    out.push(stem(&w));
    out
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n.max(1)
    }
}

/// A short command made from part of the expression's tags.
fn command_for(e: &Expr, rng: &mut Rng) -> String {
    let values: Vec<String> = e.constants.iter().map(|(_, k)| k.to_lowercase().replace('_', "")).collect();
    let mut words: Vec<String> = e.tags.iter().filter(|t| !values.contains(t) && t.len() > 2).cloned().collect();
    for i in (1..words.len()).rev() {
        words.swap(i, rng.below(i + 1));
    }
    let take = 2 + rng.below(3);
    let mut chosen: Vec<String> = words.into_iter().take(take).collect();
    if !values.is_empty() {
        chosen.push(values[rng.below(values.len())].clone());
        if values.len() > 1 && rng.below(2) == 0 {
            chosen.push(values[rng.below(values.len())].clone());
        }
    }
    let mut out = Vec::new();
    for w in chosen {
        if rng.below(3) == 0 {
            out.push(FILLERS[rng.below(FILLERS.len())].to_string());
        }
        let italian = ITALIAN.iter().find(|(en, _)| *en == w).map(|(_, it)| it[rng.below(it.len())]);
        out.push(match italian {
            Some(it) if rng.below(2) == 0 => it.to_string(),
            _ => w,
        });
    }
    out.join(" ")
}

// ---- the index ---------------------------------------------------------------------------------------------------------------

struct Entry {
    strict: String,
    loose: String,
    /// The expressions merged here, by index.
    members: Vec<usize>,
}

/// One candidate as the three indexes rank it.
#[derive(Clone)]
struct Ranked {
    strict: String,
    loose: String,
    /// constant type → the values seen in that slot
    score: f64,
}

#[derive(Default)]
struct Tally {
    n: usize,
    top1: usize,
    top3: usize,
    top3_values: usize,
    top3_loose: usize,
    silent: usize,
    offered_right: usize,
    offered: usize,
}

impl Tally {
    fn line(&self, label: &str) -> String {
        let p = |x: usize, n: usize| if n == 0 { 0.0 } else { 100.0 * x as f64 / n as f64 };
        format!(
            "{label:<22} n {:>5} | right entry: top1 {:>5.1}% top3 {:>5.1}% | top3 with the values in place {:>5.1}% | right loose shape in top3 {:>5.1}% | with a floor: silent {:>5.1}%, right when offered {:>5.1}%",
            self.n, p(self.top1, self.n), p(self.top3, self.n), p(self.top3_values, self.n), p(self.top3_loose, self.n), p(self.silent, self.n), p(self.offered_right, self.offered)
        )
    }
}

fn evaluate(exprs: &[Expr], label: &str) {
    // the merged index: one entry per strict template; variants: entries sharing a loose template
    let mut entries: Vec<Entry> = Vec::new();
    let mut by_strict: HashMap<&str, usize> = HashMap::new();
    for (i, e) in exprs.iter().enumerate() {
        let k = *by_strict.entry(&e.strict).or_insert_with(|| {
            entries.push(Entry { strict: e.strict.clone(), loose: e.loose.clone(), members: Vec::new() });
            entries.len() - 1
        });
        entries[k].members.push(i);
    }
    let mut families: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, en) in entries.iter().enumerate() {
        families.entry(&en.loose).or_default().push(k);
    }
    // tag → expressions (stems), and document frequency for the weights
    let mut postings: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, e) in exprs.iter().enumerate() {
        for t in &e.tags {
            postings.entry(stem(t)).or_default().push(i);
        }
    }
    let n_docs = exprs.len() as f64;
    let idf = |t: &str| postings.get(t).map_or(0.0, |p| (n_docs / p.len() as f64).ln());
    // every known constant, by value, to put the command's values back
    let mut constants_by_value: HashMap<String, HashSet<String>> = HashMap::new();
    for e in exprs {
        for (ty, k) in &e.constants {
            constants_by_value.entry(k.to_lowercase().replace('_', "")).or_default().insert(ty.clone());
        }
    }
    let entry_of: Vec<usize> = {
        let mut v = vec![0; exprs.len()];
        for (k, en) in entries.iter().enumerate() {
            for &i in &en.members {
                v[i] = k;
            }
        }
        v
    };

    let repeated = exprs.iter().filter(|e| entries[by_strict[e.strict.as_str()]].members.iter().any(|&j| exprs[j].file != e.file)).count();
    let family_repeat = exprs.iter().filter(|e| families[e.loose.as_str()].iter().flat_map(|&k| &entries[k].members).any(|&j| exprs[j].file != e.file)).count();
    eprintln!(
        "\n== {label}: {} expressions → {} merged entries ({:.1} per entry), {} loose families | the same expression in another file: {:.1}% | the same shape in another file: {:.1}%",
        exprs.len(),
        entries.len(),
        exprs.len() as f64 / entries.len().max(1) as f64,
        families.len(),
        100.0 * repeated as f64 / exprs.len().max(1) as f64,
        100.0 * family_repeat as f64 / exprs.len().max(1) as f64
    );

    let wanted = env_num("BENNU_MLB_N", 1500);
    let stride = (exprs.len() / wanted.max(1)).max(1);
    let mut rng = Rng(11);
    let (mut raw, mut merged, mut variants) = (Tally::default(), Tally::default(), Tally::default());
    let mut floor_samples: Vec<(f64, bool)> = Vec::new();
    for (ti, target) in exprs.iter().enumerate().step_by(stride).take(wanted) {
        // only targets whose shape exists elsewhere can be found at all; the others are counted as the ceiling's complement
        let command = command_for(target, &mut rng);
        let words: Vec<String> = command.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        let query: HashSet<String> = words.iter().filter(|w| !FILLERS.contains(&w.as_str())).flat_map(|w| read_word(w)).collect();
        let values: Vec<(String, HashSet<String>)> = words.iter().filter_map(|w| constants_by_value.get(w).map(|tys| (w.clone(), tys.clone()))).collect();
        // score of every expression of the other files that shares a tag
        let mut per_expr: HashMap<usize, f64> = HashMap::new();
        for q in &query {
            let w = idf(q);
            for &i in postings.get(q).into_iter().flatten() {
                if exprs[i].file != target.file {
                    *per_expr.entry(i).or_default() += w;
                }
            }
        }
        // a command value matches an expression when it holds a constant of that value's type
        for (i, s) in per_expr.iter_mut() {
            let tys: HashSet<&str> = exprs[*i].constants.iter().map(|(t, _)| t.as_str()).collect();
            let fit = values.iter().filter(|(_, vt)| vt.iter().any(|t| tys.contains(t.as_str()))).count();
            *s += fit as f64 * 2.0;
        }
        // raw: occurrences ranked on their own (ties: the most repeated shape)
        let mut raw_list: Vec<(usize, f64)> = per_expr.iter().map(|(&i, &s)| (i, s)).collect();
        raw_list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let raw_ranked: Vec<Ranked> = raw_list.iter().take(3).map(|&(i, s)| Ranked { strict: exprs[i].strict.clone(), loose: exprs[i].loose.clone(), score: s }).collect();
        // merged: an entry scores its best member plus how often it is written elsewhere
        let mut per_entry: HashMap<usize, (f64, usize)> = HashMap::new();
        for (&i, &s) in &per_expr {
            let e = per_entry.entry(entry_of[i]).or_insert((0.0, 0));
            e.0 = e.0.max(s);
            e.1 += 1;
        }
        let mut merged_list: Vec<(usize, f64)> = per_entry.iter().map(|(&k, &(s, n))| (k, s + (n as f64).ln_1p() * 0.5)).collect();
        merged_list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let merged_ranked: Vec<Ranked> = merged_list.iter().take(3).map(|&(k, s)| Ranked { strict: entries[k].strict.clone(), loose: entries[k].loose.clone(), score: s }).collect();
        // with variants: the best entry, then the best-scored entries of its loose family, then the next entries
        let mut var_ranked: Vec<Ranked> = Vec::new();
        if let Some(&(best, s)) = merged_list.first() {
            var_ranked.push(Ranked { strict: entries[best].strict.clone(), loose: entries[best].loose.clone(), score: s });
            let scores: HashMap<usize, f64> = merged_list.iter().copied().collect();
            let mut fam: Vec<(usize, f64)> = families[entries[best].loose.as_str()]
                .iter()
                .filter(|&&k| k != best && entries[k].members.iter().any(|&j| exprs[j].file != target.file))
                .map(|&k| (k, scores.get(&k).copied().unwrap_or(0.0) + (entries[k].members.len() as f64).ln_1p() * 0.1))
                .collect();
            fam.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            for (k, s) in fam.into_iter().take(1) {
                var_ranked.push(Ranked { strict: entries[k].strict.clone(), loose: entries[k].loose.clone(), score: s });
            }
            for &(k, s) in merged_list.iter().skip(1) {
                if var_ranked.len() >= 3 {
                    break;
                }
                if !var_ranked.iter().any(|r| r.strict == entries[k].strict) {
                    var_ranked.push(Ranked { strict: entries[k].strict.clone(), loose: entries[k].loose.clone(), score: s });
                }
            }
        }
        // the command's values in place: every constant of the target is among the command's values or its type has one value
        let values_ok = target.constants.iter().all(|(ty, k)| {
            let v = k.to_lowercase().replace('_', "");
            words.contains(&v) || values.iter().all(|(_, tys)| !tys.contains(ty))
        });
        for (tally, list) in [(&mut raw, &raw_ranked), (&mut merged, &merged_ranked), (&mut variants, &var_ranked)] {
            tally.n += 1;
            let hit = |r: &Ranked| r.strict == target.strict;
            tally.top1 += list.first().is_some_and(hit) as usize;
            let top3 = list.iter().take(3).any(hit);
            tally.top3 += top3 as usize;
            tally.top3_values += (top3 && values_ok) as usize;
            tally.top3_loose += list.iter().take(3).any(|r| r.loose == target.loose) as usize;
        }
        if let Some(best) = merged_ranked.first() {
            floor_samples.push((best.score, best.strict == target.strict));
        }
        let _ = ti;
    }
    // the floor: the score under which the merged index says nothing, chosen to keep what it offers right half the time
    let mut floor = 0.0;
    for f in (0..60).map(|x| x as f64 * 0.5) {
        let shown: Vec<&(f64, bool)> = floor_samples.iter().filter(|(s, _)| *s >= f).collect();
        if shown.is_empty() {
            break;
        }
        floor = f;
        if shown.iter().filter(|(_, r)| *r).count() * 2 >= shown.len() {
            break;
        }
    }
    let shown: Vec<&(f64, bool)> = floor_samples.iter().filter(|(s, _)| *s >= floor).collect();
    merged.silent = merged.n - shown.len();
    merged.offered = shown.len();
    merged.offered_right = shown.iter().filter(|(_, r)| *r).count();
    eprintln!("{}", raw.line("raw occurrences"));
    eprintln!("{}", merged.line("merged"));
    eprintln!("{}", variants.line("merged + variants"));
    eprintln!("  (floor on the merged score: {floor:.1})");
    let mut sizes: BTreeMap<usize, usize> = BTreeMap::new();
    for en in &entries {
        *sizes.entry(en.members.len().min(10)).or_default() += 1;
    }
    eprintln!("  entries by number of expressions merged (10 = 10+): {sizes:?}");
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m13_expression_index() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    for root in projects.split(':').filter(|r| !r.is_empty()) {
        let label = Path::new(root).file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        evaluate(&load_exprs(root), &label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_expressions_with_other_variables_and_values_share_a_strict_template() {
        let (a, ka) = template("service.search(Filter.builder().status(Status.DRAFT).build())", false);
        let (b, kb) = template("this.service.search(Filter.builder().status(Status.SENT).build())", false);
        assert_eq!(a, b, "`this.` and the constant's value do not count");
        assert_eq!(ka, vec![("Status".to_string(), "DRAFT".to_string())]);
        assert_eq!(kb[0].1, "SENT");
        let (c, _) = template("repo.findAll(Filter.builder().kind(Kind.X1).build())", false);
        assert_ne!(a, c);
        assert_eq!(template(&"other.lookup(Query.of().kind(Kind.X1).make())".to_string(), true).0, template("repo.findAll(Filter.builder().kind(Kind.X1).build())", true).0);
    }

    #[test]
    fn tags_are_the_words_of_what_is_called_and_the_values() {
        let (_, k) = template("orderService.search(Filter.builder().status(Status.DRAFT).build())", false);
        let tags = tags_of("orderService.search(Filter.builder().status(Status.DRAFT).build())", &k);
        for t in ["order", "service", "search", "filter", "status", "draft"] {
            assert!(tags.contains(&t.to_string()), "{t} in {tags:?}");
        }
    }

    #[test]
    fn an_italian_word_reads_back_to_the_code_word() {
        assert!(read_word("cerca").contains(&stem("search")));
        assert!(read_word("stato").contains(&stem("status")));
    }
}
