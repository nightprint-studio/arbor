//! A loop that never ends, said only when nothing in it could end it:
//!
//! - its condition reads only locals (no call, no field, no element), and the loop never assigns any of them — once it is
//!   true it stays true: `while (i < n) { total += prices[i]; }`;
//! - `while (true)` / `for (;;)` with nothing that leaves it and nothing that waits — no call at all, a busy spin.
//!
//! A loop that can `break` out (to itself or further), `return`, `throw` or exit is never flagged; nor one whose
//! condition reads a field (another thread may set it — that is how a stop flag works), nor `while (true)` around
//! calls (a server's accept loop, a worker taking from a queue: the call is what ends or waits).

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use super::locals::{assigns, can_leave, descendants, enclosing_method, pure_reads, unwrap_parens, LocalsMemo};
use crate::engine::check_id::CheckId;

pub fn infinite_loop_errors_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let memo = LocalsMemo::default();
    for n in nodes.iter().copied() {
        if !matches!(n.kind(), "while_statement" | "for_statement" | "do_statement") {
            continue;
        }
        let (Some(body), Some(method)) = (n.child_by_field_name("body"), enclosing_method(n)) else { continue };
        if can_leave(n, body, bytes) {
            continue;
        }
        let condition = n.child_by_field_name("condition").map(unwrap_parens);
        let always = condition.is_none_or(|c| c.kind() == "true");
        if always {
            // only a spin with no call in it: a call can end the loop (an exception) or wait (I/O, a queue, a sleep)
            if !descendants(body).iter().any(|d| matches!(d.kind(), "method_invocation" | "object_creation_expression" | "explicit_constructor_invocation")) {
                let (start, end) = head(n);
                out.push(CheckId::InfiniteLoop.span(start, end, "this loop never ends: nothing in it leaves it, and nothing in it waits"));
            }
            continue;
        }
        let Some(cond) = condition else { continue };
        let Some(reads) = pure_reads(cond, bytes) else { continue };
        if reads.is_empty() {
            continue;
        }
        let locals = memo.of(method, bytes);
        if !reads.iter().all(|r| locals.contains(r)) {
            continue;
        }
        let update = n.child_by_field_name("update");
        let changed = reads.iter().any(|r| assigns(body, r, bytes) || update.is_some_and(|u| assigns(u, r, bytes)) || assigns(cond, r, bytes));
        if changed {
            continue;
        }
        let names = dedup(&reads).join("`, `");
        let text = cond.utf8_text(bytes).unwrap_or("");
        let (start, end) = head(n);
        let verb = if names.contains(',') { "change" } else { "changes" };
        out.push(CheckId::InfiniteLoop.span(start, end, format!("`{names}` never {verb} inside the loop: once `{text}` is true it stays true, and the loop never ends")));
    }
    out.sort_by_key(|d| d.start);
    out
}

/// The loop's head — `while (…)`, `for (…;…;…)`, the `while (…)` of a `do` — rather than its whole body.
fn head(n: Node) -> (usize, usize) {
    match (n.kind(), n.child_by_field_name("body"), n.child_by_field_name("condition")) {
        ("do_statement", _, Some(c)) => (c.start_byte(), c.end_byte()),
        (_, Some(body), _) => (n.start_byte(), body.start_byte()),
        _ => (n.start_byte(), n.end_byte()),
    }
}

fn dedup(names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        if !out.contains(n) {
            out.push(n.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diags(body: &str) -> Vec<String> {
        let src = format!("class C {{\n    boolean running;\n    void m(int n, int[] prices) {{\n{body}\n    }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).expect("parse");
        infinite_loop_errors_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| format!("{}: {}", d.code, d.message)).collect()
    }

    #[test]
    fn a_condition_on_locals_the_loop_never_changes() {
        let d = diags("        int i = 0; int total = 0;\n        while (i < n) {\n            total += prices[i];\n        }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].starts_with("infinite-loop: `i`, `n` never change inside"), "{d:?}");
    }

    #[test]
    fn a_loop_that_changes_its_condition_is_fine() {
        assert!(diags("        int i = 0;\n        while (i < n) { i++; }").is_empty());
        assert!(diags("        for (int i = 0; i < n; i++) { }").is_empty());
        assert!(diags("        boolean done = false;\n        while (!done) { done = prices.length > 0; }").is_empty());
    }

    #[test]
    fn a_loop_that_can_leave_is_fine() {
        assert!(diags("        int i = 0;\n        while (i < n) { if (prices[i] > 0) break; }").is_empty());
        assert!(diags("        int i = 0;\n        while (i < n) { return; }").is_empty());
        assert!(diags("        int i = 0;\n        outer: for (;;) { while (i < n) { break outer; } }").is_empty());
    }

    #[test]
    fn an_inner_break_does_not_leave_the_outer_loop() {
        let d = diags("        int i = 0;\n        while (i < n) {\n            for (int k = 0; k < 3; k++) { break; }\n        }");
        assert_eq!(d.len(), 1, "{d:?}");
    }

    #[test]
    fn a_field_or_a_call_in_the_condition_is_never_judged() {
        assert!(diags("        while (running) { }").is_empty(), "another thread may clear it");
        assert!(diags("        java.util.List<String> l = null;\n        while (!l.isEmpty()) { }").is_empty());
    }

    #[test]
    fn while_true_only_when_it_spins() {
        let d = diags("        int x = 0;\n        while (true) {\n            x = x + 1;\n        }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(diags("        while (true) { accept(); }").is_empty(), "a call waits or throws");
    }

    // ── edge cases ─────────────────────────────────────────────────────────────

    #[test]
    fn a_do_while_on_an_unchanged_local() {
        let d = diags("        int i = 0; int t = 0;\n        do {\n            t += 1;\n        } while (i < n);");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(diags("        int i = 0;\n        do { i += 2; } while (i < n);").is_empty(), "a compound assignment changes it");
        assert!(diags("        int i = 0;\n        do { i = i; } while (i < n);").is_empty(), "any assignment is a change as far as this goes");
    }

    #[test]
    fn a_parameter_counts_as_a_local() {
        assert_eq!(diags("        int t = 0;\n        while (n > 0) { t++; }").len(), 1);
        assert!(diags("        while (n > 0) { n--; }").is_empty());
    }

    #[test]
    fn a_change_in_the_condition_itself_counts() {
        assert!(diags("        int i = 0;\n        while (i++ < n) { }").is_empty());
        assert!(diags("        int i = 0;\n        while ((i = i + 1) < n) { }").is_empty(), "an assignment is not a pure read either");
    }

    #[test]
    fn what_does_not_leave_the_loop() {
        // a `continue` goes round again; a `break` in a `switch` leaves the switch; a `return` in a lambda leaves the lambda
        assert_eq!(diags("        int i = 0;\n        outer: while (i < n) { continue outer; }").len(), 1);
        assert_eq!(diags("        int i = 0; int x = 1;\n        while (i < n) {\n            switch (x) { case 1: break; default: x = 2; }\n        }").len(), 1);
        assert_eq!(diags("        int i = 0;\n        while (i < n) {\n            Runnable r = () -> { return; };\n        }").len(), 1);
    }

    #[test]
    fn what_does_leave_the_loop() {
        assert!(diags("        int i = 0;\n        while (i < n) { throw new IllegalStateException(); }").is_empty());
        assert!(diags("        int i = 0;\n        while (i < n) { System.exit(1); }").is_empty());
        assert!(diags("        int i = 0;\n        lbl: { while (i < n) { break lbl; } }").is_empty(), "a break to a label around it");
    }

    #[test]
    fn conditions_that_are_never_judged() {
        assert!(diags("        int i = 0;\n        while (prices[i] > 0) { }").is_empty(), "an element may change");
        assert!(diags("        while (false) { }").is_empty(), "never runs: not an infinite loop");
        assert!(diags("        for (int k : prices) { }").is_empty(), "a for-each ends with its collection");
    }

    #[test]
    fn spinning_without_a_call() {
        assert_eq!(diags("        int x = 0;\n        for (;;) { x++; }").len(), 1);
        assert!(diags("        for (;;) { Thread.yield(); }").is_empty());
        assert!(diags("        while (true) { new Object(); }").is_empty(), "a constructor is a call too");
    }

    #[test]
    fn loops_in_nested_classes_are_judged_in_their_own_method() {
        let d = diags("        Runnable r = new Runnable() {\n            public void run() {\n                int i = 0;\n                while (i < 3) { }\n            }\n        };");
        assert_eq!(d.len(), 1, "{d:?}");
    }
}
