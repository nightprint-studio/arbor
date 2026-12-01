//! Templates: every call a command can write, as text with typed slots.
//!
//! Two sources, one reader. **The project's own calls** — every call on a field of a class (a service, a repository, a
//! client) whose arguments are values (enum constants, `static final` constants, strings, flags, or a builder of them) — become
//! a **shape**: the call with the field replaced by `⦃r⦄` and each value by a typed slot `⦃n⦄`; identical shapes are one,
//! counted, with the files that write them. **The declarations** give a shape to every method nobody calls yet
//! ([`synth`]): its parameters are its slots, a filter's builder one slot of all its setters, a `Pageable` the page in scope.
//!
//! A command is read ([`read`]) with the same binder for every shape — the dictionary, the constants, names of several words,
//! negations, the constant that names its field — on the shapes whose receiver the command names and whose verb is the
//! command's. A shape answers only when every one of its slots takes a word and every word finds a slot. The project's own
//! shapes come before the declared ones; what is still a tie is a question (which service, which method, which way).

use std::collections::HashMap;

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

mod pairs;
mod read;
mod synth;
#[cfg(test)]
mod tests;

pub use read::{returns_many, Candidate, Explanation, Feature, Rejected, Site};
#[cfg(test)]
pub(crate) use read::type_fit;

use crate::decl::{kids, subject_of, text, Decls, TYPE_KINDS};
use crate::words::subwords;

/// Whether a file is a test: under a `test` folder, or named like one.
pub fn is_test_path(file: &str) -> bool {
    file.contains("/test/") || file.contains("\\test\\") || file.ends_with("Test.java") || file.ends_with("Tests.java") || file.ends_with("IT.java")
}

/// The words of a test's name that say it is a test, not what it does.
const TEST_WORDS: &[&str] = &["test", "should", "dovrebbe", "deve", "when", "then", "given", "quando", "allora", "verifica", "correttamente", "correctly", "works", "funziona"];

/// How many comments a shape keeps: enough to learn from, few enough to stay a sample.
const MAX_COMMENTS: usize = 5;

/// The comment right above the statement `call` is in — `// recupera le comunicazioni in bozza` — when it reads as words, not
/// as code left commented out or a note to self (`TODO`). Contiguous line comments are one.
fn comment_above(src: &str, call: &Node) -> Option<String> {
    let mut statement = *call;
    while !(statement.kind().ends_with("statement") || statement.kind() == "local_variable_declaration") {
        statement = statement.parent()?;
        if matches!(statement.kind(), "method_declaration" | "class_body" | "lambda_expression") {
            return None;
        }
    }
    let mut lines: Vec<String> = Vec::new();
    let mut row = statement.start_position().row;
    let mut prev = statement.prev_sibling();
    while let Some(p) = prev {
        if !matches!(p.kind(), "line_comment" | "block_comment") || p.end_position().row + 1 != row {
            break;
        }
        lines.push(comment_text(&src[p.byte_range()]));
        row = p.start_position().row;
        prev = p.prev_sibling();
    }
    lines.reverse();
    let text = lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    let words = text.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count();
    let lower = text.to_lowercase();
    let code = [";", "(", "{", "=", "->"].iter().any(|c| text.contains(c));
    let note = ["todo", "fixme", "xxx", "hack"].iter().any(|n| lower.starts_with(n));
    ((2..=20).contains(&words) && !code && !note).then_some(text)
}

fn comment_text(comment: &str) -> String {
    comment
        .trim_start_matches("//")
        .trim_start_matches("/*")
        .trim_end_matches("*/")
        .lines()
        .map(|l| l.trim().trim_start_matches('*').trim())
        .collect::<Vec<_>>()
        .join(" ")
}

/// One way the project calls something.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The call, one line, `⦃r⦄` for the receiver and `⦃n⦄` for slot `n`.
    pub text: String,
    pub receiver_type: String,
    pub method: String,
    /// `(name, value type)`: the setter's or the parameter's name, and `String` / `boolean` / the constant's type.
    pub slots: Vec<(String, String)>,
    /// How each constant slot's owner is written here (`Snake.Direction`), so a value comes back qualified the same way;
    /// empty for a text or a flag.
    pub qualifiers: Vec<String>,
    /// The constants seen in each slot: for a library's constant (type `§Owner`) the only values the slot knows.
    pub seen: Vec<Vec<String>>,
    /// The constants seen in each slot only in tests: offered to a command typed in a test, never to the code under test.
    pub seen_tests: Vec<Vec<String>>,
    /// The files that write it, and how many times each.
    pub files: HashMap<String, usize>,
    pub count: usize,
    /// Made from a declaration, not from a call the project writes: offered only below the project's own shapes.
    pub synthetic: bool,
    /// What the call returns, as declared (`List<Message>`); empty when the method is not the project's.
    pub ret: String,
    /// How many arguments the call takes.
    pub arity: usize,
    /// Words a test says this call with: the name of the test method it is written in (`dovrebbeTrovarePraticheSospese`).
    pub aliases: Vec<String>,
    /// What the project says this call does, in its own words: the comments written right above it
    /// (`// recupera le comunicazioni in bozza`). A few at most; commented-out code is not one.
    pub comments: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Templates {
    pub shapes: Vec<Shape>,
    by_text: HashMap<String, usize>,
    /// A word of a receiver type's subject → the shapes on that type: a command only tries the shapes of what it names.
    by_subject: HashMap<String, Vec<usize>>,
    /// A word of a method's name → the shapes of that method: a command that says the method's whole name reaches it
    /// without naming its service.
    by_method: HashMap<String, Vec<usize>>,
    /// Per file, the catalog's constructs its methods write (see [`crate::recognize`]): how the project writes them, and
    /// what each method does.
    uses: HashMap<String, Vec<crate::recognize::Use>>,
    /// The statements the project writes in pairs, the second using what the first declared.
    pairs: Vec<pairs::Pair>,
}

/// What a value argument is, given the name of the slot it fills: its value type, or `None` when it is no value (a variable,
/// a call) — the call is then no template. `Some(None)` is a value kept as written (a library's constant, a number).
/// A slot's value as found: its type, how its owner is written, the constant.
struct Found {
    ty: String,
    qualifier: String,
    constant: Option<String>,
}

fn value_type(decls: &Decls, arg: &str) -> Option<Option<Found>> {
    let a = arg.trim();
    if a.starts_with('"') && a.ends_with('"') && a.len() >= 2 && !a[1..a.len() - 1].contains('"') {
        return Some(Some(Found { ty: "String".into(), qualifier: String::new(), constant: None }));
    }
    if a == "true" || a == "false" {
        return Some(Some(Found { ty: "boolean".into(), qualifier: String::new(), constant: None }));
    }
    if a.parse::<f64>().is_ok() || a.ends_with('L') && a[..a.len() - 1].parse::<i64>().is_ok() {
        return Some(None);
    }
    if let Some((written, k)) = a.rsplit_once('.') {
        let owner = written.rsplit('.').next().unwrap_or(written);
        if k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') && owner.starts_with(|c: char| c.is_ascii_uppercase()) {
            let ty = decls.class(owner).and_then(|c| {
                if c.is_enum() && c.constants.iter().any(|x| x == k) {
                    Some(c.name.clone())
                } else {
                    c.statics.iter().find(|(_, n)| n == k).map(|(t, _)| t.clone())
                }
            });
            // a library's constant: a slot of its owner, which knows only the values the project passes it
            let ty = ty.unwrap_or_else(|| format!("§{written}"));
            return Some(Some(Found { ty, qualifier: written.to_string(), constant: Some(k.to_string()) }));
        }
    }
    None
}

/// The node of an argument's value, and what it is: the argument itself, or — when the project wraps the value in a call
/// (`exactValue(Stato.BOZZA)`, `Criteria.eq("x")`) — the value inside, the call staying in the shape around the slot.
/// `None` when the argument is no value (the call is then no template), `Some(None)` for a value kept as written.
fn value_node<'t>(decls: &Decls, src: &str, n: Node<'t>) -> Option<Option<(Node<'t>, Found)>> {
    if let Some(found) = value_type(decls, text(src, &n)) {
        return Some(found.map(|f| (n, f)));
    }
    // a static call with nothing to say (`Pageable.unpaged()`, `Sort.unsorted()`): kept as the project writes it
    if fixed_call(&n, src) {
        return Some(None);
    }
    let inner = wrapped(&n, src)?;
    // a wrapped number or literal kept as written is no slot: the call stays as written, so it is no template
    value_type(decls, text(src, &inner))?.map(|f| Some((inner, f)))
}

/// A call on a type with no arguments: a fixed value of a library (`Pageable.unpaged()`), no slot and no variable.
fn fixed_call(n: &Node, src: &str) -> bool {
    n.kind() == "method_invocation"
        && n.child_by_field_name("object").is_some_and(|o| o.kind() == "identifier" || o.kind() == "field_access")
        && n.child_by_field_name("object").and_then(|o| text(src, &o).rsplit('.').next().map(|t| t.starts_with(|c: char| c.is_ascii_uppercase()))).unwrap_or(false)
        && n.child_by_field_name("arguments").is_some_and(|a| a.named_child_count() == 0)
}

/// The one argument of a call that only wraps a value: a static helper or a bare call (`exactValue(x)`, `Filters.eq(x)`),
/// not a call on a variable.
fn wrapped<'t>(n: &Node<'t>, src: &str) -> Option<Node<'t>> {
    if n.kind() != "method_invocation" {
        return None;
    }
    if let Some(o) = n.child_by_field_name("object") {
        if !text(src, &o).rsplit('.').next()?.starts_with(|c: char| c.is_ascii_uppercase()) {
            return None;
        }
    }
    let args: Vec<Node> = kids(&n.child_by_field_name("arguments")?).into_iter().filter(|a| a.is_named()).collect();
    (args.len() == 1).then(|| args[0])
}

/// A slot's type for a variable the project passes there (`.id(orderId)`): filled by a variable at hand.
pub(crate) const VAR: &str = "⦃var⦄";

/// A builder chain `X.builder().a(v).b(w).build()`: its steps, innermost first: (setter, the argument node).
fn builder_steps<'t>(n: &Node<'t>, src: &str) -> Option<Vec<(String, Node<'t>)>> {
    if n.kind() != "method_invocation" || n.child_by_field_name("name").map(|m| text(src, &m)) != Some("build") {
        return None;
    }
    builder_chain(n.child_by_field_name("object")?, src)
}

/// A builder's steps up to `X.builder()`, without a `build()` at the end: what a builder passed to another one's setter is
/// (`.set(StateSet.builder().state(v))`).
fn builder_chain<'t>(n: Node<'t>, src: &str) -> Option<Vec<(String, Node<'t>)>> {
    if n.kind() != "method_invocation" {
        return None;
    }
    let mut steps = Vec::new();
    let mut cur = n;
    while cur.kind() == "method_invocation" {
        let name = text(src, &cur.child_by_field_name("name")?).to_string();
        if name == "builder" {
            steps.reverse();
            return Some(steps);
        }
        let args: Vec<Node> = kids(&cur.child_by_field_name("arguments")?).into_iter().filter(|a| a.is_named()).collect();
        if args.len() != 1 {
            return None;
        }
        steps.push((name, args[0]));
        cur = cur.child_by_field_name("object")?;
    }
    None
}

impl Templates {
    /// What the project's code (its tests aside) most often puts in `slot` when it writes the construct `id`: the exception
    /// it throws when a value is missing (`absent.throw`, `exception`).
    pub fn project_choice(&self, id: &str, slot: &str) -> Option<String> {
        self.project_tally(&[id], slot).into_iter().next().map(|(v, _)| v)
    }

    /// How often the project's code (its tests aside) puts each value in `slot` across the constructs `ids`, the most
    /// frequent first (equal counts: by name, so the answer does not move between runs).
    pub fn project_tally(&self, ids: &[&str], slot: &str) -> Vec<(String, usize)> {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for (file, uses) in &self.uses {
            if is_test_path(file) {
                continue;
            }
            for u in uses.iter().filter(|u| ids.contains(&u.id.as_str())) {
                if let Some((_, v)) = u.fill.iter().find(|(k, _)| k == slot) {
                    *counts.entry(v.as_str()).or_default() += 1;
                }
            }
        }
        let mut out: Vec<(String, usize)> = counts.into_iter().map(|(v, n)| (v.to_string(), n)).collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// What the project's code puts in `slot` beside `value` in the construct `id`: the import of a check method it calls.
    pub fn project_fill_beside(&self, id: &str, slot: &str, value: &str, beside: &str) -> Option<String> {
        self.uses.values().flatten().filter(|u| u.id == id && u.fill.iter().any(|(k, v)| k == slot && v == value)).find_map(|u| u.fill.iter().find(|(k, _)| k == beside).map(|(_, v)| v.clone()))
    }

    /// The methods (`Class`, `method`, filling) of the project's code, its tests aside, written with the construct `id` where `slot`
    /// holds what `wanted` accepts: the helpers that already do a construct over a call.
    /// With each, what fills `slot` there.
    pub fn methods_doing(&self, id: &str, slot: &str, wanted: impl Fn(&str) -> bool) -> Vec<(String, String, String)> {
        let mut out: Vec<(String, String, String)> = Vec::new();
        for (file, uses) in &self.uses {
            if is_test_path(file) {
                continue;
            }
            for u in uses.iter().filter(|u| u.id == id) {
                let Some((_, v)) = u.fill.iter().find(|(k, v)| k == slot && wanted(v)) else { continue };
                if let Some((c, m)) = u.method.split_once('.') {
                    let found = (c.to_string(), m.to_string(), v.clone());
                    if !out.contains(&found) {
                        out.push(found);
                    }
                }
            }
        }
        out.sort();
        out
    }

    /// Whether the method of `shape` throws when the value it looks for is missing: its body is an `orElseThrow`.
    pub fn fails_when_absent(&self, shape: &Shape) -> bool {
        self.does(&shape.receiver_type, &shape.method).iter().any(|d| d.starts_with("absent.throw"))
    }

    /// The catalog's constructs `Class.method` is written with, in the order met.
    pub fn does(&self, class: &str, method: &str) -> Vec<String> {
        let key = format!("{class}.{method}");
        let mut out: Vec<String> = Vec::new();
        for u in self.uses.values().flatten().filter(|u| u.method == key) {
            if !out.contains(&u.id) {
                out.push(u.id.clone());
            }
        }
        out
    }

    pub fn from_sources<'a>(decls: &Decls, files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut t = Templates::default();
        for (f, s) in files {
            t.add_source(decls, f, s);
        }
        t.synthesize(decls);
        t
    }

    /// Takes back what `file` wrote: its calls no longer count, and a shape only it wrote is gone. Reading a file again is
    /// this, then [`Templates::add_source`].
    pub fn remove_source(&mut self, file: &str) {
        self.uses.remove(file);
        for p in self.pairs.iter_mut() {
            p.files.remove(file);
        }
        self.pairs.retain(|p| !p.files.is_empty());
        let mut changed = false;
        for shape in self.shapes.iter_mut() {
            if let Some(n) = shape.files.remove(file) {
                shape.count = shape.count.saturating_sub(n);
                changed = true;
            }
        }
        if changed {
            self.shapes.retain(|s| s.synthetic || !s.files.is_empty());
            self.reindex();
        }
    }

    /// The shapes written in `src`.
    pub fn add_source(&mut self, decls: &Decls, file: &str, src: &str) {
        let Some(tree) = parse_java(src) else { return };
        self.uses.insert(file.to_string(), crate::recognize::uses_in_tree(src, tree.root_node()));
        // a test names what it does: the words of the test method a call is written in
        let test_file = is_test_path(file);
        // a node, the fields of the class around it, the words of the test method around it
        type Visit<'t> = (Node<'t>, Vec<(String, String)>, Vec<String>);
        let mut stack: Vec<Visit> = vec![(tree.root_node(), Vec::new(), Vec::new())];
        while let Some((n, fields, said)) = stack.pop() {
            let said = if test_file && n.kind() == "method_declaration" {
                let name = n.child_by_field_name("name").map(|x| text(src, &x).to_string()).unwrap_or_default();
                crate::decl::words_of_text(&subwords(&name).join(" ")).into_iter().filter(|w| !TEST_WORDS.contains(&w.as_str())).collect()
            } else {
                said
            };
            let fields = if TYPE_KINDS.contains(&n.kind()) {
                let name = n.child_by_field_name("name").map(|x| text(src, &x).to_string()).unwrap_or_default();
                decls.class(&name).map(|c| c.fields.clone()).unwrap_or(fields)
            } else {
                fields
            };
            if n.kind() == "method_declaration" {
                if let Some(body) = n.child_by_field_name("body") {
                    let locals = pairs::locals_of(n, src);
                    let mut blocks = vec![body];
                    while let Some(b) = blocks.pop() {
                        for p in pairs::pairs_in(b, src, &fields, &locals) {
                            // the same pair however it is laid out
                            let key = crate::recognize::normal(&p.text);
                            match self.pairs.iter_mut().find(|x| crate::recognize::normal(&x.text) == key) {
                                Some(x) => {
                                    *x.files.entry(file.to_string()).or_default() += 1;
                                    for c in p.classes {
                                        if !x.classes.contains(&c) {
                                            x.classes.push(c);
                                        }
                                    }
                                }
                                None => {
                                    let mut p = p;
                                    p.files.insert(file.to_string(), 1);
                                    self.pairs.push(p);
                                }
                            }
                        }
                        let mut c = b.walk();
                        for k in b.children(&mut c) {
                            let mut c2 = k.walk();
                            blocks.extend(k.children(&mut c2).filter(|x| x.kind() == "block"));
                            if k.kind() == "block" {
                                blocks.push(k);
                            }
                        }
                    }
                }
            }
            if n.kind() == "method_invocation" {
                if let Some(shape) = self.shape_of(decls, src, &n, &fields) {
                    // the same text on another receiver, or with values of other types, is another shape
                    let key = format!("{}|{}|{:?}", shape.receiver_type, shape.text, shape.slots);
                    let fresh = !self.by_text.contains_key(&key);
                    let subject = subject_of(&shape.receiver_type);
                    let seen = shape.seen.clone();
                    let at = *self.by_text.entry(key).or_insert_with(|| {
                        self.shapes.push(Shape { files: HashMap::new(), count: 0, seen: vec![Vec::new(); shape.slots.len()], seen_tests: vec![Vec::new(); shape.slots.len()], ..shape });
                        self.shapes.len() - 1
                    });
                    // what the code says the call does, in the project's words
                    if !test_file {
                        if let Some(c) = comment_above(src, &n) {
                            let s = &mut self.shapes[at];
                            if s.comments.len() < MAX_COMMENTS && !s.comments.contains(&c) {
                                s.comments.push(c);
                            }
                        }
                    }
                    for (i, values) in seen.into_iter().enumerate() {
                        for v in values {
                            let s = &mut self.shapes[at];
                            if test_file {
                                if !s.seen[i].contains(&v) && !s.seen_tests[i].contains(&v) {
                                    s.seen_tests[i].push(v);
                                }
                            } else if !s.seen[i].contains(&v) {
                                // seen in the code too: no longer a test's only
                                s.seen_tests[i].retain(|x| *x != v);
                                s.seen[i].push(v);
                            }
                        }
                    }
                    if fresh {
                        for w in subject {
                            self.by_subject.entry(w).or_default().push(at);
                        }
                        for w in subwords(&self.shapes[at].method) {
                            self.by_method.entry(w).or_default().push(at);
                        }
                    }
                    *self.shapes[at].files.entry(file.to_string()).or_default() += 1;
                    for w in &said {
                        if !self.shapes[at].aliases.contains(w) && self.shapes[at].aliases.len() < 24 {
                            self.shapes[at].aliases.push(w.clone());
                        }
                    }
                    self.shapes[at].count += 1;
                }
            }
            for k in kids(&n) {
                stack.push((k, fields.clone(), said.clone()));
            }
        }
    }

    fn shape_of(&self, decls: &Decls, src: &str, n: &Node, fields: &[(String, String)]) -> Option<Shape> {
        let obj = n.child_by_field_name("object")?;
        let receiver = text(src, &obj).trim_start_matches("this.");
        if !receiver.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        let (rtype, _) = fields.iter().find(|(_, f)| f == receiver)?;
        let method = text(src, &n.child_by_field_name("name")?).to_string();
        let args: Vec<Node> = kids(&n.child_by_field_name("arguments")?).into_iter().filter(|a| a.is_named()).collect();
        let declared = decls.class(rtype).and_then(|c| c.methods.iter().find(|m| m.name == method && m.params.len() == args.len()));
        let ret = declared.map(|m| crate::decl::simple_generic(&m.full_ret)).unwrap_or_default();
        let params: Vec<String> = declared.map(|m| m.params.iter().map(|p| p.1.clone()).collect()).unwrap_or_else(|| args.iter().map(|_| "value".to_string()).collect());
        // the value nodes to turn into slots: (byte range, slot name, value type)
        let mut cuts: Vec<(usize, usize, String, Found)> = Vec::new();
        for (a, pname) in args.iter().zip(&params) {
            if let Some(steps) = builder_steps(a, src) {
                for (setter, v) in steps {
                    // a builder inside the builder (`.set(StateSet.builder().state(v))`): its setters as `set.state`
                    let inner = builder_chain(v, src).or_else(|| builder_steps(&v, src));
                    let pieces: Vec<(String, Node)> = match inner {
                        Some(inner) => inner.into_iter().map(|(s2, v2)| (format!("{setter}.{s2}"), v2)).collect(),
                        None => vec![(setter, v)],
                    };
                    for (name, v) in pieces {
                        // a variable given to a setter (`.id(orderId)`): a slot the variable at hand fills
                        if v.kind() == "identifier" && text(src, &v).starts_with(|c: char| c.is_ascii_lowercase()) {
                            cuts.push((v.start_byte(), v.end_byte(), name, Found { ty: VAR.to_string(), qualifier: String::new(), constant: None }));
                            continue;
                        }
                        if let Some((at, ty)) = value_node(decls, src, v)? {
                            cuts.push((at.start_byte(), at.end_byte(), name, ty));
                        }
                    }
                }
            } else if let Some((at, ty)) = value_node(decls, src, *a)? {
                cuts.push((at.start_byte(), at.end_byte(), pname.clone(), ty));
            }
        }
        if cuts.is_empty() {
            return None;
        }
        cuts.sort_by_key(|c| c.0);
        let start = n.start_byte();
        let mut out = String::from("⦃r⦄");
        let mut at = obj.end_byte();
        let mut slots = Vec::new();
        let (mut qualifiers, mut seen) = (Vec::new(), Vec::new());
        for (i, (from, to, name, found)) in cuts.into_iter().enumerate() {
            out.push_str(&src[at..from]);
            out.push_str(&format!("⦃{i}⦄"));
            slots.push((name, found.ty));
            qualifiers.push(found.qualifier);
            seen.push(found.constant.into_iter().collect());
            at = to;
        }
        out.push_str(&src[at..n.end_byte()]);
        let _ = start;
        let text = out.split_whitespace().collect::<Vec<_>>().join(" ").replace("( ", "(").replace(" )", ")").replace(" .", ".");
        Some(Shape { text, receiver_type: rtype.clone(), method, seen_tests: vec![Vec::new(); slots.len()], slots, qualifiers, seen, files: HashMap::new(), count: 0, synthetic: false, ret, arity: args.len(), aliases: Vec::new(), comments: Vec::new() })
    }
}
