//! Parameterized types are **invariant**: a `List<Integer>` is not a `List<Number>` (JLS §4.10.2),
//! and a wildcard argument contains only what its bound admits (§4.5.1) — `List<? extends Number>`
//! holds no `List<String>`, and `List<String>` holds no `List<?>`.
//!
//! The class walk in [`crate::typing::casts`] stops at the erasure, where all of those are fine. This
//! reads the arguments — and only where both sides WRITE them, because that is the only place they
//! are certain:
//!
//!   * the target's arguments are read from its text. The engine's [`TypeRef`] collapses `? extends B`
//!     and `? super B` onto `B` alike, which erases exactly the variance this rule is about;
//!   * the value must be a local or parameter DECLARED with arguments, or a `new C<…>()` that spells
//!     them. A diamond, or a call to a generic method (`Arrays.asList(1, 2)` into a `List<Number>`),
//!     takes its arguments from the target — javac infers them there, so what our inference answers
//!     for the value on its own would be a different, wrong question.
//!
//! Anything unreadable — a type variable, a nested wildcard, an annotated argument, a raw side —
//! leaves the pair unjudged.

use bennu_java::prelude::{
    infer_node_type_cached, is_inferred_type, same_binary_type, seen_as, written_type_ref, FileSymbols, InferCache, TypeRef,
    TypeResolver,
};
use tree_sitter::Node;

use crate::support::nodes::is_primitive;
use crate::support::walk::{hierarchy_fully_known, reaches};

const OBJECT: &str = "java/lang/Object";

/// A value refused, as the two types are written.
pub(crate) struct Refusal {
    pub(crate) found: String,
    pub(crate) expected: String,
}

/// What a judgement reads about the file.
struct Ctx<'a, 't> {
    root: &'a Node<'t>,
    source: &'a str,
    symbols: &'a FileSymbols,
    resolver: &'a dyn TypeResolver,
    cache: &'a InferCache,
}

impl Ctx<'_, '_> {
    fn type_ref(&self, text: &str) -> Option<TypeRef> {
        written_type_ref(self.root, self.source, self.symbols, text.trim(), self.resolver, self.cache)
    }
}

/// The definite refusal of `val` where `target_text` is declared, on type arguments alone.
pub(crate) fn parameterized_mismatch(
    root: &Node,
    source: &str,
    symbols: &FileSymbols,
    target_text: &str,
    val: Node,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
) -> Option<Refusal> {
    let ctx = Ctx { root, source, symbols, resolver, cache };
    let target_text = target_text.trim();
    let arguments = top_level_arguments(target_text)?;
    // What the value is, as certainly as it can be said: written with its arguments, or the declared
    // return type of a call that leaves no choice about it.
    let (value, value_text) = match written_value_type(val, source.as_bytes()) {
        Some(text) => (ctx.type_ref(&text)?, text),
        None => call_value(&ctx, val)?,
    };
    let target = ctx.type_ref(target_text)?;
    if value.dims > 0 || target.dims > 0 || value.type_args.is_empty() {
        return None;
    }
    let seen = seen_as(resolver, &value, &target.binary_name)?;
    if seen.type_args.len() != arguments.len() {
        return None;
    }
    let refused = arguments.iter().zip(&seen.type_args).any(|(written, actual)| contains(written, actual, &ctx) == Some(false));
    refused.then(|| Refusal { found: value_text, expected: target_text.to_string() })
}

/// The definite refusal of `val` passed where a method declares `target` — the same rule for a
/// parameter known by its RESOLVED type, where there is no text to read.
///
/// That costs the wildcards: the engine collapses `? extends B` and `? super B` onto `B`, and flags
/// the result, so a parameter with a wildcard anywhere in it is not judged at all (which is also the
/// safe answer — a wildcard admits more than the bare name says). What is left is the plain case, and
/// the one that matters: `Consumer<String>` handed to a `Consumer<Integer>`. A type variable, an
/// unreadable class and a capture on either side leave the position unjudged, as everywhere here.
pub(crate) fn argument_mismatch(
    root: &Node,
    source: &str,
    symbols: &FileSymbols,
    target: &TypeRef,
    val: Node,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
) -> Option<Refusal> {
    if target.type_args.is_empty() || target.dims > 0 || target.names_a_wildcard() {
        return None;
    }
    let ctx = Ctx { root, source, symbols, resolver, cache };
    let value_text = written_value_type(val, source.as_bytes())?;
    let value = ctx.type_ref(&value_text)?;
    if value.dims > 0 || value.type_args.is_empty() {
        return None;
    }
    let seen = seen_as(resolver, &value, &target.binary_name)?;
    if seen.type_args.len() != target.type_args.len() {
        return None;
    }
    let refused = target
        .type_args
        .iter()
        .zip(&seen.type_args)
        .any(|(expected, actual)| concrete(expected, resolver) && concrete(actual, resolver) && !same_type(expected, actual));
    refused.then(|| Refusal { found: value_text, expected: rendered(target) })
}

/// A resolved type as a message writes it: simple names, arguments in angle brackets.
fn rendered(t: &TypeRef) -> String {
    let name = t.binary_name.rsplit(['/', '$']).next().unwrap_or(&t.binary_name);
    let mut out = name.to_string();
    if !t.type_args.is_empty() {
        out.push('<');
        out.push_str(&t.type_args.iter().map(rendered).collect::<Vec<_>>().join(", "));
        out.push('>');
    }
    out.push_str(&"[]".repeat(t.dims as usize));
    out
}

/// Whether the written argument `written` contains the actual argument `actual` — `None` when it
/// cannot be told.
fn contains(written: &str, actual: &TypeRef, ctx: &Ctx) -> Option<bool> {
    let resolver = ctx.resolver;
    let Some(wildcard) = written.strip_prefix('?') else {
        let expected = ctx.type_ref(written)?;
        if !concrete(&expected, resolver) {
            return None;
        }
        if actual.wildcard {
            return Some(false); // a capture is never a type anyone can name
        }
        return concrete(actual, resolver).then(|| same_type(&expected, actual));
    };
    let wildcard = wildcard.trim();
    if wildcard.is_empty() {
        return Some(true);
    }
    let (upper, bound_text) = match (wildcard.strip_prefix("extends"), wildcard.strip_prefix("super")) {
        (Some(bound), _) => (true, bound),
        (_, Some(bound)) => (false, bound),
        _ => return None,
    };
    let bound = ctx.type_ref(bound_text)?;
    let flat = |t: &TypeRef| t.dims == 0 && t.type_args.is_empty() && concrete(t, resolver);
    if !flat(&bound) || !flat(actual) {
        return None;
    }
    let (sub, sup) = if upper { (actual, &bound) } else { (&bound, actual) };
    if same_binary_type(&sub.binary_name, &sup.binary_name) || sup.binary_name == OBJECT {
        return Some(true);
    }
    hierarchy_fully_known(resolver, &sub.binary_name).then(|| reaches(resolver, &sub.binary_name, &sup.binary_name))
}

/// The written type of a value that spells its arguments: a local or parameter declared with them,
/// or a `new C<…>()` — never a diamond, a call, or a field (see the module doc).
fn written_value_type(val: Node, bytes: &[u8]) -> Option<String> {
    match val.kind() {
        "identifier" => {
            let name = val.utf8_text(bytes).ok()?;
            let text = crate::support::scopes::declared_type_text(val, name, bytes, false)?;
            (!is_inferred_type(&text) && top_level_arguments(&text).is_some()).then_some(text)
        }
        "object_creation_expression" if !crate::support::nodes::is_qualified_creation(val) => {
            let ty = val.child_by_field_name("type").filter(|t| t.kind() == "generic_type")?;
            let text = ty.utf8_text(bytes).ok()?.to_string();
            top_level_arguments(&text).is_some().then_some(text)
        }
        "parenthesized_expression" => written_value_type(val.named_child(0)?, bytes),
        _ => None,
    }
}

/// A call whose result type is **declared**, not inferred: `repository.findAll()` where the one method
/// of that name and arity has no type parameter of its own, so its return type is what the method
/// says, with the receiver's arguments put in. That is as certain as a local's written type —
/// unlike `Arrays.asList(1, 2)`, whose arguments javac takes from where the value is going (see the
/// module doc), which is why a generic method, an overload set that disagrees, a varargs method and a
/// hierarchy that is not fully known are all left unjudged.
///
/// Returns the type and its rendering for the message.
fn call_value(ctx: &Ctx, val: Node) -> Option<(TypeRef, String)> {
    if val.kind() != "method_invocation" {
        return None;
    }
    let bytes = ctx.source.as_bytes();
    let receiver = val.child_by_field_name("object")?;
    let name = val.child_by_field_name("name")?.utf8_text(bytes).ok()?;
    let argc = val.child_by_field_name("arguments")?.named_child_count();
    let owner = infer_node_type_cached(ctx.root, ctx.source, ctx.symbols, &receiver, ctx.resolver, ctx.cache)?;
    if owner.dims > 0 {
        return None;
    }
    let found = ctx.cache.resolve_methods(ctx.resolver, &owner.binary_name, name);
    // Every candidate must be a method of exactly this arity: a different one may be varargs, and an
    // unread supertype may add an overload.
    if !found.complete || found.candidates.is_empty() || found.candidates.iter().any(|m| m.params.len() != argc) {
        return None;
    }
    let first = &found.candidates[0];
    if found.candidates.iter().any(|m| m.return_type != first.return_type || !m.method_type_params().is_empty()) {
        return None;
    }
    let value = infer_node_type_cached(ctx.root, ctx.source, ctx.symbols, &val, ctx.resolver, ctx.cache)?;
    (!value.type_args.is_empty() && value.dims == 0).then(|| {
        let text = rendered(&value);
        (value, text)
    })
}

/// The arguments of a written `C<A, B<X>>`, split at the top level. `None` for a diamond, for no
/// `<…>`, and for anything whose arguments do not close the text (`Outer<A>.Inner`, `List<A>[]`).
fn top_level_arguments(text: &str) -> Option<Vec<String>> {
    let open = text.find('<')?;
    let inner = text.strip_suffix('>')?.get(open + 1..)?;
    let mut args = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, ch) in inner.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ',' if depth == 0 => {
                args.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    args.push(inner[start..].trim().to_string());
    (depth == 0 && args.iter().all(|a| !a.is_empty() && !a.starts_with('@'))).then_some(args)
}

/// A type every argument can be compared on: a readable class (or a primitive array), never a type
/// variable or a capture, at any depth.
fn concrete(t: &TypeRef, resolver: &dyn TypeResolver) -> bool {
    let name = t.binary_name.as_str();
    let readable = (is_primitive(name) && t.dims > 0) || (name.contains('/') && resolver.members_of(name).is_some());
    !t.names_a_wildcard() && readable && t.type_args.iter().all(|a| concrete(a, resolver))
}

fn same_type(a: &TypeRef, b: &TypeRef) -> bool {
    a.dims == b.dims
        && same_binary_type(&a.binary_name, &b.binary_name)
        && a.type_args.len() == b.type_args.len()
        && a.type_args.iter().zip(&b.type_args).all(|(x, y)| same_type(x, y))
}

#[cfg(test)]
mod tests {
    use bennu_java::prelude::{ClassFlags, ClassMembers, Import, Member, TypeRef, TypeResolver};
    use std::collections::HashMap;
    use std::sync::Arc;

    struct Resolver {
        members: HashMap<String, ClassMembers>,
        simple: HashMap<String, String>,
    }

    impl TypeResolver for Resolver {
        fn members_of(&self, binary: &str) -> Option<Arc<ClassMembers>> {
            self.members.get(binary).cloned().map(Arc::new)
        }
        fn resolve_simple_name(&self, name: &str, _imports: &[Import]) -> Option<String> {
            self.simple.get(name).cloned()
        }
    }

    fn class(superclass: Option<&str>, interfaces: Vec<TypeRef>, type_params: &[&str], interface: bool) -> ClassMembers {
        ClassMembers {
            type_params: type_params.iter().map(|p| p.to_string()).collect(),
            superclass: superclass.map(TypeRef::simple),
            interfaces,
            methods: Vec::new(),
            fields: Vec::new(),
            flags: ClassFlags { is_interface: interface, ..ClassFlags::default() },
        }
    }

    fn of(binary: &str, argument: &str) -> TypeRef {
        TypeRef { type_args: vec![TypeRef::simple(argument)], ..TypeRef::simple(binary) }
    }

    /// `Integer extends Number`; `ArrayList<E> implements List<E> extends Collection<E>`.
    fn resolver() -> Resolver {
        let object = "java/lang/Object";
        let mut members = HashMap::new();
        members.insert(object.to_string(), class(None, vec![], &[], false));
        members.insert("java/lang/String".to_string(), class(Some(object), vec![], &[], false));
        members.insert("java/lang/Number".to_string(), class(Some(object), vec![], &[], false));
        members.insert("java/lang/Integer".to_string(), class(Some("java/lang/Number"), vec![], &[], false));
        members.insert("java/util/Collection".to_string(), class(None, vec![], &["E"], true));
        members.insert("java/util/List".to_string(), class(None, vec![of("java/util/Collection", "E")], &["E"], true));
        members.insert("java/util/ArrayList".to_string(), class(Some(object), vec![of("java/util/List", "E")], &["E"], false));
        // A repository: one method declared to return `List<Integer>`, a generic one, and an overloaded pair.
        let ints = of("java/util/List", "java/lang/Integer");
        let mut repo = class(None, vec![], &[], true);
        repo.methods = vec![
            Member::method("ints", ints.clone(), vec![]),
            Member::method("pick", ints.clone(), vec![]).sig("<T> List<T> pick()"),
            Member::method("twice", ints.clone(), vec![]),
            Member::method("twice", of("java/util/List", "java/lang/String"), vec![]),
        ];
        members.insert("com/acme/Repo".to_string(), repo);
        let simple = ["Object", "String", "Number", "Integer"]
            .iter()
            .map(|s| (s.to_string(), format!("java/lang/{s}")))
            .chain(["Collection", "List", "ArrayList"].iter().map(|s| (s.to_string(), format!("java/util/{s}"))))
            .chain([("Repo".to_string(), "com/acme/Repo".to_string())])
            .collect();
        Resolver { members, simple }
    }

    fn diags(src: &str) -> Vec<String> {
        crate::typing::casts::type_compat_errors(src, &resolver()).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn a_list_of_a_subtype_is_not_a_list_of_its_supertype() {
        let d = diags("class C { void m(List<Integer> ints) { List<Number> numbers = ints; } }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`List<Integer>` cannot be assigned to `List<Number>`"), "{d:?}");
    }

    #[test]
    fn a_creation_spelling_other_arguments_is_flagged_through_the_supertype() {
        let d = diags("class C { void m() { Collection<Object> objects = new ArrayList<String>(); } }");
        assert_eq!(d.len(), 1, "{d:?}");
    }

    #[test]
    fn a_wildcard_holds_only_what_its_bound_admits() {
        assert_eq!(diags("class C { void m(List<String> s) { List<? extends Number> n = s; } }").len(), 1);
        assert_eq!(diags("class C { void m(List<?> any) { List<String> s = any; } }").len(), 1);
        assert_eq!(diags("class C { List<Object> m(List<String> s) { return s; } }").len(), 1);
    }

    /// What a call returns is what the method DECLARES: a `List<Integer>` handed back as a `List<Number>` is
    /// the same mistake as the local that holds it, and javac refuses it.
    #[test]
    fn a_call_declared_to_return_other_arguments_is_flagged() {
        let d = diags("class C { List<Number> m(Repo r) { return r.ints(); } }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`List<Integer>` cannot be returned as `List<Number>`"), "{d:?}");
        assert_eq!(diags("class C { void m(Repo r) { List<Number> n = r.ints(); } }").len(), 1);
    }

    #[test]
    fn a_call_with_the_same_arguments_a_wildcard_or_a_raw_target_is_fine() {
        let src = "class C { List<Integer> a(Repo r) { return r.ints(); } List<? extends Number> b(Repo r) { return r.ints(); } \n                   List<?> c(Repo r) { return r.ints(); } List d(Repo r) { return r.ints(); } Collection<Integer> e(Repo r) { return r.ints(); } }";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    /// Where javac takes the arguments from the target — a generic method — or the answer is not unique, nothing is said.
    #[test]
    fn a_generic_method_an_ambiguous_overload_and_an_unread_receiver_are_left_alone() {
        assert!(diags("class C { List<Number> m(Repo r) { return r.pick(); } }").is_empty());
        assert!(diags("class C { List<Number> m(Repo r) { return r.twice(); } }").is_empty());
        assert!(diags("class C { List<Number> m(Unknown u) { return u.ints(); } }").is_empty());
    }

    #[test]
    fn wildcards_diamonds_raw_types_and_same_arguments_are_ok() {
        let src = "class C { void m(List<String> s, List<Number> nums) { \
                   List<? extends Object> a = s; List<?> b = s; List<? super Integer> c = nums; \
                   List<Number> d = new ArrayList<>(); Collection<String> e = new ArrayList<String>(); List f = s; } }";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }
}
