//! The phrasebook: commands as a person writes them — no verb, articles, the singular or the plural, a throw, a search —
//! against a small neutral project (orders, a filter whose state goes through a factory, a label constant), each with the
//! code it should give. Run with `--nocapture` for the table; the test fails when a case that passed stops passing.

use crate::decl::Decls;
use crate::engine::answer_in;
use crate::habits::NoHabits;
use crate::outcome::{fill, Outcome};
use crate::templates::{Site, Templates};

const PROJECT: &[(&str, &str)] = &[
    ("PredicateFilter.java", "package lib;\npublic interface PredicateFilter<T> { boolean test(T v); }"),
    ("ExactFilter.java", "package lib;\npublic class ExactFilter<T> implements PredicateFilter<T> {\n    public static <T> ExactFilter<T> exact_value(T value) { return null; }\n}"),
    ("OrderState.java", "package shop;\npublic enum OrderState { BOZZA, INVIATO, SCADUTO, CHIUSO }"),
    ("OrderFilter.java", "package shop;\nimport lib.PredicateFilter;\n@Builder\npublic class OrderFilter {\n    private PredicateFilter<OrderState> stato;\n    private PredicateFilter<String> codice;\n}"),
    ("Order.java", "package shop;\npublic class Order {\n    private String code;\n    private OrderState stato;\n}"),
    ("OrderService.java", "package shop;\nimport java.util.*;\npublic interface OrderService {\n    List<Order> searchOrders(OrderFilter filter);\n    Optional<Order> findOrder(OrderFilter filter);\n    long countOrders(OrderFilter filter);\n    boolean is_order_expired(Order order);\n}"),
    ("Labels.java", "package shop;\npublic final class Labels {\n    /** Stato bozza */\n    public static final String BOZZA_LABEL = \"Bozza\";\n}"),
    ("OrderClosedException.java", "package shop;\npublic class OrderClosedException extends RuntimeException { public OrderClosedException(String m) { super(m); } }"),
    ("UsesA.java", "package shop;\nimport static lib.ExactFilter.exact_value;\npublic class UsesA {\n    private OrderService orderService;\n    void a() { orderService.searchOrders(OrderFilter.builder().stato(exact_value(OrderState.INVIATO)).build()); }\n}"),
    ("UsesB.java", "package shop;\nimport static lib.ExactFilter.exact_value;\npublic class UsesB {\n    private OrderService orderService;\n    void b() { orderService.searchOrders(OrderFilter.builder().stato(exact_value(OrderState.CHIUSO)).build()); }\n}"),
];

const HERE: &str = "package shop;\npublic class Screen {\n    private OrderService orderService;\n    void show(Order order) {\n        CARET\n    }\n}\n";

/// The command, and what the answer must contain (`action:id` for an IDE action).
const CASES: &[(&str, &str)] = &[
    ("cerca ordini in stato bozza", "searchOrders(OrderFilter.builder().stato(exact_value(OrderState.BOZZA)).build())"),
    ("ordini bozza", "searchOrders(OrderFilter.builder().stato(exact_value(OrderState.BOZZA)).build())"),
    ("ordini in bozza", "searchOrders(OrderFilter.builder().stato(exact_value(OrderState.BOZZA)).build())"),
    ("per favore cercami gli ordini in bozza", "searchOrders(OrderFilter.builder().stato(exact_value(OrderState.BOZZA)).build())"),
    ("voglio gli ordini inviati", "searchOrders(OrderFilter.builder().stato(exact_value(OrderState.INVIATO)).build())"),
    ("trova l'ordine in stato bozza", "findOrder(OrderFilter.builder().stato(ExactFilter.exact_value(OrderState.BOZZA)).build())"),
    ("ordine in bozza", "findOrder("),
    ("quanti ordini in bozza", "countOrders(OrderFilter.builder().stato(ExactFilter.exact_value(OrderState.BOZZA)).build())"),
    ("conta gli ordini scaduti", "countOrders(OrderFilter.builder().stato(ExactFilter.exact_value(OrderState.SCADUTO)).build())"),
    ("is order expired", "orderService.is_order_expired(order)"),
    ("isOrderExpired", "orderService.is_order_expired(order)"),
    ("ordine expired", "orderService.is_order_expired(order)"),
    ("lancia eccezione ordine chiuso", "throw new OrderClosedException(\"Ordine chiuso\");"),
    ("lancia eccezione stato non valido messaggio ordine già chiuso", "throw new IllegalStateException(\"Ordine già chiuso\");"),
    ("ordini con codice A12", "exact_value(\"A12\")"),
    ("throw OrderClosedException", "throw new OrderClosedException(\"Order closed\");"),
    ("cerca nei file TODO", "action:findproj"),
    ("cerca nel file orderService", "action:find"),
    ("ricerca strutturale $x$.findAll()", "action:ssr"),
];

fn project() -> (Decls, Templates) {
    let d = Decls::from_sources(PROJECT.iter().copied());
    let t = Templates::from_sources(&d, PROJECT.iter().copied());
    (d, t)
}

fn got(d: &Decls, t: &Templates, cmd: &str) -> String {
    let offset = HERE.find("CARET").unwrap();
    match answer_in(d, t, &HERE.replace("CARET", ""), offset, cmd, &[], &NoHabits, Site::default()).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
        Some(Outcome::Actions { hits, .. }) => format!("action:{}", hits.first().map_or("", |h| h.id.as_str())),
        Some(Outcome::Silent(s)) => format!("silent: {}", s.why),
        other => format!("{other:?}"),
    }
}

#[test]
fn phrasebook() {
    let (d, t) = project();
    let mut failed = Vec::new();
    for (cmd, want) in CASES {
        let g = got(&d, &t, cmd);
        let ok = g.replace(char::is_whitespace, "").contains(&want.replace(char::is_whitespace, ""));
        eprintln!("{} «{cmd}»\n     {g}", if ok { "ok  " } else { "MISS" });
        if !ok {
            failed.push(*cmd);
        }
    }
    eprintln!("phrasebook: {} of {}", CASES.len() - failed.len(), CASES.len());
    assert!(failed.is_empty(), "not understood as a person says it: {failed:?}");
}

#[test]
fn sorting_the_list_at_hand_whatever_its_class_is_called() {
    let d = Decls::from_sources([("WInvOrdEntity.java", "package shop;\npublic class WInvOrdEntity {\n    private Long id;\n    public Long getId() { return id; }\n}")]);
    let t = Templates::from_sources(&d, std::iter::empty());
    let here = "package shop;\nimport java.util.List;\npublic class Screen {\n    void show(List<WInvOrdEntity> ordini) {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let code = |cmd: &str| match answer_in(&d, &t, &here.replace("CARET", ""), offset, cmd, &[], &NoHabits, Site::default()).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
        o => format!("{o:?}"),
    };
    assert_eq!(code("sort ordini x id"), "ordini.sort(Comparator.comparing(WInvOrdEntity::getId));");
    assert!(code("merge sort ordini per id").starts_with("List<WInvOrdEntity> sortedOrdini = mergeSort(ordini,"));
}

#[test]
fn a_list_is_named_by_the_call_that_filled_it() {
    let d = Decls::from_sources([("WInvOrdEntity.java", "package shop;\npublic class WInvOrdEntity {\n    private Long id;\n    public Long getId() { return id; }\n}")]);
    let t = Templates::from_sources(&d, std::iter::empty());
    let here = "package shop;\nimport java.util.List;\npublic class Screen {\n    private OrdiniService ordiniService;\n    void show() {\n        List<WInvOrdEntity> result = ordiniService.lista_ordini(42);\n        List<WInvOrdEntity> other = List.of();\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let code = |cmd: &str| match answer_in(&d, &t, &here.replace("CARET", ""), offset, cmd, &[], &NoHabits, Site::default()).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
        o => format!("{o:?}"),
    };
    assert_eq!(code("ordina ordini per id"), "result.sort(Comparator.comparing(WInvOrdEntity::getId));");
}

#[test]
fn a_text_constant_of_a_class_named_for_the_field() {
    let d = Decls::from_sources([
        ("StatiCliente.java", "package shop;\n/** A customer's state, as the legacy table stores it. */\npublic final class StatiCliente {\n    public static final String ATTIVO = \"A\";\n    public static final String SOSPESO = \"S\";\n}"),
        ("Customer.java", "package shop;\npublic class Customer { private String stato; }"),
        ("CustomerService.java", "package shop;\nimport java.util.List;\npublic interface CustomerService {\n    /** @param stato one of {@link shop.model.StatiCliente} */\n    List<Customer> findByStato(String stato);\n}"),
    ]);
    let t = Templates::from_sources(&d, std::iter::empty());
    let here = "package shop;\npublic class Screen {\n    private CustomerService customerService;\n    void show() {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    for cmd in ["cerca clienti stato attivo", "clienti attivi", "clienti stato attivo"] {
        let e = crate::engine::explain_in(&d, &t, &here.replace("CARET", ""), offset, cmd, &NoHabits, Site::default());
        assert_eq!(e.candidates.first().map(|c| c.code.as_str()), Some("customerService.findByStato(StatiCliente.ATTIVO)"), "«{cmd}»: {:?}", e.rejected);
    }
}

#[test]
fn a_count_with_an_unsaid_enum_asks_and_beats_a_method_with_no_verb() {
    let d = Decls::from_sources([
        ("MsgState.java", "package shop;\npublic enum MsgState { BOZZA, ATTESA_VERIFICA, INVIATO }"),
        ("MsgType.java", "package shop;\npublic enum MsgType { REGISTRAZIONE, AVVISO }"),
        ("MsgEntity.java", "package shop;\n@Builder\npublic class MsgEntity { private MsgState comstato; private String code; }"),
        ("MessaggiService.java", "package shop;\npublic interface MessaggiService { long count_messaggi(MsgState stato, MsgType tipo); }"),
        ("MessaggiCustomizer.java", "package shop;\npublic class MessaggiCustomizer { public boolean check_data_scadenza(MsgEntity e) { return true; } }"),
    ]);
    let t = Templates::from_sources(&d, std::iter::empty());
    let here = "package shop;\npublic class Screen {\n    private MessaggiService messaggiService;\n    private MessaggiCustomizer messaggiCustomizer;\n    void show() {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let r = answer_in(&d, &t, &here.replace("CARET", ""), offset, "conta messaggi in attesa verifica", &[], &NoHabits, Site::default()).map(|r| r.outcome);
    let Some(Outcome::Code(c)) = r else { panic!("{r:?}") };
    assert!(c.template.contains("messaggiService.count_messaggi(MsgState.ATTESA_VERIFICA,"), "{}", c.template);
    assert_eq!(c.asks.len(), 1, "the type is asked");
    assert_eq!(c.asks[0].options.iter().map(|o| o.fragment.as_str()).collect::<Vec<_>>(), ["MsgType.REGISTRAZIONE", "MsgType.AVVISO"]);
}

#[test]
fn an_object_at_hand_before_an_empty_builder() {
    let d = Decls::from_sources([
        ("DocRequest.java", "package shop;\n@Builder\npublic class DocRequest { private String code; private Integer version; }"),
        ("DocService.java", "package shop;\npublic interface DocService { byte[] download(DocRequest request); }"),
        ("Archive.java", "package shop;\npublic class Archive { private DocService docService; }"),
    ]);
    let t = Templates::from_sources(&d, std::iter::empty());
    let here = "package shop;\npublic class Screen {\n    private DocService docService;\n    void show(DocRequest richiesta) {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let code = |cmd: &str| match answer_in(&d, &t, &here.replace("CARET", ""), offset, cmd, &[], &NoHabits, Site::default()).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
        o => format!("{o:?}"),
    };
    assert!(code("download doc").contains("docService.download(richiesta)"), "{}", code("download doc"));
    // with something said for it, the builder
    assert!(code("download doc code A1").contains("DocRequest.builder().code(\"A1\").build()"), "{}", code("download doc code A1"));
}

#[test]
fn two_calls_the_project_writes_together() {
    let uses = |cls: &str, ty: &str| {
        format!(
            "package shop;\nimport java.io.*;\npublic class {cls} {{\n    private StorageUtil storage_util;\n    private XmlProcessor xml_processor;\n    void load(DocRef doc) {{\n        val is = storage_util.download_doc(doc);\n        val dati = xml_processor.sneaky_unmarshal(\n                new StreamSource(new InputStreamReader(is, StandardCharsets.UTF_8))\n                , {ty}.class\n        );\n    }}\n}}\n"
        )
    };
    let (a, b) = (uses("ImportA", "PersonType"), uses("ImportB", "CompanyType"));
    let mut files: Vec<(&str, &str)> = vec![
        ("DocRef.java", "package shop;\npublic class DocRef { private String path; }"),
        ("StorageUtil.java", "package shop;\npublic class StorageUtil { public java.io.InputStream download_doc(DocRef d) { return null; } }"),
        ("XmlProcessor.java", "package shop;\npublic class XmlProcessor { public <T> T sneaky_unmarshal(Object s, Class<T> c) { return null; } }"),
        ("PersonType.java", "package shop;\npublic class PersonType { private String name; }"),
        ("CompanyType.java", "package shop;\npublic class CompanyType { private String vat; }"),
        ("RegistrationRequestType.java", "package shop;\npublic class RegistrationRequestType { private String id; }"),
    ];
    files.push(("ImportA.java", a.as_str()));
    files.push(("ImportB.java", b.as_str()));
    let d = Decls::from_sources(files.iter().copied());
    let t = Templates::from_sources(&d, files.iter().copied());
    let here = "package shop;\npublic class Screen {\n    private StorageUtil storage_util;\n    private XmlProcessor xml_processor;\n    void show(DocRef allegato) {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let r = answer_in(&d, &t, &here.replace("CARET", ""), offset, "download doc and sneaky_unmarshal in RegistrationRequestType", &[], &NoHabits, Site::default()).map(|r| r.outcome);
    let Some(Outcome::Code(c)) = r else { panic!("{r:?}") };
    assert!(c.template.contains("val is = storage_util.download_doc(allegato);"), "{}", c.template);
    assert!(c.template.contains("val dati = xml_processor.sneaky_unmarshal(new StreamSource(new InputStreamReader(is, StandardCharsets.UTF_8)), RegistrationRequestType.class);"), "{}", c.template);
}

#[test]
fn an_update_with_nested_builders_and_a_variable() {
    let uses = |cls: &str, st: &str| {
        format!(
            "package shop;\npublic class {cls} {{\n    private OrdiniService ordiniService;\n    void mark(Long idord) {{\n        ordiniService.update_order(\n            OrdersUpdateFilter.builder()\n                .set(OrderSetFilter.builder().stato(OrderState.{st}))\n                .where(OrderFilter.builder().id(idord))\n                .build());\n    }}\n}}\n"
        )
    };
    let (a, b) = (uses("MarkA", "CHIUSO"), uses("MarkB", "BOZZA"));
    let mut files: Vec<(&str, &str)> = vec![
        ("OrderState.java", "package shop;\npublic enum OrderState { BOZZA, CHIUSO, PROCESSARE }"),
        ("OrderSetFilter.java", "package shop;\n@Builder\npublic class OrderSetFilter { private OrderState stato; }"),
        ("OrderFilter.java", "package shop;\n@Builder\npublic class OrderFilter { private Long id; }"),
        ("OrdersUpdateFilter.java", "package shop;\n@Builder\npublic class OrdersUpdateFilter { private OrderSetFilter.OrderSetFilterBuilder set; private OrderFilter.OrderFilterBuilder where; }"),
        ("OrdiniService.java", "package shop;\npublic interface OrdiniService { void update_order(OrdersUpdateFilter f); }"),
    ];
    files.push(("MarkA.java", a.as_str()));
    files.push(("MarkB.java", b.as_str()));
    let d = Decls::from_sources(files.iter().copied());
    let t = Templates::from_sources(&d, files.iter().copied());
    let here = "package shop;\npublic class Screen {\n    private OrdiniService ordiniService;\n    void show(Long idord) {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    for cmd in ["aggiorna ordini imposta stato processare", "aggiorna ordini set stato processare dove id idord"] {
        let r = answer_in(&d, &t, &here.replace("CARET", ""), offset, cmd, &[], &NoHabits, Site::default()).map(|r| r.outcome);
        let Some(Outcome::Code(c)) = r else { panic!("«{cmd}»: {r:?}") };
        let got = c.template.split_whitespace().collect::<String>();
        assert!(got.contains(".set(OrderSetFilter.builder().stato(OrderState.PROCESSARE)).where(OrderFilter.builder().id(idord))"), "«{cmd}»: {}", c.template);
    }
}
