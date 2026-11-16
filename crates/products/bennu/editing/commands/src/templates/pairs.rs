//! Two statements the project writes together: the second uses what the first declared (`val is = storage.download(doc);`
//! then `val data = xml.unmarshal(new StreamSource(…is…), Person.class);`). Mined from the methods' bodies like the single
//! calls are, with what comes from outside the pair as slots — a variable (`doc`), a class literal (`Person.class`), the two
//! receivers — and offered when a command names both calls.

use crate::recognize::replace_ident;
use std::collections::HashMap;

use tree_sitter::Node;

use super::Templates;
use crate::decl::{kids, text, Decls};
use crate::expr::{Ctx, Part, Step};
use crate::habits::Habits;
use crate::outcome::reason;
use crate::words::{names, subwords};

#[derive(Debug, Clone)]
pub struct Pair {
    /// The two statements, one per line: `⦃r0⦄`, `⦃r1⦄` the receivers, `⦃name⦄` a variable from outside, `⦃class⦄` a class.
    pub text: String,
    /// `(receiver type, method)` of the two calls.
    pub calls: [(String, String); 2],
    /// The variables from outside: `(name as written, type)`.
    pub inputs: Vec<(String, String)>,
    /// The classes the project passes as `⦃class⦄`.
    pub classes: Vec<String>,
    pub files: HashMap<String, usize>,
}

const KEYWORDS: &[&str] = &["new", "val", "var", "true", "false", "null", "this", "return", "final", "class", "super", "instanceof"];

/// The first method call on a field in `n`: `(field, method)`.
fn field_call(n: Node, src: &str, fields: &[(String, String)]) -> Option<(String, String, String)> {
    let mut stack = vec![n];
    while let Some(x) = stack.pop() {
        if x.kind() == "method_invocation" {
            if let (Some(o), Some(m)) = (x.child_by_field_name("object"), x.child_by_field_name("name")) {
                let recv = text(src, &o).trim_start_matches("this.");
                if let Some((t, f)) = fields.iter().find(|(_, f)| f == recv) {
                    return Some((f.clone(), t.clone(), text(src, &m).to_string()));
                }
            }
        }
        stack.extend(kids(&x).into_iter().rev());
    }
    None
}

/// The variable a local declaration declares.
fn declared(n: Node, src: &str) -> Option<String> {
    (n.kind() == "local_variable_declaration").then_some(())?;
    kids(&n).into_iter().find(|d| d.kind() == "variable_declarator").and_then(|d| d.child_by_field_name("name")).map(|x| text(src, &x).to_string())
}

/// Whether `code` uses the identifier `name` (not as a member after a dot).
fn uses(code: &str, name: &str) -> bool {
    let b = code.as_bytes();
    code.match_indices(name).any(|(at, _)| {
        let before = at.checked_sub(1).map(|i| b[i]);
        let after = b.get(at + name.len()).copied();
        let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        !before.is_some_and(|c| ident(c) || c == b'.') && !after.is_some_and(ident)
    })
}

/// The pairs written in one method body: consecutive statements, the first declaring a local the second uses, each calling a
/// field. `locals` gives the types of the method's parameters and locals.
pub(super) fn pairs_in(body: Node, src: &str, fields: &[(String, String)], locals: &HashMap<String, String>) -> Vec<Pair> {
    let mut out = Vec::new();
    let stmts: Vec<Node> = kids(&body).into_iter().filter(|k| k.is_named()).collect();
    for w in stmts.windows(2) {
        let Some(v) = declared(w[0], src) else { continue };
        let (first, second) = (text(src, &w[0]), text(src, &w[1]));
        if !uses(second, &v) {
            continue;
        }
        let (Some((f0, t0, m0)), Some((f1, t1, m1))) = (field_call(w[0], src, fields), field_call(w[1], src, fields)) else { continue };
        let own: Vec<String> = [Some(v.clone()), declared(w[1], src)].into_iter().flatten().collect();
        let mut body = format!("{}\n{}", tidy(first), tidy(second));
        let mut classes = Vec::new();
        // a class literal: `Person.class` → ⦃class⦄.class
        if let Some(at) = body.find(".class") {
            let name: String = body[..at].chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().chars().rev().collect();
            if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                classes.push(name.clone());
                body = body.replacen(&format!("{name}.class"), "⦃class⦄.class", 1);
            }
        }
        // the receivers
        body = replace_ident(&body, &f0, "⦃r0⦄");
        if f1 != f0 {
            body = replace_ident(&body, &f1, "⦃r1⦄");
        }
        // what comes from outside: the method's parameters and locals used, not declared here
        let mut inputs = Vec::new();
        for (name, ty) in locals {
            if own.contains(name) || !uses(&body, name) {
                continue;
            }
            body = replace_ident(&body, name, &format!("⦃{name}⦄"));
            inputs.push((name.clone(), ty.clone()));
        }
        inputs.sort();
        // an identifier left that is not the pair's own, a keyword, a call or a member: something this pair cannot carry
        let stray = body.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '⦃' || c == '⦄' || c == '.')).any(|t| {
            let t = t.trim_start_matches('.');
            let head = t.split('.').next().unwrap_or("");
            !head.is_empty() && head.starts_with(|c: char| c.is_ascii_lowercase()) && !own.iter().any(|o| o == head) && !KEYWORDS.contains(&head) && !uses_as_call(&body, head)
        });
        if stray {
            continue;
        }
        out.push(Pair { text: body, calls: [(t0, m0), (t1, m1)], inputs, classes, files: HashMap::new() });
    }
    out
}

/// A statement on one line as written: its line breaks and indentation one space, none just inside brackets or before a comma.
fn tidy(code: &str) -> String {
    let one = code.split_whitespace().collect::<Vec<_>>().join(" ");
    one.replace("( ", "(").replace(" )", ")").replace(" ,", ",")
}

fn uses_as_call(body: &str, name: &str) -> bool {
    body.contains(&format!("{name}(")) || body.contains(&format!(".{name}"))
}

/// The types of a method's parameters and locals.
pub(super) fn locals_of(method: Node, src: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(ps) = method.child_by_field_name("parameters") {
        for p in kids(&ps).into_iter().filter(|p| p.kind() == "formal_parameter") {
            if let (Some(t), Some(n)) = (p.child_by_field_name("type"), p.child_by_field_name("name")) {
                out.insert(text(src, &n).to_string(), crate::decl::decl_type(text(src, &t)));
            }
        }
    }
    let mut stack = vec![method];
    while let Some(x) = stack.pop() {
        if x.kind() == "local_variable_declaration" {
            let ty = x.child_by_field_name("type").map(|t| crate::decl::decl_type(text(src, &t))).unwrap_or_default();
            for d in kids(&x).into_iter().filter(|d| d.kind() == "variable_declarator") {
                if let Some(n) = d.child_by_field_name("name") {
                    out.insert(text(src, &n).to_string(), ty.clone());
                }
            }
        }
        stack.extend(kids(&x));
    }
    out
}

impl Templates {
    /// A pair the command names both calls of (each by a word of its method's name that says more than a verb), filled from
    /// what is at hand: the receivers, a variable of each input's type (the one the words name, else the only one), the
    /// class the words name after `in` / `come` / `as` / `to`. Only pairs the project writes twice.
    pub(crate) fn read_pair(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits) -> Option<Part> {
        let said_method = |m: &str| subwords(m).iter().filter(|w| w.chars().count() > 3 && crate::words::verb(w).is_none()).any(|w| tokens.iter().any(|t| names(t, w)));
        let pair = self
            .pairs
            .iter()
            .filter(|p| p.files.values().sum::<usize>() >= 2 && said_method(&p.calls[0].1) && said_method(&p.calls[1].1))
            .max_by_key(|p| p.files.values().sum::<usize>())?;
        let mut code = pair.text.clone();
        let mut why = vec![reason(format!("il progetto scrive {}.{} e poi {}.{} insieme ({}×)", pair.calls[0].0, pair.calls[0].1, pair.calls[1].0, pair.calls[1].1, pair.files.values().sum::<usize>()), 0.9)];
        for (i, (t, _)) in pair.calls.iter().enumerate() {
            let r = ctx.fields.iter().chain(&ctx.vars).find(|(ft, _)| ft == t).map(|(_, n)| n.clone()).or_else(|| habits.name_for(t)).unwrap_or_else(|| crate::words::lower_camel(t));
            code = code.replace(&format!("⦃r{i}⦄"), &r);
        }
        for (name, ty) in &pair.inputs {
            let at_hand: Vec<&(String, String)> = ctx.vars.iter().chain(&ctx.fields).filter(|(t, _)| t == ty).collect();
            let v = at_hand
                .iter()
                .find(|(_, n)| tokens.iter().any(|t| names(t, n)))
                .or(if at_hand.len() == 1 { at_hand.first() } else { None })
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| name.clone());
            if v == *name && at_hand.is_empty() {
                why.push(reason(format!("«{name}» ({ty}) non è qui: va definito"), 0.6));
            }
            code = code.replace(&format!("⦃{name}⦄"), &v);
        }
        if code.contains("⦃class⦄") {
            // the class the words name in full (`registrazione impresa type`), else the one the project passes most
            let named = decls.all().filter(|c| !c.is_enum()).find(|c| {
                let sw = subwords(&c.name);
                sw.len() > 1 && sw.iter().all(|s| tokens.iter().any(|t| names(t, s)))
            });
            let class = named.map(|c| c.name.clone()).or_else(|| pair.classes.first().cloned())?;
            code = code.replace("⦃class⦄", &class);
        }
        Some(Part::Code(Step { expr: code, block: true, why, key: format!("pair:{}.{}+{}.{}", pair.calls[0].0, pair.calls[0].1, pair.calls[1].0, pair.calls[1].1), understood: vec![format!("{} poi {}", pair.calls[0].1, pair.calls[1].1)], ..Default::default() }))
    }
}
