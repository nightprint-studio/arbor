//! Incompatible override return-type diagnostics (resolver-backed).
//!
//! When a method overrides a supertype method, its return type must be either the SAME type or a
//! subtype (covariant return, JLS §8.4.8.3). A method that matches an inherited method by name **and**
//! erased parameter types but returns an UNRELATED reference type — `String get()` overriding
//! `Number get()` — is a compile error ("return type is incompatible with …").
//!
//! This is the case [`crate::hierarchy::inherit_cycle`]'s `@Override`-overrides-nothing check deliberately leaves
//! alone: there, a name match of any arity is treated as "might override" and SKIPPED, precisely so a
//! legal covariant override is never mis-flagged. Here we take the opposite, equally-conservative
//! stance — we flag ONLY a signature that DEFINITELY overrides (same name + same erased params, the
//! [`crate::flow::finals`] `final_override` matching) yet whose return type DEFINITELY isn't covariant.
//!
//! PARAMOUNT — never a false positive. We flag ONLY when EVERY guard holds:
//!   * the method matches a supertype method by name + erased parameter types (a real override, never
//!     an overload);
//!   * BOTH return types resolve to concrete reference classes with FULLY-KNOWN hierarchies (a
//!     primitive/`void`, a type variable, an array, or any unresolved return → SKIP);
//!   * the overriding return type does NOT reach (isn't a subtype of) the overridden return type.
//! Anything uncertain — generics erased to a shared bound, an un-indexed supertype, a widening we
//! can't confirm — is skipped rather than risk a wrong report.

use std::collections::HashMap;

use bennu_java::prelude::{FileSymbols, MemberKind, TypeResolver, Visibility};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::hierarchy::obligations::{declared_returns, indexed_returns, returns_incompatible, Returns};
use crate::support::method_sig::{member_param_binaries, method_param_binaries};
use crate::support::nodes::{has_keyword, simple_name, text};
use crate::support::walk::for_each_supertype;

/// Flag every method whose return type is an illegal (non-covariant) override of an inherited method.
pub fn override_return_errors_in(
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for &n in nodes {
        // Supertypes to scan: the explicit `extends` (if resolvable) + every `implements` interface. We do
        // NOT seed `java/lang/Object` — its methods (`toString`/`equals`/…) are the covariant-legal cases a
        // real override wants; only a declared supertype gives us a return type worth comparing. Resolved AT
        // the declaration, so a name written inside it is read in that type's scope. Any shape that can
        // override — class, enum, record, interface, anonymous class — is asked the same way.
        if let Some((supers, body)) = crate::support::supertypes::override_site(n, bytes, symbols, resolver) {
            check_body(&supers, body, bytes, symbols, resolver, &mut out);
        }
    }
    out
}

/// Judge each method of `body` against what the hierarchies of `supers` declare.
fn check_body(
    supers: &[String],
    body: Node,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    out: &mut Vec<Diagnostic>,
) {
    if supers.is_empty() {
        return;
    }

    // name → the set of (erased params, return binary) of overridable supertype methods.
    let mut inherited: HashMap<String, Vec<(Vec<String>, Returns)>> = HashMap::new();
    for sup in supers {
        for_each_supertype(resolver, sup, &mut |_bn, cm| {
            for m in &cm.methods {
                let overridable = m.kind == MemberKind::Method
                    && !m.is_static
                    && m.visibility != Visibility::Private
                    && m.name != "<init>"
                    && m.name != "<clinit>";
                if overridable {
                    let params = member_param_binaries(m);
                    inherited
                        .entry(m.name.clone())
                        .or_default()
                        .push((params, indexed_returns(m, resolver)));
                }
            }
        });
    }
    if inherited.is_empty() {
        return;
    }

    for m in crate::support::supertypes::declared_methods(body) {
        if has_keyword(m, bytes, "static") || has_keyword(m, bytes, "private") {
            continue; // static / private methods don't override
        }
        let Some(name_node) = m.child_by_field_name("name") else { continue };
        let Some(name) = text(name_node, bytes) else { continue };
        let Some(candidates) = inherited.get(&name) else { continue };
        let Some(params) = method_param_binaries(m, bytes, symbols, resolver) else { continue };

        // SKIP unless the overriding method's own return type is one we can compare.
        let sub_ret = declared_returns(m, bytes, symbols, resolver);
        if sub_ret == Returns::Unknown {
            continue;
        }

        for (super_params, super_ret) in candidates {
            if *super_params != params {
                continue; // different signature → an overload, not this override
            }
            // `int produce()` over `Object produce()` is as wrong as `String` over `Number`: a
            // primitive is no subtype of anything, and overriding does not box.
            if returns_incompatible(&sub_ret, super_ret, resolver) {
                out.push(err(
                    format!(
                        "Return type `{}` is not compatible with the overridden method's `{}`",
                        describe(&sub_ret),
                        describe(super_ret)
                    ),
                    name_node,
                ));
                break; // one report per method is enough
            }
        }
    }
}

/// A return type as the message names it.
fn describe(returns: &Returns) -> &str {
    match returns {
        Returns::Void => "void",
        Returns::Primitive(p) => p,
        Returns::Reference(b) => simple_name(b),
        Returns::Unknown => "?",
    }
}

/// The erased binary names of a method's parameter types. `None` (skip the method) if any parameter
/// type can't be resolved, or the method is varargs. Mirrors `finals::method_param_binaries`.
fn err(message: String, node: Node) -> Diagnostic {
    crate::engine::check_id::CheckId::CovariantReturn.at(node, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::{ClassFlags, ClassMembers, Import, Member, TypeRef};
    use std::collections::HashMap;
    use std::sync::Arc;
    use tree_sitter::Parser;

    struct MapResolver {
        members: HashMap<String, ClassMembers>,
        simple: HashMap<String, String>,
    }
    impl TypeResolver for MapResolver {
        fn members_of(&self, binary: &str) -> Option<Arc<ClassMembers>> {
            self.members.get(binary).cloned().map(Arc::new)
        }
        fn resolve_simple_name(&self, name: &str, _i: &[Import]) -> Option<String> {
            self.simple.get(name).cloned()
        }
    }

    /// A method returning `ret` (binary name), no params (or the given param binaries).
    fn method(name: &str, ret: &str, params: &[&str]) -> Member {
        let params = params.iter().map(|p| TypeRef::simple(p.to_string())).collect();
        Member::method(name, TypeRef::simple(ret.to_string()), params)
    }

    fn cls(superclass: Option<&str>, methods: Vec<Member>) -> ClassMembers {
        ClassMembers {
            type_params: Vec::new(),
            superclass: superclass.map(TypeRef::simple),
            interfaces: Vec::new(),
            methods,
            fields: Vec::new(),
            flags: ClassFlags::default(),
        }
    }

    /// Object; `Number`; `String` and `Integer` (both subtypes of Object, `Integer` a subtype of
    /// `Number`); a `NumericBase` with `Number getValue()`; a `Producer` interface with `Object make()`.
    fn resolver() -> MapResolver {
        let mut members = HashMap::new();
        members.insert("java/lang/Object".to_string(), cls(None, vec![]));
        members.insert("java/lang/Number".to_string(), cls(Some("java/lang/Object"), vec![]));
        members.insert("java/lang/String".to_string(), cls(Some("java/lang/Object"), vec![]));
        members.insert("java/lang/Integer".to_string(), cls(Some("java/lang/Number"), vec![]));
        members.insert(
            "com/acme/NumericBase".to_string(),
            cls(Some("java/lang/Object"), vec![method("getValue", "java/lang/Number", &[])]),
        );
        let mut producer = cls(Some("java/lang/Object"), vec![method("make", "java/lang/Object", &[])]);
        producer.flags.is_interface = true;
        members.insert("com/acme/Producer".to_string(), producer);
        let simple = [
            ("Object", "java/lang/Object"),
            ("Number", "java/lang/Number"),
            ("String", "java/lang/String"),
            ("Integer", "java/lang/Integer"),
            ("NumericBase", "com/acme/NumericBase"),
            ("Producer", "com/acme/Producer"),
        ]
        .into_iter()
        .map(|(s, b)| (s.to_string(), b.to_string()))
        .collect();
        MapResolver { members, simple }
    }

    fn diags(src: &str) -> Vec<String> {
        let symbols = bennu_java::prelude::extract_symbols(src);
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_java::LANGUAGE.into()).unwrap();
        let tree = parser.parse(src, None).unwrap();
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        override_return_errors_in(&nodes, src, &symbols, &resolver())
            .into_iter()
            .map(|d| d.message)
            .collect()
    }

    // ── positives ──────────────────────────────────────────────────────────────

    #[test]
    fn unrelated_covariant_return_is_flagged() {
        // `String getValue()` overriding `Number getValue()` — String is not a subtype of Number.
        let d = diags("class X extends NumericBase { public String getValue() { return \"\"; } }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("String") && d[0].contains("Number"), "{d:?}");
    }

    /// A record, an enum, an anonymous class and an interface override like a class does: a return type that
    /// is no longer the inherited one is an error in each of them (and a legal one is not).
    #[test]
    fn records_enums_anonymous_classes_and_interfaces_are_judged_too() {
        assert_eq!(diags("record R(int a) implements Producer { public int make() { return 0; } }").len(), 1);
        assert_eq!(diags("enum E implements Producer { A; public int make() { return 0; } }").len(), 1);
        assert_eq!(diags("class X { Object o = new Producer() { public int make() { return 0; } }; }").len(), 1);
        assert_eq!(diags("interface I extends Producer { int make(); }").len(), 1);

        assert!(diags("record R(int a) implements Producer { public String make() { return \"\"; } }").is_empty());
        assert!(diags("enum E implements Producer { A; public String make() { return \"\"; } }").is_empty());
        assert!(diags("class X { Object o = new Producer() { public String make() { return \"\"; } }; }").is_empty());
        assert!(diags("interface I extends Producer { String make(); }").is_empty());
    }

    // ── negatives (must NEVER flag) ────────────────────────────────────────────

    #[test]
    fn legal_covariant_return_is_ok() {
        // `Integer getValue()` overriding `Number getValue()` — Integer IS-A Number → legal covariance.
        assert!(diags("class X extends NumericBase { public Integer getValue() { return 0; } }").is_empty());
    }

    #[test]
    fn identical_return_is_ok() {
        assert!(diags("class X extends NumericBase { public Number getValue() { return 0; } }").is_empty());
    }

    #[test]
    fn covariant_interface_return_is_ok() {
        // `String make()` implementing `Object make()` — String IS-A Object → legal.
        assert!(diags("class X implements Producer { public String make() { return \"\"; } }").is_empty());
    }

    #[test]
    fn different_params_is_an_overload_not_flagged() {
        // `String getValue(int i)` is a different signature than `Number getValue()` → overload, legal.
        let src = "class X extends NumericBase { public String getValue(int i) { return \"\"; } }";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn unresolved_supertype_is_not_flagged() {
        assert!(diags("class X extends Mystery { public String getValue() { return \"\"; } }").is_empty());
    }

    /// `void` or a primitive where the overridden method returns a reference is as incompatible as an
    /// unrelated class: nothing converts between them, and an override does not box.
    #[test]
    fn a_void_or_primitive_over_a_reference_return_is_flagged() {
        assert_eq!(diags("class X extends NumericBase { public void getValue() {} }").len(), 1);
        assert_eq!(diags("class X extends NumericBase { public int getValue() { return 0; } }").len(), 1);
    }

    #[test]
    fn static_method_is_not_an_override() {
        assert!(diags("class X extends NumericBase { public static String getValue() { return \"\"; } }").is_empty());
    }
}
