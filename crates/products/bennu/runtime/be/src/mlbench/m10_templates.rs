//! M10 — would **templates** write whole method bodies? Measured before anything is built.
//!
//! A template is the body of a method with its names turned into slots: the parameters by position (`P0`, `P1`…), the fields of
//! the class (`F0`…), the locals by first appearance (`L0`…), string and number literals (`S`, `N`). Two strengths:
//! **strict** keeps members (`.findById`), types and calls as written; **loose** turns them into `M`, `T` and `C` as well, the
//! shape a hand-written, generic template would have.
//!
//! For every held-out method with a body of at least two statements (its whole file left out of everything it is compared with):
//!
//! 1. **ceiling** — does its template exist in the rest of the project? in a generic catalog (`BENNU_MLB_CATALOG`, e.g. Baeldung's
//!    tutorials; and `BENNU_MLB_ALGO` for the algorithms part alone)?
//! 2. **trigger** — the context a template would be keyed by (role of the class from its annotations and name, first word of the
//!    method name, return type, number of parameters): among the project's methods with the same key, is the most frequent strict
//!    template the right one (top 1, top 3)? And with the role left out — what the class's role adds.
//! 3. **fill** — the most frequent exemplar of the chosen template written for this method: its parameters renamed by position,
//!    its fields mapped to this class's fields of the same type. Exact body? How many leading statements exact (what a ghost
//!    text could offer one by one)?
//!
//! Numbers only; `BENNU_MLB_SHOW` is not read here, so no line of a private project is ever printed.
//!
//! `BENNU_MLB_PROJECTS=/a:/b BENNU_MLB_CATALOG=/c BENNU_MLB_ALGO=/d cargo test --release -p bennu-be mlbench::m10_templates -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use super::common::*;

/// One method with what a template key needs from around it.
pub(super) struct Method {
    pub file: usize,
    pub name: String,
    pub class: String,
    pub role: &'static str,
    pub verb: String,
    pub ret: String,
    pub params: Vec<(String, String)>,
    pub fields: Vec<(String, String)>,
    pub statements: Vec<String>,
    pub looping: bool,
}

pub(super) fn text<'a>(src: &'a str, n: &Node) -> &'a str {
    &src[n.start_byte()..n.end_byte()]
}

pub(super) fn kids<'t>(n: &Node<'t>) -> Vec<Node<'t>> {
    let mut c = n.walk();
    n.children(&mut c).collect()
}

/// The annotation names of a declaration's modifiers: `@RestController` → `RestController`.
pub(super) fn annotations(n: &Node, src: &str) -> Vec<String> {
    kids(n)
        .into_iter()
        .filter(|m| m.kind() == "modifiers")
        .flat_map(|m| kids(&m))
        .filter(|a| matches!(a.kind(), "marker_annotation" | "annotation"))
        .filter_map(|a| a.child_by_field_name("name").map(|nm| text(src, &nm).rsplit('.').next().unwrap_or("").to_string()))
        .collect()
}

/// What kind of class this is, from its annotations first and its name second.
pub(super) fn role_of(annos: &[String], name: &str, path: &str, interface: bool) -> &'static str {
    let has = |a: &str| annos.iter().any(|x| x == a);
    if path.contains("/test/") || name.ends_with("Test") || name.ends_with("Tests") || name.ends_with("IT") {
        "test"
    } else if has("RestController") || has("Controller") || name.ends_with("Controller") || name.ends_with("Resource") {
        "controller"
    } else if has("Repository") || has("Mapper") || name.ends_with("Repository") || name.ends_with("Dao") || (interface && name.ends_with("Mapper")) {
        "repository"
    } else if has("Service") || name.ends_with("Service") || name.ends_with("ServiceImpl") {
        "service"
    } else if name.ends_with("Mapper") || name.ends_with("Converter") || name.ends_with("Assembler") {
        "mapper"
    } else if has("Configuration") || name.ends_with("Config") || name.ends_with("Configuration") {
        "config"
    } else if has("Component") || has("Bean") {
        "component"
    } else {
        "other"
    }
}

/// `findByCode` → `find`; `toDto` → `to`.
fn verb_of(name: &str) -> String {
    name.chars().take_while(|c| c.is_ascii_lowercase()).collect()
}

pub(super) fn simple_type(ty: &str) -> String {
    let base = ty.split('<').next().unwrap_or(ty).trim();
    base.rsplit('.').next().unwrap_or(base).to_string()
}

pub(super) fn methods_in(src: &str, path: &str, file: usize, out: &mut Vec<Method>) {
    let Some(tree) = parse_java(src) else { return };
    let mut stack = vec![(tree.root_node(), "other", Vec::<(String, String)>::new(), String::new())];
    while let Some((n, role, fields, class)) = stack.pop() {
        let class = if matches!(n.kind(), "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration") {
            n.child_by_field_name("name").map_or(class.clone(), |nm| text(src, &nm).to_string())
        } else {
            class
        };
        let (role, fields) = if matches!(n.kind(), "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration") {
            let name = n.child_by_field_name("name").map_or("", |nm| text(src, &nm));
            let r = role_of(&annotations(&n, src), name, path, n.kind() == "interface_declaration");
            let mut fs = Vec::new();
            if let Some(body) = n.child_by_field_name("body") {
                for f in kids(&body).into_iter().filter(|f| f.kind() == "field_declaration") {
                    let ty = f.child_by_field_name("type").map_or(String::new(), |t| simple_type(text(src, &t)));
                    for d in kids(&f).into_iter().filter(|d| d.kind() == "variable_declarator") {
                        if let Some(nm) = d.child_by_field_name("name") {
                            fs.push((ty.clone(), text(src, &nm).to_string()));
                        }
                    }
                }
            }
            (r, fs)
        } else {
            (role, fields)
        };
        if n.kind() == "method_declaration" {
            if let (Some(name), Some(body)) = (n.child_by_field_name("name"), n.child_by_field_name("body")) {
                let statements: Vec<String> = kids(&body)
                    .into_iter()
                    .filter(|s| s.is_named() && !s.kind().ends_with("comment"))
                    .map(|s| text(src, &s).to_string())
                    .collect();
                if !statements.is_empty() {
                    let mut params = Vec::new();
                    if let Some(list) = n.child_by_field_name("parameters") {
                        for p in kids(&list).into_iter().filter(|p| p.kind() == "formal_parameter") {
                            if let (Some(t), Some(nm)) = (p.child_by_field_name("type"), p.child_by_field_name("name")) {
                                params.push((simple_type(text(src, &t)), text(src, &nm).to_string()));
                            }
                        }
                    }
                    let body_text = text(src, &body);
                    out.push(Method {
                        file,
                        name: text(src, &name).to_string(),
                        class: class.clone(),
                        role,
                        verb: verb_of(text(src, &name)),
                        ret: n.child_by_field_name("type").map_or("void".into(), |t| simple_type(text(src, &t))),
                        params,
                        fields: fields.clone(),
                        looping: body_text.contains("for (") || body_text.contains("while (") || body_text.contains("for("),
                        statements,
                    });
                }
            }
        }
        for k in kids(&n) {
            stack.push((k, role, fields.clone(), class.clone()));
        }
    }
}

pub(super) fn java_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if ![".git", "target", "build", "node_modules", "generated-sources"].contains(&name.as_str()) {
                java_files(&p, out);
            }
        } else if name.ends_with(".java") && std::fs::metadata(&p).is_ok_and(|m| m.len() < 400_000) {
            out.push(p);
        }
    }
}

pub(super) fn load(root: &str) -> Vec<Method> {
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    files.sort();
    let mut out = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if let Ok(src) = std::fs::read_to_string(f) {
            methods_in(&src, &f.to_string_lossy(), i, &mut out);
        }
    }
    out
}

/// The body as a template. `loose` also turns members, types and receiver-less calls into slots.
pub(super) fn template(m: &Method, loose: bool) -> String {
    template_of(&m.statements, &m.params, &m.fields, loose)
}

/// The template of any run of statements, with the method's parameters and the class's fields as the named slots.
pub(super) fn template_of(statements: &[String], params: &[(String, String)], fields: &[(String, String)], loose: bool) -> String {
    let mut locals: Vec<String> = Vec::new();
    let mut field_slots: Vec<String> = Vec::new();
    let mut out = String::new();
    for s in statements {
        let toks = crate::flc_ngram::tokens(s);
        for (i, t) in toks.iter().enumerate() {
            let b = t.as_bytes()[0];
            let after_dot = i > 0 && toks[i - 1] == ".";
            let call = toks.get(i + 1) == Some(&"(");
            let word = if b == b'"' || b == b'\'' {
                "S".to_string()
            } else if b.is_ascii_digit() {
                "N".to_string()
            } else if !(b.is_ascii_alphabetic() || b == b'_' || b == b'$') || is_keyword(t) {
                t.to_string()
            } else if after_dot {
                if loose { "M".into() } else { t.to_string() }
            } else if b.is_ascii_uppercase() {
                if loose { "T".into() } else { t.to_string() }
            } else if let Some(p) = params.iter().position(|(_, n)| n == t) {
                format!("P{p}")
            } else if fields.iter().any(|(_, n)| n == t) {
                let k = field_slots.iter().position(|f| f == t).unwrap_or_else(|| {
                    field_slots.push(t.to_string());
                    field_slots.len() - 1
                });
                format!("F{k}")
            } else if call {
                if loose { "C".into() } else { t.to_string() }
            } else {
                let k = locals.iter().position(|l| l == t).unwrap_or_else(|| {
                    locals.push(t.to_string());
                    locals.len() - 1
                });
                format!("L{k}")
            };
            out.push_str(&word);
            out.push(' ');
        }
        out.push('\n');
    }
    out
}

const KEYWORDS: &[&str] = &[
    "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "continue", "default", "do", "double", "else", "enum",
    "extends", "final", "finally", "float", "for", "if", "implements", "import", "instanceof", "int", "interface", "long", "new", "null",
    "package", "private", "protected", "public", "return", "short", "static", "super", "switch", "synchronized", "this", "throw", "throws",
    "try", "void", "volatile", "while", "true", "false", "var", "yield", "record",
];

pub(super) fn is_keyword(t: &str) -> bool {
    KEYWORDS.contains(&t)
}

/// `source`'s body written for `target`: its parameters renamed by position, its fields renamed to `target`'s fields of the
/// same type (when that type names exactly one). `None` when a parameter or a field has no counterpart.
pub(super) fn fill(source: &Method, target: &Method) -> Option<Vec<String>> {
    if source.params.len() != target.params.len() {
        return None;
    }
    let mut rename: HashMap<&str, &str> = HashMap::new();
    for ((_, from), (_, to)) in source.params.iter().zip(&target.params) {
        rename.insert(from, to);
    }
    for (ty, from) in &source.fields {
        let same: Vec<&(String, String)> = target.fields.iter().filter(|(t, _)| t == ty).collect();
        if let [only] = same.as_slice() {
            rename.insert(from, &only.1);
        }
    }
    let mut out = Vec::new();
    for s in &source.statements {
        let toks = crate::flc_ngram::tokens(s);
        let mut line = String::with_capacity(s.len());
        let mut last = 0;
        for (i, t) in toks.iter().enumerate() {
            let after_dot = i > 0 && toks[i - 1] == ".";
            if let Some(to) = rename.get(t).filter(|_| !after_dot) {
                let at = t.as_ptr() as usize - s.as_ptr() as usize;
                line.push_str(&s[last..at]);
                line.push_str(to);
                last = at + t.len();
            } else if !after_dot && source.fields.iter().any(|(_, f)| f == t) && !rename.contains_key(t) {
                return None;
            }
        }
        line.push_str(&s[last..]);
        out.push(line);
    }
    Some(out)
}

pub(super) fn flat(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

#[derive(Default)]
struct Tally {
    n: usize,
    in_project_strict: usize,
    in_project_loose: usize,
    in_catalog_strict: usize,
    in_catalog_loose: usize,
    in_algo_loose: usize,
    keyed: usize,
    top1: usize,
    top3: usize,
    top1_no_role: usize,
    filled: usize,
    exact_body: usize,
    lead_statements: usize,
    statements: usize,
}

impl Tally {
    fn add(&mut self, o: &Tally) {
        self.n += o.n;
        self.in_project_strict += o.in_project_strict;
        self.in_project_loose += o.in_project_loose;
        self.in_catalog_strict += o.in_catalog_strict;
        self.in_catalog_loose += o.in_catalog_loose;
        self.in_algo_loose += o.in_algo_loose;
        self.keyed += o.keyed;
        self.top1 += o.top1;
        self.top3 += o.top3;
        self.top1_no_role += o.top1_no_role;
        self.filled += o.filled;
        self.exact_body += o.exact_body;
        self.lead_statements += o.lead_statements;
        self.statements += o.statements;
    }

    fn line(&self, label: &str) -> String {
        let p = |x: usize| if self.n == 0 { 0.0 } else { 100.0 * x as f64 / self.n as f64 };
        format!(
            "{label:<24} n {:>5} | in project strict {:>5.1}% loose {:>5.1}% | catalog strict {:>4.1}% loose {:>5.1}% algo {:>4.1}% | keyed {:>5.1}% top1 {:>5.1}% top3 {:>5.1}% (no role {:>5.1}%) | exact body {:>5.1}% | leading statements {:>5.1}%",
            self.n,
            p(self.in_project_strict),
            p(self.in_project_loose),
            p(self.in_catalog_strict),
            p(self.in_catalog_loose),
            p(self.in_algo_loose),
            p(self.keyed),
            p(self.top1),
            p(self.top3),
            p(self.top1_no_role),
            p(self.exact_body),
            if self.statements == 0 { 0.0 } else { 100.0 * self.lead_statements as f64 / self.statements as f64 },
        )
    }
}

fn templates_of(roots: &str) -> (HashSet<String>, HashSet<String>) {
    let (mut strict, mut loose) = (HashSet::new(), HashSet::new());
    for root in roots.split(':').filter(|r| !r.is_empty()) {
        for m in load(root).into_iter().filter(|m| m.statements.len() >= 2) {
            strict.insert(template(&m, false));
            loose.insert(template(&m, true));
        }
    }
    (strict, loose)
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m10_template_potential() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    let (cat_strict, cat_loose) = env("BENNU_MLB_CATALOG").map(|c| templates_of(&c)).unwrap_or_default();
    let (_, algo_loose) = env("BENNU_MLB_ALGO").map(|c| templates_of(&c)).unwrap_or_default();
    eprintln!("catalog: {} strict / {} loose templates; algorithms: {} loose", cat_strict.len(), cat_loose.len(), algo_loose.len());
    let wanted = env_num("BENNU_MLB_N", 3000);
    for root in projects.split(':').filter(|r| !r.is_empty()) {
        let methods: Vec<Method> = load(root).into_iter().filter(|m| m.statements.len() >= 2).collect();
        let strict: Vec<String> = methods.iter().map(|m| template(m, false)).collect();
        let loose: Vec<String> = methods.iter().map(|m| template(m, true)).collect();
        // where each template occurs, by file, to leave the held-out file out
        let mut strict_files: HashMap<&str, HashSet<usize>> = HashMap::new();
        let mut loose_files: HashMap<&str, HashSet<usize>> = HashMap::new();
        let mut by_key: HashMap<(&str, &str, &str, usize), Vec<usize>> = HashMap::new();
        let mut by_key_no_role: HashMap<(&str, &str, usize), Vec<usize>> = HashMap::new();
        for (i, m) in methods.iter().enumerate() {
            strict_files.entry(&strict[i]).or_default().insert(m.file);
            loose_files.entry(&loose[i]).or_default().insert(m.file);
            by_key.entry((m.role, &m.verb, &m.ret, m.params.len())).or_default().push(i);
            by_key_no_role.entry((&m.verb, &m.ret, m.params.len())).or_default().push(i);
        }
        let elsewhere = |map: &HashMap<&str, HashSet<usize>>, t: &str, file: usize| map.get(t).is_some_and(|fs| fs.iter().any(|f| *f != file));
        let ranked = |ids: &[usize], file: usize| -> Vec<(String, Vec<usize>)> {
            let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
            for &j in ids.iter().filter(|&&j| methods[j].file != file) {
                groups.entry(&strict[j]).or_default().push(j);
            }
            let mut v: Vec<(String, Vec<usize>)> = groups.into_iter().map(|(t, js)| (t.to_string(), js)).collect();
            v.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
            v
        };
        let mut per_role: BTreeMap<&str, Tally> = BTreeMap::new();
        let mut per_size: BTreeMap<&str, Tally> = BTreeMap::new();
        let mut looping = Tally::default();
        let stride = (methods.len() / wanted.max(1)).max(1);
        for (i, m) in methods.iter().enumerate().step_by(stride).take(wanted) {
            let mut t = Tally { n: 1, statements: m.statements.len(), ..Default::default() };
            t.in_project_strict = elsewhere(&strict_files, &strict[i], m.file) as usize;
            t.in_project_loose = elsewhere(&loose_files, &loose[i], m.file) as usize;
            t.in_catalog_strict = cat_strict.contains(&strict[i]) as usize;
            t.in_catalog_loose = cat_loose.contains(&loose[i]) as usize;
            t.in_algo_loose = algo_loose.contains(&loose[i]) as usize;
            let candidates = ranked(by_key.get(&(m.role, m.verb.as_str(), m.ret.as_str(), m.params.len())).map_or(&[][..], |v| v), m.file);
            if !candidates.is_empty() {
                t.keyed = 1;
                t.top1 = (candidates[0].0 == strict[i]) as usize;
                t.top3 = candidates.iter().take(3).any(|c| c.0 == strict[i]) as usize;
                // the chosen template, written for this method from its first exemplar that can be filled
                if let Some(body) = candidates[0].1.iter().find_map(|&j| fill(&methods[j], m)) {
                    t.filled = 1;
                    t.exact_body = (body.len() == m.statements.len() && body.iter().zip(&m.statements).all(|(a, b)| flat(a) == flat(b))) as usize;
                    t.lead_statements = body.iter().zip(&m.statements).take_while(|(a, b)| flat(a) == flat(b)).count();
                }
            }
            let no_role = ranked(by_key_no_role.get(&(m.verb.as_str(), m.ret.as_str(), m.params.len())).map_or(&[][..], |v| v), m.file);
            t.top1_no_role = no_role.first().is_some_and(|c| c.0 == strict[i]) as usize;
            per_role.entry(m.role).or_default().add(&t);
            let size = match m.statements.len() {
                2 => "2 statements",
                3..=5 => "3-5 statements",
                _ => "6+ statements",
            };
            per_size.entry(size).or_default().add(&t);
            if m.looping {
                looping.add(&t);
            }
        }
        let mut all = Tally::default();
        per_role.values().for_each(|t| all.add(t));
        let label = Path::new(root).file_name().and_then(|n| n.to_str()).unwrap_or("?");
        eprintln!("\n== {label} ({} methods with 2+ statements)", methods.len());
        eprintln!("{}", all.line("ALL"));
        for (r, t) in &per_role {
            eprintln!("{}", t.line(&format!("role {r}")));
        }
        for (s, t) in &per_size {
            eprintln!("{}", t.line(s));
        }
        eprintln!("{}", looping.line("with a loop"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(params: &[(&str, &str)], fields: &[(&str, &str)], body: &[&str]) -> Method {
        Method {
            file: 0,
            name: "find".into(),
            class: "OrderService".into(),
            role: "service",
            verb: "find".into(),
            ret: "Order".into(),
            params: params.iter().map(|(t, n)| (t.to_string(), n.to_string())).collect(),
            fields: fields.iter().map(|(t, n)| (t.to_string(), n.to_string())).collect(),
            statements: body.iter().map(|s| s.to_string()).collect(),
            looping: false,
        }
    }

    #[test]
    fn two_bodies_that_differ_only_in_names_share_a_template_and_one_fills_the_other() {
        let a = method(&[("Long", "id")], &[("OrderRepository", "repo")], &["Order o = repo.findById(id).orElseThrow();", "return o;"]);
        let b = method(&[("Long", "code")], &[("OrderRepository", "orders")], &["Order x = orders.findById(code).orElseThrow();", "return x;"]);
        assert_eq!(template(&a, false), template(&b, false));
        let body = fill(&a, &b).expect("a field of the same type");
        assert_eq!(body[0], "Order o = orders.findById(code).orElseThrow();", "the local keeps the exemplar's name");
    }

    #[test]
    fn loose_templates_forget_members_and_types() {
        let a = method(&[("Long", "id")], &[], &["Order o = load(id);", "return o.total();"]);
        let b = method(&[("Long", "id")], &[], &["Invoice i = fetch(id);", "return i.amount();"]);
        assert_ne!(template(&a, false), template(&b, false));
        assert_eq!(template(&a, true), template(&b, true));
    }

    #[test]
    fn the_role_comes_from_annotations_then_from_the_name() {
        assert_eq!(role_of(&["RestController".into()], "Api", "/src/main/X.java", false), "controller");
        assert_eq!(role_of(&[], "OrderServiceImpl", "/src/main/X.java", false), "service");
        assert_eq!(role_of(&[], "OrderService", "/src/test/X.java", false), "test");
        assert_eq!(verb_of("findByCode"), "find");
    }
}
