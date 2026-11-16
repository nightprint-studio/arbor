//! M16 — short commands on real calls: the declarations alone ("declared"), the project's templates alone ("templates"), and the
//! product (the templates, the declared ones and Bennu's catalog, one reader).
//!
//! **Targets.** Every call in a project made on a field of the class around it (a service, a repository) whose arguments the
//! command can say: enum constants, string literals, booleans, or a builder (`X.builder()….build()`) whose setters take those —
//! at least one value. The call is the answer; the rest of its file is the context.
//!
//! **Commands.** From each target: a verb for what its method does (Italian or English), the subject words of the receiver's
//! type, and its values — constants by their name, a string after its setter's or parameter's name, a flag by its name (`non`
//! before it when false). Two forms: values alone, and every value after its field's name.
//!
//! **Compared:**
//! - **engine** — `bennu-commands` as the product runs it: the project's declarations, the file with the call taken out, the
//!   caret where the call was. Exact (the call as written), right shape (same strict template and constants, variables and
//!   strings aside), asked (and whether the right call is among the options), silent, wrong.
//! - **index** — the project's call expressions of the *other* files as templates (M13's strict templates), ranked by the
//!   command's words; the best entry's constant slots filled with the command's values. Right shape at top 1 and top 3.
//! - **hybrid A** — the engine; where it asks or is silent, the index's best entry.
//! - **hybrid B** — the engine; where it asks, the option whose shape the project already writes elsewhere (one only) is
//!   taken; silences stay silent.
//!
//! Numbers only — the projects may be private: `BENNU_MLB_SHOW=1` prints the misses, for public projects only.
//!
//! `BENNU_MLB_PROJECTS=/a:/b cargo test --release -p bennu-be m16_engine_against_templates -- --ignored --nocapture`

use std::collections::{HashMap, HashSet};
use std::path::Path;

use bennu_commands::prelude::{answer_in, fill, scope_at, Decls, NoHabits, Outcome, Site, Templates};
use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use super::common::*;
use super::m10_templates::{java_files, kids, text};
use super::m12_commands::{builder_args, constant, words_for};
use super::m13_expr_index::{read_word, stem, tags_of, template, FILLERS};
use super::m4_methods::subwords;
use super::m9_grammar::parse_name;

/// A value a command can say.
#[derive(Clone)]
pub(super) enum Val {
    Const { name: Vec<String>, value: String },
    Str { name: Vec<String>, text: String },
    Flag { name: Vec<String>, on: bool },
}

pub(super) struct Target {
    pub(super) file: usize,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) call: String,
    pub(super) method: String,
    pub(super) receiver_type: String,
    /// What the method gives back, as declared (`List<Message>`): the number a person says its subject in.
    pub(super) ret: String,
    pub(super) values: Vec<Val>,
    /// The method finds, counts, checks or deletes: what the engine is built for. The rest (setters, sends, logs) is not.
    pub(super) domain: bool,
}

/// A call expression of the project, for the index.
pub(super) struct Indexed {
    file: usize,
    strict: String,
    constants: Vec<(String, String)>,
    tags: Vec<String>,
}

fn string_literal(s: &str) -> Option<String> {
    let t = s.trim();
    let inner = t.strip_prefix('"')?.strip_suffix('"')?;
    let ok = !inner.is_empty() && !inner.contains(['\\', '"', '%', '{', '$']) && inner.split_whitespace().count() <= 3 && inner.chars().all(|c| c.is_alphanumeric() || c == ' ');
    ok.then(|| inner.to_lowercase())
}

/// What an argument says, given the name of the setter or parameter that takes it.
pub(super) fn val_of(arg: &str, name: &str) -> Option<Val> {
    let name = subwords(name);
    if let Some((_, k)) = constant(arg) {
        return Some(Val::Const { name, value: k.to_lowercase().replace('_', "") });
    }
    if let Some(text) = string_literal(arg) {
        return Some(Val::Str { name, text });
    }
    match arg.trim() {
        "true" => Some(Val::Flag { name, on: true }),
        "false" => Some(Val::Flag { name, on: false }),
        _ => None,
    }
}

/// The project's Java files, `(path, text)`, in path order, and their declarations.
pub(super) fn sources_of(root: &str) -> (Decls, Vec<(String, String)>) {
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    files.sort();
    let sources: Vec<(String, String)> = files.iter().map(|f| (f.to_string_lossy().into_owned(), std::fs::read_to_string(f).unwrap_or_default())).collect();
    let decls = Decls::from_sources(sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    (decls, sources)
}

pub(super) fn scan(root: &str) -> (Decls, Vec<Target>, Vec<Indexed>, Vec<(String, String)>) {
    let (decls, sources) = sources_of(root);
    let mut targets = Vec::new();
    let mut index = Vec::new();
    for (fi, (_, src)) in sources.iter().enumerate() {
        let Some(tree) = parse_java(src) else { continue };
        let mut stack = vec![(tree.root_node(), Vec::<(String, String)>::new())];
        while let Some((n, fields)) = stack.pop() {
            let fields = if matches!(n.kind(), "class_declaration" | "enum_declaration" | "record_declaration") {
                let name = n.child_by_field_name("name").map(|x| text(src, &x).to_string()).unwrap_or_default();
                decls.class(&name).map(|c| c.fields.clone()).unwrap_or(fields)
            } else {
                fields
            };
            if n.kind() == "method_invocation" {
                consider(&decls, src, fi, &n, &fields, &mut targets, &mut index);
            }
            for k in kids(&n) {
                stack.push((k, fields.clone()));
            }
        }
    }
    (decls, targets, index, sources)
}

pub(super) fn consider(decls: &Decls, src: &str, fi: usize, n: &Node, fields: &[(String, String)], targets: &mut Vec<Target>, index: &mut Vec<Indexed>) {
    let (Some(name), Some(args), Some(obj)) = (n.child_by_field_name("name"), n.child_by_field_name("arguments"), n.child_by_field_name("object")) else { return };
    let receiver = text(src, &obj).trim_start_matches("this.");
    if !receiver.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return;
    }
    let Some((rtype, _)) = fields.iter().find(|(_, f)| f == receiver) else { return };
    let call = text(src, n);
    if call.contains('\n') && call.len() > 400 {
        return;
    }
    // every call on a field goes into the index
    let (strict, constants) = template(call, false);
    index.push(Indexed { file: fi, strict, tags: tags_of(call, &constants), constants });
    let method = text(src, &name).to_string();
    let Some(class) = decls.class(rtype) else { return };
    let arg_nodes: Vec<Node> = kids(&args).into_iter().filter(|a| a.is_named()).collect();
    let Some(m) = class.methods.iter().find(|m| m.name == method && m.params.len() == arg_nodes.len()) else { return };
    let mut values = Vec::new();
    for (a, (_, pname)) in arg_nodes.iter().zip(&m.params) {
        if let Some((_, setters)) = builder_args(a, src) {
            for (s, v) in setters {
                match val_of(&v, &s) {
                    Some(val) => values.push(val),
                    None => return,
                }
            }
        } else {
            match val_of(text(src, a), pname) {
                Some(val) => values.push(val),
                None => return,
            }
        }
    }
    if values.is_empty() {
        return;
    }
    use super::m9_grammar::Action as A;
    let domain = matches!(parse_name(&method).map(|p| p.action), Some(A::Find | A::Count | A::Exists | A::Delete));
    targets.push(Target { file: fi, start: n.start_byte(), end: n.end_byte(), call: call.to_string(), method, receiver_type: rtype.clone(), ret: bennu_commands::decl::simple_generic(&m.full_ret), values, domain });
}

pub(super) struct Rng(pub(super) u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n.max(1)
    }
}

pub(super) fn command_for(t: &Target, named: bool, rng: &mut Rng) -> String {
    // in the domain, a verb for what the method does; outside it, the method's own words (`set direction`, `send`)
    let mut out: Vec<String> = if t.domain {
        let action = parse_name(&t.method).map(|p| p.action).unwrap_or(super::m9_grammar::Action::Find);
        let verbs = words_for(action);
        vec![verbs[rng.below(verbs.len())].to_string()]
    } else {
        subwords(&t.method)
    };
    out.extend(bennu_commands::decl::subject_of(&t.receiver_type));
    if t.domain {
        say_the_number(&mut out, &t.ret);
    }
    for v in &t.values {
        match v {
            Val::Const { name, value } => {
                if named {
                    out.extend(name.iter().cloned());
                }
                out.push(value.clone());
            }
            Val::Str { name, text } => {
                out.extend(name.iter().cloned());
                out.push(text.clone());
            }
            Val::Flag { name, on } => {
                if !on {
                    out.push("non".into());
                }
                out.extend(name.iter().cloned());
            }
        }
    }
    out.join(" ")
}

/// The word that names what the call gives back, said in its number as a person would: `messaggi` for a `List<Message>`,
/// `messaggio` for an `Optional<Message>` — whatever number the service's name has.
fn say_the_number(out: &mut [String], ret: &str) {
    let Some(plural) = bennu_commands::prelude::returns_many(ret) else { return };
    let element = ret.rsplit('<').next().unwrap_or(ret).trim_end_matches(['>', ']', '[']).trim();
    let subject = bennu_commands::decl::subject_of(element);
    for w in out.iter_mut() {
        if let Some(s) = subject.iter().find(|s| bennu_commands::words::names(w, s)) {
            *w = if plural { bennu_commands::words::plural_of(s) } else { s.clone() };
        }
    }
}

/// The call as compared: no `this.`, no declaration before it, no `;`, one space between tokens.
pub(super) fn norm(s: &str) -> String {
    let mut s = s.trim().trim_end_matches(';').replace("this.", "");
    if let Some(eq) = s.find(" = ") {
        if !s[..eq].contains('(') {
            s = s[eq + 3..].to_string();
        }
    }
    super::m10_templates::flat(&s)
}

/// Shape and values: the strict template and its constants (variables and strings aside).
pub(super) fn shape(s: &str) -> (String, Vec<(String, String)>) {
    template(&norm(s), false)
}

#[derive(Default)]
struct Score {
    n: usize,
    exact: usize,
    shape: usize,
    asked: usize,
    asked_right: usize,
    silent: usize,
    wrong: usize,
    index_top1: usize,
    index_top3: usize,
    hybrid_a: usize,
    hybrid_a_wrong: usize,
    hybrid_b: usize,
    hybrid_b_asked: usize,
    hybrid_b_wrong: usize,
    /// The project's templates tuned (the engine's reader, a floor): right shape, asked, silent, wrong.
    tuned: [usize; 4],
    /// The product (`answer_in` with the project's templates): right shape, asked, silent, wrong.
    product: [usize; 4],
    /// Why the product's hybrid did not give the call back: cause → count (numbers only).
    product_misses: std::collections::BTreeMap<String, usize>,
    /// Why the tuned templates did not give the call back: cause → count (numbers only).
    template_misses: std::collections::BTreeMap<&'static str, usize>,
    /// Time spent in the product's hybrid, microseconds, summed.
    product_us: u128,
    /// Why the engine's code was wrong, counted (numbers only): kind → count.
    wrong_kinds: std::collections::BTreeMap<&'static str, usize>,
}

impl Score {
    fn add(&mut self, o: &Score) {
        let f = |a: &mut usize, b: usize| *a += b;
        f(&mut self.n, o.n);
        f(&mut self.exact, o.exact);
        f(&mut self.shape, o.shape);
        f(&mut self.asked, o.asked);
        f(&mut self.asked_right, o.asked_right);
        f(&mut self.silent, o.silent);
        f(&mut self.wrong, o.wrong);
        f(&mut self.index_top1, o.index_top1);
        f(&mut self.index_top3, o.index_top3);
        f(&mut self.hybrid_a, o.hybrid_a);
        f(&mut self.hybrid_a_wrong, o.hybrid_a_wrong);
        f(&mut self.hybrid_b, o.hybrid_b);
        f(&mut self.hybrid_b_asked, o.hybrid_b_asked);
        f(&mut self.hybrid_b_wrong, o.hybrid_b_wrong);
        self.product_us += o.product_us;
        for i in 0..4 {
            self.tuned[i] += o.tuned[i];
            self.product[i] += o.product[i];
        }
        for (k, v) in &o.product_misses {
            *self.product_misses.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.template_misses {
            *self.template_misses.entry(k).or_default() += v;
        }
        for (k, v) in &o.wrong_kinds {
            *self.wrong_kinds.entry(k).or_default() += v;
        }
    }

    fn print(&self, label: &str) {
        let p = |x: usize| if self.n == 0 { 0.0 } else { 100.0 * x as f64 / self.n as f64 };
        eprintln!("{label:<34} n {:>5}", self.n);
        eprintln!(
            "  declared exact {:>5.1}%  shape {:>5.1}%  asked {:>5.1}% (right among options {:>5.1}%)  silent {:>5.1}%  WRONG {:>5.1}%",
            p(self.exact), p(self.shape), p(self.asked), p(self.asked_right), p(self.silent), p(self.wrong)
        );
        eprintln!("  index    shape top1 {:>5.1}%  top3 {:>5.1}%  (always answers: the rest is wrong)", p(self.index_top1), p(self.index_top3));
        eprintln!("  hybrid A shape {:>5.1}%  WRONG {:>5.1}%   (engine, else the index's best)", p(self.hybrid_a), p(self.hybrid_a_wrong));
        eprintln!(
            "  hybrid B shape {:>5.1}%  asked {:>5.1}%  WRONG {:>5.1}%   (engine; its questions settled by the project's own shapes)",
            p(self.hybrid_b), p(self.hybrid_b_asked), p(self.hybrid_b_wrong)
        );
        let line = |name: &str, x: &[usize; 4]| {
            eprintln!("  {name} shape {:>5.1}%  asked {:>5.1}%  silent {:>5.1}%  WRONG {:>5.1}%", p(x[0]), p(x[1]), p(x[2]), p(x[3]));
        };
        line("templates tuned  ", &self.tuned);
        line("PRODUCT          ", &self.product);
        if self.n > 0 {
            eprintln!("  PRODUCT: {:.1} ms per command on average", self.product_us as f64 / self.n as f64 / 1000.0);
        }
        if !self.product_misses.is_empty() {
            let mut m: Vec<(&String, &usize)> = self.product_misses.iter().collect();
            m.sort_by(|a, b| b.1.cmp(a.1));
            eprintln!("  PRODUCT missed, by cause:");
            for (k, v) in m.into_iter().take(12) {
                eprintln!("    {:>5.1}%  {k}", p(*v));
            }
        }
        if !self.template_misses.is_empty() {
            let mut m: Vec<(&&str, &usize)> = self.template_misses.iter().collect();
            m.sort_by(|a, b| b.1.cmp(a.1));
            eprintln!("  templates missed, by cause:");
            for (k, v) in m {
                eprintln!("    {:>5.1}%  {k}", p(*v));
            }
        }
        if !self.wrong_kinds.is_empty() {
            eprintln!("  engine wrong, by kind: {:?}", self.wrong_kinds);
        }
    }
}

/// Every combination of answers to the questions, at most `cap`.
fn combinations(sizes: &[usize], cap: usize) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new()];
    for &n in sizes {
        let mut next = Vec::new();
        for c in &out {
            for i in 0..n {
                let mut d = c.clone();
                d.push(i);
                next.push(d);
            }
        }
        out = next;
        if out.len() > cap {
            out.truncate(cap);
        }
    }
    out
}

struct Index<'a> {
    items: &'a [Indexed],
    postings: HashMap<String, Vec<usize>>,
    by_value: HashMap<String, Vec<(String, String)>>,
    strict_files: HashMap<&'a str, HashSet<usize>>,
}

impl<'a> Index<'a> {
    fn new(items: &'a [Indexed]) -> Self {
        let mut postings: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_value: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut strict_files: HashMap<&str, HashSet<usize>> = HashMap::new();
        for (i, e) in items.iter().enumerate() {
            for t in &e.tags {
                postings.entry(stem(t)).or_default().push(i);
            }
            for (ty, k) in &e.constants {
                let v = by_value.entry(k.to_lowercase().replace('_', "")).or_default();
                if !v.contains(&(ty.clone(), k.clone())) {
                    v.push((ty.clone(), k.clone()));
                }
            }
            strict_files.entry(e.strict.as_str()).or_default().insert(e.file);
        }
        Index { items, postings, by_value, strict_files }
    }

    /// The best entries for a command, from files other than `skip`: (strict, constants filled with the command's values).
    fn ask(&self, command: &str, skip: usize) -> Vec<(String, Vec<(String, String)>)> {
        let words: Vec<String> = command.split_whitespace().map(str::to_lowercase).collect();
        let query: HashSet<String> = words.iter().filter(|w| !FILLERS.contains(&w.as_str())).flat_map(|w| read_word(w)).collect();
        let n_docs = self.items.len() as f64;
        let idf = |t: &str| self.postings.get(t).map_or(0.0, |p| (n_docs / p.len() as f64).ln());
        let values: Vec<&Vec<(String, String)>> = words.iter().filter_map(|w| self.by_value.get(w)).collect();
        let mut per: HashMap<usize, f64> = HashMap::new();
        for q in &query {
            let w = idf(q);
            for &i in self.postings.get(q).into_iter().flatten() {
                if self.items[i].file != skip {
                    *per.entry(i).or_default() += w;
                }
            }
        }
        for (i, s) in per.iter_mut() {
            let tys: HashSet<&str> = self.items[*i].constants.iter().map(|(t, _)| t.as_str()).collect();
            *s += values.iter().filter(|vs| vs.iter().any(|(t, _)| tys.contains(t.as_str()))).count() as f64 * 2.0;
        }
        // merged: one entry per strict template, its best member plus how often it is written
        let mut entries: HashMap<&str, (f64, usize, usize)> = HashMap::new();
        for (&i, &s) in &per {
            let e = entries.entry(self.items[i].strict.as_str()).or_insert((0.0, 0, i));
            if s > e.0 {
                e.0 = s;
                e.2 = i;
            }
            e.1 += 1;
        }
        let mut ranked: Vec<(&str, f64, usize)> = entries.into_iter().map(|(k, (s, n, i))| (k, s + (n as f64).ln_1p() * 0.5, i)).collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        ranked
            .into_iter()
            .take(3)
            .map(|(strict, _, i)| {
                // each constant slot takes a command value of its type, in order
                let mut used: HashSet<usize> = HashSet::new();
                let filled: Vec<(String, String)> = self.items[i]
                    .constants
                    .iter()
                    .map(|(ty, k)| {
                        let pick = values.iter().enumerate().find(|(vi, vs)| !used.contains(vi) && vs.iter().any(|(t, _)| t == ty));
                        match pick {
                            Some((vi, vs)) => {
                                used.insert(vi);
                                (ty.clone(), vs.iter().find(|(t, _)| t == ty).map(|(_, c)| c.clone()).unwrap_or_default())
                            }
                            None => (ty.clone(), k.clone()),
                        }
                    })
                    .collect();
                (strict.to_string(), filled)
            })
            .collect()
    }

    /// Whether the project writes this shape in a file other than `skip`.
    fn known_elsewhere(&self, strict: &str, skip: usize) -> bool {
        self.strict_files.get(strict).is_some_and(|f| f.iter().any(|x| *x != skip))
    }
}

/// 0 right shape · 1 asked · 2 silent · 3 wrong.
pub(super) fn class_of(o: &Option<Outcome>, want: &(String, Vec<(String, String)>)) -> usize {
    match o {
        Some(Outcome::Code(c)) if c.asks.is_empty() => {
            if shape(&fill(&c.template, &c.asks, &[])) == *want {
                0
            } else {
                3
            }
        }
        Some(Outcome::Code(_)) => 1,
        _ => 2,
    }
}

fn evaluate(root: &str, show: bool) -> [Score; 4] {
    let (decls, targets, indexed, sources) = scan(root);
    let templates = Templates::from_sources(&decls, sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    // the declarations alone: what Bennu writes in a project whose calls it has not read
    let declared = Templates::synthesized(&decls);
    let index = Index::new(&indexed);
    let cap = env_num("BENNU_MLB_N", 1500);
    let stride = (targets.len() / cap.max(1)).max(1);
    let mut rng = Rng(16);
    // [in the domain: values only, with names] [outside it: values only, with names]
    let mut scores: [Score; 4] = Default::default();
    for t in targets.iter().step_by(stride).take(cap) {
        let (path, src) = (&sources[t.file].0, &sources[t.file].1);
        let without = format!("{}{}", &src[..t.start], &src[t.end..]);
        let want = shape(&t.call);
        let base = if t.domain { 0 } else { 2 };
        for with_names in [false, true] {
            let score = &mut scores[base + usize::from(with_names)];
            let command = command_for(t, with_names, &mut rng);
            score.n += 1;
            let got = answer_in(&decls, &declared, &without, t.start, &command, &[], &NoHabits, Site::held_out(path)).map(|r| r.outcome);
            let tokens = bennu_commands::words::tokens(&command);
            let tuned = templates.answer(&decls, &scope_at(&without, t.start), &tokens, &NoHabits, Site::held_out(path));
            let tuned_class = class_of(&tuned, &want);
            score.tuned[tuned_class] += 1;
            if tuned_class != 0 {
                let cause = templates.diagnose(&decls, &scope_at(&without, t.start), &tokens, &NoHabits, &t.receiver_type, &t.method, t.values.len(), path);
                *score.template_misses.entry(cause).or_default() += 1;
                if show && with_names {
                    eprintln!("TEMPLATE MISS [{cause}] «{command}»\n   want {}", norm(&t.call));
                }
            }
            let started = std::time::Instant::now();
            let product = answer_in(&decls, &templates, &without, t.start, &command, &[], &NoHabits, Site::held_out(path)).map(|r| r.outcome);
            score.product_us += started.elapsed().as_micros();
            let product_class = class_of(&product, &want);
            score.product[product_class] += 1;
            // a sample of the right ones too (public projects only, like the misses): what a command that works looks like
            if show && with_names && product_class == 0 && score.product[0] % 12 == 1 {
                eprintln!("PRODUCT RIGHT «{command}»\n   got  {}", norm(&t.call));
            }
            if product_class != 0 {
                // the engine's own word for it, reduced to its kind (names and values taken out: numbers only)
                let kind = match (&product, product_class) {
                    (Some(Outcome::Silent(s)), _) => {
                        let w = s.why.split('«').next().unwrap_or("").trim().to_string();
                        let w = if w.is_empty() { s.why.split('»').nth(1).unwrap_or("").trim().to_string() } else { w };
                        format!("silent: {}", w.chars().take(60).collect::<String>())
                    }
                    (Some(Outcome::Code(c)), 1) => {
                        // the question's kind: its words, the names and values left out
                        let q = c.asks.first().map(|a| a.question.clone()).unwrap_or_default();
                        let q: String = q.split('«').map(|p| p.split_once('»').map_or(p, |(_, r)| r)).collect::<Vec<_>>().join("…");
                        let q: String = q.split(' ').map(|w| if w.chars().any(|c| c.is_ascii_uppercase() || c == '_' || c == '.') { "X" } else { w }).collect::<Vec<_>>().join(" ");
                        format!("asked: {}", q.chars().take(50).collect::<String>())
                    }
                    (_, 1) => "asked".to_string(),
                    (Some(Outcome::Code(c)), 3) => {
                        let w = fill(&c.template, &c.asks, &[]);
                        if norm(&w).contains(&format!(".{}(", t.method)) { "WRONG (same method)".to_string() } else { "WRONG (another method)".to_string() }
                    }
                    _ => "silent: no reply".to_string(),
                };
                let tmpl = templates.diagnose(&decls, &scope_at(&without, t.start), &tokens, &NoHabits, &t.receiver_type, &t.method, t.values.len(), path);
                // the call reduced to letters, no names: B a builder, C a constant, S a text, F a flag; and how many methods of
                // its receiver do what it does
                let letters: String = t.values.iter().map(|v| match v { Val::Const { .. } => 'C', Val::Str { .. } => 'S', Val::Flag { .. } => 'F' }).collect();
                let builder = if t.call.contains(".builder()") { "B" } else { "" };
                let action = bennu_commands::grammar::action_of(&t.method);
                let rivals = decls.class(&t.receiver_type).map_or(0, |c| c.methods.iter().filter(|m| action.is_some() && bennu_commands::grammar::action_of(&m.name) == action).count());
                // and the command the same way: V verb, R the receiver's subject, N a field's name, K a constant, w anything else
                let names_of: Vec<String> = t.values.iter().flat_map(|v| match v { Val::Const { name, .. } | Val::Str { name, .. } | Val::Flag { name, .. } => name.clone() }).collect();
                let subject = bennu_commands::decl::subject_of(&t.receiver_type);
                let said: String = tokens
                    .iter()
                    .enumerate()
                    .map(|(i, w)| {
                        if bennu_commands::words::verb(w).is_some() {
                            'V'
                        } else if subject.iter().any(|s| bennu_commands::words::names(w, s)) {
                            'R'
                        } else if names_of.contains(w) {
                            'N'
                        } else if bennu_commands::expr::constants_for(&decls, &tokens, i).0 > 0 {
                            'K'
                        } else {
                            'w'
                        }
                    })
                    .collect();
                *score.product_misses.entry(format!("{kind} | templates: {tmpl} | want {builder}{letters} | {rivals} alike | said {said}")).or_default() += 1;
                if show && with_names {
                    let got = match &product {
                        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
                        Some(Outcome::Silent(s)) => format!("SILENT {}", s.why),
                        _ => "nothing".into(),
                    };
                    eprintln!("PRODUCT MISS [{kind} | {tmpl}] «{command}»\n   want {}\n   got  {got}", norm(&t.call));
                }
            }
            let idx = index.ask(&command, t.file);
            let idx_hit = |k: usize| idx.get(k).is_some_and(|(s, c)| *s == want.0 && *c == want.1);
            score.index_top1 += idx_hit(0) as usize;
            score.index_top3 += (0..3).any(idx_hit) as usize;
            let index_best_right = idx_hit(0);
            match got {
                Some(Outcome::Code(c)) if c.asks.is_empty() => {
                    let w = fill(&c.template, &c.asks, &[]);
                    let ok_shape = shape(&w) == want;
                    score.exact += (norm(&w) == norm(&t.call)) as usize;
                    score.shape += ok_shape as usize;
                    score.wrong += (!ok_shape) as usize;
                    score.hybrid_a += ok_shape as usize;
                    score.hybrid_a_wrong += (!ok_shape) as usize;
                    score.hybrid_b += ok_shape as usize;
                    score.hybrid_b_wrong += (!ok_shape) as usize;
                    if !ok_shape {
                        let got_shape = shape(&w);
                        let kind = if !norm(&w).contains(&format!(".{}(", t.method)) {
                            "another method"
                        } else if got_shape.1.len() < want.1.len() && got_shape.0.contains(" S ") {
                            "a constant written as text"
                        } else if got_shape.1.len() != want.1.len() {
                            "other constants"
                        } else if got_shape.1 != want.1 {
                            "another constant of the same count"
                        } else {
                            "another shape (setters, nesting)"
                        };
                        *score.wrong_kinds.entry(kind).or_default() += 1;
                    }
                    if show && !ok_shape {
                        if t.domain { eprintln!("WRONG «{command}»\n   want {}\n   got  {}", norm(&t.call), norm(&w)); }
                    }
                }
                Some(Outcome::Code(c)) => {
                    score.asked += 1;
                    let combos = combinations(&c.asks.iter().map(|a| a.options.len()).collect::<Vec<_>>(), 64);
                    let filled: Vec<String> = combos.iter().map(|ch| fill(&c.template, &c.asks, ch)).collect();
                    score.asked_right += filled.iter().any(|w| shape(w) == want) as usize;
                    score.hybrid_a += index_best_right as usize;
                    score.hybrid_a_wrong += (!index_best_right) as usize;
                    // hybrid B: the one option the project already writes elsewhere
                    let known: Vec<&String> = filled.iter().filter(|w| index.known_elsewhere(&shape(w).0, t.file)).collect();
                    match known.as_slice() {
                        [one] => {
                            let ok = shape(one) == want;
                            score.hybrid_b += ok as usize;
                            score.hybrid_b_wrong += (!ok) as usize;
                        }
                        _ => score.hybrid_b_asked += 1,
                    }
                }
                other => {
                    if show && with_names {
                        let why = match &other {
                            Some(Outcome::Silent(s)) => s.why.clone(),
                            Some(Outcome::Actions { .. }) => "an action".into(),
                            _ => "no reply".into(),
                        };
                        if t.domain { eprintln!("SILENT «{command}» — {why}\n   want {}", norm(&t.call)); }
                    }
                    score.silent += 1;
                    score.hybrid_a += index_best_right as usize;
                    score.hybrid_a_wrong += (!index_best_right && !idx.is_empty()) as usize;
                }
            }
        }
    }
    scores
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m16_engine_against_templates() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    let show = env("BENNU_MLB_SHOW").is_some();
    let mut all: [Score; 4] = Default::default();
    const LABELS: [&str; 4] = ["IN DOMAIN · values only", "IN DOMAIN · with field names", "OUTSIDE · values only", "OUTSIDE · with field names"];
    for (i, root) in projects.split(':').filter(|r| !r.is_empty()).enumerate() {
        let scores = evaluate(root, show);
        // a private project is named by its position only
        let label = if show { Path::new(root).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default() } else { format!("project {}", i + 1) };
        eprintln!("{label}: in the domain {} calls, outside {}", scores[0].n, scores[2].n);
        for (a, s) in all.iter_mut().zip(&scores) {
            a.add(s);
        }
    }
    eprintln!("\n== all projects");
    for (s, l) in all.iter().zip(LABELS) {
        s.print(l);
    }
}
