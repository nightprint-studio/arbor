//! Sentences → questions: the examples the layer is for, Italian and English, typed in a hurry, and the sentences that
//! are not questions about the project's structure (left to the other readers).

use crate::project_query::{read, read_with, unread, Cmp, Entity, Facet, Filter, GroupKey, Here, Kind, Limit, Measure, Modifier, NameMatch, Op, Order, ProjectQuery, Role, Tests};

fn q(text: &str) -> ProjectQuery {
    read(text).unwrap_or_else(|| panic!("«{text}» was not read"))
}

fn refused(text: &str) {
    assert!(read(text).is_none(), "«{text}» should be left to the other readers, read as {:?}", read(text));
}

fn query(entity: Entity, op: Op, filters: Vec<Filter>) -> ProjectQuery {
    let tests = if matches!(entity, Entity::Files | Entity::Folders) { Tests::Include } else { Tests::Exclude };
    ProjectQuery { filters, tests, ..ProjectQuery::new(entity, op) }
}

fn kinds(k: &[Kind]) -> Filter {
    Filter::Kinds { kinds: k.to_vec() }
}

fn not(f: Filter) -> Filter {
    f.not()
}

fn has(facet: Facet) -> Filter {
    Filter::Has { facet }
}

fn modifier(m: Modifier) -> Filter {
    Filter::Modifier { modifier: m }
}

fn measure(m: Measure, cmp: Cmp, n: u64) -> Filter {
    Filter::Measure { measure: m, cmp, n }
}

fn ann(name: &str) -> Filter {
    Filter::Annotated { name: name.into() }
}

fn role(r: Role) -> Filter {
    Filter::Role { role: r }
}

// ── the examples the layer is for ───────────────────────────────────────────────────────────────────────────────────

#[test]
fn the_examples_it_was_made_for() {
    assert_eq!(q("contami la lista di interfacce"), query(Entity::Types, Op::Count, vec![kinds(&[Kind::Interface])]));
    assert_eq!(q("conta i file nella cartella docs"), query(Entity::Files, Op::Count, vec![Filter::Folder { path: "docs".into() }]));
    assert_eq!(q("quante interfacce nel package service"), query(Entity::Types, Op::Count, vec![kinds(&[Kind::Interface]), Filter::Package { name: "service".into() }]));
    assert_eq!(q("elenca gli enum senza costanti"), query(Entity::Types, Op::List, vec![kinds(&[Kind::Enum]), not(has(Facet::Constants))]));
    assert_eq!(q("conta i file .jsp in webapp"), query(Entity::Files, Op::Count, vec![Filter::Extension { ext: "jsp".into() }, Filter::Within { name: "webapp".into() }]));
    assert_eq!(
        q("classi che estendono BaseService nel modulo core"),
        query(Entity::Types, Op::List, vec![kinds(&[Kind::Class]), Filter::Extends { name: "BaseService".into() }, Filter::Module { name: "core".into() }])
    );
    assert_eq!(q("metodi pubblici senza javadoc"), query(Entity::Methods, Op::List, vec![modifier(Modifier::Public), not(has(Facet::Javadoc))]));
    assert_eq!(q("how many interfaces are there"), query(Entity::Types, Op::Count, vec![kinds(&[Kind::Interface])]));
}

// ── what is asked: count, list ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn the_ways_to_ask_how_many() {
    let interfaces = query(Entity::Types, Op::Count, vec![kinds(&[Kind::Interface])]);
    for text in [
        "quante interfacce ci sono",
        "quante sono le interfacce?",
        "il numero di interfacce",
        "numero delle interfacce",
        "conta le interfacce",
        "contami le interfacce del progetto",
        "dimmi quante interfacce ci sono",
        "mi dici quante interfacce esistono",
        "per favore conta le interfacce",
        "quante interfacce abbiamo",
        "count the interfaces",
        "count interfaces",
        "how many interfaces do we have",
        "number of interfaces",
        "can you count the interfaces please",
    ] {
        assert_eq!(q(text), interfaces, "{text}");
    }
}

#[test]
fn the_ways_to_ask_for_a_list() {
    let enums = query(Entity::Types, Op::List, vec![kinds(&[Kind::Enum])]);
    for text in [
        "elenca gli enum",
        "elencami tutti gli enum",
        "mostrami gli enum",
        "fammi vedere gli enum",
        "quali enum ci sono",
        "trova gli enum",
        "dammi la lista degli enum",
        "tutti gli enum del progetto",
        "gli enum?",
        "list the enums",
        "show me all enums",
        "which enums are there",
        "find enums",
    ] {
        assert_eq!(q(text), enums, "{text}");
    }
}

#[test]
fn every_kind_of_thing_can_be_asked_about() {
    let cases: &[(&str, Entity, Option<Kind>)] = &[
        ("classi", Entity::Types, Some(Kind::Class)),
        ("interfacce", Entity::Types, Some(Kind::Interface)),
        ("enum", Entity::Types, Some(Kind::Enum)),
        ("enumerazioni", Entity::Types, Some(Kind::Enum)),
        ("record", Entity::Types, Some(Kind::Record)),
        ("annotazioni", Entity::Types, Some(Kind::Annotation)),
        ("tipi", Entity::Types, None),
        ("metodi", Entity::Methods, None),
        ("costruttori", Entity::Constructors, None),
        ("campi", Entity::Fields, None),
        ("attributi", Entity::Fields, None),
        ("costanti", Entity::Constants, None),
        ("endpoint", Entity::Endpoints, None),
        ("rotte", Entity::Endpoints, None),
        ("bean", Entity::Beans, None),
        ("file", Entity::Files, None),
        ("cartelle", Entity::Folders, None),
        ("package", Entity::Packages, None),
        ("classes", Entity::Types, Some(Kind::Class)),
        ("interfaces", Entity::Types, Some(Kind::Interface)),
        ("records", Entity::Types, Some(Kind::Record)),
        ("methods", Entity::Methods, None),
        ("constructors", Entity::Constructors, None),
        ("fields", Entity::Fields, None),
        ("constants", Entity::Constants, None),
        ("endpoints", Entity::Endpoints, None),
        ("beans", Entity::Beans, None),
        ("files", Entity::Files, None),
        ("folders", Entity::Folders, None),
        ("directories", Entity::Folders, None),
        ("packages", Entity::Packages, None),
    ];
    for (word, entity, kind) in cases {
        for (lead, op) in [("conta", Op::Count), ("quanti", Op::Count), ("elenca", Op::List), ("count", Op::Count), ("list", Op::List), ("how many", Op::Count)] {
            let text = format!("{lead} {word}");
            let got = q(&text);
            assert_eq!((got.entity, got.op), (*entity, op), "{text}");
            assert_eq!(got.kinds(), kind.as_slice(), "{text}");
        }
    }
}

#[test]
fn roles_are_types_that_play_them() {
    assert_eq!(q("quanti service ci sono"), query(Entity::Types, Op::Count, vec![role(Role::Service)]));
    assert_eq!(q("elenca i controller"), query(Entity::Types, Op::List, vec![role(Role::Controller)]));
    assert_eq!(q("quante entità ci sono"), query(Entity::Types, Op::Count, vec![role(Role::Entity)]));
    assert_eq!(q("conta i repository"), query(Entity::Types, Op::Count, vec![role(Role::Repository)]));
    assert_eq!(q("mostra le eccezioni"), query(Entity::Types, Op::List, vec![role(Role::Exception)]));
    assert_eq!(q("list the mappers"), query(Entity::Types, Op::List, vec![role(Role::Mapper)]));
    assert_eq!(q("classi di configurazione").filters, vec![kinds(&[Kind::Class]), role(Role::Config)]);
    // and where members are
    assert_eq!(q("metodi pubblici nei service"), query(Entity::Methods, Op::List, vec![modifier(Modifier::Public), role(Role::Service)]));
    assert_eq!(q("campi dei controller"), query(Entity::Fields, Op::List, vec![role(Role::Controller)]));
}

#[test]
fn two_kinds_at_once() {
    assert_eq!(q("conta classi e interfacce"), query(Entity::Types, Op::Count, vec![kinds(&[Kind::Class, Kind::Interface])]));
    assert_eq!(q("elenca interfacce o enum nel package api").filters, vec![kinds(&[Kind::Interface, Kind::Enum]), Filter::Package { name: "api".into() }]);
}

// ── where ───────────────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn places() {
    assert_eq!(q("classi nel package it.app.service").filters, vec![kinds(&[Kind::Class]), Filter::Package { name: "it.app.service".into() }]);
    assert_eq!(q("classi nel pacchetto model").filters, vec![kinds(&[Kind::Class]), Filter::Package { name: "model".into() }]);
    assert_eq!(q("file nella cartella src/main/webapp").filters, vec![Filter::Folder { path: "src/main/webapp".into() }]);
    assert_eq!(q("file in src/main/resources").filters, vec![Filter::Folder { path: "src/main/resources".into() }]);
    assert_eq!(q("quante classi nel modulo core").filters, vec![kinds(&[Kind::Class]), Filter::Module { name: "core".into() }]);
    assert_eq!(q("metodi nel file OrderService.java").filters, vec![Filter::File { name: "OrderService.java".into() }]);
    assert_eq!(q("classes in the service package").filters, vec![kinds(&[Kind::Class]), Filter::Package { name: "service".into() }]);
    assert_eq!(q("files in the docs folder").filters, vec![Filter::Folder { path: "docs".into() }]);
    assert_eq!(q("classes in the core module").filters, vec![kinds(&[Kind::Class]), Filter::Module { name: "core".into() }]);
    assert_eq!(q("interfacce in api").filters, vec![kinds(&[Kind::Interface]), Filter::Within { name: "api".into() }]);
    assert_eq!(q("nella cartella test quanti file").filters, vec![Filter::Folder { path: "test".into() }], "a place's name may be any word");
}

#[test]
fn members_of_a_class() {
    assert_eq!(q("quanti metodi ha MessageService"), query(Entity::Methods, Op::Count, vec![Filter::Owner { name: "MessageService".into() }]));
    assert_eq!(q("campi di Message").filters, vec![Filter::Owner { name: "Message".into() }]);
    assert_eq!(q("metodi della classe OrderService").filters, vec![Filter::Owner { name: "OrderService".into() }]);
    assert_eq!(q("valori dell'enum Stato").filters, vec![Filter::Owner { name: "Stato".into() }]);
    assert_eq!(q("how many methods does OrderService have").filters, vec![Filter::Owner { name: "OrderService".into() }]);
    assert_eq!(q("methods of OrderService").filters, vec![Filter::Owner { name: "OrderService".into() }]);
    assert_eq!(q("costruttori di OrderService").entity, Entity::Constructors);
    assert_eq!(q("endpoint di OrderController").filters, vec![Filter::Owner { name: "OrderController".into() }]);
}

#[test]
fn where_the_caret_is() {
    assert_eq!(q("quanti metodi ha questa classe").filters, vec![Filter::Here { place: Here::Class }]);
    assert_eq!(q("metodi in questo file").filters, vec![Filter::Here { place: Here::File }]);
    assert_eq!(q("file in questa cartella").filters, vec![Filter::Here { place: Here::Folder }]);
    assert_eq!(q("classi in questo package").filters, vec![kinds(&[Kind::Class]), Filter::Here { place: Here::Package }]);
    assert_eq!(q("campi di quest'interfaccia").filters, vec![Filter::Here { place: Here::Class }]);
    assert_eq!(q("how many fields in this class").filters, vec![Filter::Here { place: Here::Class }]);
    assert_eq!(q("quanti metodi ci sono qui").filters, vec![Filter::Here { place: Here::Class }]);
}

#[test]
fn this_project_is_the_whole_project() {
    assert_eq!(q("Quanti file ha questo progetto"), query(Entity::Files, Op::Count, vec![]));
    assert_eq!(q("quante classi ci sono in questo progetto"), query(Entity::Types, Op::Count, vec![kinds(&[Kind::Class])]));
    assert_eq!(q("how many files in this project"), query(Entity::Files, Op::Count, vec![]));
    assert!(unread("quanti file ha questo progetto").is_empty(), "read whole");
}

// ── what it carries, is called, extends ─────────────────────────────────────────────────────────────────────────────

#[test]
fn annotations_carried_or_lacking() {
    assert_eq!(q("metodi con @Transactional").filters, vec![ann("Transactional")]);
    assert_eq!(q("metodi annotati con Transactional").filters, vec![ann("Transactional")]);
    assert_eq!(q("campi annotati con @Autowired").filters, vec![ann("Autowired")]);
    assert_eq!(q("fields annotated with @Autowired").filters, vec![ann("Autowired")]);
    assert_eq!(q("classi con l'annotazione Entity").filters, vec![kinds(&[Kind::Class]), ann("Entity")]);
    assert_eq!(q("classi senza @Service").filters, vec![kinds(&[Kind::Class]), not(ann("Service"))]);
    assert_eq!(q("classes without @Service").filters, vec![kinds(&[Kind::Class]), not(ann("Service"))]);
    assert_eq!(q("metodi che non hanno @Override").filters, vec![not(ann("Override"))]);
    assert_eq!(q("classi senza @Service nei service").filters, vec![kinds(&[Kind::Class]), not(ann("Service")), role(Role::Service)]);
    assert_eq!(q("metodi privati con @Transactional").filters, vec![modifier(Modifier::Private), ann("Transactional")]);
    assert_eq!(q("@Deprecated metodi").filters, vec![ann("Deprecated")]);
}

#[test]
fn names() {
    let named = |how: NameMatch, text: &str| Filter::Name { how, text: text.into() };
    assert_eq!(q("classi che iniziano con Abstract").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Starts, "Abstract")]);
    assert_eq!(q("classi che cominciano per Base").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Starts, "Base")]);
    assert_eq!(q("classi che finiscono con Impl").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Ends, "Impl")]);
    assert_eq!(q("classi che terminano in Dto").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Ends, "Dto")]);
    assert_eq!(q("classi il cui nome contiene Order").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Contains, "Order")]);
    assert_eq!(q("classi che contengono Order").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Contains, "Order")]);
    assert_eq!(q("classi con Order nel nome").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Contains, "Order")]);
    assert_eq!(q("classes starting with Abstract").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Starts, "Abstract")]);
    assert_eq!(q("classes whose name ends with Impl").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Ends, "Impl")]);
    assert_eq!(q("methods containing find").filters, vec![named(NameMatch::Contains, "find")]);
    assert_eq!(q("classi *Impl").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Ends, "Impl")]);
    assert_eq!(q("classi Abstract*").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Starts, "Abstract")]);
    assert_eq!(q("classi *Order*").filters, vec![kinds(&[Kind::Class]), named(NameMatch::Contains, "Order")]);
    assert_eq!(q("file di nome pom.xml").filters, vec![named(NameMatch::Equals, "pom.xml")]);
    assert_eq!(q("metodi chiamati save").filters, vec![named(NameMatch::Equals, "save")]);
    assert_eq!(q("endpoint che iniziano con /api").filters, vec![Filter::Path { text: "/api".into() }], "a route, for an endpoint");
}

#[test]
fn supertypes() {
    assert_eq!(q("classi che estendono BaseService").filters, vec![kinds(&[Kind::Class]), Filter::Extends { name: "BaseService".into() }]);
    assert_eq!(q("classi che implementano Notifier").filters, vec![kinds(&[Kind::Class]), Filter::Implements { name: "Notifier".into() }]);
    assert_eq!(q("classi che implementano l'interfaccia Notifier").filters, vec![kinds(&[Kind::Class]), Filter::Implements { name: "Notifier".into() }]);
    assert_eq!(q("sottoclassi di BaseService"), query(Entity::Types, Op::List, vec![Filter::Extends { name: "BaseService".into() }]));
    assert_eq!(q("trova le implementazioni di OrderService"), query(Entity::Types, Op::List, vec![Filter::Implements { name: "OrderService".into() }]));
    assert_eq!(q("classi che ereditano da Base").filters, vec![kinds(&[Kind::Class]), Filter::Extends { name: "Base".into() }]);
    assert_eq!(q("tipi che derivano da Base").filters, vec![Filter::Subtype { name: "Base".into() }]);
    assert_eq!(q("classi che estendono o implementano Base").filters, vec![kinds(&[Kind::Class]), Filter::Subtype { name: "Base".into() }]);
    assert_eq!(q("classi che non estendono BaseService").filters, vec![kinds(&[Kind::Class]), not(Filter::Extends { name: "BaseService".into() })]);
    assert_eq!(q("classes extending BaseService").filters, vec![kinds(&[Kind::Class]), Filter::Extends { name: "BaseService".into() }]);
    assert_eq!(q("which classes implement Notifier").filters, vec![kinds(&[Kind::Class]), Filter::Implements { name: "Notifier".into() }]);
}

#[test]
fn modifiers_and_what_declarations_have() {
    assert_eq!(q("classi astratte").filters, vec![kinds(&[Kind::Class]), modifier(Modifier::Abstract)]);
    assert_eq!(q("campi statici non final").filters, vec![modifier(Modifier::Static), not(modifier(Modifier::Final))]);
    assert_eq!(q("campi pubblici non final").filters, vec![modifier(Modifier::Public), not(modifier(Modifier::Final))]);
    assert_eq!(q("metodi package private").filters, vec![modifier(Modifier::Package)]);
    assert_eq!(q("metodi default").filters, vec![modifier(Modifier::Default)]);
    assert_eq!(q("interfacce senza implementazioni").filters, vec![kinds(&[Kind::Interface]), not(has(Facet::Implementations))]);
    assert_eq!(q("classi senza metodi").filters, vec![kinds(&[Kind::Class]), not(has(Facet::Methods))]);
    assert_eq!(q("enum vuoti").filters, vec![kinds(&[Kind::Enum]), not(has(Facet::Content))]);
    assert_eq!(q("cartelle vuote").filters, vec![not(has(Facet::Content))]);
    assert_eq!(q("metodi vuoti").filters, vec![not(has(Facet::Content))]);
    assert_eq!(q("classi documentate").filters, vec![kinds(&[Kind::Class]), has(Facet::Javadoc)]);
    assert_eq!(q("metodi non documentati").filters, vec![not(has(Facet::Javadoc))]);
    assert_eq!(q("service senza test").filters, vec![role(Role::Service), not(has(Facet::Tests))]);
    assert_eq!(q("service non testati").filters, vec![role(Role::Service), not(has(Facet::Tests))]);
    assert_eq!(q("untested services").filters, vec![not(has(Facet::Tests)), role(Role::Service)]);
    assert_eq!(q("classi con test").filters, vec![kinds(&[Kind::Class]), has(Facet::Tests)]);
    assert_eq!(q("metodi senza parametri").filters, vec![not(has(Facet::Params))]);
    assert_eq!(q("metodi senza corpo").filters, vec![not(has(Facet::Body))]);
    assert_eq!(q("classes with no javadoc").filters, vec![kinds(&[Kind::Class]), not(has(Facet::Javadoc))]);
    assert_eq!(q("enums without constants").filters, vec![kinds(&[Kind::Enum]), not(has(Facet::Constants))]);
}

#[test]
fn types_returns_and_parameters() {
    assert_eq!(q("campi di tipo Date").filters, vec![Filter::OfType { name: "Date".into() }]);
    assert_eq!(q("metodi che restituiscono List").filters, vec![Filter::OfType { name: "List".into() }]);
    assert_eq!(q("metodi che non restituiscono niente").filters, vec![Filter::OfType { name: "void".into() }]);
    assert_eq!(q("methods returning Optional").filters, vec![Filter::OfType { name: "Optional".into() }]);
    assert_eq!(q("metodi che prendono String").filters, vec![Filter::Param { name: None, of_type: Some("String".into()) }]);
    assert_eq!(q("bean di tipo DataSource").filters, vec![Filter::OfType { name: "DataSource".into() }]);
    assert_eq!(q("file di tipo xml").filters, vec![Filter::Extension { ext: "xml".into() }]);
    assert_eq!(q("tipi di tipo enum").filters, vec![kinds(&[Kind::Enum])]);
    assert_eq!(q("endpoint con parametro idCliente").filters, vec![Filter::Param { name: Some("idCliente".into()), of_type: None }]);
    assert_eq!(q("endpoint con parametro di tipo Long").filters, vec![Filter::Param { name: None, of_type: Some("Long".into()) }]);
    assert_eq!(q("metodi con un parametro di tipo Long").filters, vec![Filter::Param { name: None, of_type: Some("Long".into()) }]);
    assert_eq!(q("find endpoints with param id").filters, vec![Filter::Param { name: Some("id".into()), of_type: None }]);
}

// ── how many, in what order ─────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn comparisons() {
    assert_eq!(q("metodi con più di 5 parametri").filters, vec![measure(Measure::Params, Cmp::Gt, 5)]);
    assert_eq!(q("metodi con piu di cinque parametri").filters, vec![measure(Measure::Params, Cmp::Gt, 5)]);
    assert_eq!(q("classi con almeno 20 metodi").filters, vec![kinds(&[Kind::Class]), measure(Measure::Methods, Cmp::Ge, 20)]);
    assert_eq!(q("classi con meno di 3 campi").filters, vec![kinds(&[Kind::Class]), measure(Measure::Fields, Cmp::Lt, 3)]);
    assert_eq!(q("metodi con al massimo 1 parametro").filters, vec![measure(Measure::Params, Cmp::Le, 1)]);
    assert_eq!(q("metodi con 2 parametri").filters, vec![measure(Measure::Params, Cmp::Eq, 2)]);
    assert_eq!(q("metodi più lunghi di 80 righe").filters, vec![measure(Measure::Lines, Cmp::Gt, 80)]);
    assert_eq!(q("metodi più lunghi di 80 righe nei service").filters, vec![measure(Measure::Lines, Cmp::Gt, 80), role(Role::Service)]);
    assert_eq!(q("metodi lunghi più di 50 righe").filters, vec![measure(Measure::Lines, Cmp::Gt, 50)]);
    assert_eq!(q("metodi oltre 100 righe").filters, vec![measure(Measure::Lines, Cmp::Gt, 100)]);
    assert_eq!(q("metodi più corti di 3 righe").filters, vec![measure(Measure::Lines, Cmp::Lt, 3)]);
    assert_eq!(q("file più grandi di 100 kb").filters, vec![measure(Measure::Size, Cmp::Gt, 100 * 1024)]);
    assert_eq!(q("file più grandi di 2 mb").filters, vec![measure(Measure::Size, Cmp::Gt, 2 * 1024 * 1024)]);
    assert_eq!(q("file più grandi di 50").filters, vec![measure(Measure::Size, Cmp::Gt, 50 * 1024)], "a size with no unit, in KB");
    assert_eq!(q("classi con tra 10 e 20 metodi").filters, vec![kinds(&[Kind::Class]), measure(Measure::Methods, Cmp::Ge, 10), measure(Measure::Methods, Cmp::Le, 20)]);
    assert_eq!(q("cartelle con più di 50 file").filters, vec![measure(Measure::Files, Cmp::Gt, 50)]);
    assert_eq!(q("package con più di 10 classi").filters, vec![measure(Measure::Types, Cmp::Gt, 10)]);
    assert_eq!(q("methods with more than 5 parameters").filters, vec![measure(Measure::Params, Cmp::Gt, 5)]);
    assert_eq!(q("methods longer than 100 lines").filters, vec![measure(Measure::Lines, Cmp::Gt, 100)]);
    assert_eq!(q("files bigger than 1 mb").filters, vec![measure(Measure::Size, Cmp::Gt, 1024 * 1024)]);
    assert_eq!(q("classes with at least 10 fields").filters, vec![kinds(&[Kind::Class]), measure(Measure::Fields, Cmp::Ge, 10)]);
}

#[test]
fn orders_and_cuts() {
    let longest = Some(Order { measure: Some(Measure::Lines), descending: true });
    let got = q("le classi più lunghe");
    assert_eq!((got.order, got.limit), (longest, None));
    let got = q("il metodo più lungo");
    assert_eq!((got.order, got.limit), (longest, Some(Limit { n: 1, last: false })), "the singular wants one");
    let got = q("i primi 10 file più grandi");
    assert_eq!((got.order, got.limit), (Some(Order { measure: Some(Measure::Size), descending: true }), Some(Limit { n: 10, last: false })));
    let got = q("le 5 classi con più metodi");
    assert_eq!((got.order, got.limit), (Some(Order { measure: Some(Measure::Methods), descending: true }), Some(Limit { n: 5, last: false })));
    assert_eq!(q("classi in ordine alfabetico").order, Some(Order { measure: None, descending: false }));
    assert_eq!(q("classi ordinate per numero di metodi").order, Some(Order { measure: Some(Measure::Methods), descending: true }));
    assert_eq!(q("file ordinati per dimensione crescente").order, Some(Order { measure: Some(Measure::Size), descending: false }));
    assert_eq!(q("file modificati di recente").order, Some(Order { measure: Some(Measure::Modified), descending: true }));
    assert_eq!(q("file più recenti").order, Some(Order { measure: Some(Measure::Modified), descending: true }));
    assert_eq!(q("classi con meno campi").order, Some(Order { measure: Some(Measure::Fields), descending: false }));
    let got = q("top 3 longest methods");
    assert_eq!((got.entity, got.order, got.limit), (Entity::Methods, longest, Some(Limit { n: 3, last: false })));
    let got = q("the 10 largest files");
    assert_eq!((got.entity, got.limit), (Entity::Files, Some(Limit { n: 10, last: false })));
    assert_eq!(q("classes with the most methods").order, Some(Order { measure: Some(Measure::Methods), descending: true }));
    assert_eq!(q("gli ultimi 5 file").limit, Some(Limit { n: 5, last: true }));
}

#[test]
fn groups() {
    let g = |text: &str| q(text).group;
    assert_eq!(g("classi per package"), Some(GroupKey::Package));
    assert_eq!(g("conta le classi per package"), Some(GroupKey::Package));
    assert_eq!(g("quante classi ci sono in ogni package"), Some(GroupKey::Package));
    assert_eq!(g("conta i metodi per classe"), Some(GroupKey::Owner));
    assert_eq!(g("file per estensione"), Some(GroupKey::Extension));
    assert_eq!(g("conta i file raggruppati per cartella"), Some(GroupKey::Folder));
    assert_eq!(g("endpoint per controller"), Some(GroupKey::Owner));
    assert_eq!(g("tipi per tipo"), Some(GroupKey::Kind));
    assert_eq!(g("classes by package"), Some(GroupKey::Package));
    assert_eq!(g("count files grouped by extension"), Some(GroupKey::Extension));
    assert_eq!(g("classi x modulo"), Some(GroupKey::Module), "`x` is `per`");
}

// ── endpoints, beans, tests ─────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn endpoints() {
    assert_eq!(q("endpoint POST su /ordini").filters, vec![Filter::Http { method: "POST".into() }, Filter::Path { text: "/ordini".into() }]);
    assert_eq!(q("quanti endpoint GET ci sono").filters, vec![Filter::Http { method: "GET".into() }]);
    assert_eq!(q("endpoint delete").filters, vec![Filter::Http { method: "DELETE".into() }]);
    assert_eq!(q("trova gli endpoint senza @PreAuthorize").filters, vec![not(ann("PreAuthorize"))]);
    assert_eq!(q("endpoint POST senza @Valid").filters, vec![Filter::Http { method: "POST".into() }, not(ann("Valid"))]);
    assert_eq!(q("trova endpoint con annotation @PreAuthorize").filters, vec![ann("PreAuthorize")]);
    assert_eq!(q("mostra gli endpoint POST su /ordini").op, Op::List);
}

#[test]
fn beans_and_libraries() {
    assert_eq!(q("trova i bean di tipo DataSource"), query(Entity::Beans, Op::List, vec![Filter::OfType { name: "DataSource".into() }]));
    assert_eq!(q("bean delle librerie"), query(Entity::Beans, Op::List, vec![Filter::Library]));
    assert_eq!(q("conta i bean del progetto"), query(Entity::Beans, Op::Count, vec![not(Filter::Library)]));
}

#[test]
fn test_sources() {
    assert_eq!(q("classi di test").tests, Tests::Only);
    assert_eq!(q("conta i test").tests, Tests::Only);
    assert_eq!(q("test methods").tests, Tests::Only);
    assert_eq!(q("metodi nei test").tests, Tests::Only);
    assert_eq!(q("classi inclusi i test").tests, Tests::Include);
    assert_eq!(q("conta le classi test incluse").tests, Tests::Include);
    assert_eq!(q("classi esclusi i test").tests, Tests::Exclude);
    assert_eq!(q("metodi non di test").tests, Tests::Exclude);
    assert_eq!(q("classi in src/test").tests, Tests::Include, "a test folder asked for counts its tests");
    assert_eq!(q("classes including tests").tests, Tests::Include);
    assert_eq!(q("conta le classi").tests, Tests::Exclude);
    assert_eq!(q("conta i file").tests, Tests::Include, "a file is a file, test or not");
}

// ── typed in a hurry ────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn typos_are_read_and_said() {
    let r = read_with("conta le intefacce").expect("read");
    assert_eq!(r.query, query(Entity::Types, Op::Count, vec![kinds(&[Kind::Interface])]));
    assert_eq!(r.corrected, vec![("intefacce".to_string(), "interfacce".to_string())]);
    assert_eq!(q("quante interfaccie ci sono"), query(Entity::Types, Op::Count, vec![kinds(&[Kind::Interface])]), "the common misspelling");
    assert_eq!(q("elenca i metdoi pubblci senza javadoc").filters, vec![modifier(Modifier::Public), not(has(Facet::Javadoc))]);
    assert_eq!(q("conta le calssi astrate").filters, vec![kinds(&[Kind::Class]), modifier(Modifier::Abstract)]);
    assert_eq!(q("elenca le cartlle vuote").entity, Entity::Folders);
    assert_eq!(q("contami le enumerazoni").filters, vec![kinds(&[Kind::Enum])]);
}

#[test]
fn verbs_typed_in_a_hurry_still_ask() {
    let r = read_with("elneca i controller").expect("read");
    assert_eq!(r.query, q("elenca i controller"));
    assert_eq!(r.corrected, vec![("elneca".to_string(), "elenca".to_string())]);
    assert_eq!(q("cotnami le interfacce"), q("contami le interfacce"));
    assert_eq!(q("qunate interfacce nel package service"), q("quante interfacce nel package service"));
    assert_eq!(q("mostrmi i service"), q("mostrami i service"));
    assert_eq!(q("trvoa le classi astratte"), q("trova le classi astratte"));
    // a real word is never a verb misspelt: `nostra` is no `mostra`, `prova` no `trova`
    refused("nostra le classi");
    refused("prova le classi");
}

#[test]
fn the_words_not_read_are_the_ones_said() {
    assert_eq!(unread("quali classi usano Lombok"), vec!["usano".to_string(), "Lombok".to_string()]);
    assert_eq!(unread("conta le interfacce colorate"), vec!["colorate".to_string()]);
    assert!(unread("quante interfacce nel package service").is_empty(), "read whole");
    assert!(unread("apri il terminale").is_empty(), "nothing of the structure");
}

#[test]
fn shorthand() {
    assert_eq!(q("qnte interfacce nel pkg service"), query(Entity::Types, Op::Count, vec![kinds(&[Kind::Interface]), Filter::Package { name: "service".into() }]));
    assert_eq!(q("classi ke estendono BaseService").filters, vec![kinds(&[Kind::Class]), Filter::Extends { name: "BaseService".into() }]);
    assert_eq!(q("quanti file x cartella").group, Some(GroupKey::Folder));
    assert_eq!(q("metodi cn @Transactional").filters, vec![ann("Transactional")]);
    assert_eq!(q("classi nn astratte").filters, vec![kinds(&[Kind::Class]), not(modifier(Modifier::Abstract))]);
    assert_eq!(q("metodi pubblici w/o javadoc").filters, vec![modifier(Modifier::Public), not(has(Facet::Javadoc))]);
}

#[test]
fn upper_case_and_punctuation_change_nothing() {
    let plain = q("quante interfacce nel package service");
    assert_eq!(q("QUANTE INTERFACCE NEL PACKAGE service?"), plain);
    assert_eq!(q("Quante interfacce, nel package service?!"), plain);
}

// ── what is not a question about the structure ──────────────────────────────────────────────────────────────────────

#[test]
fn code_requests_are_left_to_the_code() {
    for text in [
        "lista messaggi bozza",
        "conta messaggi falliti",
        "contami i ticket aperti",
        "metodo che conta i messaggi per stato",
        "metodo che restituisce i messaggi in bozza come dto",
        "crea un metodo fibonacci",
        "campo stringa note",
        "trova ordini con stato aperto",
        "aggiungi un campo di tipo Date",
        "lista clienti per città",
        "filtra i clienti attivi di milano",
        "conta i messaggi per stato",
        "ordina i messaggi per data decrescente",
        "nome classe corrente",
        "uuid casuale",
    ] {
        refused(text);
    }
}

#[test]
fn a_noun_alone_is_no_question() {
    for text in ["metodi", "classi", "campi", "file", "endpoint"] {
        refused(text);
    }
}

#[test]
fn the_other_readers_keep_their_questions() {
    for text in [
        "chi ha modificato OrderService",
        "trova i commit di Mario su OrderService la settimana scorsa",
        "quali endpoint arrivano a OrderRepository.delete",
        "endpoint che chiamano OrderService",
        "bean con scope prototype",
        "trova i metodi deprecati usati",
        "quali jsp usano OrdineForm",
        "dove viene iniettato OrderService",
        "file con più todo",
        "query native che toccano ORDINI",
        "cos'è MessageService",
        "statistiche",
        "avvisami quando finisce la build",
        "apri il terminale",
        "rinomina la classe in Fattura",
        "property che contengono timeout",
        "campi del form ordineForm senza validazione",
        "trova le relazioni eager",
        "quali sono i colli di bottiglia",
        "classi più modificate nell'ultimo mese",
    ] {
        refused(text);
    }
}

#[test]
fn a_filter_that_does_not_apply_is_refused_not_dropped() {
    refused("cartelle che estendono BaseService");
    refused("classi .jsp");
    refused("file con @Service");
    refused("endpoint astratti");
    refused("classi senza");
    refused("metodi non");
}
