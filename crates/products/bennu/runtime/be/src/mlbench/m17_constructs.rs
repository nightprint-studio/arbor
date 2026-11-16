//! M17 — short commands for the *constructs* (`bennu-commands`' `constructs/`): a list in scope streamed, an object made or
//! changed, an absent value made to fail, a guard.
//!
//! **Targets.** Statements of a project that one construct writes, on a variable the scope at that point knows:
//! - a list (`List`/`Set`/`Collection`/`Iterable` of an entity, a local or a parameter) streamed into `filter(…).toList()`
//!   (conditions `==`/`!=` a constant, `.equals` a constant or a short string, a boolean getter, joined by `&&`),
//!   `groupingBy(E::getX)`, `groupingBy(E::getX, counting())`, `toMap(E::getX, identity()…)`, `mapToLong/Int/Double(E::getX).sum()`,
//!   `[filter(…)].findFirst()`, `max/min(Comparator.comparing(E::getX))`;
//! - an object made: `E x = E.builder()….build();`, or `E x = new E();` followed by setters, every value sayable;
//! - setters on an object in scope (`x.setY(CONST)`, a run of them);
//! - `field.call(…).orElseThrow(…)`, the call one M16 target;
//! - `Objects.requireNonNull(x…);` on a local or a parameter.
//!
//! **Commands.** What a user would type, in the catalog's Italian words: `filtra <list> <field> [non] <value>`, `raggruppa <list>
//! per <field>`, `conteggia … per`, `indicizza … per`, `somma <field> <list>`, `primo <list> …`, `massimo/minimo <list> per
//! <field>`, `crea <entity> <field> <value>…`, `imposta <field> <value>… su <var>`, `<M16 command> o errore`, `controlla che
//! <var> non sia nullo`. The statement is taken out of its file, the caret put where it started, and `answer_in` run with the
//! project's templates.
//!
//! **Compared:** the shape (M13's strict template: variables, strings and numbers abstracted, members, types and constants
//! kept), with the forms that mean the same made equal (`collect(Collectors.toList())` and `toList()`, a static import of
//! `Collectors`, a `toMap` merge function, `"x".equals(get)` and `get.equals("x")`, `.equals(CONST)` and `== CONST`). Right shape,
//! asked, silent, wrong.
//!
//! Numbers only. Examples (`BENNU_MLB_SHOW=1`) are printed for public projects only: never for one under the private tree.
//!
//! `BENNU_MLB_PROJECTS=/a:/b cargo test --release -p bennu-be m17_constructs -- --ignored --nocapture`

use std::collections::BTreeMap;
use std::path::Path;

use bennu_commands::prelude::{answer_in, fill, scope_at, Decls, Kind as ClassKind, NoHabits, Outcome, Site, Templates};
use bennu_commands::words::{lower_camel, subwords};
use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use super::common::*;
use super::m10_templates::{kids, text};
use super::m12_commands::{builder_args, constant};
use super::m13_expr_index::template;
use super::m16_compare::{command_for, consider, sources_of, val_of, Rng, Val};

/// Where the projects that may never be shown live: for them, numbers and ordinals only.
const PRIVATE_TREE: &str = "/sviluppo/maggioli/";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Construct {
    Filter,
    Group,
    CountBy,
    Index,
    Sum,
    First,
    Max,
    Min,
    Builder,
    NewSetters,
    Set,
    OrElseThrow,
    RequireNonNull,
}

impl Construct {
    fn label(self) -> &'static str {
        match self {
            Construct::Filter => "stream filter",
            Construct::Group => "stream groupingBy",
            Construct::CountBy => "stream groupingBy+counting",
            Construct::Index => "stream toMap identity",
            Construct::Sum => "stream mapTo*.sum",
            Construct::First => "stream findFirst",
            Construct::Max => "stream max",
            Construct::Min => "stream min",
            Construct::Builder => "object builder",
            Construct::NewSetters => "object new + setters",
            Construct::Set => "setters on a var",
            Construct::OrElseThrow => "call .orElseThrow",
            Construct::RequireNonNull => "Objects.requireNonNull",
        }
    }
}

/// What the answer must be.
enum Want {
    /// One expression (the declaration and `return` aside).
    Expr(String),
    /// Several statements, in any order.
    Lines(Vec<String>),
    /// A call made to fail when absent: the call before `.orElseThrow(`.
    Absent(String),
    /// The code starts with this (whitespace taken out), then `,` or `)`.
    Prefix(String),
}

struct Target {
    kind: Construct,
    file: usize,
    start: usize,
    end: usize,
    command: String,
    want: Want,
}

/// The code without whitespace, strings kept as written.
fn flat_code(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in s.chars() {
        match quote {
            Some(q) => {
                out.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None if c.is_whitespace() => {}
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

/// `(a, b)` → `a, b` (flat).
fn inner_args(args: &Node, src: &str) -> String {
    let t = flat_code(text(src, args));
    t.strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or("").to_string()
}

/// `List<Message>` → `Message`.
fn element_of(ty: &str) -> Option<&str> {
    let ty = ty.trim();
    ["List<", "Set<", "Collection<", "Iterable<"].iter().find_map(|p| ty.strip_prefix(p)?.strip_suffix('>'))
}

/// A class with fields that is neither an enum nor an interface: what the constructs work on.
fn is_entity(decls: &Decls, name: &str) -> bool {
    decls.class(name).is_some_and(|c| !c.is_enum() && c.kind != ClassKind::Interface && !c.fields.is_empty())
}

/// The field a getter (`getStatus`, `isActive`) reads, if the entity has it: (type, name).
fn field_of_getter(decls: &Decls, entity: &str, getter: &str) -> Option<(String, String)> {
    let rest = getter.strip_prefix("get").or_else(|| getter.strip_prefix("is")).filter(|r| r.starts_with(|c: char| c.is_ascii_uppercase()))?;
    let name = lower_camel(rest);
    decls.class(entity)?.fields.iter().find(|(_, n)| *n == name).cloned()
}

/// `Message::getSender` → the field it reads, when `Message` is the element.
fn method_ref(decls: &Decls, elem: &str, r: &str) -> Option<(String, String)> {
    let (ty, getter) = r.split_once("::")?;
    (ty == elem).then_some(())?;
    field_of_getter(decls, elem, getter)
}

/// What an argument says, when it is only a value: `Type.CONST` (qualified or not), a short string, a flag — not an
/// expression that merely ends with a constant (`cond ? A.X : A.Y`).
fn sayable(arg: &str, name: &str) -> Option<Val> {
    let a = arg.trim();
    let plain = a.starts_with('"') || a.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.');
    plain.then(|| val_of(a, name)).flatten()
}

/// The words a value is said with: the field's name, `non` when negated, the value.
fn say(v: &Val, negated: bool) -> Vec<String> {
    let mut out = Vec::new();
    match v {
        Val::Const { name, value } => {
            out.extend(name.iter().cloned());
            if negated {
                out.push("non".into());
            }
            out.push(value.clone());
        }
        Val::Str { name, text } => {
            out.extend(name.iter().cloned());
            if negated {
                out.push("non".into());
            }
            out.push(text.clone());
        }
        Val::Flag { name, on } => {
            if !*on != negated {
                out.push("non".into());
            }
            out.extend(name.iter().cloned());
        }
    }
    out
}

/// A lambda's conditions, said: `m -> m.getStatus() == Status.DRAFT && m.isActive()` → `status draft active`.
fn conditions(decls: &Decls, elem: &str, lambda: &str) -> Option<Vec<String>> {
    let (param, body) = lambda.split_once("->")?;
    let param = param.trim_start_matches('(').trim_end_matches(')');
    if param.is_empty() || !param.chars().all(|c| c.is_alphanumeric() || c == '_') || body.starts_with('{') || body.contains("||") {
        return None;
    }
    let getter = |s: &str| -> Option<(String, String)> {
        let g = s.strip_prefix(param)?.strip_prefix('.')?.strip_suffix("()")?;
        field_of_getter(decls, elem, g)
    };
    let mut words = Vec::new();
    for atom in body.split("&&") {
        let (negated, atom) = match atom.strip_prefix('!') {
            Some(a) => (true, a),
            None => (false, atom),
        };
        let said = if let Some((a, b, ne)) = atom.split_once("==").map(|(a, b)| (a, b, false)).or_else(|| atom.split_once("!=").map(|(a, b)| (a, b, true))) {
            if negated {
                return None;
            }
            let (field, value) = match (getter(a), getter(b)) {
                (Some(f), None) => (f, b),
                (None, Some(f)) => (f, a),
                _ => return None,
            };
            constant(value)?;
            say(&sayable(value, &field.1)?, ne)
        } else if let Some(at) = atom.find(".equals(") {
            let (a, b) = (&atom[..at], atom[at + ".equals(".len()..].strip_suffix(')')?);
            let (field, value) = match (getter(a), getter(b)) {
                (Some(f), None) => (f, b),
                (None, Some(f)) => (f, a),
                _ => return None,
            };
            match sayable(value, &field.1)? {
                v @ (Val::Const { .. } | Val::Str { .. }) => say(&v, negated),
                Val::Flag { .. } => return None,
            }
        } else {
            let (ty, name) = getter(atom)?;
            if ty != "boolean" && ty != "Boolean" {
                return None;
            }
            say(&Val::Flag { name: subwords(&name), on: true }, negated)
        };
        words.extend(said);
    }
    (!words.is_empty()).then_some(words)
}

/// A call chain from the outside in: the root object and the calls, innermost first.
fn chain<'t>(e: Node<'t>, src: &str) -> Option<(Node<'t>, Vec<(String, Node<'t>)>)> {
    let mut calls = Vec::new();
    let mut cur = e;
    while cur.kind() == "method_invocation" {
        calls.push((text(src, &cur.child_by_field_name("name")?).to_string(), cur.child_by_field_name("arguments")?));
        cur = cur.child_by_field_name("object")?;
    }
    calls.reverse();
    Some((cur, calls))
}

/// The variable's type at `start` in `without`, when the scope there has it as a local or a parameter.
fn var_type(without: &str, start: usize, var: &str) -> Option<String> {
    scope_at(without, start).vars.iter().rev().find(|(_, n)| n == var).map(|(t, _)| t.clone())
}

/// A stream over a list in scope: the construct, its command and the expression it writes.
fn stream_target(decls: &Decls, src: &str, e: &Node, without: &str, start: usize) -> Option<(Construct, String)> {
    let (root, calls) = chain(*e, src)?;
    if root.kind() != "identifier" || calls.first().map(|c| c.0.as_str()) != Some("stream") || !inner_args(&calls[0].1, src).is_empty() {
        return None;
    }
    let list = text(src, &root);
    let ty = var_type(without, start, list)?;
    let elem = element_of(&ty)?.to_string();
    if !is_entity(decls, &elem) {
        return None;
    }
    let list_words = subwords(list).join(" ");
    let ops: Vec<(&str, String)> = calls[1..].iter().map(|(n, a)| (n.as_str(), inner_args(a, src))).collect();
    let field_words = |f: &(String, String)| subwords(&f.1).join(" ");
    let collected = |a: &str| {
        let a = a.strip_prefix("Collectors.").unwrap_or(a);
        a == "toList()" || a == "toUnmodifiableList()"
    };
    let filter = |lambda: &str| conditions(decls, &elem, lambda).map(|w| w.join(" "));
    match ops.as_slice() {
        [("filter", l), ("toList", c)] if c.is_empty() => Some((Construct::Filter, format!("filtra {list_words} {}", filter(l)?))),
        [("filter", l), ("collect", c)] if collected(c) => Some((Construct::Filter, format!("filtra {list_words} {}", filter(l)?))),
        [("findFirst", c)] if c.is_empty() => Some((Construct::First, format!("primo {list_words}"))),
        [("filter", l), ("findFirst", c)] if c.is_empty() => Some((Construct::First, format!("primo {list_words} {}", filter(l)?))),
        [("collect", c)] => {
            let c = c.strip_prefix("Collectors.").unwrap_or(c);
            if let Some(inner) = c.strip_prefix("groupingBy(").and_then(|x| x.strip_suffix(')')) {
                return match inner.split_once(',') {
                    None => Some((Construct::Group, format!("raggruppa {list_words} per {}", field_words(&method_ref(decls, &elem, inner)?)))),
                    Some((r, "Collectors.counting()" | "counting()")) => {
                        Some((Construct::CountBy, format!("conteggia {list_words} per {}", field_words(&method_ref(decls, &elem, r)?))))
                    }
                    _ => None,
                };
            }
            let inner = c.strip_prefix("toMap(").and_then(|x| x.strip_suffix(')'))?;
            let (r, rest) = inner.split_once(',')?;
            let identity = ["Function.identity()", "identity()"].iter().any(|i| rest == *i || rest.starts_with(&format!("{i},")));
            identity.then_some(())?;
            Some((Construct::Index, format!("indicizza {list_words} per {}", field_words(&method_ref(decls, &elem, r)?))))
        }
        [("mapToLong" | "mapToInt" | "mapToDouble", r), ("sum", c)] if c.is_empty() => {
            Some((Construct::Sum, format!("somma {} {list_words}", field_words(&method_ref(decls, &elem, r)?))))
        }
        [(op @ ("max" | "min"), c)] => {
            let r = c.strip_prefix("Comparator.").unwrap_or(c).strip_prefix("comparing(")?.strip_suffix(')')?;
            let f = field_words(&method_ref(decls, &elem, r)?);
            if *op == "max" {
                Some((Construct::Max, format!("massimo {list_words} per {f}")))
            } else {
                Some((Construct::Min, format!("minimo {list_words} per {f}")))
            }
        }
        _ => None,
    }
}

/// `x.setY(VALUE);` → (x, field, value said).
fn setter_stmt(decls: &Decls, src: &str, s: &Node, entity: Option<&str>) -> Option<(String, Val)> {
    if s.kind() != "expression_statement" {
        return None;
    }
    let call = s.named_child(0).filter(|c| c.kind() == "method_invocation")?;
    let obj = call.child_by_field_name("object").filter(|o| o.kind() == "identifier")?;
    let name = text(src, &call.child_by_field_name("name")?);
    let field = lower_camel(name.strip_prefix("set").filter(|r| r.starts_with(|c: char| c.is_ascii_uppercase()))?);
    let args: Vec<Node> = kids(&call.child_by_field_name("arguments")?).into_iter().filter(|a| a.is_named()).collect();
    let [arg] = args.as_slice() else { return None };
    if let Some(e) = entity {
        decls.class(e)?.fields.iter().any(|(_, n)| *n == field).then_some(())?;
    }
    Some((text(src, &obj).to_string(), sayable(text(src, arg), &field)?))
}

/// `x.setY(…);` → `x`: a setter on a variable, whatever its value.
fn setter_var(src: &str, s: &Node) -> Option<String> {
    let c = s.named_child(0).filter(|c| s.kind() == "expression_statement" && c.kind() == "method_invocation")?;
    let o = c.child_by_field_name("object").filter(|o| o.kind() == "identifier")?;
    text(src, &c.child_by_field_name("name")?).starts_with("set").then(|| text(src, &o).to_string())
}

/// The setters on `var` from `stmts[0]` on, as long as they last: how many, and the values (`None` if one cannot be said).
fn setter_run(decls: &Decls, src: &str, stmts: &[Node], var: &str) -> (usize, Option<Vec<Val>>) {
    let n = stmts.iter().take_while(|s| setter_var(src, s).as_deref() == Some(var)).count();
    let values = stmts[..n].iter().map(|s| setter_stmt(decls, src, s, None).map(|(_, v)| v)).collect();
    (n, values)
}

fn said(values: &[Val]) -> String {
    values.iter().flat_map(|v| say(v, false)).collect::<Vec<_>>().join(" ")
}

/// The single declarator of a local variable declaration: (type, name, value).
fn declared<'t>(s: &Node<'t>, src: &str) -> Option<(String, String, Node<'t>)> {
    if s.kind() != "local_variable_declaration" {
        return None;
    }
    let ds: Vec<Node> = kids(s).into_iter().filter(|k| k.kind() == "variable_declarator").collect();
    let [d] = ds.as_slice() else { return None };
    Some((text(src, &s.child_by_field_name("type")?).to_string(), text(src, &d.child_by_field_name("name")?).to_string(), d.child_by_field_name("value")?))
}

struct Ctx<'a> {
    decls: &'a Decls,
    src: &'a str,
    file: usize,
}

impl Ctx<'_> {
    fn without(&self, start: usize, end: usize) -> String {
        format!("{}{}", &self.src[..start], &self.src[end..])
    }

    /// The statements of a block, read one by one (a run of setters as one).
    fn block(&self, block: &Node, fields: &[(String, String)], rng: &mut Rng, out: &mut Vec<Target>) {
        let src = self.src;
        let stmts: Vec<Node> = kids(block).into_iter().filter(|k| k.is_named() && !k.kind().ends_with("comment")).collect();
        let mut i = 0;
        while i < stmts.len() {
            let s = stmts[i];
            // `E x = new E();` and its setters
            if let Some((ty, var, value)) = declared(&s, src) {
                if value.kind() == "object_creation_expression" && flat_code(text(src, &value)) == format!("new{ty}()") {
                    let (n, values) = setter_run(self.decls, src, &stmts[i + 1..], &var);
                    if n > 0 {
                        let all_fields = stmts[i + 1..=i + n].iter().all(|x| setter_stmt(self.decls, src, x, Some(&ty)).is_some());
                        if let (Some(values), true, true) = (values, all_fields, is_entity(self.decls, &ty)) {
                            let lines = stmts[i..=i + n].iter().map(|x| text(src, x).to_string()).collect();
                            let command = format!("crea {} {}", subwords(&ty).join(" "), said(&values));
                            out.push(Target { kind: Construct::NewSetters, file: self.file, start: s.start_byte(), end: stmts[i + n].end_byte(), command, want: Want::Lines(lines) });
                        }
                        i += 1 + n;
                        continue;
                    }
                }
            }
            // a run of setters on an object in scope
            if let Some(var) = setter_var(src, &s) {
                let (n, values) = setter_run(self.decls, src, &stmts[i..], &var);
                if let Some(values) = values {
                    let (start, end) = (s.start_byte(), stmts[i + n - 1].end_byte());
                    let without = self.without(start, end);
                    let ty = var_type(&without, start, &var);
                    let ok = ty.as_deref().is_some_and(|t| is_entity(self.decls, t) && stmts[i..i + n].iter().all(|x| setter_stmt(self.decls, src, x, Some(t)).is_some()));
                    if ok {
                        let lines = stmts[i..i + n].iter().map(|x| text(src, x).to_string()).collect();
                        let command = format!("imposta {} su {}", said(&values), subwords(&var).join(" "));
                        out.push(Target { kind: Construct::Set, file: self.file, start, end, command, want: Want::Lines(lines) });
                    }
                }
                i += n;
                continue;
            }
            self.single(&s, fields, rng, out);
            i += 1;
        }
    }

    fn single(&self, s: &Node, fields: &[(String, String)], rng: &mut Rng, out: &mut Vec<Target>) {
        let src = self.src;
        let decl = declared(s, src);
        let e = match s.kind() {
            "local_variable_declaration" => decl.as_ref().map(|d| d.2),
            "expression_statement" | "return_statement" => s.named_child(0),
            _ => None,
        };
        let Some(e) = e else { return };
        let (start, end) = (s.start_byte(), s.end_byte());
        let push = |out: &mut Vec<Target>, kind, command: String, want| out.push(Target { kind, file: self.file, start, end, command, want });
        if e.kind() != "method_invocation" {
            return;
        }
        let name = e.child_by_field_name("name").map(|n| text(src, &n)).unwrap_or("");
        let expr = text(src, &e).to_string();
        // an object made with its builder, declared
        if let (Some((ty, _, _)), Some((owner, steps))) = (&decl, builder_args(&e, src)) {
            let setters = self.decls.builder_setters(&owner);
            let simple = owner.chars().all(|c| c.is_alphanumeric() || c == '_');
            if simple && *ty == owner && is_entity(self.decls, &owner) && !steps.is_empty() {
                let Some(setters) = setters else { return };
                let values: Option<Vec<Val>> = steps.iter().map(|(n, v)| setters.iter().any(|(s, _)| s == n).then(|| sayable(v, n)).flatten()).collect();
                if let Some(values) = values {
                    push(out, Construct::Builder, format!("crea {} {}", subwords(&owner).join(" "), said(&values)), Want::Expr(expr));
                }
            }
            return;
        }
        // a call on a field, made to fail when absent
        if name == "orElseThrow" {
            if let Some(obj) = e.child_by_field_name("object").filter(|o| o.kind() == "method_invocation") {
                let (mut ts, mut idx) = (Vec::new(), Vec::new());
                consider(self.decls, src, self.file, &obj, fields, &mut ts, &mut idx);
                if let Some(t) = ts.first() {
                    push(out, Construct::OrElseThrow, format!("{} o errore", command_for(t, true, rng)), Want::Absent(t.call.clone()));
                }
            }
            return;
        }
        // a guard on a local or a parameter
        if name == "requireNonNull" && s.kind() == "expression_statement" {
            let on_objects = e.child_by_field_name("object").is_some_and(|o| text(src, &o) == "Objects");
            let args: Vec<Node> = e.child_by_field_name("arguments").map(|a| kids(&a).into_iter().filter(|x| x.is_named()).collect()).unwrap_or_default();
            if let (true, Some(first)) = (on_objects, args.first().filter(|a| a.kind() == "identifier")) {
                let var = text(src, first);
                if var_type(&self.without(start, end), start, var).is_some() {
                    push(out, Construct::RequireNonNull, format!("controlla che {} non sia nullo", subwords(var).join(" ")), Want::Prefix(format!("Objects.requireNonNull({var}")));
                }
            }
            return;
        }
        // a stream over a list in scope: a cheap look before the scope is read
        if !expr.contains(".stream()") {
            return;
        }
        if let Some((kind, command)) = stream_target(self.decls, src, &e, &self.without(start, end), start) {
            push(out, kind, command, Want::Expr(expr));
        }
    }
}

fn scan(root: &str) -> (Decls, Vec<(String, String)>, Vec<Target>) {
    let (decls, sources) = sources_of(root);
    let mut targets = Vec::new();
    let mut rng = Rng(17);
    for (fi, (_, src)) in sources.iter().enumerate() {
        let Some(tree) = parse_java(src) else { continue };
        let ctx = Ctx { decls: &decls, src, file: fi };
        let mut stack = vec![(tree.root_node(), Vec::<(String, String)>::new())];
        while let Some((n, fields)) = stack.pop() {
            let fields = if matches!(n.kind(), "class_declaration" | "enum_declaration" | "record_declaration") {
                let name = n.child_by_field_name("name").map(|x| text(src, &x).to_string()).unwrap_or_default();
                decls.class(&name).map(|c| c.fields.clone()).unwrap_or(fields)
            } else {
                fields
            };
            if n.kind() == "block" {
                ctx.block(&n, &fields, &mut rng, &mut targets);
            }
            for k in kids(&n) {
                stack.push((k, fields.clone()));
            }
        }
    }
    (decls, sources, targets)
}

/// An answer's expression: no `;`, no `return`, no declaration before it.
fn expr_of(code: &str) -> String {
    let s = code.trim().trim_end_matches(';').trim();
    let s = s.strip_prefix("return ").unwrap_or(s);
    if let Some(eq) = s.find(" = ") {
        if !s[..eq].contains('(') {
            return s[eq + 3..].trim().to_string();
        }
    }
    s.to_string()
}

/// Replace every occurrence of `from` (a token sequence) with `to`.
fn replace_seq(toks: &mut Vec<String>, from: &[&str], to: &[&str]) {
    let mut i = 0;
    while i + from.len() <= toks.len() {
        if toks[i..i + from.len()].iter().zip(from).all(|(a, b)| a == b) {
            toks.splice(i..i + from.len(), to.iter().map(|s| s.to_string()));
            i += to.len();
        } else {
            i += 1;
        }
    }
}

/// The strict template with the equivalent forms made equal, and the constants.
fn canon(expr: &str) -> (String, Vec<(String, String)>) {
    let (t, constants) = template(expr, false);
    let mut toks: Vec<String> = t.split(' ').filter(|x| !x.is_empty()).map(String::from).collect();
    for q in ["Collectors", "Function", "Comparator"] {
        replace_seq(&mut toks, &[q, "."], &[]);
    }
    for l in ["toList", "toUnmodifiableList"] {
        replace_seq(&mut toks, &[".", "collect", "(", l, "(", ")", ")"], &[".", "toList", "(", ")"]);
    }
    // a constant of a nested type, qualified or not: `Outer.Inner.K` is `Inner.K`
    let mut i = 0;
    while i + 4 < toks.len() {
        let upper = |t: &String| t.starts_with(|c: char| c.is_ascii_uppercase());
        if upper(&toks[i]) && toks[i + 1] == "." && upper(&toks[i + 2]) && toks[i + 3] == "." && toks[i + 4] == "K" && (i == 0 || toks[i - 1] != ".") {
            toks.drain(i..i + 2);
        } else {
            i += 1;
        }
    }
    // a toMap's merge function, and an identity written as a lambda
    replace_seq(&mut toks, &[",", "(", "V", ",", "V", ")", "-", ">", "V"], &[]);
    replace_seq(&mut toks, &[",", "V", "-", ">", "V", ")"], &[",", "identity", "(", ")", ")"]);
    // `get.equals(T.K)` is `get == T.K`
    let mut i = 0;
    while i + 7 <= toks.len() {
        let t = &toks[i..i + 7];
        if t[0] == "." && t[1] == "equals" && t[2] == "(" && t[3].starts_with(|c: char| c.is_ascii_uppercase()) && t[4] == "." && t[5] == "K" && t[6] == ")" {
            let ty = t[3].clone();
            toks.splice(i..i + 7, ["=".to_string(), "=".into(), ty, ".".into(), "K".into()]);
        }
        i += 1;
    }
    // `"x".equals(get)` is `get.equals("x")`
    let mut i = 0;
    while i + 3 < toks.len() {
        if toks[i] == "S" && toks[i + 1] == "." && toks[i + 2] == "equals" && toks[i + 3] == "(" {
            let mut depth = 0;
            let mut close = None;
            for (j, t) in toks.iter().enumerate().skip(i + 3) {
                match t.as_str() {
                    "(" => depth += 1,
                    ")" => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(c) = close {
                let mut moved: Vec<String> = toks[i + 4..c].to_vec();
                moved.extend([".", "equals", "(", "S", ")"].map(String::from));
                toks.splice(i..=c, moved);
            }
        }
        i += 1;
    }
    (toks.join(" "), constants)
}

/// Whether the code written has the shape wanted.
fn right(want: &Want, got: &str) -> bool {
    match want {
        Want::Expr(w) => !got.trim().contains('\n') && canon(&expr_of(got)) == canon(w),
        Want::Absent(w) => {
            let e = expr_of(got);
            e.rfind(".orElseThrow(").is_some_and(|at| canon(&e[..at]) == canon(w))
        }
        Want::Lines(ws) => {
            let lines = |xs: Vec<&str>| {
                let mut v: Vec<(String, Vec<(String, String)>)> = xs.into_iter().map(|l| canon(&expr_of(l))).collect();
                v.sort();
                v
            };
            let got_lines: Vec<&str> = got.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            lines(got_lines) == lines(ws.iter().map(String::as_str).collect())
        }
        Want::Prefix(p) => {
            let g = flat_code(got);
            g.strip_prefix(p.as_str()).is_some_and(|rest| rest.starts_with([',', ')']))
        }
    }
}

fn want_text(want: &Want) -> String {
    match want {
        Want::Expr(w) | Want::Absent(w) | Want::Prefix(w) => w.clone(),
        Want::Lines(ws) => ws.join(" "),
    }
}

/// right · asked · silent · wrong
type Tally = [usize; 4];

fn evaluate(root: &str, examples: bool, causes: &mut BTreeMap<(Construct, String), usize>) -> BTreeMap<Construct, Tally> {
    let (decls, sources, targets) = scan(root);
    let templates = Templates::from_sources(&decls, sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    let cap = env_num("BENNU_MLB_N", 1500);
    let stride = (targets.len() / cap.max(1)).max(1);
    let mut out: BTreeMap<Construct, Tally> = BTreeMap::new();
    for t in targets.iter().step_by(stride).take(cap) {
        let (path, src) = (&sources[t.file].0, &sources[t.file].1);
        let without = format!("{}{}", &src[..t.start], &src[t.end..]);
        let got = answer_in(&decls, &templates, &without, t.start, &t.command, &[], &NoHabits, Site::held_out(path)).map(|r| r.outcome);
        let (class, written) = match &got {
            Some(Outcome::Code(c)) if c.asks.is_empty() => {
                let w = fill(&c.template, &c.asks, &[]);
                (if right(&t.want, &w) { 0 } else { 3 }, w)
            }
            Some(Outcome::Code(c)) => (1, format!("ASKED {}", fill(&c.template, &c.asks, &[]))),
            Some(Outcome::Silent(s)) => (2, format!("SILENT {}", s.why)),
            Some(_) => (2, "an action".into()),
            None => (2, "no reply".into()),
        };
        out.entry(t.kind).or_default()[class] += 1;
        if examples && class != 0 {
            let cause = match &got {
                Some(Outcome::Silent(s)) => format!("silent: {}", s.why.split('«').next().unwrap_or("").trim()),
                _ => ["", "asked", "", "wrong"][class].to_string(),
            };
            *causes.entry((t.kind, cause)).or_default() += 1;
            eprintln!("MISS [{}] «{}»\n   want {}\n   got  {}", t.kind.label(), t.command, want_text(&t.want).split_whitespace().collect::<Vec<_>>().join(" "), written.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    out
}

fn print_row(label: &str, x: &Tally) {
    let n: usize = x.iter().sum();
    let p = |v: usize| if n == 0 { 0.0 } else { 100.0 * v as f64 / n as f64 };
    eprintln!("{label:<28} n {n:>5}  right {:>5.1}%  asked {:>5.1}%  silent {:>5.1}%  WRONG {:>5.1}%", p(x[0]), p(x[1]), p(x[2]), p(x[3]));
}

/// Under the private tree, by its path as written or as resolved.
fn private(root: &str) -> bool {
    root.contains(PRIVATE_TREE) || std::fs::canonicalize(root).is_ok_and(|p| p.to_string_lossy().contains(PRIVATE_TREE))
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m17_constructs() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    let show = env("BENNU_MLB_SHOW").is_some();
    let roots: Vec<&str> = projects.split(':').filter(|r| !r.is_empty()).collect();
    let all_public = roots.iter().all(|r| !private(r));
    let mut all: BTreeMap<Construct, Tally> = BTreeMap::new();
    let mut causes: BTreeMap<(Construct, String), usize> = BTreeMap::new();
    for (i, root) in roots.iter().enumerate() {
        let examples = show && !private(root);
        let scores = evaluate(root, examples, &mut causes);
        // a project is named only when its examples may be shown: otherwise by its position
        let label = if examples { Path::new(root).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default() } else { format!("project {}", i + 1) };
        let mut total: Tally = [0; 4];
        for (k, x) in &scores {
            for j in 0..4 {
                total[j] += x[j];
                all.entry(*k).or_default()[j] += x[j];
            }
        }
        print_row(&label, &total);
    }
    eprintln!("\n== all projects, by construct");
    let mut total: Tally = [0; 4];
    for (k, x) in &all {
        print_row(k.label(), x);
        for j in 0..4 {
            total[j] += x[j];
        }
    }
    print_row("ALL", &total);
    // the engine's own words for a miss: only when every project is public (they may quote nothing, but the rule is simple)
    if show && all_public && !causes.is_empty() {
        eprintln!("\n== misses by cause");
        let mut c: Vec<(&(Construct, String), &usize)> = causes.iter().collect();
        c.sort_by(|a, b| b.1.cmp(a.1));
        for ((k, why), n) in c.into_iter().take(40) {
            eprintln!("{n:>5}  [{}] {}", k.label(), why.chars().take(90).collect::<String>());
        }
    }
}
