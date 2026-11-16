//! M14 — a short command turned into a call **from the declarations alone**, no example of use.
//!
//! "lista comunicazioni stato bozza tipo fs11": the words name the service (a class whose name holds them), the action (a method
//! of that class whose verb the dictionary knows), and the values; the declarations say the rest — the method takes a type that
//! has a builder (Lombok's `@Builder`, or a static `builder()` returning a class of setters), the builder's setters take enum
//! types, the enums have the constants. Nothing is learned from how the project already calls anything: this is the case of a
//! call written for the first time.
//!
//! Targets are the project's calls whose argument is a builder and whose receiver is a field of the class around them (a
//! service, a repository). Each becomes a command — the verb, the service's subject, and for every setter given an enum constant
//! its name and its value (or, in the second form, **the value alone**, the setter to be found from the constant's type) — and
//! the command is resolved against the declarations, with the class around the call as the only context (its fields: which
//! services are at hand). Measured: the service, the method, every value in the right setter, the whole call; and where the
//! declarations leave a choice open (two services, two methods, two setters of the same type) — the place a ranker learned from
//! the user's corrections would decide. Numbers only.
//!
//! `BENNU_MLB_PROJECTS=/a:/b cargo test --release -p bennu-be m14_commands_from_declarations -- --ignored --nocapture`

use std::collections::{HashMap, HashSet};
use std::path::Path;

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use super::common::*;
use super::m10_templates::{annotations, flat, java_files, kids, simple_type, text};
use super::m12_commands::{bucket_of_verb, builder_args, constant, stem, words, words_for};
use super::m4_methods::subwords;
use super::m9_grammar::{parse_name, Action};

// ---- the declarations --------------------------------------------------------------------------------------------------------

#[derive(Default, Clone)]
pub(super) struct Class {
    pub name: String,
    pub constants: Vec<String>,
    /// (name, parameter types, return type, static)
    pub methods: Vec<(String, Vec<String>, String, bool)>,
    /// (type, name), static fields left out
    pub fields: Vec<(String, String)>,
    pub lombok_builder: bool,
    /// The return type of each method as written (`List<Message>`), in the order of `methods`.
    pub full_returns: Vec<String>,
}

#[derive(Default)]
pub(super) struct Decls {
    pub classes: HashMap<String, Vec<Class>>,
}

const ROLE_WORDS: &[&str] = &["service", "impl", "controller", "repository", "repo", "dao", "client", "manager", "api", "facade", "adapter", "helper", "port", "gateway"];

pub(super) fn subject_of(class: &str) -> Vec<String> {
    subwords(class).into_iter().filter(|w| !ROLE_WORDS.contains(&w.as_str())).collect()
}

impl Decls {
    pub(super) fn class(&self, name: &str) -> Option<&Class> {
        self.classes.get(name).and_then(|v| v.first())
    }

    /// The setters of the builder of `ty`, with the type each takes.
    pub(super) fn builder_setters(&self, ty: &str) -> Option<Vec<(String, String)>> {
        let c = self.class(ty)?;
        if c.lombok_builder {
            return Some(c.fields.clone().into_iter().map(|(t, n)| (n, t)).collect());
        }
        let (_, _, ret, _) = c.methods.iter().find(|m| m.0 == "builder" && m.3)?;
        let b = self.class(ret)?;
        Some(b.methods.iter().filter(|m| m.2 == b.name && m.1.len() == 1 && m.0 != "build").map(|m| (m.0.clone(), m.1[0].clone())).collect())
    }

    /// Enum types that hold a constant written `value` (lower case, no underscores).
    fn constants_named(&self, value: &str) -> Vec<(String, String)> {
        self.classes
            .values()
            .flatten()
            .flat_map(|c| c.constants.iter().filter(|k| k.to_lowercase().replace('_', "") == value).map(|k| (c.name.clone(), k.clone())))
            .collect()
    }
}

/// A field's or a parameter's type, simple; a collection keeps its element (`List<Segment>`), which is what a setter taking
/// several values of an enum is recognised by.
pub(super) fn decl_type(ty: &str) -> String {
    let base = simple_type(ty);
    let inner = ty.split_once('<').and_then(|(_, r)| r.rsplit_once('>')).map(|(i, _)| simple_type(i.trim()));
    match inner {
        Some(el) if matches!(base.as_str(), "List" | "Set" | "Collection" | "Iterable") && !el.contains(',') => format!("{base}<{el}>"),
        _ => base,
    }
}

pub(super) fn class_of(n: &Node, src: &str) -> Class {
    let mut c = Class { name: n.child_by_field_name("name").map_or(String::new(), |x| text(src, &x).to_string()), ..Default::default() };
    c.lombok_builder = annotations(n, src).iter().any(|a| a == "Builder" || a == "SuperBuilder");
    let Some(body) = n.child_by_field_name("body") else { return c };
    for k in kids(&body) {
        match k.kind() {
            "enum_body_declarations" => {}
            "enum_constant" => {
                if let Some(x) = k.child_by_field_name("name") {
                    c.constants.push(text(src, &x).to_string());
                }
            }
            "field_declaration" => {
                let mods = kids(&k).into_iter().find(|m| m.kind() == "modifiers").map_or(String::new(), |m| text(src, &m).to_string());
                if mods.contains("static") {
                    continue;
                }
                let ty = k.child_by_field_name("type").map_or(String::new(), |t| decl_type(text(src, &t)));
                for d in kids(&k).into_iter().filter(|d| d.kind() == "variable_declarator") {
                    if let Some(x) = d.child_by_field_name("name") {
                        c.fields.push((ty.clone(), text(src, &x).to_string()));
                    }
                }
            }
            "method_declaration" => {
                let name = k.child_by_field_name("name").map_or(String::new(), |x| text(src, &x).to_string());
                let ret = k.child_by_field_name("type").map_or(String::new(), |t| simple_type(text(src, &t)));
                c.full_returns.push(k.child_by_field_name("type").map_or(String::new(), |t| text(src, &t).replace(' ', "")));
                let is_static = kids(&k).into_iter().any(|m| m.kind() == "modifiers" && text(src, &m).contains("static"));
                let params = k
                    .child_by_field_name("parameters")
                    .map(|p| kids(&p).into_iter().filter(|f| f.kind() == "formal_parameter").filter_map(|f| f.child_by_field_name("type").map(|t| decl_type(text(src, &t)))).collect())
                    .unwrap_or_default();
                c.methods.push((name, params, ret, is_static));
            }
            _ => {}
        }
    }
    c
}

// ---- the targets -------------------------------------------------------------------------------------------------------------

struct Target {
    receiver: String,
    receiver_type: String,
    method: String,
    /// The setters given an enum constant: (setter, type, constant)
    constants: Vec<(String, String, String)>,
    other_setters: usize,
    /// The fields of the class around the call: what services are at hand.
    at_hand: Vec<(String, String)>,
}

fn scan(root: &str) -> (Decls, Vec<Target>) {
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    files.sort();
    let mut decls = Decls::default();
    let mut targets = Vec::new();
    for f in &files {
        let Ok(src) = std::fs::read_to_string(f) else { continue };
        let Some(tree) = parse_java(&src) else { continue };
        let mut stack = vec![(tree.root_node(), Vec::<(String, String)>::new())];
        while let Some((n, fields)) = stack.pop() {
            let fields = if matches!(n.kind(), "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration") {
                let c = class_of(&n, &src);
                let f = c.fields.clone();
                decls.classes.entry(c.name.clone()).or_default().push(c);
                f
            } else {
                fields
            };
            if n.kind() == "method_invocation" {
                if let (Some(name), Some(args), Some(obj)) = (n.child_by_field_name("name"), n.child_by_field_name("arguments"), n.child_by_field_name("object")) {
                    let receiver = text(&src, &obj).trim_start_matches("this.").to_string();
                    let receiver_type = fields.iter().find(|(_, f)| *f == receiver).map(|(t, _)| t.clone());
                    for a in kids(&args).into_iter().filter(|a| a.is_named()) {
                        if let (Some((_, setters)), Some(rt)) = (builder_args(&a, &src), receiver_type.clone()) {
                            let constants: Vec<(String, String, String)> = setters.iter().filter_map(|(s, v)| constant(v).map(|(t, k)| (s.clone(), t.to_string(), k.to_string()))).collect();
                            if !constants.is_empty() {
                                targets.push(Target {
                                    receiver: receiver.clone(),
                                    receiver_type: rt,
                                    method: text(&src, &name).to_string(),
                                    other_setters: setters.len() - constants.len(),
                                    constants,
                                    at_hand: fields.clone(),
                                });
                            }
                        }
                    }
                }
            }
            for k in kids(&n) {
                stack.push((k, fields.clone()));
            }
        }
    }
    (decls, targets)
}

// ---- the command and its resolution ------------------------------------------------------------------------------------------

fn command_for(t: &Target, with_setter_names: bool, rng: &mut u64) -> String {
    let mut next = || {
        *rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*rng >> 33) as usize
    };
    let action = parse_name(&t.method).map(|p| p.action).unwrap_or(Action::Find);
    let verbs = words_for(action);
    let mut out = vec![verbs[next() % verbs.len()].to_string()];
    out.extend(subject_of(&t.receiver_type));
    for (setter, _, k) in &t.constants {
        if with_setter_names {
            out.extend(subwords(setter));
        }
        out.push(k.to_lowercase().replace('_', ""));
    }
    out.join(" ")
}

#[derive(Default)]
struct Tally {
    n: usize,
    service: usize,
    service_ambiguous: usize,
    method: usize,
    method_ambiguous: usize,
    values: usize,
    value_ambiguous: usize,
    whole: usize,
}

fn resolve(decls: &Decls, t: &Target, command: &str, tally: &mut Tally) {
    tally.n += 1;
    let ws = words(command);
    let stems: HashSet<String> = ws.iter().map(|w| stem(w)).collect();
    let verb = ws.first().and_then(|w| bucket_of_verb(w)).unwrap_or(Action::Find);
    let acts = |m: &str| parse_name(m).map(|p| p.action) == Some(verb);
    // 1. the service: a class whose subject is in the command and that has a method of the verb taking a builder's type
    let mut services: Vec<(usize, bool, &Class)> = decls
        .classes
        .values()
        .flatten()
        .filter(|c| c.methods.iter().any(|m| acts(&m.0) && m.1.iter().any(|p| decls.builder_setters(p).is_some())))
        .map(|c| (subject_of(&c.name).iter().filter(|w| stems.contains(&stem(w))).count(), t.at_hand.iter().any(|(ty, _)| *ty == c.name), c))
        .filter(|(n, _, _)| *n > 0)
        .collect();
    // the most words of the command; then one already at hand in the class being written
    services.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.name.cmp(&b.2.name)));
    let Some(&(best_n, best_hand, svc)) = services.first() else { return };
    tally.service_ambiguous += (services.iter().filter(|s| s.0 == best_n && s.1 == best_hand).count() > 1) as usize;
    tally.service += (svc.name == t.receiver_type) as usize;
    // 2. the method: of the verb, taking a builder's type whose setters cover the command's setter words; fewer parameters first
    let mut methods: Vec<(usize, usize, &(String, Vec<String>, String, bool))> = svc
        .methods
        .iter()
        .filter(|m| acts(&m.0))
        .filter_map(|m| {
            let setters = m.1.iter().find_map(|p| decls.builder_setters(p))?;
            let covered = setters.iter().filter(|(s, _)| subwords(s).iter().all(|w| stems.contains(&stem(w)))).count();
            Some((covered, m.1.len(), m))
        })
        .collect();
    methods.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2 .0.cmp(&b.2 .0)));
    let Some(&(cov, np, m)) = methods.first() else { return };
    tally.method_ambiguous += (methods.iter().filter(|x| x.0 == cov && x.1 == np).count() > 1) as usize;
    tally.method += (m.0 == t.method) as usize;
    // 3. the values: each to the setter that takes its enum type, by name when the command names it
    let Some(setters) = m.1.iter().find_map(|p| decls.builder_setters(p)) else { return };
    let mut placed: HashSet<(String, String)> = HashSet::new();
    let mut ambiguous = false;
    for (k, w) in ws.iter().enumerate() {
        let kinds = decls.constants_named(w);
        if kinds.is_empty() {
            continue;
        }
        let fits: Vec<(&String, &(String, String))> =
            setters.iter().filter_map(|(s, ty)| kinds.iter().find(|(e, _)| e == ty).map(|kc| (s, kc))).collect();
        let named = fits.iter().find(|(s, _)| k > 0 && subwords(s).iter().any(|x| stem(x) == stem(&ws[k - 1])));
        let choice = named.or_else(|| {
            ambiguous |= fits.len() > 1;
            fits.first()
        });
        if let Some((s, (e, c))) = choice {
            placed.insert((s.to_string(), format!("{e}.{c}")));
        }
    }
    tally.value_ambiguous += ambiguous as usize;
    let want: HashSet<(String, String)> = t.constants.iter().map(|(s, ty, k)| (s.clone(), format!("{ty}.{k}"))).collect();
    let values_ok = want == placed;
    tally.values += values_ok as usize;
    // 4. the whole call: the service's field at hand, the method, every value, and nothing the command did not say
    let receiver = t.at_hand.iter().find(|(ty, _)| *ty == svc.name).map(|(_, n)| n.clone());
    tally.whole += (receiver.as_deref().map(flat) == Some(flat(&t.receiver)) && m.0 == t.method && values_ok && t.other_setters == 0) as usize;
}

fn pct(x: usize, n: usize) -> f64 {
    if n == 0 { 0.0 } else { 100.0 * x as f64 / n as f64 }
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m14_commands_from_declarations() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    for root in projects.split(':').filter(|r| !r.is_empty()) {
        let label = Path::new(root).file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        let (decls, targets) = scan(root);
        let builders = decls.classes.keys().filter(|c| decls.builder_setters(c).is_some()).count();
        let only_constants = targets.iter().filter(|t| t.other_setters == 0).count();
        eprintln!("\n== {label}: {} classes, {builders} with a builder; {} calls with a builder on a field (of which {only_constants} with only constants)", decls.classes.len(), targets.len());
        for (form, names) in [("setter names and values", true), ("values only", false)] {
            let mut rng = 5u64;
            let mut t = Tally::default();
            for target in &targets {
                let command = command_for(target, names, &mut rng);
                resolve(&decls, target, &command, &mut t);
            }
            eprintln!(
                "  [{form:<24}] n {:>4} | service {:>5.1}% (left open {:>4.1}%) | method {:>5.1}% (open {:>4.1}%) | values in their setters {:>5.1}% (open {:>4.1}%) | whole call {:>5.1}%",
                t.n,
                pct(t.service, t.n),
                pct(t.service_ambiguous, t.n),
                pct(t.method, t.n),
                pct(t.method_ambiguous, t.n),
                pct(t.values, t.n),
                pct(t.value_ambiguous, t.n),
                pct(t.whole, t.n)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = r#"
enum Status { DRAFT, SENT }
enum Kind { A1, B2 }
@Builder class Filter { private Status status; private Kind kind; }
class Message {}
class MessageService { public List<Message> list(Filter f) { return null; } public Message save(Message m) { return m; } }
class Screen {
    private MessageService messageService;
    void show() { messageService.list(Filter.builder().status(Status.DRAFT).kind(Kind.A1).build()); }
}
"#;

    #[test]
    fn a_command_is_resolved_from_the_declarations_alone() {
        let dir = std::env::temp_dir().join(format!("m14-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("All.java"), CODE).unwrap();
        let (decls, targets) = scan(dir.to_str().unwrap());
        assert_eq!(targets.len(), 1);
        assert_eq!(decls.builder_setters("Filter").unwrap().len(), 2);
        for names in [true, false] {
            let mut t = Tally::default();
            let mut rng = 1u64;
            let command = command_for(&targets[0], names, &mut rng);
            resolve(&decls, &targets[0], &command, &mut t);
            assert_eq!((t.service, t.method, t.values, t.whole), (1, 1, 1, 1), "{command}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
