use super::*;

/// `(scope, key)` of every write whose key is a literal — the shape most of these tests ask about.
fn literals(src: &str) -> Vec<(AttrScope, String)> {
    scan(src)
        .writes
        .into_iter()
        .filter_map(|w| match w.key {
            Key::Literal(k) => Some((w.scope, k)),
            Key::Constant { .. } => None,
        })
        .collect()
}

fn session(k: &str) -> (AttrScope, String) {
    (AttrScope::Session, k.to_string())
}

#[test]
fn the_usual_ways_of_writing_to_a_session_are_found() {
    let src = r#"
        class A extends ActionSupport implements SessionAware {
            void go(HttpServletRequest request) {
                session.put("user", u);
                this.session.putValue("cart", c);
                request.getSession().setAttribute("order", o);
                ActionContext.getContext().getSession().put("filter", f);
                ServletActionContext.getRequest().setAttribute("msg", m);
            }
        }"#;
    assert_eq!(
        literals(src),
        [session("user"), session("cart"), session("order"), session("filter"), (AttrScope::Request, "msg".to_string())]
    );
}

#[test]
fn a_session_is_known_by_how_it_is_declared_and_not_only_by_its_name() {
    let src = r#"
        class A implements SessionAware {
            private Map<String, Object> mappa;
            private Map<String, Object> cache;
            public void setSession(Map<String, Object> s) { this.mappa = s; }
            void go(HttpSession hs, HttpServletRequest req) {
                mappa.put("a", 1);
                this.mappa.put("b", 2);
                hs.setAttribute("c", 3);
                req.setAttribute("d", 4);
                HttpSession local = req.getSession();
                local.setAttribute("e", 5);
                Map<String, Object> sm = ActionContext.getContext().getSession();
                sm.put("f", 6);
            }
        }"#;
    assert_eq!(
        literals(src),
        [session("a"), session("b"), session("c"), (AttrScope::Request, "d".to_string()), session("e"), session("f")]
    );
}

#[test]
fn a_plain_map_a_computed_key_and_a_read_are_not_writes() {
    let src = r#"
        class A {
            void go() {
                cache.put("user", u);
                session.put("a" + b, u);
                session.put(compute(), u);
                Object o = session.get("user");
                request.getParameter("x");
                session.put("one");
            }
        }"#;
    assert!(scan(src).writes.is_empty(), "{:?}", scan(src).writes);
    // A `Map` field of a class that is not a `SessionAware` is just a map.
    let map = "class B { private Map<String, Object> m; void go() { m.put(\"k\", 1); } }";
    assert!(scan(map).writes.is_empty());
}

#[test]
fn a_file_with_nothing_to_find_is_not_parsed() {
    let s = scan("class A { void go() { m.put(\"k\", v); } }");
    assert!(s.writes.is_empty() && s.constants.is_empty());
}

#[test]
fn the_key_span_selects_the_key_inside_its_quotes_and_the_value_its_expression() {
    let src = "class A { void go() { session.put(\"dettElenchi\", d); } }";
    let w = &scan(src).writes[0];
    assert_eq!(&src[w.key_span.0..w.key_span.1], "dettElenchi");
    assert_eq!(&src[w.value.0..w.value.1], "d");
    assert_eq!(w.owner, "A");
}

#[test]
fn a_constant_key_is_read_from_its_declaration() {
    let consts = scan(
        "class Costanti { public static final String DETT = \"dettElenchiRiservati\"; static final String OTHER = \"o\"; String notConst = \"x\"; int N = 3; }
         interface Keys { String IN_INTERFACE = \"viaInterface\"; }",
    )
    .constants;
    let value = |k: Key, owner: &str| resolve_key(&k, owner, &consts);
    let c = |owner: Option<&str>, name: &str| Key::Constant { owner: owner.map(str::to_string), name: name.to_string() };

    assert_eq!(value(c(Some("Costanti"), "DETT"), "Action").as_deref(), Some("dettElenchiRiservati"));
    // Unqualified — a static import, or the class's own — resolves when the name means one thing.
    assert_eq!(value(c(None, "DETT"), "Action").as_deref(), Some("dettElenchiRiservati"));
    assert_eq!(value(c(None, "IN_INTERFACE"), "Action").as_deref(), Some("viaInterface"));
    // Not a constant (not static final, not a String, not a literal): no key.
    assert_eq!(value(c(None, "notConst"), "Action"), None);
    assert_eq!(value(c(None, "N"), "Action"), None);
    assert_eq!(value(c(None, "MISSING"), "Action"), None);
    assert_eq!(value(Key::Literal("k".into()), ""), Some("k".to_string()));
}

#[test]
fn two_constants_of_one_name_are_told_apart_by_the_class_and_never_guessed_between() {
    let a = scan("class A { static final String KEY = \"fromA\"; }").constants;
    let b = scan("class B { static final String KEY = \"fromB\"; }").constants;
    let all: Vec<Constant> = a.into_iter().chain(b).collect();
    let key = |owner: Option<&str>| Key::Constant { owner: owner.map(str::to_string), name: "KEY".to_string() };
    assert_eq!(resolve_key(&key(Some("B")), "Z", &all).as_deref(), Some("fromB"));
    // The class the write is in wins for an unqualified name…
    assert_eq!(resolve_key(&key(None), "A", &all).as_deref(), Some("fromA"));
    // …and with nothing to choose by, two values are an ambiguity.
    assert_eq!(resolve_key(&key(None), "Z", &all), None);
}

#[test]
fn a_write_through_a_constant_names_the_constant_and_the_class_it_is_in() {
    let src = "class Act { void go() { session.put(Costanti.DETT, d); session.put(LOCAL, d); } }";
    let writes = scan(src).writes;
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].key, Key::Constant { owner: Some("Costanti".into()), name: "DETT".into() });
    assert_eq!(writes[1].key, Key::Constant { owner: None, name: "LOCAL".into() });
    assert!(writes.iter().all(|w| w.owner == "Act"));
}
