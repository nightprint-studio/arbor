//! One-statement shapes: the braces around a lone body, where a body without braces sits, and the
//! body of a method that is one statement.
//!
//! All three are token edits — a token removed, or a line-break flag changed — made before the
//! spacing and layout passes, which then indent and space what is left. The rule they share is the
//! one of the whole formatter: **when in doubt, leave it**. A body is touched only when it is exactly
//! one plain statement and nothing would be lost: no comment, no nested control flow (where a
//! dangling `else` would change what the code means), no local declaration (`if (x) int y = 1;` is
//! not Java).

use super::classify::{next_sig, BraceKind, Info, Role, NO_MATCH};
use super::lex::Tok;
use super::style::{BodyPlacement, FormatStyle, MethodBody};

const CONTROL: &[&str] = &["if", "for", "while", "do", "try", "switch", "synchronized", "else"];
const JUMPS: &[&str] = &["return", "throw", "break", "continue", "yield", "assert"];
/// What may follow the first word of an expression statement (`a.b()`, `x = 1`, `n++`, `f(x)`).
const AFTER_NAME: &[&str] =
    &[".", "(", "=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", "++", "--", "[", "::"];

/// Slack, in columns, kept when deciding whether a joined line fits: the indentation is not known
/// yet at this stage, so a line is joined only when it fits with room to spare.
const JOIN_SLACK: usize = 12;

/// Whether `toks[a..=b]` is exactly one statement: it ends with the only `;` at depth zero, holds no
/// comment, and is not control flow.
pub(crate) fn one_statement(toks: &[Tok], a: usize, b: usize) -> bool {
    if a > b || b >= toks.len() || !toks[b].is(";") {
        return false;
    }
    if toks[a..=b].iter().any(Tok::is_comment) {
        return false;
    }
    if toks[a].is_word() && CONTROL.contains(&toks[a].text.as_str()) {
        return false;
    }
    let mut depth = 0i32;
    for t in &toks[a..b] {
        match t.text.as_str() {
            "(" | "[" | "{" if !is_literal(t) => depth += 1,
            ")" | "]" | "}" if !is_literal(t) => depth -= 1,
            ";" if depth == 0 && !is_literal(t) => return false,
            _ => {}
        }
    }
    depth == 0
}

fn is_literal(t: &Tok) -> bool {
    !matches!(t.kind, super::lex::Kind::Punct)
}

/// A statement that may be the body of a braceless `if`: a jump, or an expression statement — never a
/// declaration.
pub(crate) fn lone_statement(toks: &[Tok], a: usize, b: usize) -> bool {
    if !one_statement(toks, a, b) {
        return false;
    }
    let first = &toks[a];
    if first.is_word() && JUMPS.contains(&first.text.as_str()) {
        return true;
    }
    if first.is("++") || first.is("--") {
        return true;
    }
    first.is_word() && a < b && AFTER_NAME.contains(&toks[a + 1].text.as_str())
}

/// The first token of the body of the control statement at `i` (`if (…) body`, `else body`), and
/// whether it is an `else`'s. `None` for anything that is not one — `else if` included, which is a
/// chain and is left to the `if` it carries.
pub(crate) fn body_of(toks: &[Tok], info: &[Info], i: usize) -> Option<usize> {
    if !toks[i].is_word() {
        return None;
    }
    match toks[i].text.as_str() {
        "if" | "for" | "while" => {
            let open = next_sig(toks, i)?;
            if !toks[open].is("(") || info[open].matching == NO_MATCH {
                return None;
            }
            next_sig(toks, info[open].matching)
        }
        "else" => match next_sig(toks, i) {
            Some(n) if toks[n].is("if") => None,
            other => other,
        },
        _ => None,
    }
}

/// The index of the `;` that ends the statement starting at `b`.
pub(crate) fn statement_end(toks: &[Tok], b: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (j, t) in toks.iter().enumerate().skip(b) {
        if is_literal(t) {
            continue;
        }
        match t.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ";" if depth == 0 => return Some(j),
            _ => {}
        }
    }
    None
}

/// Columns the tokens `from..=to` take when written on one line, one space between each — an estimate
/// that errs high (a `(` is not followed by a space), which is the safe side for "does it fit".
fn joined_width(toks: &[Tok], from: usize, to: usize) -> usize {
    toks[from..=to].iter().map(|t| t.text.chars().count() + 1).sum()
}

/// The first token of the line that token `i` sits on.
fn line_start(toks: &[Tok], mut i: usize) -> usize {
    while i > 0 && toks[i].nl_before == 0 {
        i -= 1;
    }
    i
}

fn fits(style: &FormatStyle, width: usize) -> bool {
    style.line_width == 0 || width + JOIN_SLACK <= style.line_width
}

/// Remove the braces of every `if` / `else` / `for` / `while` (those whose keyword `wants` accepts)
/// whose body is one plain statement. Returns whether anything changed (the caller then classifies
/// again).
pub(crate) fn remove_braces(toks: &mut Vec<Tok>, info: &[Info], wants: &dyn Fn(&str) -> bool) -> bool {
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    for i in 0..toks.len() {
        if !wants(&toks[i].text) {
            continue;
        }
        let Some(open) = body_of(toks, info, i) else { continue };
        if !toks[open].is("{") || info[open].brace != Some(BraceKind::Block) {
            continue;
        }
        let close = info[open].matching;
        if close == NO_MATCH || close < open + 2 || !lone_statement(toks, open + 1, close - 1) {
            continue;
        }
        cuts.push((open, close));
    }
    if cuts.is_empty() {
        return false;
    }
    let mut drop = vec![false; toks.len()];
    for &(open, close) in &cuts {
        drop[open] = true;
        drop[close] = true;
        // `x(); else y();` is not how anyone writes it: an `else` after a removed brace starts a line.
        if let Some(next) = toks.get_mut(close + 1) {
            if next.is_word() && next.text == "else" {
                next.nl_before = next.nl_before.max(1);
            }
        }
    }
    let mut at = 0usize;
    toks.retain(|_| {
        let keep = !drop[at];
        at += 1;
        keep
    });
    true
}

/// Turn every lambda whose block body is one statement into an expression lambda:
/// `x -> { return f(x); }` → `x -> f(x)`, `x -> { log(x); }` → `x -> log(x)`.
///
/// Only a `return` with a value or a plain expression statement qualifies — a `throw`, `break` or bare
/// `return;` has no expression form — and nothing with a comment in it. An arrow `case` is never
/// touched: `case A -> { return x; }` returns from the method, and `case A -> x;` would not.
/// Returns whether anything changed (the caller then classifies again).
pub(crate) fn expression_lambdas(toks: &mut Vec<Tok>, info: &[Info]) -> bool {
    let mut drop = vec![false; toks.len()];
    let mut joins: Vec<usize> = Vec::new();
    for a in 0..toks.len() {
        let Some(body) = convertible_lambda(toks, info, a) else { continue };
        for j in [body.open, body.close - 1, body.close] {
            drop[j] = true;
        }
        if body.expr == body.open + 2 {
            drop[body.open + 1] = true;
        }
        joins.push(body.expr);
    }
    if joins.is_empty() {
        return false;
    }
    // The expression goes up beside its arrow.
    for &j in &joins {
        toks[j].nl_before = 0;
        toks[j].ws_before = true;
        toks[j].gap = " ".to_string();
    }
    let mut at = 0usize;
    toks.retain(|_| {
        let keep = !drop[at];
        at += 1;
        keep
    });
    true
}

/// The block body of a lambda that has an expression form.
pub(crate) struct LambdaBlock {
    pub open: usize,
    pub close: usize,
    /// The first token of what becomes the expression (after a `return`).
    pub expr: usize,
}

/// The body of the lambda whose `->` is at `arrow`, when it is a block that could be an expression —
/// the rule [`expression_lambdas`] applies and style detection counts by.
pub(crate) fn convertible_lambda(toks: &[Tok], info: &[Info], arrow: usize) -> Option<LambdaBlock> {
    if info[arrow].role != Role::Arrow || is_switch_rule(toks, arrow) {
        return None;
    }
    let open = next_sig(toks, arrow)?;
    if !toks[open].is("{") || info[open].brace != Some(BraceKind::Lambda) {
        return None;
    }
    let close = info[open].matching;
    if close == NO_MATCH || close < open + 3 || !toks[close - 1].is(";") || !one_statement(toks, open + 1, close - 1) {
        return None;
    }
    let first = &toks[open + 1];
    let expr = if first.is_word() && first.text == "return" {
        // `return;` has nothing to be the expression.
        if open + 2 >= close - 1 {
            return None;
        }
        open + 2
    } else {
        let jump = first.is_word() && JUMPS.contains(&first.text.as_str());
        if jump || !lone_statement(toks, open + 1, close - 1) {
            return None;
        }
        open + 1
    };
    Some(LambdaBlock { open, close, expr })
}

/// Whether the `->` at `arrow` is a switch rule's (`case A ->`, `default ->`) rather than a lambda's:
/// walking back, a `case` / `default` comes before the statement starts — and before any `(` the arrow
/// would sit inside if it were a lambda passed as an argument.
pub(crate) fn is_switch_rule(toks: &[Tok], arrow: usize) -> bool {
    let mut depth = 0i32;
    for t in toks[..arrow].iter().rev() {
        if t.is_comment() {
            continue;
        }
        if t.is_word() && depth == 0 && matches!(t.text.as_str(), "case" | "default") {
            return true;
        }
        if is_literal(t) {
            continue;
        }
        match t.text.as_str() {
            ")" | "]" => depth += 1,
            "(" | "[" => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            ";" | "{" | "}" if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

/// Where the body of a control statement **without braces** goes: with its condition, or below it.
pub(crate) fn apply_body_placement(toks: &mut [Tok], info: &[Info], style: &FormatStyle) {
    if style.placement_single_statement == BodyPlacement::Preserve {
        return;
    }
    for i in 0..toks.len() {
        let Some(b) = body_of(toks, info, i) else { continue };
        if toks[b].is("{") || b == 0 || toks[b - 1].is_comment() {
            continue;
        }
        let Some(e) = statement_end(toks, b) else { continue };
        if !lone_statement(toks, b, e) {
            continue;
        }
        match style.placement_single_statement {
            BodyPlacement::NextLine => toks[b].nl_before = toks[b].nl_before.max(1),
            BodyPlacement::SameLine if toks[b].nl_before > 0 => {
                // Not onto a line that already holds something else after the header, and only
                // when the whole statement then fits.
                let header_end = b - 1;
                let start = line_start(toks, header_end);
                if fits(style, joined_width(toks, start, e)) {
                    toks[b].nl_before = 0;
                }
            }
            _ => {}
        }
    }
}

/// A method whose body is one statement: on the signature's line, or always below it.
pub(crate) fn apply_method_bodies(toks: &mut [Tok], info: &[Info], style: &FormatStyle) {
    if style.method_single_statement == MethodBody::Preserve {
        return;
    }
    for open in 0..toks.len() {
        if !toks[open].is("{") || info[open].brace != Some(BraceKind::Method) {
            continue;
        }
        let close = info[open].matching;
        if close == NO_MATCH || close < open + 2 || !one_statement(toks, open + 1, close - 1) {
            continue;
        }
        match style.method_single_statement {
            MethodBody::Expanded => {
                toks[open + 1].nl_before = toks[open + 1].nl_before.max(1);
                toks[close].nl_before = toks[close].nl_before.max(1);
            }
            MethodBody::Inline => {
                let already = toks[open + 1].nl_before == 0 && toks[close].nl_before == 0;
                if already {
                    continue;
                }
                let start = line_start(toks, open);
                if fits(style, joined_width(toks, start, close)) {
                    toks[open + 1].nl_before = 0;
                    toks[close].nl_before = 0;
                }
            }
            MethodBody::Preserve => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::classify::classify;
    use crate::format::lex::lex;
    use crate::format::style::BodyBraces;
    use crate::format::{format_source, FormatStyle};

    fn d() -> FormatStyle {
        FormatStyle::default()
    }

    fn fmt(src: &str, style: &FormatStyle) -> String {
        format_source(src, style)
    }

    fn removed(src: &str) -> String {
        let mut toks = lex(src);
        let info = classify(&toks);
        remove_braces(&mut toks, &info, &|_| true);
        toks.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn braces_come_off_a_lone_statement_and_stay_on_anything_else() {
        assert_eq!(removed("if (a) { x(); } else { y(); }"), "if ( a ) x ( ) ; else y ( ) ;");
        assert_eq!(removed("for (;;) { n++; }"), "for ( ; ; ) n ++ ;");
        assert_eq!(removed("if (a) { return; }"), "if ( a ) return ;");
        // Two statements, a comment, a declaration: all stay.
        assert_eq!(removed("if (a) { x(); y(); }"), "if ( a ) { x ( ) ; y ( ) ; }");
        assert_eq!(removed("if (a) { // why\n x(); }"), "if ( a ) { // why x ( ) ; }");
        assert_eq!(removed("if (a) { int y = 1; }"), "if ( a ) { int y = 1 ; }");
        // Control flow inside: removing the braces could capture a following else.
        assert_eq!(removed("if (a) { if (b) x(); } else y();"), "if ( a ) { if ( b ) x ( ) ; } else y ( ) ;");
    }

    #[test]
    fn the_older_force_braces_switch_still_means_add() {
        let style = FormatStyle { force_braces: true, ..d() };
        assert_eq!(style.single_statement_braces(), BodyBraces::Add);
        let style = FormatStyle { force_braces: true, braces_single_statement: BodyBraces::Remove, ..d() };
        assert_eq!(style.single_statement_braces(), BodyBraces::Remove, "the newer setting wins");
    }

    #[test]
    fn the_engine_removes_braces_and_the_result_is_indented() {
        let style = FormatStyle { braces_single_statement: BodyBraces::Remove, ..d() };
        let src = "class C {\n    void m() {\n        if (a) {\n            x();\n        } else {\n            y();\n        }\n    }\n}\n";
        assert_eq!(
            fmt(src, &style),
            "class C {\n    void m() {\n        if (a)\n            x();\n        else\n            y();\n    }\n}\n"
        );
    }

    #[test]
    fn a_braceless_body_goes_up_beside_its_condition_or_down_below_it() {
        let up = FormatStyle { placement_single_statement: BodyPlacement::SameLine, ..d() };
        let src = "class C {\n    void m() {\n        if (a)\n            return;\n    }\n}\n";
        assert_eq!(fmt(src, &up), "class C {\n    void m() {\n        if (a) return;\n    }\n}\n");
        let down = FormatStyle { placement_single_statement: BodyPlacement::NextLine, ..d() };
        let src = "class C {\n    void m() {\n        if (a) return;\n    }\n}\n";
        assert_eq!(fmt(src, &down), "class C {\n    void m() {\n        if (a)\n            return;\n    }\n}\n");
    }

    #[test]
    fn a_body_is_not_joined_when_it_would_not_fit() {
        let style = FormatStyle { placement_single_statement: BodyPlacement::SameLine, line_width: 30, ..d() };
        let src = "class C {\n    void m() {\n        if (veryLongCondition(a, b))\n            doSomethingLong(c, d);\n    }\n}\n";
        assert_eq!(fmt(src, &style), src);
    }

    #[test]
    fn a_one_statement_method_is_inlined_or_expanded() {
        let inline = FormatStyle { method_single_statement: MethodBody::Inline, ..d() };
        let src = "class C {\n    int size() {\n        return n;\n    }\n}\n";
        assert_eq!(fmt(src, &inline), "class C {\n    int size() { return n; }\n}\n");
        let expanded = FormatStyle { method_single_statement: MethodBody::Expanded, ..d() };
        let src = "class C {\n    int size() { return n; }\n}\n";
        assert_eq!(fmt(src, &expanded), "class C {\n    int size() {\n        return n;\n    }\n}\n");
    }

    #[test]
    fn a_method_with_two_statements_or_a_comment_is_left_alone() {
        let inline = FormatStyle { method_single_statement: MethodBody::Inline, ..d() };
        let src = "class C {\n    void m() {\n        a();\n        b();\n    }\n    void n() {\n        // why\n        a();\n    }\n}\n";
        assert_eq!(fmt(src, &inline), src);
    }

    fn lambdas(src: &str) -> String {
        let mut toks = lex(src);
        let info = classify(&toks);
        expression_lambdas(&mut toks, &info);
        toks.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_one_statement_lambda_becomes_an_expression() {
        assert_eq!(lambdas("f(x -> { return g(x); });"), "f ( x -> g ( x ) ) ;");
        assert_eq!(lambdas("f(x -> { log(x); });"), "f ( x -> log ( x ) ) ;");
        assert_eq!(lambdas("Runnable r = () -> { run(); };"), "Runnable r = ( ) -> run ( ) ;");
    }

    #[test]
    fn a_lambda_that_has_no_expression_form_keeps_its_braces() {
        for src in [
            "f(x -> { throw new E(); });",
            "f(x -> { return; });",
            "f(x -> { a(); b(); });",
            "f(x -> { // why\n a(); });",
            "f(x -> { int y = 1; });",
        ] {
            assert_eq!(lambdas(src), lambdas_untouched(src), "{src}");
        }
    }

    fn lambdas_untouched(src: &str) -> String {
        lex(src).iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn an_arrow_case_is_not_a_lambda() {
        let src = "switch (k) { case A -> { return x; } default -> { y(); } }";
        assert_eq!(lambdas(src), lambdas_untouched(src));
        // A lambda inside a case rule still is one.
        assert_eq!(
            lambdas("switch (k) { case A -> f(x -> { return g(x); }); }"),
            "switch ( k ) { case A -> f ( x -> g ( x ) ) ; }"
        );
    }

    #[test]
    fn the_engine_writes_an_expression_lambda_on_the_arrow_line() {
        let style = FormatStyle { lambda_single_statement: crate::format::style::LambdaBody::Expression, ..d() };
        let src = "class C {\n    void m() {\n        list.forEach(x -> {\n            log(x);\n        });\n    }\n}\n";
        assert_eq!(fmt(src, &style), "class C {\n    void m() {\n        list.forEach(x -> log(x));\n    }\n}\n");
    }

    #[test]
    fn loops_and_conditions_can_follow_different_brace_rules() {
        use crate::format::style::LoopBraces;
        let style = FormatStyle {
            braces_single_statement: BodyBraces::Remove,
            braces_single_statement_loops: LoopBraces::Add,
            ..d()
        };
        let src = "class C {\n    void m() {\n        if (a) {\n            x();\n        }\n        for (T t : ts)\n            y(t);\n    }\n}\n";
        assert_eq!(
            fmt(src, &style),
            "class C {\n    void m() {\n        if (a)\n            x();\n        for (T t : ts) {\n            y(t);\n        }\n    }\n}\n"
        );
    }

    #[test]
    fn the_default_style_changes_nothing_here() {
        let src = "class C {\n    int size() { return n; }\n    void m() {\n        if (a) { x(); }\n    }\n}\n";
        assert_eq!(fmt(src, &d()), src);
    }
}
