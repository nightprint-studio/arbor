//! The `check_file` aggregator — parse once, run every AST-level check, return the merged
//! diagnostics ordered by position.

use bennu_java::prelude::TypeResolver;
use bennu_proto::prelude::Diagnostic;

/// Cap on diagnostics returned for one file — a badly-broken buffer shouldn't paint the whole
/// gutter red (or flood the Problems panel). Ordered by position, so the cap keeps the earliest.
pub const MAX_DIAGNOSTICS: usize = 200;

/// Cap on one diagnostic's message.
///
/// Checks quote the code they are about — through [`crate::support::text::short`], which keeps
/// that to a phrase. This is the backstop for the ones that don't, present or future:
/// a message is a sentence, and the failure mode when it isn't is a tooltip the size
/// of the file, which reads as a crash rather than as a note about a line.
pub const MAX_MESSAGE_CHARS: usize = 400;

/// Order by position, cap the count, cap each message — the tail every entry point
/// here shares, so a new one cannot forget a third of it.
pub(crate) fn finish(mut out: Vec<Diagnostic>) -> Vec<Diagnostic> {
    out.sort_by_key(|d| d.start);
    out.truncate(MAX_DIAGNOSTICS);
    for d in &mut out {
        clamp_message(&mut d.message);
    }
    out
}

fn clamp_message(message: &mut String) {
    // Bytes ≥ chars, so this rules out every ordinary message without counting.
    if message.len() <= MAX_MESSAGE_CHARS {
        return;
    }
    if let Some((cut, _)) = message.char_indices().nth(MAX_MESSAGE_CHARS) {
        message.truncate(cut);
        message.push_str(" […]");
    }
}

/// Every node of the tree in the SAME order a check's `stack.pop()` DFS visits them (children pushed
/// then the node recorded), so a check can iterate this flat slice instead of re-walking the tree and
/// get byte-for-byte identical behaviour. Collecting once and sharing it across the resolver-backed
/// checks turns their ~dozen independent tree walks — the dominant per-file cost on a big file — into
/// one walk plus cheap slice passes.
pub fn collect_nodes(root: tree_sitter::Node) -> Vec<tree_sitter::Node> {
    let mut nodes = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let mut c = n.walk();
        for ch in n.named_children(&mut c) {
            stack.push(ch);
        }
        nodes.push(n);
    }
    nodes
}

/// Per-file context the source alone doesn't carry — the file's location + the project's language
/// level. All optional: a field left `None` skips the check that needs it (a scratch buffer with no
/// path / unknown JDK still gets every source-only check). A struct so new context-dependent checks
/// don't churn the `check_file` signature.
#[derive(Debug, Clone, Default)]
pub struct FileContext {
    /// The file's base name without `.java` (public-type / file-name check).
    pub file_stem: Option<String>,
    /// The package inferred from the file's location under its source root (package-mismatch check).
    /// Empty / default-package / non-source-root files leave this `None`.
    pub expected_package: Option<String>,
    /// The project's target major Java version (`8` for `1.8`) — drives the version-gated feature
    /// checks. `None` skips them.
    pub java_major: Option<u32>,
    /// The major version of the JDK whose classes the resolver reads (`None` when unknown). When the
    /// file's own level is HIGHER — a `src/main/java24` folder on a machine with JDK 21 — a `java.*`
    /// type the resolver lacks may simply be newer than the JDK it can read, so the import checks stop
    /// treating the JDK as authoritative for that file.
    pub jdk_major: Option<u32>,
    /// Whether the project's dependency classpath is **known-complete** — the Maven/library jars were
    /// resolved, so a library import that DOESN'T resolve is a genuine "cannot resolve", not a gap in
    /// our knowledge. When `false` (no `pom` / Maven not resolved / dependency indexing off) the
    /// resolver only knows the JDK + project, so a `javax.*` / `org.*` / any non-`java.*` import that
    /// fails to resolve is very likely a real library type we simply didn't index — flagging it would
    /// be a false positive. The unresolved-import check therefore adjudicates only `java.*` (always
    /// JDK-authoritative) unless this is `true`. `#[default]` = `false` (conservative: assume we can't
    /// see the whole classpath).
    pub classpath_complete: bool,
}

impl FileContext {
    /// The file is compiled at a higher level than the JDK the resolver reads: both known, and the file's
    /// the larger. See [`FileContext::jdk_major`].
    pub fn jdk_is_behind(&self) -> bool {
        matches!((self.java_major, self.jdk_major), (Some(file), Some(jdk)) if file > jdk)
    }
}

/// Validate one Java `source` with the no-resolver checks and return the merged diagnostics, ordered
/// by start offset and capped at [`MAX_DIAGNOSTICS`]. Never errors: an unparseable grammar handle or
/// a failed parse yields `[]`.
pub fn check_file(source: &str, ctx: &FileContext) -> Vec<Diagnostic> {
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let _parents = bennu_java::prelude::ParentTable::arm(root);
    check_file_in(root, &collect_nodes(root), source, ctx)
}

/// Run one pure-AST check and add what it found. With `BENNU_PROFILE` set, a check that took 5 ms or more says
/// so on stderr: which of these seventy checks a slow "pure-AST" phase is spent in.
fn timed(out: &mut Vec<Diagnostic>, label: &'static str, check: impl FnOnce() -> Vec<Diagnostic>) {
    let started = profiling_enabled().then(std::time::Instant::now);
    out.extend(check());
    if let Some(started) = started {
        let took = started.elapsed();
        if took >= std::time::Duration::from_millis(5) {
            eprintln!("bennu-profile pure {label}: {:.1} ms", took.as_secs_f64() * 1000.0);
        }
    }
}

/// The pure-AST checks over an ALREADY-parsed `root` + its pre-collected node list — so both tiers
/// share ONE parse AND ONE tree traversal. Every check that just visits nodes by kind iterates the
/// flat `nodes` slice instead of re-walking the tree (a dozen independent DFS walks were the dominant
/// per-file cost on a big legacy class). The few that need anonymous nodes / subtree pruning /
/// top-level-only scans (`syntax_errors`, the import checks) stay `root`-based.
pub fn check_file_in(
    root: tree_sitter::Node,
    nodes: &[tree_sitter::Node],
    source: &str,
    ctx: &FileContext,
) -> Vec<Diagnostic> {
    let mut out = crate::source::syntax::syntax_errors(root, source);
    timed(&mut out, "invalid_statements_nodes", || crate::source::statements::invalid_statements_nodes(nodes, source));
    timed(&mut out, "literal_errors_nodes", || crate::source::literals::literal_errors_nodes(nodes, source));
    timed(&mut out, "generic_override_clash_nodes", || crate::decls::generic_override::generic_override_clash_nodes(nodes, source));
    timed(&mut out, "grammar_gap_errors_at", || crate::source::grammar_gaps::grammar_gap_errors_at(nodes, source, ctx.java_major));
    timed(&mut out, "target_dupe_errors_nodes", || crate::annotation::target_dupes::target_dupe_errors_nodes(nodes, source));
    timed(&mut out, "enum_rule_errors_nodes", || crate::decls::enum_rules::enum_rule_errors_nodes(nodes, source));
    timed(&mut out, "legacy_nesting_errors_nodes", || crate::decls::legacy_nesting::legacy_nesting_errors_nodes(nodes, source, ctx.java_major));
    timed(&mut out, "missing_return_nodes", || crate::flow::returns::missing_return_nodes(nodes, source));
    timed(&mut out, "return_statement_errors_nodes", || crate::flow::returns::return_statement_errors_nodes(nodes, source));
    timed(&mut out, "lambda_body_errors_nodes", || crate::flow::returns::lambda_body_errors_nodes(nodes, source));
    timed(&mut out, "definite_assignment_errors_nodes", || crate::flow::definite::definite_assignment_errors_nodes(nodes, source));
    timed(&mut out, "switch_yield_errors_nodes", || crate::switching::switches::switch_yield_errors_nodes(nodes, source));
    timed(&mut out, "switch_selector_errors_at", || crate::switching::switches::switch_selector_errors_at(nodes, source, ctx.java_major));
    timed(&mut out, "constant_switch_exhaustiveness_nodes", || crate::switching::switches::constant_switch_exhaustiveness_nodes(nodes, source));
    timed(&mut out, "duplicate_signatures_nodes", || crate::decls::duplicates::duplicate_signatures_nodes(nodes, source));
    timed(&mut out, "lombok_constructor_clash_nodes", || crate::decls::lombok_ctor::lombok_constructor_clash_nodes(nodes, source));
    timed(&mut out, "lombok_all_args_constructor_nodes", || crate::decls::lombok_all_args::lombok_all_args_constructor_nodes(nodes, source));
    timed(&mut out, "lombok_misuse_nodes", || crate::decls::lombok_misuse::lombok_misuse_nodes(nodes, source));
    timed(&mut out, "redeclaration_errors_nodes",|| crate::decls::redeclaration::redeclaration_errors_nodes(nodes, source));
    timed(&mut out, "final_reassignment_errors_nodes", || crate::flow::finals::final_reassignment_errors_nodes(nodes, source));
    timed(&mut out, "unreachable_code_nodes", || crate::flow::reachable::unreachable_code_nodes(nodes, source));
    timed(&mut out, "declaration_errors_nodes", || crate::decls::declarations::declaration_errors_nodes(nodes, source));
    timed(&mut out, "annotation_errors_nodes", || crate::annotation::annotations::annotation_errors_nodes(nodes, source));
    timed(&mut out, "lambda_capture_errors_nodes", || crate::calls::lambdas::lambda_capture_errors_nodes(nodes, source));
    timed(&mut out, "ctor_check_errors_nodes", || crate::decls::ctor_checks::ctor_check_errors_nodes(nodes, source));
    timed(&mut out, "branch_errors_nodes", || crate::flow::branches::branch_errors_nodes(nodes, source));
    timed(&mut out, "self_ref_errors_nodes", || crate::decls::self_ref::self_ref_errors_nodes(nodes, source));
    timed(&mut out, "ctor_before_errors_nodes", || crate::decls::ctor_before::ctor_before_errors_nodes(nodes, source));
    timed(&mut out, "local_class_errors_nodes", || crate::decls::local_class::local_class_errors_nodes(nodes, source));
    timed(&mut out, "duplicate_annotation_values_nodes", || crate::annotation::annotations::duplicate_annotation_values_nodes(nodes, source));
    timed(&mut out, "expr_lint_warnings_nodes", || crate::flow::expr_lint::expr_lint_warnings_nodes(nodes, source));
    timed(&mut out, "switch_flow_warnings_nodes", || crate::switching::switch_flow::switch_flow_warnings_nodes(nodes, source));
    timed(&mut out, "generics_syntax_errors_nodes", || crate::source::generics_syntax::generics_syntax_errors_nodes(nodes, source, ctx.java_major));
    timed(&mut out, "erasure_clash_errors_nodes", || crate::decls::erasure_clash::erasure_clash_errors_nodes(nodes, source));
    timed(&mut out, "iface_dup_errors_nodes", || crate::decls::iface_dup::iface_dup_errors_nodes(nodes, source));
    timed(&mut out, "init_check_errors_nodes", || crate::decls::init_checks::init_check_errors_nodes(nodes, source));
    timed(&mut out, "func_iface_errors_nodes", || crate::annotation::func_iface::func_iface_errors_nodes(nodes, source));
    timed(&mut out, "switch_dup_errors_nodes", || crate::switching::switch_dup::switch_dup_errors_nodes(nodes, source));
    timed(&mut out, "ctor_recursion_errors_nodes", || crate::decls::ctor_recursion::ctor_recursion_errors_nodes(nodes, source));
    timed(&mut out, "method_body_errors_nodes", || crate::decls::method_body::method_body_errors_nodes(nodes, source));
    timed(&mut out, "record_ctor_errors_nodes", || crate::decls::record_ctor::record_ctor_errors_nodes(nodes, source));
    timed(&mut out, "sealed_errors_nodes", || crate::hierarchy::sealed::sealed_errors_nodes(nodes, source));
    timed(&mut out, "default_conflict_errors_nodes", || crate::hierarchy::default_conflict::default_conflict_errors_nodes(nodes, source));
    timed(&mut out, "literal_label_errors_nodes", || crate::switching::literal_labels::literal_label_errors_nodes(nodes, source));
    timed(&mut out, "local_record_errors_nodes", || crate::decls::local_record::local_record_errors_nodes(nodes, source));
    timed(&mut out, "anonymous_interface_errors_nodes", || crate::decls::anonymous_interface::anonymous_interface_errors_nodes(nodes, source));
    timed(&mut out, "qualified_super_errors_nodes", || crate::hierarchy::qualified_super::qualified_super_errors_nodes(nodes, source));
    timed(&mut out, "pattern_label_errors_nodes", || crate::switching::pattern_labels::pattern_label_errors_nodes(nodes, source));
    timed(&mut out, "pattern_scope_errors_nodes", || crate::calls::pattern_scope::pattern_scope_errors_nodes(nodes, source));
    timed(&mut out, "static_type_var_errors_nodes", || crate::typing::static_type_var::static_type_var_errors_nodes(nodes, source));
    timed(&mut out, "var_target_errors_nodes", || crate::source::var_target::var_target_errors_nodes(nodes, source));
    timed(&mut out, "var_position_errors_nodes", || crate::source::var_target::var_position_errors_nodes(nodes, source, ctx.java_major));
    timed(&mut out, "forward_ref_errors_nodes", || crate::decls::forward_ref::forward_ref_errors_nodes(nodes, source));
    timed(&mut out, "capture_errors_nodes", || crate::calls::capture::capture_errors_nodes(nodes, source));
    // Data flow — the checks that follow a value through a method rather than reading a
    // declaration. Pure AST like everything else here: the model is straight-line and forgets at
    // the first branch, which is what keeps it sound without a solver (see `crate::flow::dataflow`).
    timed(&mut out, "dataflow_errors_in", || crate::flow::dataflow::dataflow_errors_in(root, source));
    // The three that follow the code a step further, each only where the code in front of the reader proves it: a loop
    // nothing ends, a branch nothing reaches, a local the code itself says may be null.
    // Each over the shared `nodes`: no walk of their own, and what a method's locals are is asked once per method.
    timed(&mut out, "infinite_loop_errors_in", || crate::flow::infinite_loop::infinite_loop_errors_in(nodes, source));
    timed(&mut out, "dead_branch_errors_in", || crate::flow::dead_branch::dead_branch_errors_in(nodes, source));
    timed(&mut out, "possible_null_errors_in", || crate::flow::possible_null::possible_null_errors_in(nodes, source));
    // Hygiene: code that compiles and runs and is wrong anyway (see `crate::hygiene`). Pure syntax, the shared nodes.
    timed(&mut out, "equals_hashcode", || crate::hygiene::equals_hashcode::equals_hashcode_warnings_in(nodes, source));
    timed(&mut out, "unclosed_resource", || crate::hygiene::unclosed_resource::unclosed_resource_warnings_in(nodes, source));
    timed(&mut out, "swallowed_exception", || crate::hygiene::swallowed_exception::swallowed_exception_warnings_in(nodes, source));
    timed(&mut out, "concurrent_modification", || crate::hygiene::concurrent_modification::concurrent_modification_warnings_in(nodes, source));
    timed(&mut out, "format_args", || crate::hygiene::format_args::format_args_warnings_in(nodes, source));
    timed(&mut out, "sync_lock", || crate::hygiene::sync_lock::sync_lock_warnings_in(nodes, source));
    timed(&mut out, "unused_imports", || crate::source::imports::unused_imports(root, source));
    timed(&mut out, "duplicate_imports", || crate::source::imports::duplicate_imports(root, source));
    timed(&mut out, "redundant_imports", || crate::source::imports::redundant_imports(root, source));
    timed(&mut out, "import_clash_errors", || crate::source::import_clash::import_clash_errors(root, source));
    if let Some(stem) = &ctx.file_stem {
        out.extend(crate::source::naming::class_name_matches_file(root, source, stem));
        out.extend(crate::source::special_files::special_file_errors(root, source, stem));
    }
    if let Some(expected) = &ctx.expected_package {
        out.extend(crate::source::packaging::package_mismatch(root, source, expected));
    }
    if let Some(major) = ctx.java_major {
        out.extend(crate::source::version::version_errors_nodes(root, nodes, source, major));
    }
    finish(out)
}

/// Like [`check_file`], plus the **resolver-backed** checks (currently: unknown members on an
/// inferred receiver). The pure-AST checks always run; the resolver checks run only when
/// `jdk_available` (otherwise every type resolves to "unknown" and they'd stay silent anyway).
pub fn check_file_resolved(
    source: &str,
    ctx: &FileContext,
    resolver: &dyn TypeResolver,
    jdk_available: bool,
) -> Vec<Diagnostic> {
    // Opt-in per-check timing (env `BENNU_PROFILE`): logs the breakdown for any file over a threshold,
    // so the slowest files reveal WHERE the time goes on real project types — zero cost when unset.
    let prof = profiling_enabled();
    let t_total = prof.then(std::time::Instant::now);
    let mut times: Vec<(&'static str, std::time::Duration)> = Vec::new();

    // ONE parse for BOTH tiers. The pure-AST checks and the resolver-backed checks run over the same
    // tree; a second parse (and a third from `extract_symbols`) per file was pure waste — costly on a
    // 2.8k-line class validated across a whole project.
    let t_parse = prof.then(std::time::Instant::now);
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return check_file(source, ctx);
    };
    let root = tree.root_node();
    // Every check below climbs ancestors; with the table each climb step is a lookup instead of a descent
    // from the root (see `bennu_java::parents`). Declared after the tree, so it is dropped before it.
    let _parents = bennu_java::prelude::ParentTable::arm(root);
    let _types = crate::support::resolve::TypeMemo::begin();
    if let Some(t) = t_parse {
        times.push(("parse", t.elapsed()));
    }

    // Collect every node ONCE (one DFS) and share the slice across BOTH tiers: the pure-AST checks
    // iterate it (no per-check re-walk) and the resolver-backed checks iterate it too. One traversal
    // feeds every check that visits nodes by kind.
    let t_collect = prof.then(std::time::Instant::now);
    let nodes = collect_nodes(root);
    if let Some(t) = t_collect {
        times.push(("collect_nodes", t.elapsed()));
    }
    let t_pure = prof.then(std::time::Instant::now);
    let mut out = check_file_in(root, &nodes, source, ctx);
    if let Some(t) = t_pure {
        times.push(("pure-AST", t.elapsed()));
    }
    // What a parse error costs. Everything below reads the tree as if it meant something, and a
    // broken parse does not: on one real file — a fuzzer test whose payload is a 16 KB string
    // literal — recovery ended the literal early, so its CONTENTS were read as code and the checks
    // reported 199 undefined symbols with names like `t` and `Ë`. Reporting on a tree we do not
    // believe is the one way to produce a page of errors about code that compiles.
    //
    // What was wrong was giving up the FILE for it. A file is edited one member at a time, and for
    // most of the time it spends being edited exactly one member does not parse — which is when
    // the checks are worth the most, and when they all went quiet. So the error is charged to the
    // member it landed in, that member is left unread, and the rest of the file is checked
    // normally. An error no member contains is the shape of the file not being understood, and
    // there `Quarantine::WholeFile` keeps the old behaviour. See `crate::engine::quarantine`.
    let quarantine = crate::engine::quarantine::quarantine(root, source);
    if quarantine == crate::engine::quarantine::Quarantine::WholeFile {
        if let Some(t) = t_total {
            log_profile(ctx, t.elapsed(), &times);
        }
        return out;
    }
    // The nodes the checks may read. Filtering here rather than only filtering the diagnostics
    // afterwards is what stops the cascade: the 199 names above were read out of a region that
    // never has to be visited.
    let nodes: Vec<tree_sitter::Node> = match &quarantine {
        crate::engine::quarantine::Quarantine::Clean => nodes,
        _ => nodes.into_iter().filter(|n| !quarantine.hides_node(n)).collect(),
    };
    // Declarations nothing reads. Private members and locals only — the scope this file can see all
    // of; the wider question needs the reference index and belongs with safe delete.
    //
    // Only on a tree that parsed WHOLE, and unlike everything else below that is not fussiness:
    // "no identifier in this tree names it" is a claim about the whole tree, and the one region
    // this file admits it cannot read is exactly where the missing reference would be.
    if quarantine == crate::engine::quarantine::Quarantine::Clean {
        out.extend(crate::decls::unused_member::unused_member_errors(root, source));
    }
    if jdk_available {
        // ONE symbol extraction + ONE shared inference cache for every resolver-backed check. The
        // cache memoizes each site's inferred type (so the unknown-member / arity / argument / cast
        // checks that infer the SAME site pay once), each scope's locals, each type-text resolution,
        // and each `(type, method)` member lookup — turning quadratic per-file validation roughly linear.
        let t_sym = prof.then(std::time::Instant::now);
        let symbols = bennu_java::prelude::extract_symbols_from_root(&root, source);
        if let Some(t) = t_sym {
            times.push(("extract_symbols", t.elapsed()));
        }
        let cache = bennu_java::prelude::InferCache::new();
        // The resolver-backed checks live in `crate::engine::resolved`, shared with the incremental
        // pass: one list, so a check cannot be registered in one driver and forgotten in the other.
        let subject = crate::engine::resolved::Subject { root, source, symbols: &symbols, resolver, ctx };
        let mut run = crate::engine::resolved::Run::new(std::mem::take(&mut out), std::mem::take(&mut times), prof);
        crate::engine::resolved::whole_file(&mut run, &subject, &nodes, &cache);
        crate::engine::resolved::per_body(&mut run, &subject, &nodes, &cache);
        out = run.out;
        times = run.times;
    }
    if let Some(t) = t_total {
        log_profile(ctx, t.elapsed(), &times);
    }
    // The backstop. A check handed `root` walks the tree itself rather than the filtered slice, so
    // the node filter above cannot be the only thing standing between a broken member and a page
    // of diagnostics about it.
    //
    // The syntax errors themselves are exempt, and they are the whole reason this is a filter and
    // not a second pass: they live INSIDE the quarantined member by construction — the member is
    // quarantined because they are there — and dropping them would answer a file that does not
    // parse with silence.
    let syntax = [
        crate::engine::check_id::CheckId::SyntaxError.code(),
        crate::engine::check_id::CheckId::MissingToken.code(),
    ];
    out.retain(|d| syntax.contains(&d.code.as_str()) || !quarantine.hides(d.start, d.end));
    finish(out)
}

/// Whether opt-in per-check profiling is enabled (env `BENNU_PROFILE` set). Read once.
fn profiling_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("BENNU_PROFILE").is_some())
}

/// Log the per-check timing breakdown for a file whose validation crossed the reporting threshold, so
/// a project run surfaces its slow files with WHICH check dominated (real resolver, real types).
fn log_profile(ctx: &FileContext, total: std::time::Duration, times: &[(&str, std::time::Duration)]) {
    const REPORT_OVER_MS: u128 = 60;
    if total.as_millis() < REPORT_OVER_MS {
        return;
    }
    let file = ctx.file_stem.as_deref().unwrap_or("?");
    let mut line = format!("bennu-profile {file}: {}ms total", total.as_millis());
    let mut sorted: Vec<&(&str, std::time::Duration)> = times.iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    for (name, dur) in sorted {
        line.push_str(&format!("  {name}={:.1}", dur.as_secs_f64() * 1000.0));
    }
    eprintln!("{line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(stem: Option<&str>) -> FileContext {
        FileContext { file_stem: stem.map(str::to_string), ..Default::default() }
    }

    #[test]
    fn clean_file_yields_nothing() {
        let src = "package com.acme;\nimport java.util.List;\npublic class Foo {\n  List<String> xs;\n}\n";
        assert!(check_file(src, &ctx(Some("Foo"))).is_empty());
    }

    #[test]
    fn combines_syntax_and_unused_import_ordered() {
        // An unused import (line 2) + a broken statement (later) → both, ordered by position.
        let src = "package a;\nimport java.util.List;\nclass Foo { void run() { int x = ; } }\n";
        let diags = check_file(src, &FileContext::default());
        assert!(diags.len() >= 2, "expected the unused import + a syntax error ({:?})", diags);
        assert!(diags.windows(2).all(|w| w[0].start <= w[1].start));
        assert!(diags.iter().any(|d| d.severity == "warning" && d.message.contains("List")));
        assert!(diags.iter().any(|d| d.severity == "error"));
    }

    #[test]
    fn public_class_file_name_mismatch_is_flagged() {
        let diags = check_file("public class Foo {}\n", &ctx(Some("Bar")));
        assert!(diags.iter().any(|d| d.message.contains("Foo.java")), "{diags:?}");
    }

    #[test]
    fn package_mismatch_flows_through_context() {
        let src = "package com.acme.web;\npublic class Foo {}\n";
        let c = FileContext {
            file_stem: Some("Foo".to_string()),
            expected_package: Some("com.acme.model".to_string()),
            ..Default::default()
        };
        assert!(check_file(src, &c).iter().any(|d| d.message.contains("does not match")));
    }

    #[test]
    fn version_check_flows_through_context() {
        let src = "public record R(int x) {}\n";
        let c = FileContext { java_major: Some(8), ..Default::default() };
        assert!(check_file(src, &c).iter().any(|d| d.message.contains("Records")));
        // Same file on Java 17 → no version error.
        let c17 = FileContext { java_major: Some(17), ..Default::default() };
        assert!(check_file(src, &c17).iter().all(|d| !d.message.contains("Records")));
    }

    #[test]
    fn empty_source_is_safe() {
        assert!(check_file("", &FileContext::default()).is_empty());
    }

    #[test]
    fn diagnostic_spans_are_true_utf8_byte_offsets_past_multibyte_chars() {
        // REGRESSION GUARD for "diagnostics on the wrong line / portion". A comment with accented
        // (multi-byte UTF-8) text precedes an unused import: `caffè` is 6 chars but 7 bytes (`è` = 2
        // bytes), so a check that mistakenly emitted CHAR or UTF-16 offsets would land the span one
        // position early. The span MUST be a true UTF-8 byte range, so slicing the source bytes by
        // [start,end) yields exactly the flagged `import …;` — the FE then maps those bytes onto the
        // editor's UTF-16 positions (`makeByteToU16`) and the squiggle lands precisely.
        let src = "// caffè macchiato\nimport java.util.List;\nclass Foo {}\n";
        let diags = check_file(src, &FileContext::default());
        let unused = diags
            .iter()
            .find(|d| d.severity == "warning" && d.message.contains("List"))
            .expect("the unused import must be flagged");
        let slice = &src.as_bytes()[unused.start..unused.end];
        assert_eq!(
            std::str::from_utf8(slice).unwrap(),
            "import java.util.List;",
            "the span must be a true byte range covering exactly the import (not shifted by the multi-byte è)",
        );
    }

    #[test]
    fn misplaced_super_call_is_reported() {
        // A `super()` that isn't the first statement is legal from Java 25 (JEP 513) and the grammar
        // parses it at every level, so it is the version pass that flags it below 25.
        let src = "class X { X() { int a = 1; super(); } }";
        let at = |major| FileContext { java_major: Some(major), ..FileContext::default() };
        assert!(
            check_file(src, &at(21)).iter().any(|d| d.severity == "error"),
            "misplaced super() must surface as an error below Java 25",
        );
        assert!(
            !check_file(src, &at(25)).iter().any(|d| d.severity == "error"),
            "flexible constructor bodies are legal on Java 25",
        );
    }

    #[test]
    fn unreachable_and_redeclaration_flow_through() {
        let dead = check_file("class C { int m() { return 1; int x = 2; } }", &FileContext::default());
        assert!(dead.iter().any(|d| d.message.contains("Unreachable")), "{dead:?}");
        let dup = check_file("class C { int a; int a; }", &FileContext::default());
        assert!(dup.iter().any(|d| d.message.contains("Duplicate field")), "{dup:?}");
    }
}
