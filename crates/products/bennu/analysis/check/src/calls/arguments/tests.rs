use super::*;
use bennu_java::prelude::{ClassFlags, ClassMembers, Import, Member};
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
    fn resolve_simple_name(&self, name: &str, _i: &[Import]) -> Option<String> {
        self.simple.get(name).cloned()
    }
}

fn method(name: &str, params: &[&str]) -> Member {
    let params = params.iter().map(|p| TypeRef::simple(p.to_string())).collect();
    Member::method(name, TypeRef::simple("void"), params)
}

fn returning(name: &str, params: &[&str], ret: TypeRef) -> Member {
    let mut m = method(name, params);
    m.return_type = ret;
    m
}

fn generic(binary: &str, args: &[&str]) -> TypeRef {
    TypeRef {
        type_args: args.iter().map(|a| TypeRef::simple(a.to_string())).collect(),
        ..TypeRef::simple(binary)
    }
}

fn cls(methods: Vec<Member>) -> ClassMembers {
    ClassMembers {
        type_params: Vec::new(),
        superclass: Some(TypeRef::simple("java/lang/Object")),
        interfaces: Vec::new(),
        methods,
        fields: Vec::new(),
        flags: ClassFlags::default(),
    }
}

fn extending(superclass: &str, interfaces: &[&str]) -> ClassMembers {
    let mut c = cls(vec![]);
    c.superclass = Some(TypeRef::simple(superclass));
    c.interfaces = interfaces.iter().map(|i| TypeRef::simple(i.to_string())).collect();
    c
}

fn interface(methods: Vec<Member>) -> ClassMembers {
    let mut c = cls(methods);
    c.flags.is_interface = true;
    c.flags.is_abstract = true;
    c
}

/// `Svc` and the types around it. Animal / Dog (Dog extends Animal) / Widget (unrelated).
fn resolver() -> MapResolver {
    let mut members = HashMap::new();
    let object = ClassMembers { superclass: None, ..cls(vec![]) };
    members.insert("java/lang/Object".to_string(), object);
    members.insert("java/lang/String".to_string(), cls(vec![]));
    // The box of `int`: the loose phase asks whether an `Integer` can be passed, and an unreadable
    // one would (rightly) abstain — which is not what a real classpath does.
    members.insert("java/lang/Integer".to_string(), cls(vec![]));
    members.insert("java/lang/Enum".to_string(), cls(vec![]));
    members.insert("com/acme/Animal".to_string(), cls(vec![]));
    members.insert("com/acme/Dog".to_string(), extending("com/acme/Animal", &[]));
    members.insert("com/acme/Widget".to_string(), cls(vec![]));
    // A DIFFERENT type sharing the simple name `Widget` (another package) — for the same-name skip.
    members.insert("com/other/Widget".to_string(), cls(vec![]));
    members.insert("com/acme/Color".to_string(), extending("java/lang/Enum", &[]));
    members.insert("com/acme/Task".to_string(), interface(vec![]));
    members.insert("com/acme/Job".to_string(), extending("java/lang/Object", &["com/acme/Task"]));
    // Hierarchies with a hole: above the CLASS chain, and above an interface only.
    members.insert("com/acme/Orphan".to_string(), extending("com/missing/Base", &[]));
    members.insert(
        "com/acme/HalfKnown".to_string(),
        extending("java/lang/Object", &["com/missing/Marker"]),
    );
    let mut sealed = cls(vec![]);
    sealed.flags.is_final = true;
    members.insert("com/acme/Sealed".to_string(), sealed);
    members.insert(
        "com/acme/Svc".to_string(),
        cls(vec![
            method("label", &["java/lang/String", "java/lang/String"]),
            method("take", &["com/acme/Animal"]),
            method("overloaded", &["int"]),
            method("overloaded", &["java/lang/String"]),
            // Two arity-2 overloads, ONE with an array param (non-checkable): a call must not be
            // judged against the lone checkable `(String, String)` — mirrors the reported
            // `setRecipients(String, Addresses[])` + `setRecipients(String, String)` case.
            method("recip", &["java/lang/String", "com/acme/Widget[]"]),
            method("recip", &["java/lang/String", "java/lang/String"]),
            // A VARARGS overload of a DIFFERENT arity than a fixed sibling — SLF4J's
            // `debug(String, Object...)` vs `debug(Marker, String, Object, Object)`. A 3-arg call
            // could bind the varargs, so the fixed arity-3 must not be judged alone.
            method("emit", &["java/lang/String", "java/lang/Object[]"]),
            method("emit", &["com/acme/Widget", "java/lang/String", "java/lang/String"]),
            method("logv", &["java/lang/String", "java/lang/String[]"]),
            // A parameter typed as a SAME-SIMPLE-NAME type in another package (`com/other/Widget`
            // vs the argument's `com/acme/Widget`) — the same-name-collision case.
            method("dup", &["com/other/Widget"]),
            // Boxing both ways, and widening.
            method("count", &["java/lang/Integer"]),
            method("prim", &["int"]),
            method("wide", &["long"]),
            // Three parameters, the THIRD the one gone wrong.
            method("triple", &["java/lang/String", "int", "com/acme/Animal"]),
            method("named", &["java/lang/String", "int", "java/lang/String"]),
            // A generic method whose third parameter is concrete.
            method("gen", &["T", "T", "com/acme/Animal"]),
            // Two same-arity overloads that refuse the same position, and two that refuse different
            // ones.
            method("pair", &["java/lang/String", "int", "com/acme/Animal"]),
            method("pair", &["java/lang/String", "int", "com/acme/Dog"]),
            method("swap", &["java/lang/String", "int"]),
            method("swap", &["int", "java/lang/String"]),
            method("run", &["com/acme/Task"]),
            method("seal", &["com/acme/Sealed"]),
            method("flag", &["boolean"]),
            returning("dog", &[], TypeRef::simple("com/acme/Dog")),
            returning("widget", &[], TypeRef::simple("com/acme/Widget")),
            returning("boxed", &[], TypeRef::simple("java/lang/Integer")),
            returning("job", &[], TypeRef::simple("com/acme/Job")),
            returning("orphan", &[], TypeRef::simple("com/acme/Orphan")),
            returning("half", &[], TypeRef::simple("com/acme/HalfKnown")),
            returning("me", &[], TypeRef::simple("com/acme/Svc")),
        ]),
    );
    members.insert(
        "com/acme/Util".to_string(),
        cls(vec![method("convert", &["java/lang/String", "int", "com/acme/Animal"]).stat()]),
    );
    members.insert(
        "lib/Mailer".to_string(),
        cls(vec![method("send", &["java/lang/String", "int", "java/lang/String"])]),
    );
    // The class the test sources are written in, so a BARE call has a fully-known `this`, plus a
    // constructor to judge `new Ctor("x")` against.
    members.insert(
        "C".to_string(),
        cls(vec![
            method("own", &["int"]),
            method("put", &["java/lang/String[]", "int"]),
            method("keep", &["T", "int"]),
        ]),
    );
    members.insert("com/acme/Ctor".to_string(), cls(vec![method("<init>", &["int"])]));
    // A member class of `C` with its own `own(String)` — the innermost class that has the name.
    members.insert("C/Inner".to_string(), cls(vec![method("own", &["java/lang/String"])]));
    // `Box<T>` with `set(T)`, and a `put` that declares a `T` of its own; `StringBox extends
    // Box<String>`.
    let mut boxed = cls(vec![
        method("set", &["T"]),
        method("put", &["T"]).sig("<T> void put(T value)"),
    ]);
    boxed.type_params = vec!["T".to_string()];
    members.insert("com/acme/Box".to_string(), boxed);
    let mut string_box = cls(vec![]);
    string_box.superclass = Some(generic("com/acme/Box", &["java/lang/String"]));
    members.insert("com/acme/StringBox".to_string(), string_box);
    // `Sorts<E>` declares `sort(Comparator<E>)`; `SortList<T> implements Sorts<T>` overrides it in its
    // own variable — the same method, met twice by a walk up from a `SortList<String>`.
    // A functional interface: `compare(a, b)` is its one abstract method. With none, a lambda has nothing
    // to be — an interface with no abstract method is no functional interface, which is a verdict.
    let mut compare = Member::method(
        "compare",
        TypeRef::simple("int"),
        vec![TypeRef::simple("java/lang/Object"), TypeRef::simple("java/lang/Object")],
    );
    compare.is_abstract = true;
    members.insert("java/util/Comparator".to_string(), interface(vec![compare]));
    let mut sorts = interface(vec![Member::method(
        "sort",
        TypeRef::simple("void"),
        vec![generic("java/util/Comparator", &["E"])],
    )]);
    sorts.type_params = vec!["E".to_string()];
    members.insert("com/acme/Sorts".to_string(), sorts);
    let mut sort_list = cls(vec![Member::method(
        "sort",
        TypeRef::simple("void"),
        vec![generic("java/util/Comparator", &["T"])],
    )]);
    sort_list.type_params = vec!["T".to_string()];
    sort_list.interfaces = vec![generic("com/acme/Sorts", &["T"])];
    members.insert("com/acme/SortList".to_string(), sort_list);
    add_reported_project(&mut members);
    let simple = [
        ("C", "C"),
        ("Ctor", "com/acme/Ctor"),
        ("Svc", "com/acme/Svc"),
        ("Animal", "com/acme/Animal"),
        ("Dog", "com/acme/Dog"),
        ("Widget", "com/acme/Widget"),
        ("Color", "com/acme/Color"),
        ("Util", "com/acme/Util"),
        ("Mailer", "lib/Mailer"),
        ("String", "java/lang/String"),
        ("Object", "java/lang/Object"),
        ("Optional", "java/util/Optional"),
        ("IdentityResolver", "com/acme/IdentityResolver"),
        ("ResolvedIdentity", "com/acme/ResolvedIdentity"),
        ("DelegateClient", "com/acme/DelegateClient"),
        ("Token", "com/acme/Token"),
        ("Box", "com/acme/Box"),
        ("StringBox", "com/acme/StringBox"),
        ("SortList", "com/acme/SortList"),
        ("Comparator", "java/util/Comparator"),
        ("Integer", "java/lang/Integer"),
    ]
    .into_iter()
    .map(|(s, b)| (s.to_string(), b.to_string()))
    .collect();
    MapResolver { members, simple }
}

/// The reported Spring/Lombok project: `Optional<T>`, an interface returning one, and a client
/// whose third parameter is a `Token`.
fn add_reported_project(members: &mut HashMap<String, ClassMembers>) {
    let mut optional = cls(vec![
        returning("get", &[], TypeRef::simple("T")),
        returning("isEmpty", &[], TypeRef::simple("boolean")),
    ]);
    optional.type_params = vec!["T".to_string()];
    optional.flags.is_final = true;
    members.insert("java/util/Optional".to_string(), optional);
    members.insert(
        "com/acme/IdentityResolver".to_string(),
        interface(vec![returning(
            "resolve_identity",
            &[],
            generic("java/util/Optional", &["com/acme/ResolvedIdentity"]),
        )]),
    );
    members.insert(
        "com/acme/ResolvedIdentity".to_string(),
        cls(vec![returning("identifier", &[], TypeRef::simple("java/lang/String"))]),
    );
    members.insert("com/acme/Token".to_string(), cls(vec![]));
    members.insert(
        "com/acme/DelegateClient".to_string(),
        interface(vec![returning(
            "delegate_for_user",
            &["java/lang/String", "java/lang/String", "com/acme/Token"],
            generic("java/util/Optional", &["com/acme/Token"]),
        )]),
    );
}

fn file_diags(src: &str) -> Vec<String> {
    argument_type_errors(src, &resolver()).into_iter().map(|d| d.message).collect()
}

fn diags(body: &str) -> Vec<String> {
    file_diags(&format!("class C {{ Svc s; void m() {{ {body} }} }}"))
}

#[track_caller]
fn one(d: &[String], needles: &[&str]) {
    assert_eq!(d.len(), 1, "{d:?}");
    for n in needles {
        assert!(d[0].contains(n), "`{n}` missing: {d:?}");
    }
}

// ── the shapes that were already judged ─────────────────────────────────────────────────────────

#[test]
fn bare_call_with_a_bad_argument_is_flagged() {
    one(&diags("own(\"x\");"), &["own"]);
}

#[test]
fn bare_call_with_a_good_argument_is_ok() {
    assert!(diags("own(1);").is_empty());
}

#[test]
fn bare_call_the_buffer_overloads_is_not_judged() {
    // The source adds `own(String)`, which the index has not seen. The stale overload set would
    // otherwise stand alone and call a perfectly legal call wrong.
    assert!(file_diags("class C { void own(String t) {} void m() { own(\"x\"); } }").is_empty());
}

#[test]
fn constructor_with_a_bad_argument_is_flagged() {
    one(&diags("Ctor c = new Ctor(\"x\");"), &["Argument 1 of `Ctor`"]);
}

#[test]
fn constructor_with_a_good_argument_is_ok() {
    assert!(diags("Ctor c = new Ctor(1);").is_empty());
}

#[test]
fn int_for_string_param_is_flagged() {
    one(&diags("s.label(1, \"b\");"), &["Argument 1", "String"]);
}

#[test]
fn correct_string_args_are_ok() {
    assert!(diags("s.label(\"a\", \"b\");").is_empty());
}

#[test]
fn subtype_argument_is_ok() {
    assert!(diags("s.take(s.dog());").is_empty());
}

#[test]
fn unrelated_class_argument_is_flagged() {
    one(&diags("s.take(s.widget());"), &["Widget", "Animal"]);
}

#[test]
fn ambiguous_overload_is_skipped() {
    // `overloaded` has two distinct 1-arg signatures, and each call is applicable to one of them.
    assert!(diags("s.overloaded(1);").is_empty());
    assert!(diags("s.overloaded(\"x\");").is_empty());
}

#[test]
fn overload_with_array_param_sibling_is_skipped() {
    // `recip(String, Widget[])` can take a lone `Widget` as its varargs element.
    assert!(diags("s.recip(\"a\", s.widget());").is_empty());
    assert!(diags("s.recip(\"a\", \"b\");").is_empty());
}

#[test]
fn unknown_receiver_is_skipped() {
    assert!(diags("Unknown u = null; u.whatever(1);").is_empty());
}

#[test]
fn same_simple_name_argument_is_not_flagged() {
    assert!(diags("s.dup(s.widget());").is_empty());
}

#[test]
fn varargs_overload_of_other_arity_is_skipped() {
    // `emit(String, Object...)` binds the 3-argument call — the SLF4J `LOG.debug("fmt", a, b, c)`
    // shape, which must never be judged against the fixed arity-3 sibling.
    assert!(diags("s.emit(\"a\", s.widget(), \"c\");").is_empty());
}

/// A class is no functional interface of any arity, so a lambda cannot be passed where one is
/// declared — the one lambda verdict that needs no SAM read.
#[test]
fn a_lambda_for_a_class_parameter_is_flagged() {
    one(&diags("s.take(x -> x);"), &["Argument 1 of `take`", "`lambda` cannot be passed where `Animal`"]);
}

/// A type variable may be bound to any functional interface: nothing about the lambda is certain.
#[test]
fn a_lambda_for_a_type_variable_is_never_reported() {
    assert!(diags("s.gen(x -> x, y -> y, s.dog());").is_empty());
}

#[test]
fn varargs_elements_are_not_judged() {
    // The varargs phase takes `1` and `2` as `Object` elements.
    assert!(diags("s.emit(\"a\", 1, 2);").is_empty());
    // Nothing applies to `logv("a", widget)`, but the refused position is a varargs element.
    assert!(diags("s.logv(\"a\", s.widget());").is_empty());
}

#[test]
fn a_fixed_parameter_before_varargs_is_judged() {
    // `emit(String, Object...)` is the only overload `emit(1)` could be, and its first parameter
    // is fixed whether or not the array is varargs.
    one(&diags("s.emit(1);"), &["Argument 1 of `emit`", "String"]);
}

// ── numeric conversions, `null`, a spelled `Object` ─────────────────────────────────────────────

/// An invocation context widens and never narrows — not even a constant.
#[test]
fn a_narrowing_primitive_argument_is_flagged() {
    one(&diags("s.prim(1L);"), &["`long` cannot be passed where `int`"]);
}

#[test]
fn a_widening_primitive_argument_is_ok() {
    assert!(diags("s.wide(1); s.prim('a');").is_empty());
}

#[test]
fn null_for_a_primitive_is_flagged_and_for_a_box_is_ok() {
    one(&diags("s.prim(null);"), &["`null` cannot be passed where `int`"]);
    assert!(diags("s.count(null);").is_empty());
}

/// `Svc` plus `obj() -> Object` and two overload pairs: `pick(String)` / `pick(Widget)` are
/// incomparable, `gen2(T)` / `gen2(String)` are compared through a type variable.
fn wider_resolver() -> MapResolver {
    let mut r = resolver();
    let svc = r.members.get_mut("com/acme/Svc").expect("Svc");
    svc.methods.push(returning("obj", &[], TypeRef::simple("java/lang/Object")));
    svc.methods.push(method("pick", &["java/lang/String"]));
    svc.methods.push(method("pick", &["com/acme/Widget"]));
    svc.methods.push(method("gen2", &["T"]));
    svc.methods.push(method("gen2", &["java/lang/String"]));
    // `reg(String, Object...)` beside `reg(String, Widget...)`: both variable-arity.
    for element in ["java/lang/Object", "com/acme/Widget"] {
        let array = TypeRef { dims: 1, ..TypeRef::simple(element) };
        svc.methods.push(Member::method("reg", TypeRef::simple("void"), vec![TypeRef::simple("java/lang/String"), array]));
    }
    r
}

fn wider_diags(body: &str) -> Vec<String> {
    let src = format!("class C {{ Svc s; void m() {{ {body} }} }}");
    argument_type_errors(&src, &wider_resolver()).into_iter().map(|d| d.message).collect()
}

/// A written `new Object()` is an `Object`; an inferred one may be an erased type variable.
#[test]
fn a_spelled_object_is_judged_and_an_inferred_one_is_not() {
    one(&wider_diags("s.label(new Object(), \"b\");"), &["`Object` cannot be passed where `String`"]);
    assert!(wider_diags("s.label(s.obj(), \"b\");").is_empty());
}

// ── ambiguity ───────────────────────────────────────────────────────────────────────────────────

#[test]
fn null_between_two_unrelated_reference_overloads_is_ambiguous() {
    one(&wider_diags("s.pick(null);"), &["Ambiguous call to `pick`", "`pick(String)`", "`pick(Widget)`"]);
}

/// Two variable-arity overloads are compared on their trailing element types even when the call passes
/// nothing for them (JLS §15.12.2.5): `reg("a")` binds `reg(String, Widget...)`, the more specific.
#[test]
fn varargs_overloads_are_ordered_by_their_element_types_with_no_variable_argument() {
    assert!(wider_diags("s.reg(\"a\");").is_empty(), "{:?}", wider_diags("s.reg(\"a\");"));
    assert!(wider_diags("s.reg(\"a\", s.widget());").is_empty());
}

#[test]
fn a_typed_argument_that_picks_one_overload_is_not_ambiguous() {
    assert!(wider_diags("s.pick(\"a\"); s.pick(s.widget());").is_empty());
}

/// A type variable fits in every phase, so two survivors through one prove nothing.
#[test]
fn survivors_compared_through_a_type_variable_are_not_reported() {
    assert!(wider_diags("s.gen2(\"a\");").is_empty());
}

#[test]
fn boxing_unboxing_and_widening_are_not_reported() {
    assert!(diags("s.count(1);").is_empty());
    assert!(diags("s.prim(s.boxed());").is_empty());
    assert!(diags("s.wide(1);").is_empty());
}

#[test]
fn an_untyped_argument_is_not_reported() {
    assert!(diags("s.take(mystery());").is_empty());
    assert!(diags("s.label(mystery(), \"b\");").is_empty());
}

// ── the third argument, in every shape ──────────────────────────────────────────────────────────

#[test]
fn a_wrong_third_argument_is_flagged_whatever_its_expression() {
    one(&diags("s.triple(\"a\", 1, \"c\");"), &["Argument 3 of `triple`", "`String`", "`Animal`"]);
    one(&diags("s.triple(\"a\", 1, s.widget());"), &["Argument 3", "`Widget`"]);
    one(&diags("s.triple(\"a\", 1, new Widget());"), &["Argument 3", "`Widget`"]);
    one(&diags("Widget w = null; s.triple(\"a\", 1, w);"), &["Argument 3", "`Widget`"]);
    one(&diags("Color c = null; s.named(\"a\", 1, c);"), &["Argument 3", "`Color`", "`String`"]);
    one(&diags("s.triple(\"a\", \"b\", s.dog());"), &["Argument 2", "`int`"]);
    assert!(diags("s.triple(\"a\", 1, s.dog());").is_empty());
}

#[test]
fn every_wrong_position_is_reported() {
    let d = diags("s.triple(1, \"b\", s.widget());");
    assert_eq!(d.len(), 3, "{d:?}");
}

#[test]
fn the_receiver_may_be_a_local_a_chain_or_this() {
    one(&diags("Svc local = s; local.triple(\"a\", 1, s.widget());"), &["Argument 3"]);
    one(&diags("s.me().triple(\"a\", 1, s.widget());"), &["Argument 3"]);
    one(&diags("this.own(\"x\");"), &["own"]);
}

#[test]
fn a_call_on_this_the_buffer_overloads_is_not_judged() {
    assert!(file_diags("class C { void own(String t) {} void m() { this.own(\"x\"); } }").is_empty());
}

#[test]
fn a_classpath_method_is_judged() {
    one(&diags("Mailer mailer = null; mailer.send(\"a\", 1, 2);"), &["Argument 3 of `send`"]);
}

#[test]
fn a_static_call_is_judged() {
    one(&diags("Util.convert(\"a\", 1, s.widget());"), &["Argument 3 of `convert`"]);
    assert!(diags("Util.convert(\"a\", 1, s.dog());").is_empty());
}

#[test]
fn a_variable_named_like_a_type_is_not_read_as_the_type() {
    // `Util` is a local whose type nothing can read: it obscures the class `Util`.
    assert!(diags("Mystery Util = null; Util.convert(\"a\", 1, s.widget());").is_empty());
}

#[test]
fn a_generic_methods_concrete_parameter_is_judged() {
    one(&diags("s.gen(1, \"x\", s.widget());"), &["Argument 3 of `gen`"]);
    // The type-variable positions take anything.
    assert!(diags("s.gen(s.widget(), s.dog(), s.dog());").is_empty());
}

#[test]
fn same_arity_overloads_refusing_the_same_position_name_every_expected_type() {
    one(&diags("s.pair(\"a\", 1, s.widget());"), &["Argument 3 of `pair`", "`Animal` or `Dog`"]);
    assert!(diags("s.pair(\"a\", 1, s.dog());").is_empty());
}

#[test]
fn overloads_refusing_different_positions_report_the_call() {
    one(&diags("s.swap(\"a\", \"b\");"), &["No overload of `swap` accepts these arguments"]);
}

#[test]
fn an_interface_parameter_is_judged_over_a_known_hierarchy() {
    one(&diags("s.run(s.widget());"), &["`Widget`", "`Task`"]);
    assert!(diags("s.run(s.job());").is_empty());
    // An unreadable interface above the argument could be `Task` itself.
    assert!(diags("s.run(s.half());").is_empty());
}

#[test]
fn an_unreadable_part_of_the_arguments_hierarchy_abstains_only_where_it_could_matter() {
    // `Orphan extends com.missing.Base`: the missing base could extend `Animal`.
    assert!(diags("s.take(s.orphan());").is_empty());
    // A `final` class has no subtype to be reached through it.
    one(&diags("s.seal(s.orphan());"), &["`Orphan`", "`Sealed`"]);
    // A missing INTERFACE cannot lead to a class.
    one(&diags("s.take(s.half());"), &["`HalfKnown`", "`Animal`"]);
}

#[test]
fn primitives_against_classes_and_booleans_are_judged() {
    one(&diags("s.take(1);"), &["`int`", "`Animal`"]);
    one(&diags("s.prim(s.widget());"), &["`Widget`", "`int`"]);
    one(&diags("s.flag(1);"), &["`int`", "`boolean`"]);
}

#[test]
fn an_object_argument_is_left_alone() {
    // What an unbound type variable reads as, not a type anybody wrote.
    assert!(diags("Object o = null; s.take(o);").is_empty());
}

// ── shapes that used to be refused wholesale ─────────────────────────────────────────────────────

#[test]
fn a_bare_call_inside_a_lambda_is_judged() {
    one(&diags("Runnable r = () -> own(\"x\");"), &["own"]);
    one(&diags("Runnable r = () -> s.take(s.widget());"), &["Animal"]);
}

/// JLS §15.12.1: the name is looked up in the innermost class that HAS a method of it. An anonymous
/// `Object` has no `own`, so the call is the enclosing class's `own(int)` — judged like any other.
#[test]
fn a_bare_call_inside_an_anonymous_class_binds_through_it() {
    one(&diags("Object o = new Object() { void go() { own(\"x\"); } };"), &["own"]);
}

/// …but a body that declares the name itself is where it binds, and those methods are not in the
/// index — so nothing is judged.
#[test]
fn a_bare_call_to_a_method_the_anonymous_body_declares_is_skipped() {
    assert!(diags("Object o = new Object() { void own(String v) {} void go() { own(\"x\"); } };").is_empty());
}

/// Inside a member class the name binds in THAT class when it has a method of it — the enclosing
/// class's `own(int)` is shadowed, whatever its arity.
#[test]
fn a_bare_call_inside_a_member_class_binds_in_that_class() {
    let src = "class C { void own(int v) {} class Inner { void own(String v) {} void go() { own(1); } } }";
    one(&file_diags(src), &["own"]);
    let fine = "class C { void own(int v) {} class Inner { void own(String v) {} void go() { own(\"x\"); } } }";
    assert!(file_diags(fine).is_empty(), "{:?}", file_diags(fine));
}

/// A name no class in scope has is the static imports' — a single one, or every one on demand.
#[test]
fn a_bare_call_a_static_import_supplies_is_judged() {
    let single = "import static com.acme.Util.convert;\nclass C { void m() { convert(\"a\", \"b\", null); } }";
    one(&file_diags(single), &["convert"]);
    let on_demand = "import static com.acme.Util.*;\nclass C { void m() { convert(\"a\", \"b\", null); } }";
    one(&file_diags(on_demand), &["convert"]);
    let fine = "import static com.acme.Util.*;\nclass C { void m() { convert(\"a\", 1, null); } }";
    assert!(file_diags(fine).is_empty(), "{:?}", file_diags(fine));
}

/// A method a NESTED type declares is not in scope of a call outside it, so it neither shadows the
/// static import that supplies the name nor is the overload set the call is counted against.
#[test]
fn a_method_of_a_sibling_nested_type_does_not_hide_a_static_import() {
    let nested = "record R(int x) { String convert() { return \"\"; } }";
    let fine = format!("import static com.acme.Util.convert;\nclass C {{\n  void m() {{ convert(\"a\", 1, null); }}\n  {nested}\n}}");
    assert!(file_diags(&fine).is_empty(), "{:?}", file_diags(&fine));
    let wrong = format!("import static com.acme.Util.convert;\nclass C {{\n  void m() {{ convert(\"a\", \"b\", null); }}\n  {nested}\n}}");
    one(&file_diags(&wrong), &["convert"]);
}

/// A parameter typed by the class's type variable is read through the receiver's argument.
#[test]
fn a_type_variable_parameter_is_read_through_the_receivers_argument() {
    one(&diags("Box<String> b = null; b.set(1);"), &["set"]);
    assert!(diags("Box<String> b = null; b.set(\"x\");").is_empty());
    // Through a supertype written with the argument.
    one(&diags("StringBox b = null; b.set(1);"), &["set"]);
}

/// An override and the declaration it overrides, each written in its own type variable, are one
/// method — the call binds, and it is not reported as ambiguous between two copies of itself.
#[test]
fn an_override_met_twice_through_the_receiver_is_not_ambiguous() {
    let d = diags("SortList<String> l = null; Comparator<String> c = null; l.sort(c);");
    assert!(d.is_empty(), "{d:?}");
}

/// Parameterized types are invariant: a `Comparator<Integer>` is not the `Comparator<String>` that
/// `SortList<String>.sort` takes. Wildcards, raw types and the same arguments are all fine.
#[test]
fn a_parameterized_argument_must_have_the_parameters_type_arguments() {
    let d = diags("SortList<String> l = null; Comparator<Integer> c = null; l.sort(c);");
    one(&d, &["Argument 1 of `sort`", "Comparator<Integer>", "Comparator<String>"]);
    // The same arguments, a raw value, `null` and a lambda say nothing wrong.
    assert!(diags("SortList<String> l = null; Comparator<String> c = null; l.sort(c);").is_empty());
    assert!(diags("SortList<String> l = null; Comparator c = null; l.sort(c);").is_empty());
    assert!(diags("SortList<String> l = null; l.sort(null);").is_empty());
    assert!(diags("SortList<String> l = null; l.sort((a, b) -> 0);").is_empty());
    // A `new` that spells its arguments is judged like a variable.
    one(&diags("SortList<String> l = null; l.sort(new Comparator<Integer>());"), &["Comparator<Integer>"]);
}

/// A method that declares its own `T` is not bound by the receiver's, and neither is a raw receiver.
#[test]
fn a_shadowed_or_raw_type_variable_is_never_substituted() {
    assert!(diags("Box<String> b = null; b.put(1);").is_empty());
    assert!(diags("Box b = null; b.set(1);").is_empty());
}

/// A method of the class shadows a static import of the same name, however it is imported.
#[test]
fn an_own_method_shadows_a_static_import_of_its_name() {
    let src = "import static com.acme.Util.convert;\nclass C { void m() { own(\"x\"); } }";
    one(&file_diags(src), &["own"]);
}

#[test]
fn an_anonymous_class_creation_is_judged_against_its_supertypes_constructors() {
    one(&diags("Ctor c = new Ctor(\"x\") { };"), &["Argument 1 of `Ctor`"]);
    assert!(diags("Ctor c = new Ctor(1) { };").is_empty());
}

#[test]
fn a_lombok_class_still_judges_calls_to_its_own_methods() {
    one(&file_diags("@Data class C { void m() { own(\"x\"); } }"), &["own"]);
}

#[test]
fn an_unreadable_static_wildcard_import_does_not_hide_own_methods() {
    // A member `own` shadows every statically imported `own` (JLS §6.4.1).
    let src = "import static com.missing.Util.*;\nclass C { void m() { own(\"x\"); } }";
    one(&file_diags(src), &["own"]);
}

#[test]
fn own_methods_with_array_or_type_variable_parameters_are_judged() {
    let src = "class C { void put(String[] xs, int n) {} <T> void keep(T v, int n) {}\n\
               void m() { put(null, \"x\"); keep(1, \"x\"); keep(\"any\", 1); } }";
    let d = file_diags(src);
    assert_eq!(d.len(), 2, "{d:?}");
    assert!(d.iter().all(|m| m.contains("Argument 2")), "{d:?}");
}

// ── the reported method, as written ──────────────────────────────────────────────────────────────

fn check_delegate_src() -> String {
    "package com.acme;\n\
     \n\
     import lombok.RequiredArgsConstructor;\n\
     import lombok.val;\n\
     \n\
     @RequiredArgsConstructor\n\
     public class CheckAssignedUser {\n\
     \x20   private final IdentityResolver identity_resolver;\n\
     \x20   private final DelegateClient client;\n\
     \n\
     \x20   private ValidationOutcome check_delegate(final String username) {\n\
     \x20       val delegate_opt = identity_resolver.resolve_identity();\n\
     \n\
     \x20       if (delegate_opt.isEmpty())\n\
     \x20           return STD_DENIED;\n\
     \n\
     \x20       val delegate = delegate_opt.get();\n\
     \n\
     \x20       val delegate_db_opt =\n\
     \x20           client.delegate_for_user(\n\
     \x20               username\n\
     \x20               , delegate.identifier()\n\
     \x20               , ARG3\n\
     \x20           );\n\
     \n\
     \x20       if (delegate_db_opt.isEmpty())\n\
     \x20           return STD_DENIED;\n\
     \n\
     \x20       return ValidationOutcome.allow();\n\
     \x20   }\n\
     }\n"
        .to_string()
}

#[test]
fn the_reported_third_argument_is_flagged() {
    let src = check_delegate_src().replace("ARG3", "delegate_opt.get()");
    one(
        &file_diags(&src),
        &["Argument 3 of `delegate_for_user`", "`ResolvedIdentity`", "`Token`"],
    );
}

#[test]
fn the_reported_call_with_the_right_third_argument_is_ok() {
    let src = check_delegate_src().replace("ARG3", "new Token()");
    assert!(file_diags(&src).is_empty(), "{:?}", file_diags(&src));
}

// ── the commons-lang shapes ────────────────────────────────────────────────────────────────────

/// `Svc` plus: an annotation type read from source (it lists no interface), an `Annotation`
/// parameter, `int[]` / `Object[]` overloads, and a public overload beside two private ones.
fn commons_lang_resolver() -> MapResolver {
    use bennu_java::prelude::Visibility;
    let mut r = resolver();
    r.members.insert("java/lang/annotation/Annotation".to_string(), interface(vec![]));
    let mut tag = interface(vec![]);
    tag.flags.is_annotation = true;
    r.members.insert("com/acme/Tag".to_string(), tag);
    r.simple.insert("Tag".to_string(), "com/acme/Tag".to_string());
    let array = |binary: &str| TypeRef { dims: 1, ..TypeRef::simple(binary) };
    let ints = |m: &mut Member| m.params = vec![array("int"), array("int")];
    let objects = |m: &mut Member| m.params = vec![array("java/lang/Object"), array("java/lang/Object")];
    let mut contains_ints = method("containsAny", &[]);
    ints(&mut contains_ints);
    let mut contains_objects = method("containsAny", &[]);
    objects(&mut contains_objects);
    let svc = r.members.get_mut("com/acme/Svc").expect("Svc");
    svc.methods.push(method("annotated", &["java/lang/annotation/Annotation"]));
    svc.methods.push(returning("tag", &[], TypeRef::simple("com/acme/Tag")));
    svc.methods.push(returning("ints", &[], array("int")));
    svc.methods.push(contains_ints);
    svc.methods.push(contains_objects);
    svc.methods.push(method("same", &["com/acme/Animal", "com/acme/Animal"]));
    svc.methods.push(method("same", &["com/acme/Dog", "com/acme/Animal"]).vis(Visibility::Private));
    svc.methods.push(method("same", &["com/acme/Widget", "com/acme/Animal"]).vis(Visibility::Private));
    r
}

fn commons_lang_diags(body: &str) -> Vec<String> {
    let src = format!("class C {{ Svc s; void m() {{ {body} }} }}");
    argument_type_errors(&src, &commons_lang_resolver()).into_iter().map(|d| d.message).collect()
}

#[test]
fn an_annotation_type_read_from_source_is_an_annotation() {
    assert!(commons_lang_diags("s.annotated(s.tag());").is_empty());
}

#[test]
fn a_type_that_is_no_annotation_is_still_refused_where_one_is_wanted() {
    one(&commons_lang_diags("s.annotated(s.widget());"), &["`Widget` cannot be passed where `Annotation`"]);
}

#[test]
fn a_primitive_array_binds_to_the_primitive_overload_not_both() {
    assert!(commons_lang_diags("s.containsAny(s.ints(), s.ints());").is_empty());
}

#[test]
fn private_overloads_are_not_candidates_of_an_ambiguity() {
    assert!(commons_lang_diags("s.same(null, s.dog());").is_empty());
}
