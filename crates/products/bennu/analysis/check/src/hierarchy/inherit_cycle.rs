//! Two resolver-backed inheritance diagnostics, both **errors**:
//!
//!   * **`cyclic_inheritance`** — a type that transitively extends/implements ITSELF
//!     (`class A extends B`, `class B extends A`; or `class A extends A`). Detected by resolving the
//!     declared type to a binary name, then walking its supertypes via the resolver: if the walk
//!     returns to the starting binary name, the loop is closed → cycle.
//!   * **`override_overrides_nothing`** — a method annotated `@Override` (or `@java.lang.Override`)
//!     that overrides/implements NOTHING in any supertype (the clear typo case).
//!
//! PARAMOUNT RULE — never a false positive. These are the *extra*-conservative guards:
//!
//!   * **cycle**: every link in the cycle must be a resolvable type AND the walk must actually return
//!     to the starting binary name. An unresolvable type in the walk (`members_of` → `None`) is a
//!     dead end that CANNOT close a loop — we never infer a cycle through an unknown type. A depth cap
//!     + visited-set guard the walk (mirrors the existing hierarchy walkers). We flag only the
//!     declared type whose own name closes the loop, and only once per type.
//!   * **override**: we flag ONLY when (a) the enclosing type's ENTIRE supertype hierarchy is fully
//!     resolvable ([`hierarchy_fully_known`] over every direct supertype), AND (b) NO supertype
//!     declares ANY method of that name. Matching is by name only for the "flag" decision — if a
//!     supertype has a method of the same name with ANY arity, we treat it as "might override" and
//!     SKIP (name+arity/erased-signature differences are legal covariant/generic overrides we must
//!     not mis-report). If any supertype is unresolvable, or the enclosing type itself is
//!     unresolvable, we SKIP. This yields the single safe case: an `@Override` on a name that exists
//!     NOWHERE in a fully-known hierarchy — an unambiguous typo.

use std::collections::HashSet;

use bennu_java::prelude::{FileSymbols, TypeResolver};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::support::nodes::simple_name;
use crate::support::resolve::type_binary;
use crate::support::walk::hierarchy_fully_known;

/// Parse `source` and flag cyclic inheritance + `@Override`-overrides-nothing.
pub fn inherit_cycle_errors(source: &str, resolver: &dyn TypeResolver) -> Vec<Diagnostic> {
    let symbols = bennu_java::prelude::extract_symbols(source);
    with_parse(source, |root| {
        inherit_cycle_errors_in(&crate::engine::check::collect_nodes(root), source, &symbols, resolver)
    })
}

/// Tree-driven core: iterates the shared `nodes` + reuses the caller's `symbols`. Mirrors
/// `inheritance_errors_in`'s signature so the `check_file_resolved` aggregator can call it the same way.
pub fn inherit_cycle_errors_in(
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for &n in nodes {
        match n.kind() {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration" => {
                check_cycle(n, bytes, symbols, resolver, &mut out);
                check_overrides(n, bytes, symbols, resolver, &mut out);
            }
            "object_creation_expression" => check_anonymous_overrides(n, bytes, symbols, resolver, &mut out),
            _ => {}
        }
    }
    out
}

// ── check 1: cyclic inheritance ──────────────────────────────────────────────

/// Flag `n` when its declared type transitively extends/implements ITSELF, and every link in the
/// loop is resolvable. The declared type's own binary name is the target: we walk its resolved
/// supertypes and only flag if we return to that exact name.
fn check_cycle(
    n: Node,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    out: &mut Vec<Diagnostic>,
) {
    // The declared type's own binary name — the loop target. `symbols.types` is authoritative for a
    // same-file declaration; fall back to the resolver via `type_binary`.
    let Some(name_node) = n.child_by_field_name("name") else { return };
    let Some(simple) = name_node.utf8_text(bytes).ok() else { return };
    let Some(self_bin) = type_binary(simple, symbols, resolver) else { return };

    // If the type isn't resolvable we can't know its supertypes → skip (never guess a cycle).
    if resolver.members_of(&self_bin).is_none() {
        return;
    }

    // Does anything reachable from this type LINK BACK to it? Asked of the edges rather than the
    // nodes, and that is deliberate: the shared walk visits each type once, so a cycle's second
    // arrival at the starting type is deduped away and never reaches the visitor. An edge is
    // visible the first time.
    //
    // Conservative inversion of `walk::reaches`: a positive verdict is drawn only from links we
    // actually read, so an unresolvable supertype is a dead end and a cycle is never inferred
    // through one. `class A extends A` is caught at depth 0 by its own edge.
    let closes = bennu_java::prelude::walk_up(resolver, &bennu_java::prelude::TypeRef::simple(&self_bin), |a| {
        a.members
            .superclass
            .iter()
            .chain(a.members.interfaces.iter())
            .any(|link| link.binary_name == self_bin)
            .then_some(())
    })
    .is_some();
    if closes {
        out.push(CheckId::CyclicInheritance.at(
            name_node,
            format!("Cyclic inheritance involving `{}`", simple_name(&self_bin)),
        ));
    }
}


// ── check 2: @Override overrides nothing ─────────────────────────────────────

/// Flag each `@Override` method in `n`'s body that overrides/implements nothing:
///
/// * a `static` one, always — a static method overrides nothing by definition;
/// * in a class with no written supertype, one not named like a method of `Object`, the only
///   type it can override from;
/// * otherwise, only when `n`'s entire supertype hierarchy is fully known, and then for a name that
///   exists nowhere in it — or exists only with other parameter counts, which makes the method an
///   overload.
fn check_overrides(
    n: Node,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    out: &mut Vec<Diagnostic>,
) {
    let Some(body) = n.child_by_field_name("body") else { return };
    let annotated = annotated_overrides(body, bytes, out);
    if annotated.is_empty() {
        return;
    }
    // What a type can override without writing a supertype: `Object`'s methods, plus — because a record
    // declares its components' accessors (an `@Override` on one is legal) and an enum extends `Enum` — those.
    // An enum whose `Enum` cannot be read is not judged: what it inherits is not known.
    let mut object_methods = crate::hierarchy::inheritance::object_method_names(resolver);
    match n.kind() {
        "record_declaration" => object_methods.extend(crate::support::supertypes::record_components(n, bytes)),
        "enum_declaration" => match resolver.members_of("java/lang/Enum") {
            Some(cm) => object_methods.extend(cm.methods.iter().map(|m| m.name.clone())),
            None => return,
        },
        _ => {}
    }
    let written_supers = crate::support::supertypes::all(n, bytes);
    if written_supers.is_empty() {
        // Nothing written after its name: `Object` (and what the line above added) is the whole hierarchy.
        for (_, name_node, name) in &annotated {
            if !object_methods.contains(name) {
                out.push(CheckId::OverrideOverridesNothing.at(
                    *name_node,
                    "Method does not override or implement a method from a supertype",
                ));
            }
        }
        return;
    }
    check_overrides_in_hierarchy(n, &annotated, &object_methods, bytes, symbols, resolver, out);
}

/// `(method, its @Override annotation, name)` for each `@Override` instance method of `body` —
/// reported on the annotation, as javac does: it is the claim that is wrong, and removing it is one
/// of the two fixes. A `static` one is reported here, at once: it overrides nothing by definition.
fn annotated_overrides<'t>(body: Node<'t>, bytes: &[u8], out: &mut Vec<Diagnostic>) -> Vec<(Node<'t>, Node<'t>, String)> {
    let mut annotated = Vec::new();
    for m in crate::support::supertypes::declared_methods(body) {
        let Some(annotation) = override_annotation(m, bytes) else { continue };
        let Some(name_node) = m.child_by_field_name("name") else { continue };
        let Ok(name) = name_node.utf8_text(bytes) else { continue };
        if crate::support::nodes::has_keyword(m, bytes, "static") {
            out.push(CheckId::OverrideOverridesNothing.at(annotation, "Static methods cannot be annotated with `@Override`"));
            continue;
        }
        annotated.push((m, annotation, name.to_string()));
    }
    annotated
}

/// An anonymous class body — `new Base<>() { @Override void m() { } }` — judged against the one type
/// written after `new`. The diamond and any type arguments are irrelevant to which methods exist.
fn check_anonymous_overrides(
    creation: Node,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    out: &mut Vec<Diagnostic>,
) {
    let mut cursor = creation.walk();
    let Some(body) = creation.named_children(&mut cursor).find(|c| c.kind() == "class_body") else { return };
    // A qualified creation (`outer.new Inner() { }`) names the type relative to an instance: skip it.
    if creation.child_by_field_name("object").is_some() {
        return;
    }
    let annotated = annotated_overrides(body, bytes, out);
    if annotated.is_empty() {
        return;
    }
    let Some(written) = creation.child_by_field_name("type").and_then(|t| t.utf8_text(bytes).ok()) else { return };
    let erased = written.split('<').next().unwrap_or(written).trim();
    let Some(binary) = type_binary(erased, symbols, resolver) else { return };
    let object_methods = crate::hierarchy::inheritance::object_method_names(resolver);
    judge_overrides(&[binary], &annotated, &object_methods, resolver, out);
}

/// The `@Override` methods of a type that names supertypes, judged against the whole hierarchy.
#[allow(clippy::too_many_arguments)]
fn check_overrides_in_hierarchy(
    n: Node,
    annotated: &[(Node, Node, String)],
    object_methods: &HashSet<String>,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    out: &mut Vec<Diagnostic>,
) {
    // Direct supertypes (extends + implements) as binary names, read in the scope a HEADER is read
    // in — the shared reading, not a sixth copy of it.
    //
    // This check used to resolve them file-at-large, and that is not where a header's names live: a
    // member type's scope is the *body* of its class (JLS §6.3). `class HashCodeBuilder implements
    // Builder<Integer>`, in a class that also declares a nested `Builder`, names the same-package
    // INTERFACE — which is why javac compiles commons-lang. Bound to the nested class instead, the
    // interface's `build()` was in no supertype at all, and four classes that implement it were
    // reported for overriding nothing.
    //
    // `None` — one supertype did not resolve — means the hierarchy is incomplete, so we cannot
    // assert "overrides nothing" and skip the WHOLE type.
    let Some(supers) = crate::support::supertypes::binaries_complete(n, bytes, symbols, resolver) else {
        return;
    };
    judge_overrides(&supers, annotated, object_methods, resolver, out);
}

/// Whether each annotated method exists, by name and arity, in the hierarchy of `supers` — judged only
/// when every one of them is fully known.
fn judge_overrides(
    supers: &[String],
    annotated: &[(Node, Node, String)],
    object_methods: &HashSet<String>,
    resolver: &dyn TypeResolver,
    out: &mut Vec<Diagnostic>,
) {
    if supers.is_empty() {
        return; // no explicit supertype (only Object) → an @Override can only mean an Object method;
                // we don't have Object's method table guaranteed, so nothing to assert here safely.
    }
    // Every reachable supertype must be fully resolvable, else the method set is incomplete and a
    // real override could be hiding in an un-indexed base.
    if !supers.iter().all(|s| hierarchy_fully_known(resolver, s)) {
        return;
    }

    // Every method name declared anywhere in the (fully-known) supertype hierarchy, with the parameter
    // counts it is declared with. Because the hierarchy is fully known, a name absent here is
    // DEFINITELY not overridable → a real typo.
    let mut super_methods: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for s in supers {
        crate::support::walk::for_each_supertype(resolver, s, &mut |_bn, cm| {
            for m in &cm.methods {
                super_methods.entry(m.name.clone()).or_default().push(m.params.len());
            }
        });
    }

    for (method, name_node, name) in annotated {
        let overrides = match super_methods.get(name) {
            None => false,
            // Same name: an override unless no declaration takes as many parameters. Covariant
            // returns and erased generic signatures are legal overrides, so arity is all that is
            // compared — and a varargs method, or one of `Object`'s, is not compared at all.
            Some(arities) => {
                let own = parameter_count(*method);
                own.is_none() || object_methods.contains(name) || arities.contains(&own.unwrap_or(0))
            }
        };
        if !overrides {
            out.push(CheckId::OverrideOverridesNothing.at(
                *name_node,
                "Method does not override or implement a method from a supertype",
            ));
        }
    }
}

/// The number of parameters a method declares; `None` for a varargs method, whose arity a caller
/// cannot compare.
fn parameter_count(method: Node) -> Option<usize> {
    let params = method.child_by_field_name("parameters")?;
    let mut c = params.walk();
    let mut count = 0;
    for p in params.named_children(&mut c) {
        match p.kind() {
            "formal_parameter" => count += 1,
            "spread_parameter" => return None,
            _ => {}
        }
    }
    Some(count)
}

/// The `@Override` / `@java.lang.Override` annotation in a method declaration's `modifiers`.
fn override_annotation<'t>(md: Node<'t>, bytes: &[u8]) -> Option<Node<'t>> {
    let mut c = md.walk();
    for ch in md.children(&mut c) {
        if ch.kind() != "modifiers" {
            continue;
        }
        let mut mc = ch.walk();
        for a in ch.children(&mut mc) {
            if matches!(a.kind(), "marker_annotation" | "annotation") {
                if let Some(name) = a.child_by_field_name("name") {
                    if let Ok(t) = name.utf8_text(bytes) {
                        // Simple name (last segment of a possibly-qualified annotation).
                        if t.rsplit('.').next().unwrap_or(t) == "Override" {
                            return Some(a);
                        }
                    }
                }
            }
        }
    }
    None
}

// ── CST helpers ──────────────────────────────────────────────────────────────

fn with_parse(source: &str, f: impl FnOnce(Node) -> Vec<Diagnostic>) -> Vec<Diagnostic> {
    match bennu_java::prelude::parse_java(source) {
        Some(tree) => f(tree.root_node()),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::{ClassFlags, ClassMembers, Import, Member, TypeRef};
    use std::collections::HashMap;
    use std::sync::Arc;

    // Same mock shape as inheritance.rs / finals.rs tests: a `binary → members` map + a
    // `simple → binary` table.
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

    fn cm(
        superclass: Option<&str>,
        ifaces: &[&str],
        methods: Vec<Member>,
        flags: ClassFlags,
    ) -> ClassMembers {
        ClassMembers {
            type_params: Vec::new(),
            superclass: superclass.map(TypeRef::simple),
            interfaces: ifaces.iter().map(|s| TypeRef::simple(*s)).collect(),
            methods,
            fields: Vec::new(),
            flags,
        }
    }

    fn method(name: &str, params: &[&str]) -> Member {
        let params = params.iter().map(|p| TypeRef::simple(p.to_string())).collect();
        Member::method(name, TypeRef::simple("void"), params)
    }

    fn iface_flags() -> ClassFlags {
        let mut f = ClassFlags::default();
        f.is_interface = true;
        f
    }

    fn diags(src: &str, r: &MapResolver) -> Vec<String> {
        inherit_cycle_errors(src, r).into_iter().map(|d| d.message).collect()
    }

    // ── cyclic inheritance ─────────────────────────────────────────────────────

    /// A genuine 2-type cycle: `A extends B`, `B extends A` (both project types, both resolvable).
    #[test]
    fn genuine_two_type_cycle_is_flagged() {
        let mut members = HashMap::new();
        members.insert("com/acme/A".to_string(), cm(Some("com/acme/B"), &[], vec![], ClassFlags::default()));
        members.insert("com/acme/B".to_string(), cm(Some("com/acme/A"), &[], vec![], ClassFlags::default()));
        let simple = [("A", "com/acme/A"), ("B", "com/acme/B")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        // The declared type in-source is `A` (its fqn resolves to com/acme/A via same-file symbols),
        // but we drive the resolver's own supertypes; give the source a matching package.
        let src = "package com.acme; class A extends B {}";
        let d = diags(src, &r);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("Cyclic inheritance") && d[0].contains("`A`"), "{d:?}");
    }

    /// A normal linear hierarchy `A extends B extends Object` does NOT flag.
    #[test]
    fn linear_hierarchy_is_not_flagged() {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cm(None, &[], vec![], ClassFlags::default()));
        members.insert("com/acme/B".to_string(), cm(Some("java/lang/Object"), &[], vec![], ClassFlags::default()));
        members.insert("com/acme/A".to_string(), cm(Some("com/acme/B"), &[], vec![], ClassFlags::default()));
        let simple = [("A", "com/acme/A"), ("B", "com/acme/B"), ("Object", "java/lang/Object")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        assert!(diags("package com.acme; class A extends B {}", &r).is_empty());
    }

    /// A chain through an UNKNOWN type does NOT flag — a cycle can't be proven through an unresolvable
    /// link, even if the source *looks* self-referential via an unindexed base.
    #[test]
    fn cycle_through_unknown_type_is_not_flagged() {
        let mut members = HashMap::new();
        // A extends Mystery (unresolved); Mystery is NOT in the map. No way to close a loop.
        members.insert("com/acme/A".to_string(), cm(Some("com/acme/Mystery"), &[], vec![], ClassFlags::default()));
        let simple = [("A", "com/acme/A")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        assert!(diags("package com.acme; class A extends Mystery {}", &r).is_empty());
    }

    /// Direct self-extension `A extends A` (resolvable) IS a cycle.
    #[test]
    fn direct_self_cycle_is_flagged() {
        let mut members = HashMap::new();
        members.insert("com/acme/A".to_string(), cm(Some("com/acme/A"), &[], vec![], ClassFlags::default()));
        let simple = [("A", "com/acme/A")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        let d = diags("package com.acme; class A extends A {}", &r);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("Cyclic inheritance"), "{d:?}");
    }

    // ── @Override overrides nothing ─────────────────────────────────────────────

    /// `@Override` on a method that really overrides a known supertype method does NOT flag.
    #[test]
    fn override_of_real_supertype_method_is_ok() {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cm(None, &[], vec![], ClassFlags::default()));
        members.insert(
            "com/acme/Base".to_string(),
            cm(Some("java/lang/Object"), &[], vec![method("run", &[])], ClassFlags::default()),
        );
        let simple = [("Base", "com/acme/Base"), ("Object", "java/lang/Object")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        let src = "package com.acme; class X extends Base { @Override public void run() {} }";
        assert!(diags(src, &r).is_empty(), "{:?}", diags(src, &r));
    }

    /// `@Override` on a method whose name exists NOWHERE in a fully-known hierarchy DOES flag.
    #[test]
    fn override_of_absent_method_is_flagged() {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cm(None, &[], vec![], ClassFlags::default()));
        members.insert(
            "com/acme/Base".to_string(),
            cm(Some("java/lang/Object"), &[], vec![method("run", &[])], ClassFlags::default()),
        );
        let simple = [("Base", "com/acme/Base"), ("Object", "java/lang/Object")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        // `runn` is a typo: no `runn` anywhere in {X's supers} = {Base, Object}.
        let src = "package com.acme; class X extends Base { @Override public void runn() {} }";
        let d = diags(src, &r);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("does not override or implement"), "{d:?}");
    }

    /// Same name, but no declaration in the hierarchy takes that many parameters → javac's own error:
    /// `run(int)` is an overload of `run()`, not an override of it. Arity is the one thing compared
    /// (erased generics and covariant returns are legal overrides), so the same arity is left alone.
    #[test]
    fn same_name_different_arity_is_flagged_and_the_same_arity_is_not() {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cm(None, &[], vec![], ClassFlags::default()));
        members.insert(
            "com/acme/Base".to_string(),
            cm(Some("java/lang/Object"), &[], vec![method("run", &[])], ClassFlags::default()),
        );
        let simple = [("Base", "com/acme/Base"), ("Object", "java/lang/Object")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        // run(int) vs Base.run() — an overload, and `@Override` on it is what javac rejects.
        let src = "package com.acme; class X extends Base { @Override public void run(int a) {} }";
        let d = diags(src, &r);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("does not override or implement"), "{d:?}");
        // run() against Base.run() overrides it.
        let ok = "package com.acme; class X extends Base { @Override public void run() {} }";
        assert!(diags(ok, &r).is_empty(), "{:?}", diags(ok, &r));
    }

    /// `@Override` where a supertype is UNRESOLVABLE does NOT flag (conservative).
    #[test]
    fn override_with_unresolvable_supertype_is_not_flagged() {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cm(None, &[], vec![], ClassFlags::default()));
        // Base extends an unindexed `Mystery` → hierarchy not fully known.
        members.insert(
            "com/acme/Base".to_string(),
            cm(Some("com/acme/Mystery"), &[], vec![], ClassFlags::default()),
        );
        let simple = [("Base", "com/acme/Base"), ("Object", "java/lang/Object")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        let src = "package com.acme; class X extends Base { @Override public void whatever() {} }";
        assert!(diags(src, &r).is_empty(), "{:?}", diags(src, &r));
    }

    /// Qualified `@java.lang.Override` is recognised the same as `@Override`.
    #[test]
    fn qualified_override_annotation_is_recognised() {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cm(None, &[], vec![], ClassFlags::default()));
        members.insert(
            "com/acme/Base".to_string(),
            cm(Some("java/lang/Object"), &[], vec![], ClassFlags::default()),
        );
        let simple = [("Base", "com/acme/Base"), ("Object", "java/lang/Object")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        let src = "package com.acme; class X extends Base { @java.lang.Override public void gone() {} }";
        let d = diags(src, &r);
        assert_eq!(d.len(), 1, "{d:?}");
    }

    /// An `@Override` implementing an interface method does NOT flag.
    #[test]
    fn override_implementing_interface_method_is_ok() {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cm(None, &[], vec![], ClassFlags::default()));
        members.insert(
            "com/acme/Task".to_string(),
            cm(None, &[], vec![method("execute", &[])], iface_flags()),
        );
        let simple = [("Task", "com/acme/Task"), ("Object", "java/lang/Object")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        let r = MapResolver { members, simple };
        let src = "package com.acme; class X implements Task { @Override public void execute() {} }";
        assert!(diags(src, &r).is_empty(), "{:?}", diags(src, &r));
    }
}
