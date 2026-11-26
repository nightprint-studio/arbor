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

use super::{Out, Votes};
use crate::format::classify::{classify, prev_sig, BraceKind, Info, Role, NO_MATCH};
use crate::format::lex::{lex, Tok};
use crate::format::statements::{body_of, lone_statement, one_statement, statement_end};
use crate::format::structure::{is_static, unit_kind, units, DeclKind};

/// A chain is a convention only from this many calls on — the engine's own default.
const CHAIN_MIN_CALLS: usize = 3;

#[derive(Default)]
pub(super) struct ShapeVotes {
    /// `true` = a one-statement `if` / `for` / `while` body has braces.
    braced_body: Votes<bool>,
    /// For a braceless body: `true` = on the line of the condition.
    body_inline: Votes<bool>,
    /// A one-statement method: `true` = braces and statement on one line.
    method_inline: Votes<bool>,
    /// `true` = the ternary is broken across lines.
    ternary_wrapped: Votes<bool>,
    chain_wrapped: Votes<bool>,
    clause_wrapped: Votes<bool>,
    /// Blank lines (0..=2) between a type's `{` and its first member.
    header_gap: Votes<u32>,
    /// Blank lines (0..=2) between a static field and the instance field after it.
    static_gap: Votes<u32>,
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
        self.gaps(&toks, &info);
    }

    pub(super) fn report(&self, out: &mut Out) {
        out.choice("braces_single_statement", &self.braced_body, "add", "remove");
        out.choice("placement_single_statement", &self.body_inline, "same_line", "next_line");
        out.choice("method_single_statement", &self.method_inline, "inline", "expanded");
        out.choice("wrap_ternary", &self.ternary_wrapped, "always", "chop");
        out.choice("wrap_chain", &self.chain_wrapped, "always", "chop");
        out.choice("wrap_clauses", &self.clause_wrapped, "always", "chop");
        out.number("blank_lines_after_class_header", &self.header_gap, |n| n <= 2);
        out.number("blank_lines_after_static_fields", &self.static_gap, |n| n <= 2);
    }

    /// `if (x) { y(); }` against `if (x) y();`, and where the second one puts its statement.
    fn bodies(&mut self, toks: &[Tok], info: &[Info]) {
        for i in 0..toks.len() {
            let Some(b) = body_of(toks, info, i) else { continue };
            if toks[b].is("{") {
                let close = info[b].matching;
                if info[b].brace == Some(BraceKind::Block)
                    && close != NO_MATCH
                    && close >= b + 2
                    && lone_statement(toks, b + 1, close - 1)
                {
                    self.braced_body.add(true);
                }
            } else if b > 0 && !toks[b - 1].is_comment() {
                if let Some(e) = statement_end(toks, b) {
                    if lone_statement(toks, b, e) {
                        self.braced_body.add(false);
                        self.body_inline.add(toks[b].nl_before == 0);
                    }
                }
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
            if dots.len() >= CHAIN_MIN_CALLS {
                self.chain_wrapped.add(dots.iter().any(|&j| toks[j].nl_before > 0));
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
                if toks[p].is("{") && info[p].brace == Some(BraceKind::Type) {
                    self.header_gap.add(blank(&toks[u.start]));
                }
            }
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
        assert_eq!(count(&v.braced_body, true), 1);
        assert_eq!(count(&v.braced_body, false), 2);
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

    #[test]
    fn nothing_is_reported_from_a_handful_of_samples() {
        let v = shapes("class C { void m() { if (a) { x(); } } }");
        let mut out = Out::default();
        v.report(&mut out);
        assert!(out.patch.is_empty(), "one occurrence is not a convention");
    }
}
