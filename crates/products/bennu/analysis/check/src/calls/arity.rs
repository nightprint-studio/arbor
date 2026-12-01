//! Argument-count diagnostics — a `recv.method(a, b, c)` or `new Foo(a, b)` whose argument count
//! matches **no** overload of that method/constructor. Purely about arity (not argument *types* —
//! that's a separate, harder check), which makes it safe: boxing, generics and widening never change
//! how many arguments a call has.
//!
//! Two shapes are read: `recv.method(…)`, whose receiver gives the type to ask — a value, or the type
//! of a static call (`Util.convert(…)`, see [`crate::support::resolve::call_receiver_binary`]) — and a **bare**
//! `method(…)`, whose receiver is the implicit `this` — see [`crate::support::bare_call`] for the guards that
//! make naming `this` safe. The bare one is the shape a class calling its own methods is made of,
//! and it went unjudged for as long as the check only looked for a receiver. A bare call inside a
//! lambda is judged too: a lambda adds no methods.
//!
//! Conservative to the bone (docs: never a false "cannot resolve"):
//!   * only checked when the receiver type is inferred AND its whole hierarchy is resolvable — an
//!     un-indexed supertype could hide the matching overload, so we bail;
//!   * only when at least one overload of that name exists (a *missing* method is
//!     [`crate::calls::members`]'s job, not ours — no double report);
//!   * a trailing array parameter is treated as possibly-varargs (we can't see `ACC_VARARGS` through
//!     the seam), so a varargs call is never mis-flagged.

use bennu_java::prelude::{extract_symbols, FileSymbols, InferCache, TypeResolver};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::support::constructors::{constructor_call, qualified_constructor_call};
use crate::support::nodes::simple_name;

/// One overload's arity shape: its parameter count and whether the last parameter is an array
/// (hence *maybe* varargs).
#[derive(Clone, Copy)]
struct Sig {
    params: usize,
    last_is_array: bool,
}

impl Sig {
    /// Whether a call with `argc` arguments could bind to this overload — the shared count rule
    /// (`bennu_java`'s `arity_admits`), the same one overload applicability starts from. A varargs
    /// flag on an empty parameter list cannot happen, and is not allowed to widen anything if it does.
    fn accepts(&self, argc: usize) -> bool {
        bennu_java::prelude::arity_admits(self.params, self.last_is_array && self.params >= 1, argc)
    }
}

/// Parse `source` and flag calls / constructions whose argument count fits no overload.
pub fn arity_errors(source: &str, resolver: &dyn TypeResolver) -> Vec<Diagnostic> {
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return Vec::new();
    };
    let symbols = extract_symbols(source);
    let root = tree.root_node();
    let nodes = crate::engine::check::collect_nodes(root);
    arity_errors_in(root, &nodes, source, &symbols, resolver, &InferCache::new())
}

/// Tree-driven core: iterates the shared `nodes` + reuses `root` + `symbols` + inference `cache`.
pub fn arity_errors_in(
    root: Node,
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    // Built once per file, not per call: it walks the static-import owners' hierarchies and gathers
    // every signature the file declares. `None` means some whole-file guard failed → no bare call in
    // this file is judgeable, and the receiver-ful ones carry on unaffected.
    let bare = crate::support::bare_call::bare_call_scope(root, source, symbols, resolver);
    for &n in nodes {
        match n.kind() {
            "method_invocation" => {
                check_call(n, &root, source, bytes, symbols, resolver, cache, &mut out);
                if let Some(bare) = &bare {
                    check_bare_call(n, bare, bytes, symbols, resolver, cache, &mut out);
                }
            }
            "object_creation_expression" | "explicit_constructor_invocation" => {
                check_constructor(n, &root, source, symbols, resolver, cache, &mut out)
            }
            "enum_constant" => check_enum_constant(n, symbols, &mut out),
            _ => {}
        }
    }
    out
}

/// A bare `method(a, b)` — the receiver is `this`, so the overload set is the top type's, plus every
/// signature the file itself declares (which the index may not have seen yet).
#[allow(clippy::too_many_arguments)]
fn check_bare_call(
    n: Node,
    bare: &crate::support::bare_call::BareCalls,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
    out: &mut Vec<Diagnostic>,
) {
    use crate::support::bare_call::MemberOwner;
    let Some(name) = n.child_by_field_name("name") else { return };
    let Some(args) = n.child_by_field_name("arguments") else { return };
    let Ok(method) = name.utf8_text(bytes) else { return };

    // Across lambdas: a lambda declares no methods and does not rebind `this`, so the overload set
    // is the same inside one as outside — and counting arguments never needs their types. A nested
    // or anonymous class between the call and the top type is looked through too, for the name it
    // declares or inherits: `helper(1)` inside an inner class that has only `helper()` calls THAT one.
    let sigs: Vec<Sig> = match bare.member_owner(n, bytes, symbols, resolver) {
        Some(MemberOwner::Nested(owner)) => {
            let res = cache.resolve_methods(resolver, &owner, method);
            if !res.complete || res.candidates.is_empty() {
                return;
            }
            // A type of this file whose index entry lags the buffer is not one to count against.
            if bare.declares(&owner, symbols)
                && !crate::support::bare_call::index_covers_file_sigs(&owner, method, &res.candidates, symbols, resolver)
            {
                return;
            }
            res.candidates.iter().map(sig_of).collect()
        }
        Some(MemberOwner::Top) => {
            // A method-generating annotation may add one at any arity.
            if bare.generates_methods() {
                return;
            }
            let res = cache.resolve_methods(resolver, &bare.top_binary, method);
            if !res.complete {
                return;
            }
            let mut sigs: Vec<Sig> = res.candidates.iter().map(sig_of).collect();
            // The buffer's own declarations, ahead of the index. A `T...` parameter reaches us as
            // written, so varargs is read off the text rather than from a resolved array binary name.
            for fs in bare.file_sigs(method) {
                sigs.push(Sig { params: fs.param_texts.len(), last_is_array: fs.varargs });
            }
            // Nothing of the name in the class: a static import supplies it (JLS §15.12.1).
            if sigs.is_empty() {
                match bare.static_import_methods(method, resolver) {
                    Some(imported) => sigs = imported.iter().map(sig_of).collect(),
                    None => return, // no such method at all → `unresolved_call`'s finding
                }
            }
            sigs
        }
        None => return,
    };
    let argc = arg_count(args);
    if !sigs.iter().any(|s| s.accepts(argc)) {
        out.push(crate::engine::check_id::CheckId::WrongArgumentCount.span(
            name.start_byte(),
            args.end_byte(),
            format!("No overload of `{method}` takes {argc} argument{}", plural(argc)),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn check_call(
    n: Node,
    root: &Node,
    source: &str,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
    out: &mut Vec<Diagnostic>,
) {
    // Only `receiver.method(...)` — a bare `foo()` is `check_bare_call`'s, behind its own guards.
    if n.child_by_field_name("object").is_none() {
        return;
    }
    let Some(name) = n.child_by_field_name("name") else { return };
    let Some(args) = n.child_by_field_name("arguments") else { return };
    if name.has_error() || args.has_error() {
        return;
    }
    let Ok(method) = name.utf8_text(bytes) else { return };
    // A value's type, or the type a static call names (`Util.convert(…)`).
    let Some(receiver) =
        crate::support::resolve::call_receiver_binary(n, root, source, symbols, resolver, cache)
    else {
        return;
    };
    // Shared memoized hierarchy walk (see `InferCache::resolve_methods`) — `complete` is the
    // hierarchy-fully-known gate, the candidates are the overload set (no separate walk per call).
    let res = cache.resolve_methods(resolver, &receiver, method);
    if !res.complete {
        return;
    }
    if res.candidates.is_empty() {
        return; // unknown method → members.rs handles it
    }
    let sigs: Vec<Sig> = res.candidates.iter().map(sig_of).collect();
    let argc = arg_count(args);
    if !sigs.iter().any(|s| s.accepts(argc)) {
        let mut takes: Vec<usize> = sigs.iter().map(|s| s.params).collect();
        takes.sort_unstable();
        takes.dedup();
        let list = takes.iter().map(usize::to_string).collect::<Vec<_>>().join(" or ");
        out.push(crate::engine::check_id::CheckId::WrongArgumentCount.span(
            name.start_byte(),
            args.end_byte(),
            format!(
                "No overload of `{method}` in `{}` takes {argc} argument{} — it takes {list}",
                simple_name(&receiver),
                plural(argc)
            ),
        ));
    }
}

/// `new Foo(…)` — an anonymous body included, whose arguments go to `Foo`'s constructor —, `super(…)`
/// or `this(…)`: see [`constructor_call`] for which constructors those are.
fn check_constructor(
    n: Node,
    root: &Node,
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
    out: &mut Vec<Diagnostic>,
) {
    let call = match crate::support::nodes::is_qualified_creation(n) {
        true => qualified_constructor_call(n, root, source, symbols, resolver, cache),
        false => constructor_call(n, source.as_bytes(), symbols, resolver),
    };
    let Some(call) = call else { return };
    if call.args.has_error() {
        return;
    }
    let argc = arg_count(call.args);
    if !call.candidates.iter().map(sig_of).any(|s| s.accepts(argc)) {
        // What the class does take, so a reader can tell "I passed one too few" from "the class is not
        // what I think it is" — and from a wrong *type*, which is a different message and a different check.
        let mut takes: Vec<usize> = call.candidates.iter().map(|m| m.params.len()).collect();
        takes.sort_unstable();
        takes.dedup();
        let list = takes.iter().map(usize::to_string).collect::<Vec<_>>().join(" or ");
        out.push(crate::engine::check_id::CheckId::WrongArgumentCount.span(
            call.head.start_byte(),
            call.args.end_byte(),
            format!(
                "No constructor of `{}` takes {argc} argument{} — it takes {list}",
                simple_name(&call.binary),
                plural(argc)
            ),
        ));
    }
}

/// `DOMAIN("X-DOMAIN")` in an enum whose constructors take two arguments: an enum constant calls one of its enum's
/// constructors, with no `new` to show it. Judged from this file's own declaration — the constants only ever sit in
/// the enum's source — so a compiled class file's synthetic `(String name, int ordinal)` never enters the count. An
/// enum with no constructor written is the declarations check's: it knows which annotations (Lombok) write one.
fn check_enum_constant(n: Node, symbols: &FileSymbols, out: &mut Vec<Diagnostic>) {
    let Some(name) = n.child_by_field_name("name") else { return };
    let args = n.child_by_field_name("arguments");
    if args.is_some_and(|a| a.has_error()) {
        return;
    }
    let Some(decl) = n.parent().and_then(|body| body.parent()).filter(|e| e.kind() == "enum_declaration") else { return };
    let Some(owner) = bennu_java::prelude::type_decl_at(&decl, symbols) else { return };
    let ctors: Vec<Sig> = owner
        .methods
        .iter()
        .filter(|m| m.name == "<init>")
        .map(|m| Sig { params: m.params.len(), last_is_array: m.params.last().is_some_and(|p| p.type_text.trim_end().ends_with("[]")) })
        .collect();
    // none written: `decls::declarations` already reports arguments passed to the implicit one (Lombok-aware)
    if ctors.is_empty() {
        return;
    }
    let argc = args.map_or(0, arg_count);
    if ctors.iter().any(|s| s.accepts(argc)) {
        return;
    }
    let mut takes: Vec<usize> = ctors.iter().map(|s| s.params).collect();
    takes.sort_unstable();
    takes.dedup();
    let list = takes.iter().map(usize::to_string).collect::<Vec<_>>().join(" or ");
    out.push(crate::engine::check_id::CheckId::WrongArgumentCount.span(
        name.start_byte(),
        args.map_or(name.end_byte(), |a| a.end_byte()),
        format!("No constructor of `{}` takes {argc} argument{} — it takes {list}", owner.name, plural(argc)),
    ));
}

fn sig_of(m: &bennu_java::prelude::Member) -> Sig {
    Sig {
        params: m.params.len(),
        last_is_array: m.params.last().is_some_and(|p| p.is_array()),
    }
}

/// The number of ACTUAL arguments in an `argument_list` — tree-sitter exposes `line_comment` /
/// `block_comment` as NAMED children, so a comment between arguments (`f(a, /* x */ b)`, or a
/// commented-out arg) must not be counted or it inflates the arity into a false "too many arguments".
fn arg_count(args: Node) -> usize {
    let mut c = args.walk();
    args.named_children(&mut c)
        .filter(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
        .count()
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::{ClassMembers, Import, Member, TypeRef};
    use std::collections::HashMap;
    use std::sync::Arc;

    struct MapResolver {
        members: HashMap<String, ClassMembers>,
        simple: HashMap<String, String>,
    }

    impl TypeResolver for MapResolver {
        fn members_of(&self, binary: &str) -> Option<Arc<ClassMembers>> {
            self.members.get(binary).cloned().map(Arc::new)
        }
        fn resolve_simple_name(&self, name: &str, _imports: &[Import]) -> Option<String> {
            self.simple.get(name).cloned()
        }
    }

    fn method(name: &str, params: &[&str]) -> Member {
        let params = params.iter().map(|p| TypeRef::simple(p.to_string())).collect();
        Member::method(name, TypeRef::simple("void"), params)
    }

    /// `Svc` with `run()`, `add(int)`, `add(int,int)`, `varargs(String...)`; ctor `Svc(int)`.
    fn resolver() -> MapResolver {
        let mut members = HashMap::new();
        members.insert(
            "com/acme/Svc".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: vec![
                    method("<init>", &["int"]),
                    method("run", &[]),
                    method("add", &["int"]),
                    method("add", &["int", "int"]),
                    method("varargs", &["java/lang/String[]"]),
                ],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        members.insert(
            "java/lang/Object".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: vec![method("toString", &[])],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        // The class the test sources are written in, so a BARE call has a fully-known `this` to bind
        // against. `helper(int)` is the indexed overload; a test that declares another in the source
        // exercises the buffer-ahead-of-index path.
        members.insert(
            "C".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: vec![method("helper", &["int"])],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        let simple = [("Svc", "com/acme/Svc"), ("C", "C")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        MapResolver { members, simple }
    }

    fn diags(body: &str) -> Vec<String> {
        let src = format!("class C {{ void m() {{ {body} }} }}");
        arity_errors(&src, &resolver()).into_iter().map(|d| d.message).collect()
    }

    /// `D extends Svc`, and `C.Plain`, a nested class declaring no constructor.
    fn constructor_resolver() -> MapResolver {
        let mut r = resolver();
        let plain = |superclass: &str| ClassMembers {
            type_params: Vec::new(),
            superclass: Some(TypeRef::simple(superclass)),
            interfaces: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
            flags: Default::default(),
        };
        r.members.insert("D".to_string(), plain("com/acme/Svc"));
        // Both spellings of a nested binary are in circulation: source resolves `C/Plain`, bytecode
        // carries `C$Plain`.
        r.members.insert("C$Plain".to_string(), plain("java/lang/Object"));
        r.members.insert("C/Plain".to_string(), plain("java/lang/Object"));
        r.simple.insert("D".to_string(), "D".to_string());
        r.simple.insert("Plain".to_string(), "C$Plain".to_string());
        r
    }

    fn constructor_diags(src: &str) -> Vec<String> {
        arity_errors(src, &constructor_resolver()).into_iter().map(|d| d.message).collect()
    }

    /// The arguments of `new Svc(…) { … }` go to `Svc`'s constructor, body or not.
    #[test]
    fn an_anonymous_subclass_passes_its_arguments_to_the_superclass_constructor() {
        let d = diags("Object o = new Svc() { };");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("No constructor of `Svc` takes 0 arguments"), "{d:?}");
        // …and says what the class does take, so the count is not a guess to be made from the message.
        assert!(d[0].ends_with("— it takes 1"), "{d:?}");
        assert!(diags("Object o = new Svc(1) { };").is_empty());
    }

    #[test]
    fn a_super_call_is_judged_against_the_superclass_constructors() {
        let d = constructor_diags("class D extends Svc { D() { super(); } }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("No constructor of `Svc` takes 0 arguments"), "{d:?}");
        assert!(constructor_diags("class D extends Svc { D() { super(1); } }").is_empty());
    }

    /// A class declaring no constructor has the implicit no-argument one (JLS §8.8.9).
    #[test]
    fn a_class_without_constructors_takes_no_arguments() {
        let d = constructor_diags("class C { static class Plain { } void m() { new Plain(1); } }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("No constructor of `Plain` takes 1 argument"), "{d:?}");
        assert!(constructor_diags("class C { static class Plain { } void m() { new Plain(); } }").is_empty());
    }

    #[test]
    fn correct_arity_is_ok() {
        assert!(diags("Svc s = null; s.add(1); s.add(1, 2); s.run();").is_empty());
    }

    #[test]
    fn wrong_arity_is_flagged() {
        let d = diags("Svc s = null; s.add(1, 2, 3);");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("add") && d[0].contains("3 arguments"), "{d:?}");
    }

    #[test]
    fn zero_args_to_a_one_arg_method_is_flagged() {
        let d = diags("Svc s = null; s.add();");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("0 arguments"), "{d:?}");
    }

    #[test]
    fn varargs_accepts_any_trailing_count() {
        assert!(diags("Svc s = null; s.varargs(); s.varargs(\"a\"); s.varargs(\"a\", \"b\");").is_empty());
    }

    #[test]
    fn unknown_method_is_not_arity_flagged() {
        // `nope` doesn't exist → members.rs reports it, arity stays silent (no double count).
        assert!(diags("Svc s = null; s.nope(1, 2, 3);").is_empty());
    }

    #[test]
    fn constructor_arity_is_checked() {
        assert!(diags("Svc s = new Svc(1);").is_empty());
        let d = diags("Svc s = new Svc(1, 2);");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("constructor") && d[0].contains("Svc"), "{d:?}");
    }

    #[test]
    fn unknown_receiver_is_not_flagged() {
        assert!(diags("Unknown u = null; u.whatever(1, 2, 3);").is_empty());
    }

    // ── bare calls (receiver = the implicit `this`) ─────────────────────────────

    #[test]
    fn bare_call_with_the_right_arity_is_ok() {
        assert!(diags("helper(1);").is_empty());
    }

    #[test]
    fn bare_call_with_the_wrong_arity_is_flagged() {
        let d = diags("helper(1, 2);");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("helper") && d[0].contains("2 arguments"), "{d:?}");
    }

    #[test]
    fn bare_call_to_a_method_only_the_buffer_declares_is_not_flagged() {
        // `fresh` is in the source but not in the resolver — the index has not caught up. Its arity
        // comes off the CST, so the call is judged against the truth rather than reported missing.
        let src = "class C { void fresh(int a, int b) {} void m() { fresh(1, 2); } }";
        assert!(arity_errors(src, &resolver()).is_empty());
    }

    #[test]
    fn bare_call_of_an_unknown_name_is_not_arity_flagged() {
        // No candidate at all → `unresolved_call` reports it; arity must not double-report.
        assert!(diags("nothingLikeThis(1, 2, 3);").is_empty());
    }

    #[test]
    fn bare_call_inside_a_nested_type_is_not_flagged() {
        // A nested class can declare its own `helper` that the top type's hierarchy knows nothing of.
        let src = "class C { void m() {} class Inner { void go() { helper(1, 2, 3); } } }";
        assert!(arity_errors(src, &resolver()).is_empty());
    }

    fn file_diags(src: &str) -> Vec<String> {
        arity_errors(src, &resolver()).into_iter().map(|d| d.message).collect()
    }

    /// The report, verbatim: a private snake_case method whose parameters are `final`, one per line
    /// with a leading comma, called with an enum constant that nothing here can type.
    fn insert_header_src(call: &str) -> String {
        format!(
            "class C {{\n\
             \x20   void run() {{\n\
             \x20       {call}\n\
             \x20   }}\n\
             \x20   private void insert_header_opt(\n\
             \x20           final HttpRequest request\n\
             \x20           , final Headers header\n\
             \x20       ) {{\n\
             \x20       RequestInfo.opt_header(header)\n\
             \x20           .ifPresent(h -> request.getHeaders().add(header.header_name(), h));\n\
             \x20   }}\n\
             }}\n"
        )
    }

    #[test]
    fn the_reported_call_missing_an_argument_is_flagged() {
        let d = file_diags(&insert_header_src("insert_header_opt(Headers.TRACE_ID);"));
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("insert_header_opt") && d[0].contains("1 argument"), "{d:?}");
    }

    #[test]
    fn the_reported_call_with_both_arguments_is_ok() {
        let src = insert_header_src("insert_header_opt(null, Headers.TRACE_ID);");
        assert!(file_diags(&src).is_empty(), "{:?}", file_diags(&src));
    }

    #[test]
    fn the_reported_call_inside_a_lambda_is_flagged() {
        let d = file_diags(&insert_header_src(
            "java.util.Optional.of(1).ifPresent(x -> insert_header_opt(Headers.TRACE_ID));",
        ));
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("insert_header_opt"), "{d:?}");
    }

    #[test]
    fn an_overload_taking_one_argument_is_ok() {
        let src = "class C {\n\
                   void run() { own(Headers.TRACE_ID); }\n\
                   private void own(final Object request, final Headers header) {}\n\
                   private void own(final Headers header) {}\n\
                   }";
        assert!(file_diags(src).is_empty(), "{:?}", file_diags(src));
    }

    #[test]
    fn a_varargs_method_of_the_file_accepts_any_trailing_count() {
        let src = "class C {\n\
                   void run() { log_all(); log_all(\"a\"); log_all(\"a\", \"b\", \"c\"); }\n\
                   private void log_all(\n\
                   \x20   final String... parts\n\
                   ) {}\n\
                   }";
        assert!(file_diags(src).is_empty(), "{:?}", file_diags(src));
    }

    #[test]
    fn an_unresolvable_supertype_silences_bare_calls() {
        // The unknown base could declare `own(int)` — an inherited overload binds a bare call just as
        // an own one does, `private` or not (JLS §15.12.2 searches every member method of that name).
        let mut r = resolver();
        r.members.insert(
            "D".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("com/missing/Base")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        r.simple.insert("D".to_string(), "D".to_string());
        let src = "class D extends Base { private void own(int a, int b) {} void m() { own(1); } }";
        assert!(arity_errors(src, &r).is_empty());
    }

    #[test]
    fn a_bare_call_inside_a_lambda_is_judged() {
        let d = diags("Runnable r = () -> helper(1, 2);");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("helper"), "{d:?}");
        assert!(diags("Runnable r = () -> helper(1); Runnable q = () -> { helper(2); };").is_empty());
    }

    #[test]
    fn a_bare_call_inside_an_anonymous_class_is_still_skipped() {
        // The anonymous body could declare its own `helper(int, int)`.
        assert!(diags("Runnable r = new Runnable() { public void run() { helper(1, 2); } };").is_empty());
    }

    #[test]
    fn a_call_on_this_is_judged() {
        let d = diags("this.helper(1, 2);");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("helper"), "{d:?}");
        assert!(diags("this.helper(1);").is_empty());
    }

    #[test]
    fn a_static_method_of_the_file_is_judged() {
        let src = "class C { static void s_helper(int a, int b) {} static void sm() { s_helper(1); } }";
        let d = file_diags(src);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("s_helper"), "{d:?}");
    }

    #[test]
    fn a_statically_imported_name_is_not_judged() {
        // Its owner's overloads are not enumerated here.
        let src = "import static com.acme.Util.util_call;\nclass C { void m() { util_call(1, 2, 3); } }";
        assert!(file_diags(src).is_empty(), "{:?}", file_diags(src));
    }

    fn enum_diags(body: &str) -> Vec<String> {
        file_diags(&format!("enum Header {{\n{body}\n}}"))
    }

    #[test]
    fn an_enum_constant_missing_an_argument() {
        let d = enum_diags("A(\"x\", false), DOMAIN(\"X-DOMAIN\"), ;\nprivate final String h; private final boolean m;\nHeader(String h, boolean m) { this.h = h; this.m = m; }");
        assert_eq!(d, ["No constructor of `Header` takes 1 argument — it takes 2"]);
    }

    #[test]
    fn enum_constants_against_overloads_varargs_and_none() {
        assert!(enum_diags("A(\"x\"), B(\"x\", true);\nHeader(String h) {} Header(String h, boolean m) {}").is_empty(), "overloads");
        assert!(enum_diags("A, B(), C(\"a\", \"b\");\nHeader(String... xs) {}").is_empty(), "varargs");
        assert!(enum_diags("A, B(1);").is_empty(), "no constructor written: the declarations check reports it, once");
        assert_eq!(enum_diags("A(1, 2) { void f() {} };\nHeader(int a) {}").len(), 1, "a constant with a body still calls one");
        assert_eq!(enum_diags("A;\nHeader(int a) {}").len(), 1, "no parentheses is no argument");
    }

    #[test]
    fn an_annotated_enum_without_constructors_is_not_judged() {
        let src = "@lombok.AllArgsConstructor\nenum Header { A(\"x\", 1); private final String h; private final int n; }";
        assert!(file_diags(src).is_empty(), "{:?}", file_diags(src));
    }
}
