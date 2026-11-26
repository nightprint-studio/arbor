//! Lombok's `@Delegate`, expanded: the methods it forwards, as members of the type that carries it.
//!
//! `@Delegate` on a field (or on a method with no parameters) copies every public instance method of
//! that member's TYPE onto the owner. The index is built from the owner's own source, where those
//! methods are not written — so until now the owner could only say "my member list is incomplete"
//! (`has_hidden_members`), which silenced the "no such method" check and offered nothing in
//! completion or go-to.
//!
//! Here the question the index could not ask while it was being built is asked afterwards, of a
//! resolver that can answer it: what does the field's type declare, through its supertypes, with its
//! type arguments bound (`ArrayList<String>.add(E)` is `add(String)`)?
//!
//! The rules are Lombok's:
//! * only `public` instance methods, none of `Object`'s;
//! * `types = {A.class, …}` narrows it to those types' methods; no `types` means the member's own type;
//! * `excludes = {B.class, …}` removes every method of those types, by name and parameter types;
//! * a method the owner declares itself is not forwarded — the written one stays.
//!
//! **Only a complete answer is acted on.** If a named type does not resolve, or a hierarchy cannot be
//! read to its top, the owner keeps saying its list is incomplete and nothing is concluded from it: a
//! half-expanded list would make the missing half look deliberate.

use std::collections::HashSet;

use crate::hierarchy::{seen_as, substitute, walk};
use crate::seam::{ClassMembers, Member, MemberKind, TypeRef, TypeResolver, Visibility};

/// `owner` with the methods its `@Delegate`s forward, or `None` when it has none to expand (nothing
/// to do) — see the module docs for when `has_hidden_members` is cleared.
pub fn expand_delegates(resolver: &dyn TypeResolver, owner: &ClassMembers) -> Option<ClassMembers> {
    if !owner.flags.has_hidden_members {
        return None;
    }
    let sources: Vec<&Member> = owner
        .fields
        .iter()
        .chain(owner.methods.iter().filter(|m| m.params.is_empty() && m.kind == MemberKind::Method))
        .filter(|m| m.annotations.iter().any(|a| a.name == "Delegate"))
        .collect();
    if sources.is_empty() {
        return None;
    }

    let mut complete = true;
    let mut added: Vec<Member> = Vec::new();
    let mut taken: HashSet<(String, Vec<String>)> = owner.methods.iter().map(signature).collect();
    for source in sources {
        let Some(ann) = source.annotations.iter().find(|a| a.name == "Delegate") else { continue };
        let named = |key: &str| ann.args.iter().find(|(k, _)| k == key).map(|(_, v)| class_literals(v));
        let own_type = &source.return_type;

        let targets: Vec<TypeRef> = match named("types") {
            None => vec![own_type.clone()],
            Some(literals) => literals
                .iter()
                .filter_map(|l| {
                    let found = binary_of(resolver, l).map(|b| seen_as(resolver, own_type, &b).unwrap_or_else(|| TypeRef::simple(b)));
                    complete &= found.is_some();
                    found
                })
                .collect(),
        };
        let mut excluded: HashSet<(String, Vec<String>)> = HashSet::new();
        for literal in named("excludes").unwrap_or_default() {
            match binary_of(resolver, &literal) {
                Some(b) => {
                    let (surface, ok) = surface_of(resolver, &seen_as(resolver, own_type, &b).unwrap_or_else(|| TypeRef::simple(b)), false);
                    complete &= ok;
                    excluded.extend(surface.iter().map(signature));
                }
                None => complete = false,
            }
        }

        for target in &targets {
            let (surface, ok) = surface_of(resolver, target, true);
            complete &= ok;
            for m in surface {
                let key = signature(&m);
                if excluded.contains(&key) || !taken.insert(key) {
                    continue;
                }
                added.push(m);
            }
        }
    }

    let mut out = owner.clone();
    out.methods.extend(added);
    // Complete, so what is here is the whole list; otherwise the honest answer stays "not all of it".
    out.flags.has_hidden_members = !complete;
    Some(out)
}

/// A method's identity for "already there": its name and its parameter types, by binary name.
fn signature(m: &Member) -> (String, Vec<String>) {
    (m.name.clone(), m.params.iter().map(|p| format!("{}{}", p.binary_name, "[]".repeat(p.dims as usize))).collect())
}

/// The public instance methods `ty` offers through its whole hierarchy, type arguments bound; and
/// whether the hierarchy was read to its top. `forwardable` drops what Lombok never forwards.
fn surface_of(resolver: &dyn TypeResolver, ty: &TypeRef, forwardable: bool) -> (Vec<Member>, bool) {
    let mut out: Vec<Member> = Vec::new();
    let walked = walk::<()>(resolver, ty, |a| {
        if a.ty.binary_name == "java/lang/Object" {
            return None;
        }
        for m in &a.members.methods {
            if m.kind != MemberKind::Method || m.is_static || m.name.starts_with('<') {
                continue;
            }
            if forwardable && m.visibility != Visibility::Public {
                continue;
            }
            let (params, args) = (&a.members.type_params, &a.ty.type_args);
            let mut bound = m.clone();
            bound.params = m.params.iter().map(|p| substitute(p, params, args)).collect();
            bound.return_type = substitute(&m.return_type, params, args);
            // An interface method that is abstract there is a plain method here: the owner writes it.
            bound.is_abstract = false;
            bound.is_default = false;
            bound.annotations = Vec::new();
            out.push(bound);
        }
        None
    });
    (out, walked.complete)
}

/// The class literals written in an annotation value: `A.class`, `{A.class, b.C.class}`.
fn class_literals(value: &str) -> Vec<String> {
    value
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .split(',')
        .filter_map(|part| part.trim().strip_suffix(".class").map(|n| n.trim().to_string()))
        .filter(|n| !n.is_empty())
        .collect()
}

/// The binary name a class literal written in the owner's source stands for.
///
/// A qualified one is exact. A bare one is looked up by the resolver's simple-name table, which holds
/// the project's own types and `java.lang`; anything else would need the owner's imports, which a
/// member list does not carry — it answers `None`, and the expansion stays incomplete.
fn binary_of(resolver: &dyn TypeResolver, literal: &str) -> Option<String> {
    if literal.contains('.') {
        let binary = literal.replace('.', "/");
        return resolver.members_of(&binary).is_some().then_some(binary);
    }
    resolver.resolve_simple_name(literal, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbols::Annotation;
    use std::collections::HashMap;
    use std::sync::Arc;

    struct Types(HashMap<String, Arc<ClassMembers>>);

    impl TypeResolver for Types {
        fn members_of(&self, binary: &str) -> Option<Arc<ClassMembers>> {
            self.0.get(binary).cloned()
        }
        fn resolve_simple_name(&self, name: &str, _imports: &[crate::symbols::Import]) -> Option<String> {
            self.0.keys().find(|k| k.rsplit('/').next() == Some(name)).cloned()
        }
    }

    fn ty(name: &str) -> TypeRef {
        TypeRef::simple(name)
    }

    fn generic(name: &str, arg: &str) -> TypeRef {
        TypeRef { type_args: vec![ty(arg)], ..ty(name) }
    }

    fn class(methods: Vec<Member>, interfaces: Vec<TypeRef>, params: &[&str]) -> ClassMembers {
        ClassMembers {
            superclass: None,
            interfaces,
            methods,
            fields: Vec::new(),
            flags: Default::default(),
            type_params: params.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn method(name: &str, params: Vec<TypeRef>) -> Member {
        Member::method(name, ty("void"), params)
    }

    fn delegate(args: &[(&str, &str)]) -> Annotation {
        Annotation {
            name: "Delegate".into(),
            qualified: "lombok.experimental.Delegate".into(),
            start: 0,
            end: 0,
            strings: Vec::new(),
            args: args.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            positional: Vec::new(),
        }
    }

    /// An owner with one `@Delegate` field of `field_type`.
    fn owner(field_type: TypeRef, args: &[(&str, &str)], own: Vec<Member>) -> ClassMembers {
        let mut field = Member::method("items", field_type, Vec::new());
        field.kind = MemberKind::Field;
        field.annotations = vec![delegate(args)];
        let mut o = class(own, Vec::new(), &[]);
        o.fields = vec![field];
        o.flags.has_hidden_members = true;
        o
    }

    fn world() -> Types {
        let mut m: HashMap<String, Arc<ClassMembers>> = HashMap::new();
        // `Coll<E>` with `add(E)`, and `Lst<E> extends Coll<E>` adding `get(int)` and a package-private one.
        let mut hidden = method("secret", vec![]);
        hidden.visibility = Visibility::Package;
        let mut statik = method("of", vec![]);
        statik.is_static = true;
        m.insert("p/Coll".into(), Arc::new(class(vec![method("add", vec![ty("E")]), method("size", vec![])], vec![], &["E"])));
        m.insert(
            "p/Lst".into(),
            Arc::new(class(vec![method("get", vec![ty("int")]), hidden, statik], vec![generic("p/Coll", "E")], &["E"])),
        );
        m.insert("p/Greeter".into(), Arc::new(class(vec![method("greet", vec![ty("java/lang/String")])], vec![], &[])));
        m.insert("p/Skipped".into(), Arc::new(class(vec![method("size", vec![])], vec![], &[])));
        m.insert("java/lang/Object".into(), Arc::new(class(vec![method("hashCode", vec![])], vec![], &[])));
        Types(m)
    }

    fn names(m: &ClassMembers) -> Vec<String> {
        let mut v: Vec<String> = m.methods.iter().map(|x| x.name.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn the_public_instance_methods_of_the_whole_hierarchy_arrive_with_their_arguments_bound() {
        let r = world();
        let out = expand_delegates(&r, &owner(generic("p/Lst", "java/lang/String"), &[], vec![])).expect("expanded");
        assert_eq!(names(&out), ["add", "get", "size"]);
        let add = out.methods.iter().find(|m| m.name == "add").unwrap();
        assert_eq!(add.params[0].binary_name, "java/lang/String", "E is bound to what the field says");
        assert!(!out.flags.has_hidden_members, "the list is whole now");
    }

    #[test]
    fn what_lombok_never_forwards_stays_out() {
        let r = world();
        let out = expand_delegates(&r, &owner(generic("p/Lst", "java/lang/String"), &[], vec![])).unwrap();
        let n = names(&out);
        assert!(!n.contains(&"secret".to_string()) && !n.contains(&"of".to_string()) && !n.contains(&"hashCode".to_string()), "{n:?}");
    }

    #[test]
    fn a_method_the_owner_writes_is_not_forwarded_over() {
        let r = world();
        let out = expand_delegates(&r, &owner(ty("p/Greeter"), &[], vec![method("greet", vec![ty("java/lang/String")])])).unwrap();
        assert_eq!(out.methods.iter().filter(|m| m.name == "greet").count(), 1);
    }

    #[test]
    fn types_narrows_and_excludes_removes_by_signature() {
        let r = world();
        let narrowed = expand_delegates(&r, &owner(generic("p/Lst", "java/lang/String"), &[("types", "Coll.class")], vec![])).unwrap();
        assert_eq!(names(&narrowed), ["add", "size"]);
        let excluding = expand_delegates(&r, &owner(generic("p/Lst", "java/lang/String"), &[("excludes", "{Skipped.class}")], vec![])).unwrap();
        assert_eq!(names(&excluding), ["add", "get"]);
    }

    #[test]
    fn a_type_that_does_not_resolve_keeps_the_list_marked_incomplete() {
        let r = world();
        let missing = expand_delegates(&r, &owner(ty("p/Nowhere"), &[], vec![])).unwrap();
        assert!(missing.flags.has_hidden_members);
        let unnamed = expand_delegates(&r, &owner(ty("p/Greeter"), &[("types", "Unknown.class")], vec![])).unwrap();
        assert!(unnamed.flags.has_hidden_members);
    }

    #[test]
    fn a_class_with_nothing_to_expand_is_left_alone() {
        let r = world();
        let mut plain = class(vec![method("run", vec![])], vec![], &[]);
        assert!(expand_delegates(&r, &plain).is_none());
        // Hidden for another reason (a builder's setters): no `@Delegate` member, nothing to do.
        plain.flags.has_hidden_members = true;
        assert!(expand_delegates(&r, &plain).is_none());
    }

    #[test]
    fn a_delegate_on_a_method_without_parameters_counts_like_one_on_a_field() {
        let r = world();
        let mut o = class(vec![], vec![], &[]);
        let mut getter = Member::method("audit", ty("p/Greeter"), vec![]);
        getter.annotations = vec![delegate(&[])];
        o.methods.push(getter);
        o.flags.has_hidden_members = true;
        let out = expand_delegates(&r, &o).unwrap();
        assert!(names(&out).contains(&"greet".to_string()));
    }

    #[test]
    fn class_literals_are_read_alone_or_in_braces() {
        assert_eq!(class_literals("A.class"), ["A"]);
        assert_eq!(class_literals("{ A.class , b.C.class }"), ["A", "b.C"]);
        assert!(class_literals("not a literal").is_empty());
    }
}
