//! Unknown-member diagnostics — a call `receiver.method(...)` whose `method` doesn't exist on the
//! receiver's inferred type. The first **resolver-backed** check: it runs `bennu-java`'s type
//! inference on the receiver, then looks the method up in that type's members (walking supertypes),
//! and flags only when the type is KNOWN and the method genuinely absent.
//!
//! Conservative — no false positives:
//!   * only `receiver.method(...)` (a call with an explicit receiver) is checked; a bare `foo()`
//!     is `bare_call`'s. A **static** `Type.method()` IS checked: the receiver is read as a type
//!     name when inference declines, which is what `Files.copy(…)` is — see `receiver_type`;
//!   * we flag only when inference returns a type AND that type's members are known; if inference
//!     fails or the type (or any supertype in the walk) is unknown, we stay silent;
//!   * the member walk treats an unknown supertype as "might declare it" (returns `true`), so an
//!     un-indexed base class never causes a wrong "cannot resolve".

use bennu_java::prelude::{infer_node_type_cached, FileSymbols, InferCache, TypeResolver};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::support::nodes::{simple_name};

/// Parse `source` and flag calls to non-existent methods on their inferred receiver types.
pub fn unknown_members(source: &str, resolver: &dyn TypeResolver) -> Vec<Diagnostic> {
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return Vec::new();
    };
    let symbols = bennu_java::prelude::extract_symbols(source);
    let root = tree.root_node();
    let nodes = crate::engine::check::collect_nodes(root);
    unknown_members_in(root, &nodes, source, &symbols, resolver, &InferCache::new())
}

/// The tree-driven core: iterates the caller's pre-collected `nodes` (one shared DFS) and reuses
/// `root` (for inference) + `symbols` + the shared per-file inference `cache`.
pub fn unknown_members_in(
    root: Node,
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for &n in nodes {
        match n.kind() {
            "method_invocation" => {
                check_call(n, &root, source, bytes, symbols, resolver, cache, &mut out)
            }
            // `Type::method` / `obj::method` — the same question, and one nothing asked. It is also
            // the construct a half-applied rename breaks most often, because the reference index
            // did not see method references at all until recently: the declaration moved and every
            // `::` site was left naming something gone, silently.
            "method_reference" => {
                check_reference(n, &root, source, bytes, symbols, resolver, cache, &mut out)
            }
            _ => {}
        }
    }
    out
}

/// What is before the dot: the receiver as a **value**, else the written name read as a **TYPE**.
///
/// `files.copy(…)` and `Files.copy(…)` are the same shape and different programs. Inference
/// answers only the first — a type name is not an expression, so it declines — and until this was
/// shared, only the method-REFERENCE check asked the second question. A call
/// `Type.method(…)` was therefore checked by nothing at all: a static method that does not exist
/// was silent, and so was everything typed from its result, because a `var` bound to an
/// unresolvable call has no type to check anything against. One missing call took a whole
/// statement chain with it.
///
/// Stays conservative in the type branch the same way the rest of the module does: the name has to
/// resolve to a type whose members are actually READABLE. A type from an un-indexed jar answers
/// `None` and nothing is said about it.
///
/// The `bool` in the return is `true` when the receiver was resolved as a **type name** (not
/// inferred as a value expression) — the caller uses this to flag instance methods called through
/// a type rather than through an instance.
#[allow(clippy::too_many_arguments)]
fn receiver_type(
    root: &Node,
    source: &str,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
    receiver: &Node,
) -> Option<(bennu_java::prelude::TypeRef, bool)> {
    if let Some(ty) = infer_node_type_cached(root, source, symbols, receiver, resolver, cache) {
        return Some((ty, false));
    }
    let text = receiver.utf8_text(bytes).ok()?;
    let scope = crate::support::resolve::enclosing_scope(*receiver, bytes, symbols);
    let binary = bennu_java::prelude::resolve_written_type(
        text,
        &crate::support::type_scope::FileScope { symbols, resolver, scope },
    )
    .resolved()?;
    resolver
        .members_of(&binary)
        .is_some()
        .then(|| (bennu_java::prelude::TypeRef::simple(binary), true))
}

/// `Qualifier::member` — flag when the qualifier's type is KNOWN and declares no such method.
///
/// As conservative as [`check_call`]: an unresolved qualifier, an unknown type, or an unknown
/// supertype in the walk all stay silent. `Foo::new` names a constructor, not a method, and is
/// skipped.
#[allow(clippy::too_many_arguments)]
fn check_reference(
    n: Node,
    root: &Node,
    source: &str,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
    out: &mut Vec<Diagnostic>,
) {
    let mut c = n.walk();
    let children: Vec<Node> = n.named_children(&mut c).collect();
    let (Some(qualifier), Some(name)) = (children.first(), children.last()) else { return };
    // One named child means `Foo::new`: the "name" would be the qualifier itself.
    if qualifier.id() == name.id() || name.kind() != "identifier" || name.has_error() {
        return;
    }
    let Ok(method) = name.utf8_text(bytes) else { return };
    // The qualifier as a VALUE (`obj::run`), else as a TYPE (`Util::create`).
    let Some((ty, _)) = receiver_type(root, source, bytes, symbols, resolver, cache, qualifier) else {
        return;
    };
    if resolver.members_of(&ty.binary_name).is_none() || crate::support::nodes::is_type_var(simple_name(&ty.binary_name)) {
        return;
    }
    let has = crate::support::walk::hierarchy_has(resolver, &ty.binary_name, &|cm| {
        cm.methods.iter().any(|m| m.name == method)
    });
    if !has {
        out.push(crate::engine::check_id::CheckId::UnknownMember.at(
            *name,
            format!(
                "Cannot resolve method `{method}` in `{}`",
                ty.binary_name.rsplit('/').next().unwrap_or(&ty.binary_name)
            ),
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
    // Only `receiver.method(...)` — a bare `foo()` has no `object` field.
    let Some(obj) = n.child_by_field_name("object") else { return };
    let Some(name) = n.child_by_field_name("name") else { return };
    if name.has_error() {
        return;
    }
    let Ok(method) = name.utf8_text(bytes) else { return };
    if receiver_type_is_unwritten(obj, bytes) {
        return;
    }

    // The receiver as a VALUE, else as a TYPE — see `receiver_type`.
    let Some((ty, is_type_ref)) = receiver_type(root, source, bytes, symbols, resolver, cache, &obj) else {
        return;
    };
    if ty.binary_name.is_empty() {
        return;
    }
    // A type variable (`D d;` in `Foo<D extends Bar>`) has its bound's members, which the index does not
    // keep — and a nested class of that name elsewhere in the project (`Stray.D`) must not stand in for
    // it. A class called `D` is read as the variable: silence over a wrong "cannot resolve".
    if crate::support::nodes::is_type_var(simple_name(&ty.binary_name)) {
        return;
    }
    // A primitive has no members at all — javac's `int cannot be dereferenced`.
    if ty.dims == 0 && crate::support::nodes::is_primitive(&ty.binary_name) {
        out.push(crate::engine::check_id::CheckId::UnknownMember.at(
            name,
            format!("`{}` is a primitive and cannot be dereferenced", ty.binary_name),
        ));
        return;
    }
    // Shared, memoized hierarchy walk (see `InferCache::resolve_methods`): one traversal per
    // `(receiver type, method)` feeds this check + arity + argument-type, across every call site.
    //
    // An ARRAY has the methods of `Object` (and `clone`), not those of its element: `names.length()` on a
    // `String[]` must not be answered by `String.length()`.
    let owner = if ty.dims > 0 && !is_type_ref { "java/lang/Object" } else { ty.binary_name.as_str() };
    let res = cache.resolve_methods(resolver, owner, method);
    let has_super_child = {
        let mut cursor = n.walk();
        let found = n.children(&mut cursor).any(|child| child.kind() == "super");
        found
    };
    // Conservative: a match anywhere in the hierarchy, OR an incomplete hierarchy (an unknown
    // supertype — including the receiver type itself being unknown — might declare the method).
    let has = !res.candidates.is_empty() || !res.complete;
    if !has {
        out.push(crate::engine::check_id::CheckId::UnknownMember.at(
            name,
            format!("Cannot resolve method `{method}` in `{}`", simple_name(owner)),
        ));
    } else if is_type_ref
        && res.complete
        && res.candidates.iter().all(|m| !m.is_static)
        // `Iface.super.m()` / `Outer.super.m()` names a type but calls on an instance.
        && !has_super_child
    {
        // The method exists but every overload is an instance method, yet the receiver was read as
        // a type name (e.g. `Builder.matcher("..")`). That's javac's "non-static method cannot be
        // referenced from a static context". Only flag when the hierarchy is FULLY KNOWN (`complete`)
        // and NO overload is static — an unknown supertype or a static overload could change the picture.
        out.push(crate::engine::check_id::CheckId::StaticContextAccess.at(
            name,
            format!(
                "Non-static member `{method}` cannot be referenced from a static context",
            ),
        ));
    }
}

/// Whether the receiver's real type is one no name in the source denotes, so inference can only
/// answer something wider than the truth:
///
/// * an instance of an ANONYMOUS class — `new Object() { int extra() … }.extra()`, or a `var` local
///   holding one. Inference answers the supertype, which does not declare what the body adds;
/// * a QUALIFIED creation, `outer.new Inner()`, whose `Inner` is a member of `outer`'s type
///   ([`crate::support::nodes::is_qualified_creation`]).
fn receiver_type_is_unwritten(obj: Node, bytes: &[u8]) -> bool {
    let mut obj = obj;
    while obj.kind() == "parenthesized_expression" {
        match obj.named_child(0) {
            Some(inner) => obj = inner,
            None => return false,
        }
    }
    let anonymous = |creation: Node| {
        creation.kind() == "object_creation_expression"
            && crate::support::nodes::child_of_kind(creation, "class_body").is_some()
    };
    if obj.kind() == "object_creation_expression" {
        return anonymous(obj) || crate::support::nodes::is_qualified_creation(obj);
    }
    if obj.kind() != "identifier" {
        return false;
    }
    let Ok(name) = obj.utf8_text(bytes) else { return false };
    let mut cur = bennu_java::prelude::parent_of(obj);
    while let Some(n) = cur {
        if n.kind() == "block" {
            let mut c = n.walk();
            for stmt in n.named_children(&mut c).take_while(|s| s.start_byte() < obj.start_byte()) {
                if stmt.kind() != "local_variable_declaration" {
                    continue;
                }
                let is_var = stmt
                    .child_by_field_name("type")
                    .and_then(|t| t.utf8_text(bytes).ok())
                    .is_some_and(bennu_java::prelude::is_inferred_type);
                let mut dc = stmt.walk();
                for d in stmt.named_children(&mut dc).filter(|d| d.kind() == "variable_declarator") {
                    if d.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()) == Some(name) {
                        return is_var && d.child_by_field_name("value").is_some_and(anonymous);
                    }
                }
            }
        }
        if matches!(n.kind(), "method_declaration" | "constructor_declaration" | "class_body") {
            break;
        }
        cur = bennu_java::prelude::parent_of(n);
    }
    false
}

#[cfg(test)]
mod anonymous_receiver_tests {
    use super::receiver_type_is_unwritten;

    fn receiver_of_last_call(src: &str) -> bool {
        let tree = bennu_java::prelude::parse_java(src).unwrap();
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        let call = nodes
            .iter()
            .filter(|n| n.kind() == "method_invocation")
            .max_by_key(|n| n.start_byte())
            .unwrap();
        receiver_type_is_unwritten(call.child_by_field_name("object").unwrap(), src.as_bytes())
    }

    #[test]
    fn anonymous_and_qualified_receivers_are_unwritten() {
        assert!(receiver_of_last_call("class C { void m() { int x = new Object() { int extra() { return 1; } }.extra(); } }"));
        assert!(receiver_of_last_call("class C { void m() { var a = new Object() { int h() { return 1; } }; a.h(); } }"));
        assert!(receiver_of_last_call("class C { void m(O outer) { outer.new Inner().work(); } }"));
    }

    #[test]
    fn named_receivers_are_written() {
        assert!(!receiver_of_last_call("class C { void m() { Object a = new Object() { }; a.hashCode(); } }"));
        assert!(!receiver_of_last_call("class C { void m() { var a = new StringBuilder(); a.append(1); } }"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::{ClassMembers, Import, Member, TypeRef};
    use std::collections::HashMap;
    use std::sync::Arc;

    /// A fixed resolver: a `binary → members` map + a `simple → binary` table. The same shape the
    /// inherited/completion tests use.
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

    fn method(name: &str, ret: &str) -> Member {
        Member::method(name, TypeRef::simple(ret.to_string()), Vec::new()).sig(format!("{ret} {name}()"))
    }

    /// String (super Object) with length/toUpperCase/trim; Object with toString/equals; List<E> with
    /// add/get/size. Enough to drive inference (declared locals, chains, generics, inheritance).
    fn resolver() -> MapResolver {
        let mut members = HashMap::new();
        members.insert(
            "java/lang/Object".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: vec![method("toString", "java/lang/String"), method("equals", "boolean")],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        members.insert(
            "java/lang/String".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: vec![
                    method("length", "int"),
                    method("toUpperCase", "java/lang/String"),
                    method("trim", "java/lang/String"),
                ],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        members.insert(
            "java/util/List".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: vec![
                    method("add", "boolean"),
                    method("get", "E"),
                    method("size", "int"),
                ],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        let simple = [
            ("String", "java/lang/String"),
            ("Object", "java/lang/Object"),
            ("List", "java/util/List"),
        ]
        .into_iter()
        .map(|(s, b)| (s.to_string(), b.to_string()))
        .collect();
        MapResolver { members, simple }
    }

    fn diags(body: &str) -> Vec<String> {
        let src = format!("import java.util.List; class C {{ void m() {{ {body} }} }}");
        unknown_members(&src, &resolver()).into_iter().map(|d| d.message).collect()
    }

    /// **Two static imports offering the same NAME, and only the argument count tells them apart.**
    ///
    /// Straight out of a WireMock test: `WireMock.*` is starred in (its `options(UrlPattern)` builds
    /// an HTTP OPTIONS stub) and `WireMockConfiguration.options` is named (its `options()` builds a
    /// server configuration). Taking the first owner that has *a* method called `options` typed
    /// `options()` as the one-argument one, so the chain continued on a `MappingBuilder` and
    /// `dynamicPort()` was reported as a method that does not exist — on a line javac accepts.
    #[test]
    fn a_bare_call_picks_the_static_import_whose_arity_fits() {
        fn ty(methods: Vec<Member>) -> ClassMembers {
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods,
                fields: Vec::new(),
                flags: Default::default(),
            }
        }
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), ty(vec![]));
        // The starred owner: one `options`, and it takes an argument.
        members.insert(
            "com/acme/Stubs".to_string(),
            ty(vec![Member::method(
                "options",
                TypeRef::simple("com/acme/MappingBuilder"),
                vec![TypeRef::simple("java/lang/String")],
            )
            .stat()]),
        );
        members.insert("com/acme/MappingBuilder".to_string(), ty(vec![]));
        // The named owner: `options()` with none, returning something that goes on being configured.
        members.insert(
            "com/acme/Config".to_string(),
            ty(vec![
                Member::method("options", TypeRef::simple("com/acme/Config"), vec![]).stat(),
                Member::method("dynamicPort", TypeRef::simple("com/acme/Config"), vec![]),
            ]),
        );
        members.insert("com/acme/Server".to_string(), ty(vec![]));
        let simple: HashMap<String, String> = [
            ("Server", "com/acme/Server"),
            ("Config", "com/acme/Config"),
            ("MappingBuilder", "com/acme/MappingBuilder"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let r = MapResolver { members, simple };

        // The starred import comes FIRST, as it does in the real file.
        let head = "import static com.acme.Stubs.*;\nimport static com.acme.Config.options;\n";
        let msgs = |src: &str| -> Vec<String> {
            unknown_members(src, &r).into_iter().map(|d| d.message).collect()
        };

        // In a field initialiser — where the real one is — and in a method body.
        let field = format!("{head}class C {{ static final Server s = new Server(options().dynamicPort()); }}");
        let body = format!("{head}class C {{ void m() {{ Server s = new Server(options().dynamicPort()); }} }}");
        assert!(msgs(&field).is_empty(), "{:?}", msgs(&field));
        assert!(msgs(&body).is_empty(), "{:?}", msgs(&body));

        // And the other one still answers when the call really does pass an argument: a typo on its
        // result is still caught, so this is arity choosing an owner, not the check going quiet.
        let one_arg = format!("{head}class C {{ void m() {{ options(\"/x\").nope(); }} }}");
        assert_eq!(msgs(&one_arg).len(), 1, "{:?}", msgs(&one_arg));
    }

    #[test]
    fn known_method_on_inferred_local_is_ok() {
        assert!(diags("String s = \"x\"; s.length();").is_empty());
    }

    #[test]
    fn unknown_method_on_inferred_local_is_flagged() {
        let d = diags("String s = \"x\"; s.lengthh();");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("lengthh") && d[0].contains("String"), "{d:?}");
    }

    #[test]
    fn method_chain_return_type_is_inferred() {
        // trim() returns String → length() on the result is fine; a typo is caught.
        assert!(diags("String s = \"x\"; s.trim().length();").is_empty());
        assert_eq!(diags("String s = \"x\"; s.trim().lengthh();").len(), 1);
    }

    #[test]
    fn inherited_method_from_supertype_is_ok() {
        // toString() is declared on Object (String's superclass) — the walk must find it.
        assert!(diags("String s = \"x\"; s.toString();").is_empty());
    }

    #[test]
    fn generic_receiver_method_is_resolved() {
        // A List<String> local: add() exists, addd() doesn't. Exercises generic inference.
        assert!(diags("List<String> xs = null; xs.add(\"a\");").is_empty());
        let d = diags("List<String> xs = null; xs.addd(\"a\");");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("addd"));
    }

    #[test]
    fn generic_element_type_carries_through_the_chain() {
        // xs.get(0) → E → String; .length() on it is valid, a typo is caught.
        assert!(diags("List<String> xs = null; xs.get(0).length();").is_empty());
        assert_eq!(diags("List<String> xs = null; xs.get(0).lengthh();").len(), 1);
    }

    #[test]
    fn unknown_receiver_type_is_not_flagged() {
        // `mystery` has no declared type the resolver knows → inference yields nothing → silent.
        assert!(diags("Unknown mystery = null; mystery.whatever();").is_empty());
    }

    #[test]
    fn bare_and_static_calls_are_skipped() {
        // A bare call (no receiver) and a call whose receiver isn't a value type → not checked.
        assert!(diags("size();").is_empty());
    }

    #[test]
    fn method_type_variable_from_a_chain_is_not_misresolved() {
        // Regression: `xs.stream().map(f).collect(toList()).indexOf(u)` must NOT flag `indexOf` as
        // missing. `Stream.collect` returns a METHOD-level type variable (`R`), NOT the stream's
        // element type — the old heuristic mapped `R` to the receiver's sole type argument, so
        // `collect(...)` inferred as `Attachment` and `.indexOf(…)` resolved against `Attachment`
        // (which lacks it) → a false "cannot resolve method". `R` now stays unresolved → the call is
        // skipped conservatively.
        fn gen(bn: &str, args: Vec<TypeRef>) -> TypeRef {
            TypeRef { binary_name: bn.to_string(), dims: 0, type_args: args, wildcard: false, super_bound: false }
        }
        fn ty(type_params: Vec<&str>, superclass: Option<&str>, methods: Vec<Member>) -> ClassMembers {
            ClassMembers {
                type_params: type_params.into_iter().map(str::to_string).collect(),
                superclass: superclass.map(TypeRef::simple),
                interfaces: Vec::new(),
                methods,
                fields: Vec::new(),
                flags: Default::default(),
            }
        }
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), ty(vec![], None, vec![]));
        members.insert("com/acme/Attachment".to_string(), ty(vec![], Some("java/lang/Object"), vec![]));
        members.insert(
            "java/util/List".to_string(),
            ty(
                vec!["E"],
                Some("java/lang/Object"),
                vec![
                    Member::method("stream", gen("java/util/stream/Stream", vec![TypeRef::simple("E")]), vec![]),
                    Member::method("indexOf", TypeRef::simple("int"), vec![TypeRef::simple("java/lang/Object")]),
                ],
            ),
        );
        members.insert(
            "java/util/stream/Stream".to_string(),
            ty(
                vec!["T"],
                Some("java/lang/Object"),
                vec![
                    // `<R> Stream<R> map(Function<? super T, ? extends R>)` — return carries the METHOD var R.
                    Member::method("map", gen("java/util/stream/Stream", vec![TypeRef::simple("R")]), vec![TypeRef::simple("java/lang/Object")]),
                    // `<R,A> R collect(Collector<? super T,A,R>)` — return IS the method var R.
                    Member::method("collect", TypeRef::simple("R"), vec![TypeRef::simple("java/lang/Object")]),
                ],
            ),
        );
        let simple = [
            ("List", "java/util/List"),
            ("Attachment", "com/acme/Attachment"),
            ("Object", "java/lang/Object"),
        ]
        .into_iter()
        .map(|(s, b)| (s.to_string(), b.to_string()))
        .collect();
        let resolver = MapResolver { members, simple };
        let src = "import java.util.List; class C { void m() { \
                   List<Attachment> xs = null; xs.stream().map(xs).collect(xs).indexOf(xs); } }";
        let d: Vec<String> =
            unknown_members(src, &resolver).into_iter().map(|x| x.message).collect();
        assert!(d.is_empty(), "expected no cannot-resolve on the stream chain, got {d:?}");
    }

    #[test]
    fn instance_method_on_type_name_is_flagged() {
        // `Builder.matcher("..")` — `matcher` is an instance method; the receiver is a type name
        // (inference declines on a type, so receiver_type falls back to type-name resolution and
        // sets `is_type_ref = true`). The check must flag StaticContextAccess.
        let mut members = HashMap::new();
        members.insert(
            "org/springframework/Builder".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: vec![Member::method(
                    "matcher",
                    TypeRef::simple("org/springframework/Builder"),
                    vec![TypeRef::simple("java/lang/String")],
                )],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        let simple = [("Builder", "org/springframework/Builder")]
            .iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        let d: Vec<String> =
            unknown_members("class C { void m() { Builder.matcher(\"..\"); } }", &r)
                .into_iter()
                .map(|d| d.message)
                .collect();
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("static") && d[0].contains("matcher"), "{d:?}");
    }

    #[test]
    fn static_method_on_type_name_is_not_flagged() {
        // `Builder.create()` — `create` IS a static method on Builder; must stay silent.
        let mut members = HashMap::new();
        members.insert(
            "org/springframework/Builder".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: vec![Member::method(
                    "create",
                    TypeRef::simple("org/springframework/Builder"),
                    vec![],
                )
                .stat()],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        let simple = [("Builder", "org/springframework/Builder")]
            .iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        let d: Vec<String> = unknown_members("class C { void m() { Builder.create(); } }", &r)
            .into_iter()
            .map(|d| d.message)
            .collect();
        assert!(d.is_empty(), "{d:?}");
    }

    #[test]
    fn untyped_lambda_param_is_target_typed_not_a_shadowed_field() {
        // `svc.consume(result -> result.getName())`: `result` is an UNTYPED lambda parameter bound to
        // `Consumer<Attachment>` (consume's parameter), so it types as `Attachment` — NOT the enclosing
        // class's same-named `String result` field. Before the fix the field won and `result.getName()`
        // was falsely flagged (String has no getName).
        fn gen(bn: &str, args: Vec<TypeRef>) -> TypeRef {
            TypeRef { binary_name: bn.to_string(), dims: 0, type_args: args, wildcard: false, super_bound: false }
        }
        fn ty(type_params: Vec<&str>, superclass: Option<&str>, methods: Vec<Member>) -> ClassMembers {
            ClassMembers {
                type_params: type_params.into_iter().map(str::to_string).collect(),
                superclass: superclass.map(TypeRef::simple),
                interfaces: Vec::new(),
                methods,
                fields: Vec::new(),
                flags: Default::default(),
            }
        }
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), ty(vec![], None, vec![]));
        members.insert(
            "java/lang/String".to_string(),
            ty(vec![], Some("java/lang/Object"), vec![Member::method("length", TypeRef::simple("int"), vec![])]),
        );
        members.insert(
            "com/acme/Attachment".to_string(),
            ty(vec![], Some("java/lang/Object"), vec![Member::method("getName", TypeRef::simple("java/lang/String"), vec![])]),
        );
        // `Consumer<T>` with its single abstract method `accept(T)` — the SAM the param is read from.
        members.insert(
            "java/util/function/Consumer".to_string(),
            ty(vec!["T"], None, vec![Member::method("accept", TypeRef::simple("void"), vec![TypeRef::simple("T")]).abstract_()]),
        );
        members.insert(
            "com/acme/Svc".to_string(),
            ty(
                vec![],
                Some("java/lang/Object"),
                vec![Member::method("consume", TypeRef::simple("void"), vec![gen("java/util/function/Consumer", vec![TypeRef::simple("com/acme/Attachment")])])],
            ),
        );
        let simple = [
            ("Svc", "com/acme/Svc"),
            ("Attachment", "com/acme/Attachment"),
            ("Consumer", "java/util/function/Consumer"),
            ("String", "java/lang/String"),
            ("Object", "java/lang/Object"),
        ]
        .into_iter()
        .map(|(s, b)| (s.to_string(), b.to_string()))
        .collect();
        let resolver = MapResolver { members, simple };

        // getName IS on Attachment → the correctly-typed lambda param resolves → no false positive.
        let ok = "class C { String result; Svc svc; void m() { svc.consume(result -> result.getName()); } }";
        let d: Vec<String> = unknown_members(ok, &resolver).into_iter().map(|x| x.message).collect();
        assert!(d.is_empty(), "target-typed lambda param should resolve getName on Attachment, got {d:?}");

        // A method NOT on Attachment IS flagged — proving `result` typed to Attachment (not skipped,
        // and not the `String` field, which also lacks `nope`).
        let bad = "class C { String result; Svc svc; void m() { svc.consume(result -> result.nope()); } }";
        let d2: Vec<String> = unknown_members(bad, &resolver).into_iter().map(|x| x.message).collect();
        assert_eq!(d2.len(), 1, "nope() is not on Attachment → one diagnostic, got {d2:?}");
        assert!(d2[0].contains("nope"), "{d2:?}");
    }
}

#[cfg(test)]
mod method_reference_tests {
    use super::*;
    use bennu_java::prelude::{ClassMembers, Import, Member, TypeRef};
    use std::collections::HashMap;

    struct Res(HashMap<String, ClassMembers>);
    impl TypeResolver for Res {
        fn members_of(&self, b: &str) -> Option<std::sync::Arc<ClassMembers>> {
            self.0.get(b).cloned().map(std::sync::Arc::new)
        }
        fn resolve_simple_name(&self, n: &str, _i: &[Import]) -> Option<String> {
            (n == "Util").then(|| "p/Util".to_string())
        }
        fn is_project_type(&self, b: &str) -> bool {
            self.0.contains_key(b)
        }
    }

    fn resolver() -> Res {
        let mut m = HashMap::new();
        m.insert(
            "p/Util".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: vec![Member::method(
                    "validazioneStandard",
                    TypeRef::simple("boolean"),
                    Vec::new(),
                )],
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        Res(m)
    }

    fn run(src: &str) -> Vec<String> {
        unknown_members(src, &resolver()).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn a_method_reference_to_something_that_exists_is_silent() {
        let out = run("package p;\nclass A { Object f() { return Util::validazioneStandard; } }\n");
        assert!(out.is_empty(), "{out:?}");
    }

    /// What a half-applied rename leaves: the declaration moved, the `::` site did not.
    #[test]
    fn a_method_reference_to_a_gone_method_is_reported() {
        let out = run("package p;\nclass A { Object f() { return Util::validazione_standard; } }\n");
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].contains("validazione_standard"), "{out:?}");
    }

    /// A constructor reference names no method, and an unresolvable qualifier stays silent.
    #[test]
    fn constructor_references_and_unknown_qualifiers_are_left_alone() {
        assert!(run("package p;\nclass A { Object f() { return Util::new; } }\n").is_empty());
        assert!(run("package p;\nclass A { Object f() { return Mystery::whatever; } }\n").is_empty());
    }
}
