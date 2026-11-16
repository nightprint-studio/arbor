//! M11 — templates, measured properly: portions, words, chains, and partial credit.
//!
//! M10 asked one coarse question (is the whole body, matched exactly, already somewhere?). This asks the ones that decide whether a
//! template system is worth building, on any project (`BENNU_MLB_PROJECTS`), with a generic catalog for comparison
//! (`BENNU_MLB_CATALOG`). Every held-out unit leaves its whole file out of everything it is compared with. Numbers only.
//!
//! **A. Portions.** A body is cut where the data flow restarts (M8's `dataflow_starts`); each portion gets M8's role (guard,
//! preparation, loop, try/catch, construction, fields, return, effect) and a template (M10's slots: parameters, fields, locals,
//! literals; strict and loose).
//! * A1 ceiling: the portion's template elsewhere in the project / in the catalog, by length.
//! * A2 what is usually done: the next portion's *role* from the class's role, the method's verb and the role before.
//! * A3 the next portion itself: its template from the class's role and the template before (the first portion: from role,
//!   verb, shape of the result and number of parameters); the exemplar written for this method (words, parameters, fields), then
//!   exact / right but for names / token similarity.
//!
//! **B. Whole methods with words mapped** (one statement and up): the neighbour under (class role, action of the name, shape of the
//! result, number of parameters), nearest by name and signature; its body rewritten three ways — **b0** parameters by position and
//! fields by type only (M10), **b1** + the words of the method name (`findByCodiceCliente` → `findByCodiceFornitore`, M9's grammar),
//! **b2** + the entity of the class (`OrderService` → `CustomerService`: `Order` → `Customer` in every identifier and field type).
//!
//! **C. Chains as structure.** From the syntax tree, every call chain of two steps or more, written on one line or many: the
//! operators in order, the shape of each step's argument (a lambda with n parameters and an expression or block body, a method
//! reference, n plain arguments), the return type of the method around it.
//! * C1 the next operator from the one before / the two before / the one before and the method's return type, top 1 and top 3;
//! * C2 the next operator with the shape of its argument;
//! * C3 the next step as written, from the step before, exact and right but for names;
//! * C4 the whole sequence of operators elsewhere in the project / in the catalog.
//!
//! `BENNU_MLB_PROJECTS=/a:/b BENNU_MLB_CATALOG=/c cargo test --release -p bennu-be mlbench::m11_templates2 -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use super::common::*;
use super::m10_templates::{annotations, flat, is_keyword, java_files, kids, load, role_of, simple_type, template_of, text, Method};
use super::m4_methods::subwords;
use super::m8_portions::{dataflow_starts, role_of as portion_role};
use super::m78_shared::declaration;
use super::m9_grammar::{parse_name, result_form, substitute, word_pairs};

// ---- comparing two pieces of code --------------------------------------------------------------------------------------------

fn toks(s: &str) -> Vec<&str> {
    crate::flc_ngram::tokens(s)
}

fn is_variable_at(t: &[&str], i: usize) -> bool {
    let b = t[i].as_bytes()[0];
    b.is_ascii_lowercase() && !is_keyword(t[i]) && (i == 0 || t[i - 1] != ".") && t.get(i + 1) != Some(&"(")
}

/// The same tokens, except variables told apart by a consistent one-to-one renaming.
fn same_up_to_names(got: &str, want: &str) -> bool {
    let (a, b) = (toks(got), toks(want));
    if a.len() != b.len() {
        return false;
    }
    let (mut there, mut back): (HashMap<&str, &str>, HashMap<&str, &str>) = Default::default();
    for i in 0..a.len() {
        if a[i] == b[i] {
            continue;
        }
        if !(is_variable_at(&a, i) && is_variable_at(&b, i)) || *there.entry(a[i]).or_insert(b[i]) != b[i] || *back.entry(b[i]).or_insert(a[i]) != a[i] {
            return false;
        }
    }
    true
}

/// 1 − token edit distance / the longer length (both cut at 300 tokens).
fn similarity(got: &str, want: &str) -> f64 {
    let (a, b): (Vec<&str>, Vec<&str>) = (toks(got).into_iter().take(300).collect(), toks(want).into_iter().take(300).collect());
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    1.0 - prev[b.len()] as f64 / a.len().max(b.len()) as f64
}

// ---- rewriting an exemplar for the method being written ---------------------------------------------------------------------

/// What the role adds to a class name and is not its entity: `OrderServiceImpl` → `order`.
const ROLE_WORDS: &[&str] = &[
    "service", "impl", "controller", "repository", "repo", "dao", "mapper", "converter", "test", "tests", "it", "resource", "handler",
    "client", "manager", "helper", "util", "utils", "factory", "builder", "config", "configuration", "component", "facade", "adapter",
    "validator", "processor", "provider", "api", "rest", "endpoint", "dto", "entity", "model", "abstract", "default", "base",
];

fn entity_of(class: &str) -> Vec<String> {
    subwords(class).into_iter().filter(|w| !ROLE_WORDS.contains(&w.as_str())).collect()
}

/// The word groups that turn the exemplar's identifiers into ours: from the method names (M9) and, when `entity`, the classes.
fn pairs_for(source: &Method, target: &Method, names: bool, entity: bool) -> Vec<(Vec<String>, Vec<String>)> {
    let mut pairs = Vec::new();
    if names {
        if let (Some(a), Some(b)) = (parse_name(&source.name), parse_name(&target.name)) {
            pairs.extend(word_pairs(&a, &b));
        }
    }
    if entity {
        let (a, b) = (entity_of(&source.class), entity_of(&target.class));
        if !a.is_empty() && !b.is_empty() && a != b {
            pairs.push((a, b));
        }
    }
    pairs.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
    pairs
}

/// `stmts` (the exemplar's) written for `target`: words substituted, parameters renamed by position, fields renamed to `target`'s
/// field of the same (substituted) type or name. `None` when the parameters do not line up or a field has no counterpart.
fn rewrite(stmts: &[String], source: &Method, target: &Method, pairs: &[(Vec<String>, Vec<String>)]) -> Option<Vec<String>> {
    if source.params.len() != target.params.len() {
        return None;
    }
    let sub = |s: &str| if pairs.is_empty() { s.to_string() } else { substitute(s, pairs) };
    let mut rename: HashMap<String, String> = HashMap::new();
    for ((_, from), (_, to)) in source.params.iter().zip(&target.params) {
        rename.insert(sub(from), to.clone());
    }
    for (ty, from) in &source.fields {
        let (ty2, from2) = (sub(ty), sub(from));
        let by_type: Vec<&(String, String)> = target.fields.iter().filter(|(t, _)| *t == ty2).collect();
        if let [only] = by_type.as_slice() {
            rename.insert(from2, only.1.clone());
        } else if target.fields.iter().any(|(_, n)| *n == from2) {
            rename.insert(from2.clone(), from2);
        }
    }
    let fields: HashSet<String> = source.fields.iter().map(|(_, f)| sub(f)).collect();
    let mut out = Vec::new();
    for s in stmts {
        let s = sub(s);
        let t = toks(&s);
        let mut line = String::with_capacity(s.len());
        let mut last = 0;
        for (i, w) in t.iter().enumerate() {
            let after_dot = i > 0 && t[i - 1] == ".";
            if after_dot {
                continue;
            }
            if let Some(to) = rename.get(*w) {
                let at = w.as_ptr() as usize - s.as_ptr() as usize;
                line.push_str(&s[last..at]);
                line.push_str(to);
                last = at + w.len();
            } else if fields.contains(*w) {
                return None;
            }
        }
        line.push_str(&s[last..]);
        out.push(line);
    }
    Some(out)
}

/// Words of a method for "nearest by name and signature": its name, its parameter types, its class's entity.
fn bag(m: &Method) -> HashSet<String> {
    let mut b: HashSet<String> = subwords(&m.name).into_iter().map(|w| format!("n:{w}")).collect();
    b.extend(m.params.iter().map(|(t, _)| format!("t:{t}")));
    b.extend(entity_of(&m.class).into_iter().map(|w| format!("e:{w}")));
    b
}

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    let inter = a.intersection(b).count() as f64;
    let union = (a.len() + b.len()) as f64 - inter;
    if union == 0.0 { 0.0 } else { inter / union }
}

// ---- tallies -----------------------------------------------------------------------------------------------------------------

#[derive(Default, Clone)]
struct Score {
    n: usize,
    produced: usize,
    exact: usize,
    renamed: usize,
    sim: f64,
    lead: usize,
    units: usize,
}

impl Score {
    /// One unit compared: `got` (if anything was produced) against `want`, both as statements.
    fn add(&mut self, got: Option<&[String]>, want: &[String]) {
        self.n += 1;
        self.units += want.len();
        let Some(got) = got else { return };
        self.produced += 1;
        let (g, w) = (got.join("\n"), want.join("\n"));
        let exact = got.len() == want.len() && got.iter().zip(want).all(|(a, b)| flat(a) == flat(b));
        self.exact += exact as usize;
        self.renamed += (!exact && same_up_to_names(&g, &w)) as usize;
        self.sim += similarity(&g, &w);
        self.lead += got.iter().zip(want).take_while(|(a, b)| flat(a) == flat(b)).count();
    }

    fn line(&self) -> String {
        let p = |x: usize| if self.n == 0 { 0.0 } else { 100.0 * x as f64 / self.n as f64 };
        format!(
            "n {:>5} produced {:>5.1}% exact {:>5.1}% right-but-names {:>5.1}% similar {:>5.1}% leading-statements {:>5.1}%",
            self.n,
            p(self.produced),
            p(self.exact),
            p(self.renamed),
            if self.n == 0 { 0.0 } else { 100.0 * self.sim / self.n as f64 },
            if self.units == 0 { 0.0 } else { 100.0 * self.lead as f64 / self.units as f64 },
        )
    }
}

#[derive(Default)]
struct Hit {
    n: usize,
    top1: usize,
    top3: usize,
}

impl Hit {
    fn add(&mut self, ranked: &[String], want: &str) {
        self.n += 1;
        self.top1 += ranked.first().is_some_and(|r| r == want) as usize;
        self.top3 += ranked.iter().take(3).any(|r| r == want) as usize;
    }

    fn line(&self) -> String {
        let p = |x: usize| if self.n == 0 { 0.0 } else { 100.0 * x as f64 / self.n as f64 };
        format!("n {:>6} top1 {:>5.1}% top3 {:>5.1}%", self.n, p(self.top1), p(self.top3))
    }
}

/// A table key → value → files where it was seen; ranked answers leave one file out.
#[derive(Default)]
struct Table {
    rows: HashMap<String, HashMap<String, Vec<usize>>>,
}

impl Table {
    fn add(&mut self, key: String, value: String, file: usize) {
        self.rows.entry(key).or_default().entry(value).or_default().push(file);
    }

    fn ranked(&self, key: &str, file: usize) -> Vec<String> {
        let Some(row) = self.rows.get(key) else { return Vec::new() };
        let mut v: Vec<(&String, usize)> = row.iter().map(|(val, fs)| (val, fs.iter().filter(|f| **f != file).count())).filter(|(_, n)| *n > 0).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        v.into_iter().map(|(val, _)| val.clone()).collect()
    }
}

fn pct(x: usize, n: usize) -> f64 {
    if n == 0 { 0.0 } else { 100.0 * x as f64 / n as f64 }
}

// ---- A: portions -------------------------------------------------------------------------------------------------------------

struct PortionOf {
    method: usize,
    index: usize,
    role: &'static str,
    strict: String,
    loose: String,
    range: std::ops::Range<usize>,
}

fn portions(methods: &[Method]) -> Vec<PortionOf> {
    let mut out = Vec::new();
    for (mi, m) in methods.iter().enumerate().filter(|(_, m)| m.statements.len() >= 2) {
        let starts = dataflow_starts(&m.statements);
        let locals: HashSet<String> = m.params.iter().map(|p| p.1.clone()).chain(m.statements.iter().filter_map(|s| declaration(s).map(|d| d.1))).collect();
        for (k, &s) in starts.iter().enumerate() {
            let e = starts.get(k + 1).copied().unwrap_or(m.statements.len());
            let stmts = &m.statements[s..e];
            out.push(PortionOf {
                method: mi,
                index: k,
                role: portion_role(stmts, &locals),
                strict: template_of(stmts, &m.params, &m.fields, false),
                loose: template_of(stmts, &m.params, &m.fields, true),
                range: s..e,
            });
        }
    }
    out
}

fn first_key(m: &Method) -> String {
    let action = parse_name(&m.name).map(|p| format!("{:?}", p.action)).unwrap_or_else(|| m.verb.clone());
    format!("{}|{}|{}|{}", m.role, action, result_form(&m.ret), m.params.len())
}

fn part_a(label: &str, methods: &[Method], catalog: &(HashSet<String>, HashSet<String>)) {
    let ps = portions(methods);
    let (mut strict_at, mut loose_at): (HashMap<&str, HashSet<usize>>, HashMap<&str, HashSet<usize>>) = Default::default();
    let (mut roles, mut next_t, mut first_t) = (Table::default(), Table::default(), Table::default());
    let mut by_strict: HashMap<&str, Vec<usize>> = HashMap::new();
    for (pi, p) in ps.iter().enumerate() {
        let m = &methods[p.method];
        strict_at.entry(&p.strict).or_default().insert(m.file);
        loose_at.entry(&p.loose).or_default().insert(m.file);
        by_strict.entry(&p.strict).or_default().push(pi);
        if p.index == 0 {
            first_t.add(first_key(m), p.strict.clone(), m.file);
        } else {
            let prev = &ps[pi - 1];
            roles.add(format!("{}|{}|{}", m.role, m.verb, prev.role), p.role.to_string(), m.file);
            next_t.add(format!("{}|{}", m.role, prev.strict), p.strict.clone(), m.file);
        }
    }
    let mut ceiling: BTreeMap<&str, [usize; 5]> = BTreeMap::new(); // n, project strict, project loose, catalog strict, catalog loose
    let (mut role_hit, mut tmpl_hit, mut first_hit) = (Hit::default(), Hit::default(), Hit::default());
    let (mut filled_next, mut filled_first) = (Score::default(), Score::default());
    for (pi, p) in ps.iter().enumerate() {
        let m = &methods[p.method];
        let size = match p.range.len() { 1 => "1 statement", 2 => "2 statements", _ => "3+ statements" };
        let c = ceiling.entry(size).or_default();
        let elsewhere = |map: &HashMap<&str, HashSet<usize>>, t: &str| map.get(t).is_some_and(|fs| fs.iter().any(|f| *f != m.file));
        c[0] += 1;
        c[1] += elsewhere(&strict_at, &p.strict) as usize;
        c[2] += elsewhere(&loose_at, &p.loose) as usize;
        c[3] += catalog.0.contains(&p.strict) as usize;
        c[4] += catalog.1.contains(&p.loose) as usize;
        let want = &m.statements[p.range.clone()];
        let (ranked, score) = if p.index == 0 {
            (first_t.ranked(&first_key(m), m.file), &mut filled_first)
        } else {
            let prev = &ps[pi - 1];
            role_hit.add(&roles.ranked(&format!("{}|{}|{}", m.role, m.verb, prev.role), m.file), p.role);
            (next_t.ranked(&format!("{}|{}", m.role, prev.strict), m.file), &mut filled_next)
        };
        if p.index == 0 { first_hit.add(&ranked, &p.strict) } else { tmpl_hit.add(&ranked, &p.strict) }
        // the chosen template's exemplar nearest by name, written for this method
        let got = ranked.first().and_then(|t| {
            let mine = bag(m);
            let mut ex: Vec<&PortionOf> = by_strict.get(t.as_str()).into_iter().flatten().map(|&j| &ps[j]).filter(|q| methods[q.method].file != m.file).collect();
            ex.sort_by(|a, b| jaccard(&bag(&methods[b.method]), &mine).total_cmp(&jaccard(&bag(&methods[a.method]), &mine)));
            ex.iter().take(5).find_map(|q| {
                let src = &methods[q.method];
                rewrite(&src.statements[q.range.clone()], src, m, &pairs_for(src, m, true, true))
            })
        });
        score.add(got.as_deref(), want);
    }
    eprintln!("\n-- A. portions: {label} ({} portions in {} methods of 2+ statements)", ps.len(), methods.iter().filter(|m| m.statements.len() >= 2).count());
    for (size, c) in &ceiling {
        eprintln!(
            "  A1 {size:<14} n {:>6} | in project strict {:>5.1}% loose {:>5.1}% | catalog strict {:>5.1}% loose {:>5.1}%",
            c[0], pct(c[1], c[0]), pct(c[2], c[0]), pct(c[3], c[0]), pct(c[4], c[0])
        );
    }
    eprintln!("  A2 next portion's role (class role, verb, role before):      {}", role_hit.line());
    eprintln!("  A3 first portion's template (class role, action, result, arity): {}", first_hit.line());
    eprintln!("  A3 next portion's template (class role, template before):   {}", tmpl_hit.line());
    eprintln!("  A3 first portion written:  {}", filled_first.line());
    eprintln!("  A3 next portion written:   {}", filled_next.line());
}

// ---- B: whole methods, words mapped ------------------------------------------------------------------------------------------

fn part_b(label: &str, methods: &[Method]) {
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, m) in methods.iter().enumerate() {
        by_key.entry(first_key(m)).or_default().push(i);
    }
    let bags: Vec<HashSet<String>> = methods.iter().map(bag).collect();
    let variants = [("b0 parameters + fields", false, false), ("b1 + words of the name", true, false), ("b2 + entity of the class", true, true)];
    let mut scores: Vec<BTreeMap<&str, Score>> = vec![BTreeMap::new(); variants.len()];
    let wanted = env_num("BENNU_MLB_N", 4000);
    let stride = (methods.len() / wanted.max(1)).max(1);
    for (i, m) in methods.iter().enumerate().step_by(stride).take(wanted) {
        let mut near: Vec<usize> = by_key.get(&first_key(m)).into_iter().flatten().copied().filter(|&j| methods[j].file != m.file).collect();
        near.sort_by(|&a, &b| jaccard(&bags[b], &bags[i]).total_cmp(&jaccard(&bags[a], &bags[i])).then(a.cmp(&b)));
        let size = match m.statements.len() { 1 => "1 statement", 2 => "2 statements", 3..=5 => "3-5 statements", _ => "6+ statements" };
        for (v, (_, names, entity)) in variants.iter().enumerate() {
            let got = near.iter().take(5).find_map(|&j| rewrite(&methods[j].statements, &methods[j], m, &pairs_for(&methods[j], m, *names, *entity)));
            scores[v].entry("all").or_default().add(got.as_deref(), &m.statements);
            scores[v].entry(size).or_default().add(got.as_deref(), &m.statements);
            scores[v].entry(m.role).or_default().add(got.as_deref(), &m.statements);
        }
    }
    eprintln!("\n-- B. whole methods, neighbour by name and signature, words mapped: {label}");
    for (v, (name, _, _)) in variants.iter().enumerate() {
        eprintln!("  {name}");
        for (k, s) in &scores[v] {
            eprintln!("    {k:<16} {}", s.line());
        }
    }
}

// ---- C: chains ---------------------------------------------------------------------------------------------------------------

struct Step {
    op: String,
    shape: String,
    text: String,
}

struct Chain {
    file: usize,
    ret: String,
    steps: Vec<Step>,
}

/// The shape of a step's argument list: `λ1e` (a lambda of one parameter with an expression body), `λ2b`, `::`, `a2`, `()`.
fn arg_shape(args: &Node, src: &str) -> String {
    let named: Vec<Node> = kids(args).into_iter().filter(|a| a.is_named() && !a.kind().ends_with("comment")).collect();
    match named.as_slice() {
        [] => "()".into(),
        [one] if one.kind() == "lambda_expression" => {
            let params = one.child_by_field_name("parameters").map_or(1, |p| {
                if p.kind() == "identifier" { 1 } else { kids(&p).into_iter().filter(|k| k.is_named()).count() }
            });
            let body = one.child_by_field_name("body").map_or("e", |b| if b.kind() == "block" { "b" } else { "e" });
            format!("λ{params}{body}")
        }
        [one] if one.kind() == "method_reference" => "::".into(),
        many => format!("a{}", many.len()).replace("a1", if text(src, &named[0]).starts_with(|c: char| c.is_ascii_uppercase()) { "aT" } else { "a1" }),
    }
}

fn chains_in(src: &str, file: usize, out: &mut Vec<Chain>) {
    let Some(tree) = parse_java(src) else { return };
    let mut stack = vec![(tree.root_node(), String::new())];
    while let Some((n, ret)) = stack.pop() {
        let ret = if n.kind() == "method_declaration" {
            n.child_by_field_name("type").map_or(ret.clone(), |t| simple_type(text(src, &t)))
        } else {
            ret
        };
        // the outermost call of a chain: not itself the receiver of another call
        let is_receiver = n.parent().is_some_and(|p| p.kind() == "method_invocation" && p.child_by_field_name("object").is_some_and(|o| o.id() == n.id()));
        if n.kind() == "method_invocation" && !is_receiver {
            let mut steps = Vec::new();
            let mut cur = Some(n);
            while let Some(c) = cur.filter(|c| c.kind() == "method_invocation") {
                let (Some(name), Some(args)) = (c.child_by_field_name("name"), c.child_by_field_name("arguments")) else { break };
                steps.push(Step { op: text(src, &name).to_string(), shape: arg_shape(&args, src), text: flat(&format!("{}{}", text(src, &name), text(src, &args))) });
                cur = c.child_by_field_name("object");
            }
            if steps.len() >= 2 {
                steps.reverse();
                out.push(Chain { file, ret: ret.clone(), steps });
            }
        }
        for k in kids(&n) {
            stack.push((k, ret.clone()));
        }
    }
}

fn load_chains(root: &str) -> Vec<Chain> {
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    files.sort();
    let mut out = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if let Ok(src) = std::fs::read_to_string(f) {
            chains_in(&src, i, &mut out);
        }
    }
    out
}

fn ops_of(c: &Chain) -> String {
    c.steps.iter().map(|s| s.op.as_str()).collect::<Vec<_>>().join(".")
}

fn part_c(label: &str, chains: &[Chain], catalog_ops: &HashSet<String>) {
    let (mut t1, mut t2, mut tr, mut ts, mut tt) = (Table::default(), Table::default(), Table::default(), Table::default(), Table::default());
    let mut seq_at: HashMap<String, HashSet<usize>> = HashMap::new();
    for c in chains {
        seq_at.entry(ops_of(c)).or_default().insert(c.file);
        for i in 1..c.steps.len() {
            let (p1, p2) = (&c.steps[i - 1], if i >= 2 { c.steps[i - 2].op.as_str() } else { "^" });
            let next = &c.steps[i];
            t1.add(p1.op.clone(), next.op.clone(), c.file);
            t2.add(format!("{p2}.{}", p1.op), next.op.clone(), c.file);
            tr.add(format!("{}|{}", c.ret, p1.op), next.op.clone(), c.file);
            ts.add(format!("{}{}", p1.op, p1.shape), format!("{}{}", next.op, next.shape), c.file);
            tt.add(p1.text.clone(), next.text.clone(), c.file);
        }
    }
    let (mut h1, mut h2, mut hr, mut hs, mut ht) = (Hit::default(), Hit::default(), Hit::default(), Hit::default(), Hit::default());
    let mut renamed = 0usize;
    let (mut seq_n, mut seq_p, mut seq_c) = (0usize, 0usize, 0usize);
    let mut lengths: BTreeMap<usize, usize> = BTreeMap::new();
    for c in chains {
        *lengths.entry(c.steps.len().min(8)).or_default() += 1;
        seq_n += 1;
        seq_p += seq_at.get(&ops_of(c)).is_some_and(|fs| fs.iter().any(|f| *f != c.file)) as usize;
        seq_c += catalog_ops.contains(&ops_of(c)) as usize;
        for i in 1..c.steps.len() {
            let (p1, p2) = (&c.steps[i - 1], if i >= 2 { c.steps[i - 2].op.as_str() } else { "^" });
            let next = &c.steps[i];
            h1.add(&t1.ranked(&p1.op, c.file), &next.op);
            h2.add(&t2.ranked(&format!("{p2}.{}", p1.op), c.file), &next.op);
            hr.add(&tr.ranked(&format!("{}|{}", c.ret, p1.op), c.file), &next.op);
            hs.add(&ts.ranked(&format!("{}{}", p1.op, p1.shape), c.file), &format!("{}{}", next.op, next.shape));
            let texts = tt.ranked(&p1.text, c.file);
            ht.add(&texts, &next.text);
            renamed += texts.first().is_some_and(|g| *g != next.text && same_up_to_names(g, &next.text)) as usize;
        }
    }
    eprintln!("\n-- C. chains: {label} ({} chains of 2+ steps; by length {:?})", chains.len(), lengths);
    eprintln!("  C1 next operator from the one before:                 {}", h1.line());
    eprintln!("  C1 next operator from the two before:                 {}", h2.line());
    eprintln!("  C1 next operator from the one before + return type:   {}", hr.line());
    eprintln!("  C2 next operator with its argument's shape:           {}", hs.line());
    eprintln!("  C3 next step as written, from the step before:        {}  (+ right but for names {:.1}%)", ht.line(), pct(renamed, ht.n));
    eprintln!("  C4 whole sequence of operators: in project {:.1}%, in catalog {:.1}% (n {seq_n})", pct(seq_p, seq_n), pct(seq_c, seq_n));
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m11_templates_measured_properly() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    let mut cat: (HashSet<String>, HashSet<String>) = Default::default();
    let mut cat_ops: HashSet<String> = HashSet::new();
    for root in env("BENNU_MLB_CATALOG").unwrap_or_default().split(':').filter(|r| !r.is_empty()) {
        let methods = load(root);
        for p in portions(&methods) {
            cat.0.insert(p.strict);
            cat.1.insert(p.loose);
        }
        cat_ops.extend(load_chains(root).iter().map(ops_of));
    }
    eprintln!("catalog: {} strict / {} loose portion templates, {} operator sequences", cat.0.len(), cat.1.len(), cat_ops.len());
    for root in projects.split(':').filter(|r| !r.is_empty()) {
        let label = Path::new(root).file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        let methods = load(root);
        eprintln!("\n================ {label}: {} methods ({} of one statement)", methods.len(), methods.iter().filter(|m| m.statements.len() == 1).count());
        part_a(&label, &methods, &cat);
        part_b(&label, &methods);
        part_c(&label, &load_chains(root), &cat_ops);
    }
    let _ = (annotations, role_of, PathBuf::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_with_its_variables_renamed_is_right_but_for_names() {
        assert!(same_up_to_names("svc.find(id);", "service.find(code);"));
        assert!(!same_up_to_names("svc.find(id);", "svc.load(id);"));
        assert!(similarity("a.b(c);", "a.b(c);") == 1.0);
    }

    #[test]
    fn the_entity_of_a_class_is_its_name_without_the_role_words() {
        assert_eq!(entity_of("OrderServiceImpl"), vec!["order".to_string()]);
        assert_eq!(entity_of("CustomerRestController"), vec!["customer".to_string()]);
    }

    #[test]
    fn a_chain_is_read_from_the_tree_in_order_with_its_argument_shapes() {
        let src = "class A { Mono<X> f() { return repo.findById(id).map(x -> x.name()).flatMap(this::load).defaultIfEmpty(Y.EMPTY); } }";
        let mut out = Vec::new();
        chains_in(src, 0, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(ops_of(&out[0]), "findById.map.flatMap.defaultIfEmpty");
        assert_eq!(out[0].steps.iter().map(|s| s.shape.as_str()).collect::<Vec<_>>(), vec!["a1", "λ1e", "::", "aT"]);
        assert_eq!(out[0].ret, "Mono");
    }
}
