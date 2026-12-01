//! The conventions that need to know what a token *is*: how a project writes the body of a one-statement
//! `if`, a one-statement method, a ternary, a call chain, an `extends` / `implements` clause, and the
//! blank lines under a class header.
//!
//! The line-by-line scan in the parent module cannot tell a ternary's `?` from a generic's, or a call
//! chain from a field access, so this reads the file through the formatter's own tokenizer and
//! classifier — the same eyes that will later apply what it finds.
//!
//! Each construct casts one vote per occurrence, and the parent's thresholds decide whether the votes
//! amount to a convention. Two of the mappings are worth saying out loud:
//!
//! - a project that keeps its ternaries / chains / clauses on **one line** is reported as `chop`, not
//!   `never`: it still breaks the long ones, and a policy that joins them however long they get would
//!   undo that;
//! - one that breaks them **every time** is reported as `always`.

use super::{convincing, Out, Votes, MIN_SAMPLES};
use crate::format::classify::{classify, is_control_word, next_sig, prev_sig, BraceKind, Info, Role, NO_MATCH};
use crate::format::lex::{lex, Tok};
use crate::format::statements::{body_of, convertible_lambda, is_switch_rule, lone_statement, one_statement, statement_end};
use crate::format::structure::{is_injected, is_static, unit_kind, units, DeclKind};
use serde_json::Value;

/// A chain is a convention only from this many calls on — the engine's own default.
const CHAIN_MIN_CALLS: usize = 3;
/// A call's arguments say something about wrapping only from this many on: two short arguments are
/// on one line in every style.
const ARGS_MIN: usize = 3;
/// The margin assumed when the project's own could not be measured.
const DEFAULT_WIDTH: usize = 120;

/// How a parameter or argument list is laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ListLayout {
    OneLine,
    /// Every element after the first starts a line.
    Chopped,
    Mixed,
}

/// One list, and how wide it would be written on one line.
#[derive(Clone, Copy)]
struct ListShape {
    layout: ListLayout,
    joined: usize,
}

#[derive(Default)]
pub(super) struct ShapeVotes {
    /// `true` = a one-statement `if` / `else` body has braces.
    braced_if: Votes<bool>,
    /// The same for `for` / `while`.
    braced_loop: Votes<bool>,
    /// For a braceless body: `true` = on the line of the condition.
    body_inline: Votes<bool>,
    /// A one-statement method: `true` = braces and statement on one line.
    method_inline: Votes<bool>,
    /// `true` = the ternary is broken across lines.
    ternary_wrapped: Votes<bool>,
    chain_wrapped: Votes<bool>,
    /// Every chain of two or more calls: `(calls, broken across lines)`.
    chains: Vec<(usize, bool)>,
    clause_wrapped: Votes<bool>,
    /// Parameter lists of two or more parameters.
    params: Vec<ListShape>,
    /// Argument lists of [`ARGS_MIN`] or more arguments.
    args: Vec<ListShape>,
    /// `true` = a one-statement lambda is written as an expression, `false` = as a block.
    lambda_expression: Votes<bool>,
    /// Blank lines (0..=2) between a class's `{` and its first member — enums and annotation types,
    /// whose constants sit right under the brace in nearly every style, do not vote.
    header_gap: Votes<u32>,
    /// Blank lines (0..=2) between a static field and the instance field after it.
    static_gap: Votes<u32>,
    /// Blank lines (0..=2) where instance fields change between plain and injected.
    injected_gap: Votes<u32>,
}

impl ShapeVotes {
    pub(super) fn scan(&mut self, src: &str) {
        let toks = lex(src);
        if toks.len() < 4 {
            return;
        }
        let info = classify(&toks);
        self.bodies(&toks, &info);
        self.methods(&toks, &info);
        self.ternaries(&toks, &info);
        self.chains(&toks, &info);
        self.clauses(&toks, &info);
        self.lists(&toks, &info);
        self.lambdas(&toks, &info);
        self.gaps(&toks, &info);
    }

    pub(super) fn report(&self, out: &mut Out) {
        self.report_braces(out);
        out.choice("placement_single_statement", &self.body_inline, "same_line", "next_line");
        out.choice("method_single_statement", &self.method_inline, "inline", "expanded");
        out.choice("lambda_single_statement", &self.lambda_expression, "expression", "preserve");
        out.choice("wrap_ternary", &self.ternary_wrapped, "always", "chop");
        self.report_chains(out);
        out.choice("wrap_clauses", &self.clause_wrapped, "always", "chop");
        let width = out.patch.get("line_width").and_then(Value::as_u64).map_or(DEFAULT_WIDTH, |w| w as usize);
        report_lists(out, "wrap_parameters", &self.params, width);
        report_lists(out, "wrap_arguments", &self.args, width);
        out.number("blank_lines_after_class_header", &self.header_gap, |n| n <= 2);
        out.number("blank_lines_after_static_fields", &self.static_gap, |n| n <= 2);
        out.number("blank_lines_around_injected_fields", &self.injected_gap, |n| n <= 2);
    }

    /// `if` / `else` set the main key; loops get a key of their own only when they disagree with it.
    fn report_braces(&self, out: &mut Out) {
        out.choice("braces_single_statement", &self.braced_if, "add", "remove");
        let Some((braced, count, total)) = self.braced_loop.leader() else { return };
        let loops = if braced { "add" } else { "remove" };
        if out.patch.get("braces_single_statement").and_then(Value::as_str) != Some(loops) {
            out.decide("braces_single_statement_loops", Value::from(loops), count, total);
        }
    }

    /// `wrap_chain`, and — when the project breaks chains from a certain length on and keeps the shorter
    /// ones together — that length as `chain_min_calls`.
    fn report_chains(&self, out: &mut Out) {
        let share = |pick: &dyn Fn(&(usize, bool)) -> bool, broken: bool| -> (u32, u32) {
            let picked: Vec<&(usize, bool)> = self.chains.iter().filter(|c| pick(c)).collect();
            (picked.iter().filter(|c| c.1 == broken).count() as u32, picked.len() as u32)
        };
        for n in 2..=6 {
            let (broken, long) = share(&|c| c.0 >= n, true);
            let (kept, short) = share(&|c| c.0 >= 2 && c.0 < n, false);
            let short_agrees = short < 10 || kept as f32 / short as f32 >= super::MIN_SHARE;
            if convincing(broken, long) && short_agrees {
                out.push("wrap_chain", Value::from("always"), broken, long);
                if n != CHAIN_MIN_CALLS {
                    out.push("chain_min_calls", Value::from(n as u64), broken, long);
                }
                return;
            }
        }
        out.choice("wrap_chain", &self.chain_wrapped, "always", "chop");
    }

    /// `if (x) { y(); }` against `if (x) y();`, and where the second one puts its statement.
    fn bodies(&mut self, toks: &[Tok], info: &[Info]) {
        for i in 0..toks.len() {
            let Some(b) = body_of(toks, info, i) else { continue };
            let votes = if matches!(toks[i].text.as_str(), "for" | "while") { &mut self.braced_loop } else { &mut self.braced_if };
            if toks[b].is("{") {
                let close = info[b].matching;
                if info[b].brace == Some(BraceKind::Block)
                    && close != NO_MATCH
                    && close >= b + 2
                    && lone_statement(toks, b + 1, close - 1)
                {
                    votes.add(true);
                }
            } else if b > 0 && !toks[b - 1].is_comment() {
                if let Some(e) = statement_end(toks, b) {
                    if lone_statement(toks, b, e) {
                        votes.add(false);
                        self.body_inline.add(toks[b].nl_before == 0);
                    }
                }
            }
        }
    }

    /// The parameter lists of method and constructor declarations, and the argument lists of calls.
    fn lists(&mut self, toks: &[Tok], info: &[Info]) {
        let mut declared = std::collections::HashSet::new();
        for open in 0..toks.len() {
            if toks[open].is("{") && info[open].brace == Some(BraceKind::Method) {
                if let Some(params) = parameter_list(toks, info, open) {
                    declared.insert(params);
                    if let Some(shape) = list_shape(toks, info, params, 2) {
                        self.params.push(shape);
                    }
                }
            }
        }
        for open in 0..toks.len() {
            if !toks[open].is("(") || declared.contains(&open) || info[open].role != Role::None {
                continue;
            }
            let Some(p) = prev_sig(toks, open) else { continue };
            let called = toks[p].is_word()
                && !is_control_word(&toks[p].text)
                && !matches!(toks[p].text.as_str(), "return" | "throw" | "case" | "else" | "assert" | "yield" | "catch")
                && !(p > 0 && toks[p - 1].is("@"));
            if called {
                if let Some(shape) = list_shape(toks, info, open, ARGS_MIN) {
                    self.args.push(shape);
                }
            }
        }
    }

    /// Lambdas whose body is one statement: written as an expression, or as a block that could be one.
    fn lambdas(&mut self, toks: &[Tok], info: &[Info]) {
        for a in 0..toks.len() {
            if info[a].role != Role::Arrow || is_switch_rule(toks, a) {
                continue;
            }
            if convertible_lambda(toks, info, a).is_some() {
                self.lambda_expression.add(false);
            } else if next_sig(toks, a).is_some_and(|n| !toks[n].is("{")) {
                self.lambda_expression.add(true);
            }
        }
    }

    fn methods(&mut self, toks: &[Tok], info: &[Info]) {
        for open in 0..toks.len() {
            if !toks[open].is("{") || info[open].brace != Some(BraceKind::Method) {
                continue;
            }
            let close = info[open].matching;
            if close == NO_MATCH || close < open + 2 || !one_statement(toks, open + 1, close - 1) {
                continue;
            }
            self.method_inline.add(toks[open + 1..=close].iter().all(|t| t.nl_before == 0));
        }
    }

    fn ternaries(&mut self, toks: &[Tok], info: &[Info]) {
        for q in 0..toks.len() {
            if info[q].role != Role::TernaryQ {
                continue;
            }
            // Its `:` is the next ternary colon that closes it — nested ternaries open more `?` first.
            let mut open = 0usize;
            let colon = (q + 1..toks.len()).find(|&j| match info[j].role {
                Role::TernaryQ => {
                    open += 1;
                    false
                }
                Role::TernaryColon if open == 0 => true,
                Role::TernaryColon => {
                    open -= 1;
                    false
                }
                _ => false,
            });
            let Some(c) = colon else { continue };
            let end = (c + 1).min(toks.len() - 1);
            self.ternary_wrapped.add(toks[q..=end].iter().any(|t| t.nl_before > 0));
        }
    }

    /// `a.b().c().d()` — the calls counted by their dots, the same count `chain_min_calls` uses.
    fn chains(&mut self, toks: &[Tok], info: &[Info]) {
        let mut seen = vec![false; toks.len()];
        for d in 0..toks.len() {
            if seen[d] || !is_call_dot(toks, d) {
                continue;
            }
            let mut dots = vec![d];
            let mut at = d;
            loop {
                seen[at] = true;
                let open = at + 2;
                let close = info[open].matching;
                if close == NO_MATCH {
                    break;
                }
                let next = close + 1;
                if next + 2 < toks.len() && is_call_dot(toks, next) {
                    dots.push(next);
                    at = next;
                } else {
                    break;
                }
            }
            let broken = dots.iter().any(|&j| toks[j].nl_before > 0);
            if dots.len() >= 2 {
                self.chains.push((dots.len(), broken));
            }
            if dots.len() >= CHAIN_MIN_CALLS {
                self.chain_wrapped.add(broken);
            }
        }
    }

    /// `class A extends B implements C, D` — whether `extends` / `implements` start a line.
    fn clauses(&mut self, toks: &[Tok], info: &[Info]) {
        for i in 0..toks.len() {
            if !(toks[i].is("{") && info[i].brace == Some(BraceKind::Type)) {
                continue;
            }
            // The header: back to the type keyword, through nothing but the header's own tokens.
            let mut j = i;
            let mut header: Vec<usize> = Vec::new();
            while j > 0 {
                j -= 1;
                if matches!(toks[j].text.as_str(), ";" | "{" | "}") && !matches!(toks[j].kind, crate::format::lex::Kind::Str) {
                    break;
                }
                header.push(j);
                if toks[j].is_word() && matches!(toks[j].text.as_str(), "class" | "interface" | "enum" | "record") {
                    break;
                }
            }
            let clauses: Vec<usize> = header
                .iter()
                .copied()
                .filter(|&k| toks[k].is_word() && matches!(toks[k].text.as_str(), "extends" | "implements" | "permits"))
                .collect();
            if clauses.is_empty() {
                continue;
            }
            self.clause_wrapped.add(clauses.iter().any(|&k| toks[k].nl_before > 0));
        }
    }

    fn gaps(&mut self, toks: &[Tok], info: &[Info]) {
        let us = units(toks, info);
        let blank = |t: &Tok| t.nl_before.saturating_sub(1).min(2) as u32;

        // Under a class header: the first member's gap.
        for u in &us {
            if info[u.start].scope != Some(BraceKind::Type) || toks[u.start].nl_before == 0 || toks[u.start].is("}") {
                continue;
            }
            if let Some(p) = prev_sig(toks, u.start) {
                if toks[p].is("{")
                    && info[p].brace == Some(BraceKind::Type)
                    && !matches!(type_keyword(toks, p), Some("enum" | "@interface"))
                {
                    self.header_gap.add(blank(&toks[u.start]));
                }
            }
        }

        // Where instance fields change between plain and injected — the run broken by anything else.
        let mut previous: Option<bool> = None;
        for u in &us {
            if info[u.start].scope != Some(BraceKind::Type) {
                continue;
            }
            if unit_kind(toks, info, u) != DeclKind::Field || is_static(toks, u) {
                previous = None;
                continue;
            }
            let injected = is_injected(toks, u);
            if previous.is_some_and(|was| was != injected) && toks[u.start].nl_before > 0 {
                self.injected_gap.add(blank(&toks[u.start]));
            }
            previous = Some(injected);
        }

        // Between a static field and the instance field that follows it.
        let mut static_ends = std::collections::HashSet::new();
        for u in &us {
            if info[u.start].scope == Some(BraceKind::Type) && unit_kind(toks, info, u) == DeclKind::Field && is_static(toks, u) {
                if let Some(last) = (u.start..=u.end).rev().find(|&j| !toks[j].is_comment()) {
                    static_ends.insert(last);
                }
            }
        }
        for u in &us {
            if info[u.start].scope != Some(BraceKind::Type)
                || unit_kind(toks, info, u) != DeclKind::Field
                || is_static(toks, u)
                || toks[u.start].nl_before == 0
            {
                continue;
            }
            if prev_sig(toks, u.start).is_some_and(|p| static_ends.contains(&p)) {
                self.static_gap.add(blank(&toks[u.start]));
            }
        }
    }
}

/// `.name(` — a call link of a chain.
fn is_call_dot(toks: &[Tok], d: usize) -> bool {
    toks[d].is(".") && toks.get(d + 1).is_some_and(Tok::is_word) && toks.get(d + 2).is_some_and(|t| t.is("("))
}

/// `class`, `interface`, `enum`, `record` or `@interface` — the kind of type the `{` at `open` opens.
fn type_keyword(toks: &[Tok], open: usize) -> Option<&'static str> {
    let mut j = open;
    while j > 0 {
        j -= 1;
        let t = &toks[j];
        if t.is(";") || t.is("{") || t.is("}") {
            return None;
        }
        if t.is_word() {
            match t.text.as_str() {
                "class" => return Some("class"),
                "enum" => return Some("enum"),
                "record" => return Some("record"),
                "interface" => return Some(if j > 0 && toks[j - 1].is("@") { "@interface" } else { "interface" }),
                _ => {}
            }
        }
    }
    None
}

/// The `(` of the parameter list of the method or constructor whose body opens at `body` — back past
/// a `throws` clause to the `)`, and from there to its `(`, which a name must precede.
fn parameter_list(toks: &[Tok], info: &[Info], body: usize) -> Option<usize> {
    let mut j = prev_sig(toks, body)?;
    while !toks[j].is(")") {
        if !(toks[j].is_word() || toks[j].is(",") || toks[j].is(".")) {
            return None;
        }
        j = prev_sig(toks, j)?;
    }
    let open = info[j].matching;
    if open == NO_MATCH || open > j {
        return None;
    }
    let name = prev_sig(toks, open)?;
    toks[name].is_word().then_some(open)
}

/// How the list opening at `open` is laid out, when it has at least `min` elements — the commas counted
/// at its own depth, so a nested call's or a generic's do not count.
fn list_shape(toks: &[Tok], info: &[Info], open: usize, min: usize) -> Option<ListShape> {
    let close = info[open].matching;
    if close == NO_MATCH || close <= open + 1 {
        return None;
    }
    let mut starts: Vec<usize> = vec![next_sig(toks, open)?];
    let mut generic = 0usize;
    let mut j = open + 1;
    while j < close {
        let t = &toks[j];
        match info[j].role {
            Role::GenericOpen => generic += 1,
            Role::GenericClose => generic = generic.saturating_sub(1),
            _ => {}
        }
        let nested = (t.is("(") || t.is("[") || t.is("{")) && info[j].matching != NO_MATCH && info[j].matching < close;
        if nested {
            j = info[j].matching + 1;
            continue;
        }
        if t.is(",") && generic == 0 {
            starts.push(next_sig(toks, j)?);
        }
        j += 1;
    }
    if starts.len() < min || toks[open + 1..close].iter().any(Tok::is_comment) {
        return None;
    }
    let broken = starts[1..].iter().filter(|&&s| toks[s].nl_before > 0).count();
    let any_break = toks[open + 1..=close].iter().any(|t| t.nl_before > 0);
    let layout = if !any_break {
        ListLayout::OneLine
    } else if broken == starts.len() - 1 {
        ListLayout::Chopped
    } else {
        ListLayout::Mixed
    };
    Some(ListShape { layout, joined: joined_width(toks, open, close) })
}

/// Columns the line holding `open` would take if everything up to `close` were written on it: its
/// indent, each token, and one space wherever there is one now or a line break would become one.
fn joined_width(toks: &[Tok], open: usize, close: usize) -> usize {
    let mut start = open;
    while start > 0 && toks[start].nl_before == 0 {
        start -= 1;
    }
    // The indentation is what the gap holds after its last line break.
    let line_indent = toks[start].gap.rsplit('\n').next().unwrap_or("");
    let indent: usize = line_indent.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
    let mut width = indent;
    for (k, t) in toks[start..=close].iter().enumerate() {
        if k > 0 && (t.ws_before || t.nl_before > 0) && !t.is(")") {
            width += 1;
        }
        width += t.text.chars().count();
    }
    width
}

/// `wrap_parameters` / `wrap_arguments` from how the lists are written, judged against the margin:
///
/// - every list one element per line, even those that would fit → `always`;
/// - the ones that fit on one line, the long ones chopped → `chop`.
///
/// A list that is chopped and too long agrees with both, so it counts for both.
fn report_lists(out: &mut Out, key: &str, lists: &[ListShape], width: usize) {
    let total = lists.len() as u32;
    if total == 0 {
        return;
    }
    let count = |f: &dyn Fn(&ListShape) -> bool| lists.iter().filter(|l| f(l)).count() as u32;
    let chopped = count(&|l| l.layout == ListLayout::Chopped);
    let chop = count(&|l| match l.layout {
        ListLayout::OneLine => l.joined <= width,
        ListLayout::Chopped => l.joined > width,
        ListLayout::Mixed => false,
    });
    if total >= MIN_SAMPLES && convincing(chopped, total) {
        out.push(key, Value::from("always"), chopped, total);
    } else if total >= MIN_SAMPLES && convincing(chop, total) {
        out.push(key, Value::from("chop"), chop, total);
    } else if chopped >= chop {
        out.leave_out(key, Value::from("always"), chopped, total);
    } else {
        out.leave_out(key, Value::from("chop"), chop, total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes(src: &str) -> ShapeVotes {
        let mut v = ShapeVotes::default();
        v.scan(src);
        v
    }

    fn count<K: Ord + Clone>(votes: &Votes<K>, key: K) -> u32 {
        votes.counts.get(&key).copied().unwrap_or(0)
    }

    #[test]
    fn a_one_statement_body_votes_for_braces_or_against_and_says_where() {
        let v = shapes("class C { void m() {\n if (a) { x(); }\n if (b)\n y();\n if (c) z();\n } }");
        assert_eq!(count(&v.braced_if, true), 1);
        assert_eq!(count(&v.braced_if, false), 2);
        assert_eq!((count(&v.body_inline, true), count(&v.body_inline, false)), (1, 1));
    }

    #[test]
    fn a_one_statement_method_votes_inline_or_expanded() {
        let v = shapes("class C {\n int a() { return 1; }\n int b() {\n return 2;\n }\n void c() {\n x();\n y();\n }\n}");
        assert_eq!((count(&v.method_inline, true), count(&v.method_inline, false)), (1, 1));
    }

    #[test]
    fn a_ternary_votes_wrapped_or_inline_and_a_generic_question_mark_does_not_vote() {
        let v = shapes("class C { void m() {\n int a = x ? 1 : 2;\n int b = y\n ? 1\n : 2;\n List<?> l = null;\n } }");
        assert_eq!((count(&v.ternary_wrapped, false), count(&v.ternary_wrapped, true)), (1, 1));
    }

    #[test]
    fn a_chain_of_three_calls_votes_and_a_short_one_does_not() {
        let v = shapes("class C { void m() {\n a.b().c().d();\n a.b()\n .c()\n .d();\n a.b().c();\n } }");
        assert_eq!((count(&v.chain_wrapped, false), count(&v.chain_wrapped, true)), (1, 1));
    }

    #[test]
    fn extends_and_implements_vote_on_whether_they_start_a_line() {
        let v = shapes("class A extends B implements C {\n}\nclass D\n    extends E\n    implements F {\n}\nclass G {\n}\n");
        assert_eq!((count(&v.clause_wrapped, false), count(&v.clause_wrapped, true)), (1, 1));
    }

    #[test]
    fn the_gaps_under_a_header_and_after_the_static_fields_are_counted() {
        let v = shapes("class C {\n\n    static int a;\n\n    int b;\n    int c;\n}\nclass D {\n    static int a;\n    int b;\n}\n");
        assert_eq!((count(&v.header_gap, 1), count(&v.header_gap, 0)), (1, 1));
        assert_eq!((count(&v.static_gap, 1), count(&v.static_gap, 0)), (1, 1));
    }

    fn repeat(member: &str, n: usize) -> String {
        format!("class C {{\n{}}}\n", member.repeat(n))
    }

    fn report(src: &str) -> Out {
        let v = shapes(src);
        let mut out = Out::default();
        v.report(&mut out);
        out
    }

    #[test]
    fn loops_and_conditions_vote_apart_and_loops_report_only_when_they_differ() {
        let member = "    void m() {\n        if (a) return;\n        for (T t : ts) {\n            use(t);\n        }\n    }\n";
        let out = report(&repeat(member, 35));
        assert_eq!(out.patch.get("braces_single_statement").and_then(Value::as_str), Some("remove"));
        assert_eq!(out.patch.get("braces_single_statement_loops").and_then(Value::as_str), Some("add"));
        let same = "    void m() {\n        if (a) return;\n        for (T t : ts) use(t);\n    }\n";
        assert!(!report(&repeat(same, 35)).patch.contains_key("braces_single_statement_loops"));
    }

    #[test]
    fn parameters_one_per_line_even_when_short_mean_always() {
        let member = "    void m(\n            int a,\n            int b) {\n    }\n";
        let out = report(&repeat(member, 35));
        assert_eq!(out.patch.get("wrap_parameters").and_then(Value::as_str), Some("always"));
    }

    #[test]
    fn parameters_on_one_line_mean_chop_and_a_generic_comma_is_not_a_parameter() {
        let member = "    void m(Map<String, Integer> a, int b) {\n    }\n";
        let v = shapes(&repeat(member, 35));
        assert!(v.params.iter().all(|p| p.layout == ListLayout::OneLine));
        let mut out = Out::default();
        v.report(&mut out);
        assert_eq!(out.patch.get("wrap_parameters").and_then(Value::as_str), Some("chop"));
    }

    #[test]
    fn the_chain_length_from_which_chains_break_is_found() {
        let member = "    void m() {\n        a.b().c();\n        x.y()\n            .z()\n            .w();\n    }\n";
        let out = report(&repeat(member, 35));
        assert_eq!(out.patch.get("wrap_chain").and_then(Value::as_str), Some("always"));
        assert!(!out.patch.contains_key("chain_min_calls"), "3 is the default and is not repeated");
        let from_two = "    void m() {\n        a.b()\n            .c();\n        d.e();\n    }\n";
        let out = report(&repeat(from_two, 35));
        assert_eq!(out.patch.get("chain_min_calls").and_then(Value::as_u64), Some(2));
    }

    #[test]
    fn an_enum_does_not_vote_on_the_blank_line_under_its_header() {
        let v = shapes("enum E {\n    A, B;\n}\nclass C {\n\n    int a;\n}\n");
        assert_eq!((count(&v.header_gap, 1), count(&v.header_gap, 0)), (1, 0));
    }

    #[test]
    fn the_gap_between_plain_and_injected_fields_is_counted() {
        let v = shapes("class C {\n    int a;\n\n    @Autowired\n    Repo r;\n    @Inject Svc s;\n\n    int b;\n}\n");
        assert_eq!(count(&v.injected_gap, 1), 2);
    }

    #[test]
    fn a_one_statement_lambda_votes_expression_or_block() {
        let v = shapes("class C { void m() {\n f(x -> g(x));\n f(x -> { return g(x); });\n f(x -> { a(); b(); });\n } }");
        assert_eq!((count(&v.lambda_expression, true), count(&v.lambda_expression, false)), (1, 1));
    }

    #[test]
    fn a_measured_key_that_is_not_convincing_says_why() {
        let half = "    void m() {\n        if (a) return;\n        if (b) {\n            c();\n        }\n    }\n";
        let out = report(&repeat(half, 20));
        assert!(!out.patch.contains_key("braces_single_statement"));
        let u = out.undecided.iter().find(|u| u.key == "braces_single_statement").expect("reported as undecided");
        assert_eq!(u.reason, "no_majority");
        assert_eq!(u.samples, 40);
    }

    #[test]
    fn nothing_is_reported_from_a_handful_of_samples() {
        let v = shapes("class C { void m() { if (a) { x(); } } }");
        let mut out = Out::default();
        v.report(&mut out);
        assert!(out.patch.is_empty(), "one occurrence is not a convention");
    }
}
