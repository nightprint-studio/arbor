//! A branch that can never run, said only when the code in front of the reader proves it:
//!
//! - **a condition the one around it contradicts** — `if (x > 5) { … if (x < 3) … }`, on a local of an integral type
//!   compared with numbers, the local not assigned in between: the inner `if` never runs (or, when the outer makes it
//!   always true, its `else` never does);
//! - **a condition repeated in an `else if` chain** — `if (stato == 1) … else if (stato == 1)`: the second is never
//!   reached, the first took it;
//! - **`a && !a`** (never true) and **`a || !a`** (always true) in an `if`.
//!
//! Only conditions that just read locals (no call, no field — a call or another thread could change those) are judged.

use std::collections::HashMap;

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use super::locals::{assigns, descendants, enclosing_method, pure_reads, unwrap_parens, LocalsMemo};
use crate::engine::check_id::CheckId;

/// What is known of an integral local: the values it can hold, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Range {
    lo: i64,
    hi: i64,
}

impl Range {
    const ALL: Range = Range { lo: i64::MIN, hi: i64::MAX };
    fn meet(self, o: Range) -> Option<Range> {
        let r = Range { lo: self.lo.max(o.lo), hi: self.hi.min(o.hi) };
        (r.lo <= r.hi).then_some(r)
    }
    fn within(self, o: Range) -> bool {
        self.lo >= o.lo && self.hi <= o.hi
    }
}

pub fn dead_branch_errors_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let memo = LocalsMemo::default();
    for n in nodes.iter().copied() {
        if n.kind() != "if_statement" {
            continue;
        }
        let (Some(cond), Some(method)) = (n.child_by_field_name("condition").map(unwrap_parens), enclosing_method(n)) else { continue };
        if pure_reads(cond, bytes).is_none() {
            continue;
        }
        self_contradiction(n, cond, bytes, &mut out);
        repeated_in_chain(n, cond, bytes, &mut out);
        nested_contradiction(n, cond, method, &memo, bytes, &mut out);
    }
    out.sort_by_key(|d| d.start);
    out.dedup_by(|a, b| a.start == b.start && a.code == b.code);
    out
}

/// `a && !a`, `a || !a`.
fn self_contradiction(_if: Node, cond: Node, bytes: &[u8], out: &mut Vec<Diagnostic>) {
    if cond.kind() != "binary_expression" {
        return;
    }
    let op = cond.child_by_field_name("operator").and_then(|o| o.utf8_text(bytes).ok()).unwrap_or("");
    let (Some(l), Some(r)) = (cond.child_by_field_name("left").map(unwrap_parens), cond.child_by_field_name("right").map(unwrap_parens)) else { return };
    let negation_of = |a: Node, b: Node| b.kind() == "unary_expression" && b.child(0).is_some_and(|o| o.kind() == "!") && b.named_child(0).map(unwrap_parens).is_some_and(|inner| same(inner, a, bytes));
    if !(negation_of(l, r) || negation_of(r, l)) {
        return;
    }
    match op {
        "&&" => out.push(CheckId::DeadBranch.at(cond, "this is never true: a value and its negation cannot hold together, so the branch never runs")),
        "||" => out.push(CheckId::DeadBranch.at(cond, "this is always true: one of a value and its negation always holds, so an `else` never runs")),
        _ => {}
    }
}

/// `if (c) … else if (c)`: the repeated condition's branch is never reached.
fn repeated_in_chain(n: Node, cond: Node, bytes: &[u8], out: &mut Vec<Diagnostic>) {
    // only from the head of a chain, so each repetition is said once
    if n.parent().is_some_and(|p| p.kind() == "if_statement" && p.child_by_field_name("alternative").is_some_and(|a| a.id() == n.id())) {
        return;
    }
    let mut seen: Vec<(String, usize)> = vec![(norm(cond, bytes), n.start_position().row + 1)];
    let mut next = n.child_by_field_name("alternative");
    while let Some(alt) = next.filter(|a| a.kind() == "if_statement") {
        let Some(c) = alt.child_by_field_name("condition").map(unwrap_parens) else { break };
        if pure_reads(c, bytes).is_none() {
            break;
        }
        let key = norm(c, bytes);
        if let Some((_, line)) = seen.iter().find(|(k, _)| *k == key) {
            out.push(CheckId::DeadBranch.at(c, format!("the same condition as line {line}: that branch took it, so this one is never reached")));
        } else {
            seen.push((key, alt.start_position().row + 1));
        }
        next = alt.child_by_field_name("alternative");
    }
}

/// `if (x > 5) { … if (x < 3) … }`: the outer condition holds inside its branch (its negation inside the `else`), and
/// decides the inner one when it is about the same untouched local.
fn nested_contradiction(n: Node, cond: Node, method: Node, memo: &LocalsMemo, bytes: &[u8], out: &mut Vec<Diagnostic>) {
    let Some(outer) = ranges(cond, bytes) else { return };
    let locals = memo.of(method, bytes);
    let branches = [(n.child_by_field_name("consequence"), outer.clone()), (n.child_by_field_name("alternative"), negated(cond, bytes).unwrap_or_default())];
    for (branch, known) in branches {
        let Some(branch) = branch else { continue };
        let known: HashMap<String, Range> = known.into_iter().filter(|(name, _)| locals.contains(name) && !assigns(branch, name, bytes)).collect();
        if known.is_empty() {
            continue;
        }
        for inner in descendants(branch).into_iter().filter(|d| d.kind() == "if_statement" && d.id() != n.id()) {
            let Some(c) = inner.child_by_field_name("condition").map(unwrap_parens) else { continue };
            let Some(asked) = ranges(c, bytes) else { continue };
            let text = c.utf8_text(bytes).unwrap_or("");
            for (name, wanted) in &asked {
                let Some(have) = known.get(name) else { continue };
                if have.meet(*wanted).is_none() {
                    out.push(CheckId::DeadBranch.at(c, format!("`{text}` is never true here: `{name}` is {} by the condition around it", said(*have))));
                } else if asked.len() == 1 && have.within(*wanted) && inner.child_by_field_name("alternative").is_some() {
                    out.push(CheckId::DeadBranch.at(c, format!("`{text}` is always true here (`{name}` is {}): its `else` never runs", said(*have))));
                }
            }
        }
    }
}

/// The ranges a condition sets: `x > 5`, `3 <= x`, `x == 4`, joined by `&&`. `None` for anything else.
fn ranges(cond: Node, bytes: &[u8]) -> Option<HashMap<String, Range>> {
    let cond = unwrap_parens(cond);
    if cond.kind() != "binary_expression" {
        return None;
    }
    let op = cond.child_by_field_name("operator")?.utf8_text(bytes).ok()?;
    let (l, r) = (unwrap_parens(cond.child_by_field_name("left")?), unwrap_parens(cond.child_by_field_name("right")?));
    if op == "&&" {
        let mut all = ranges(l, bytes)?;
        for (name, range) in ranges(r, bytes)? {
            let merged = all.get(&name).map_or(Some(range), |have| have.meet(range)).unwrap_or(Range { lo: 1, hi: 0 });
            all.insert(name, merged);
        }
        return Some(all);
    }
    let (name, op, value) = match (l.kind(), number(r, bytes), number(l, bytes), r.kind()) {
        ("identifier", Some(v), _, _) => (l.utf8_text(bytes).ok()?, op.to_string(), v),
        (_, _, Some(v), "identifier") => (r.utf8_text(bytes).ok()?, flipped(op)?.to_string(), v),
        _ => return None,
    };
    let range = match op.as_str() {
        "<" => Range { lo: i64::MIN, hi: value.checked_sub(1)? },
        "<=" => Range { lo: i64::MIN, hi: value },
        ">" => Range { lo: value.checked_add(1)?, hi: i64::MAX },
        ">=" => Range { lo: value, hi: i64::MAX },
        "==" => Range { lo: value, hi: value },
        _ => return None,
    };
    Some(HashMap::from([(name.to_string(), range)]))
}

/// The negation of a single comparison, for what holds in the `else`.
fn negated(cond: Node, bytes: &[u8]) -> Option<HashMap<String, Range>> {
    let got = ranges(cond, bytes)?;
    if got.len() != 1 || unwrap_parens(cond).child_by_field_name("operator")?.utf8_text(bytes).ok()? == "&&" {
        return None;
    }
    let (name, r) = got.into_iter().next()?;
    let neg = match (r.lo == i64::MIN, r.hi == i64::MAX) {
        (true, false) => Range { lo: r.hi.checked_add(1)?, hi: i64::MAX },
        (false, true) => Range { lo: i64::MIN, hi: r.lo.checked_sub(1)? },
        _ => return None,
    };
    Some(HashMap::from([(name, neg)]))
}

fn flipped(op: &str) -> Option<&'static str> {
    Some(match op {
        "<" => ">",
        "<=" => ">=",
        ">" => "<",
        ">=" => "<=",
        "==" => "==",
        _ => return None,
    })
}

fn number(n: Node, bytes: &[u8]) -> Option<i64> {
    let (neg, n) = if n.kind() == "unary_expression" && n.child(0).is_some_and(|o| o.kind() == "-") { (true, n.named_child(0)?) } else { (false, n) };
    if n.kind() != "decimal_integer_literal" {
        return None;
    }
    let v: i64 = n.utf8_text(bytes).ok()?.trim_end_matches(['l', 'L']).replace('_', "").parse().ok()?;
    Some(if neg { -v } else { v })
}

fn said(r: Range) -> String {
    match (r.lo == i64::MIN, r.hi == i64::MAX) {
        _ if r.lo == r.hi => format!("{}", r.lo),
        (true, false) => format!("at most {}", r.hi),
        (false, true) => format!("at least {}", r.lo),
        _ => format!("between {} and {}", r.lo, r.hi),
    }
}

fn norm(n: Node, bytes: &[u8]) -> String {
    n.utf8_text(bytes).unwrap_or("").split_whitespace().collect::<Vec<_>>().join("")
}

fn same(a: Node, b: Node, bytes: &[u8]) -> bool {
    norm(a, bytes) == norm(b, bytes)
}

impl Default for Range {
    fn default() -> Self {
        Range::ALL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diags(body: &str) -> Vec<String> {
        let src = format!("class C {{\n    int f;\n    void m(int x, boolean a) {{\n{body}\n    }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).expect("parse");
        dead_branch_errors_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| format!("{}: {}", d.code, d.message)).collect()
    }

    #[test]
    fn a_condition_the_outer_one_contradicts() {
        let d = diags("        if (x > 5) {\n            if (x < 3) { }\n        }");
        assert_eq!(d, ["dead-branch: `x < 3` is never true here: `x` is at least 6 by the condition around it"]);
        let d = diags("        if (x > 5) { } else {\n            if (x == 9) { }\n        }");
        assert_eq!(d.len(), 1, "{d:?}");
    }

    #[test]
    fn an_else_that_never_runs() {
        let d = diags("        if (x > 5) {\n            if (x > 0) { } else { }\n        }");
        assert_eq!(d, ["dead-branch: `x > 0` is always true here (`x` is at least 6): its `else` never runs"]);
        assert!(diags("        if (x > 5) {\n            if (x > 0) { }\n        }").is_empty(), "no else, nothing dead");
    }

    #[test]
    fn a_local_changed_in_between_or_a_field_is_not_judged() {
        assert!(diags("        if (x > 5) {\n            x = 0;\n            if (x < 3) { }\n        }").is_empty());
        assert!(diags("        if (f > 5) {\n            if (f < 3) { }\n        }").is_empty(), "a field may change");
    }

    #[test]
    fn a_condition_repeated_in_the_chain() {
        let d = diags("        if (x == 1) { } else if (x == 2) { } else if (x == 1) { }");
        assert_eq!(d, ["dead-branch: the same condition as line 4: that branch took it, so this one is never reached"]);
    }

    #[test]
    fn a_value_and_its_negation() {
        assert_eq!(diags("        if (a && !a) { }").len(), 1);
        assert_eq!(diags("        if (a || !(a)) { }").len(), 1);
        assert!(diags("        if (a && !(x > 2)) { }").is_empty());
    }

    // ── edge cases ─────────────────────────────────────────────────────────────

    #[test]
    fn literals_on_either_side_and_negative_numbers() {
        assert_eq!(diags("        if (5 < x) {\n            if (x <= 5) { }\n        }").len(), 1);
        assert_eq!(diags("        if (x > -1) {\n            if (x < 0) { }\n        }").len(), 1);
        assert_eq!(diags("        if (x >= 10L) {\n            if (x == 9) { }\n        }").len(), 1);
    }

    #[test]
    fn an_outer_conjunction_and_an_equality() {
        assert_eq!(diags("        if (x > 0 && x < 10) {\n            if (x > 20) { }\n        }").len(), 1);
        assert_eq!(diags("        if (x == 3) {\n            if (x > 5) { }\n        }").len(), 1);
        assert!(diags("        if (x == 3) {\n            if (x >= 3) { }\n        }").is_empty(), "always true, but without an else nothing is dead");
    }

    #[test]
    fn what_is_never_judged() {
        assert!(diags("        if (x > 0 || x < -5) {\n            if (x == -2) { }\n        }").is_empty(), "a disjunction says too little");
        assert!(diags("        if (x > 5) {\n            for (int k = 0; k < 2; k++) { x--; }\n            if (x < 3) { }\n        }").is_empty(), "changed in a loop between");
        assert!(diags("        if (x > 5) {\n            Runnable r = () -> { if (x < 3) { } };\n        }").is_empty(), "a lambda runs later");
        assert!(diags("        if (x > 5) { }\n        if (x < 3) { }").is_empty(), "siblings, not nested");
    }

    #[test]
    fn the_else_of_the_outer_holds_its_negation() {
        assert_eq!(diags("        if (x < 0) { } else {\n            if (x < 0) { }\n        }").len(), 1);
        assert_eq!(diags("        if (x > 5) { } else if (x > 10) { }").len(), 1, "an else-if is inside the else");
    }

    #[test]
    fn chains_only_with_conditions_that_just_read() {
        assert_eq!(diags("        if (x==1) { } else if (x == 1) { }").len(), 1, "spacing does not matter");
        assert!(diags("        if (next() == 1) { } else if (next() == 1) { }").is_empty(), "a call may answer differently");
        assert!(diags("        if (x == 1) { } else if (x == 2) { } else { }").is_empty());
    }

    #[test]
    fn negation_in_either_order() {
        assert_eq!(diags("        if (!a && a) { }").len(), 1);
        assert!(diags("        if (a && !(x == 1)) { }").is_empty());
    }
}
