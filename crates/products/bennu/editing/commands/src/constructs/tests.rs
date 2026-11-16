//! The constructs, written where a statement starts.

use crate::decl::tests::sandbox;
use crate::decl::Decls;
use crate::engine::answer;
use crate::habits::NoHabits;
use crate::outcome::{fill, Code, Outcome};

fn decls() -> Decls {
    let mut d = sandbox();
    d.add_source("Payment.java", "package demo;\nimport lombok.Data;\nimport java.math.BigDecimal;\n@Data\npublic class Payment { private BigDecimal amount; private long cents; private boolean active; private String payer; }");
    d.add_source("EventFilter.java", "package demo;\nimport lombok.Builder;\nimport java.time.LocalDate;\n@Builder\npublic class EventFilter { private LocalDate createdFrom; private String place; }");
    d.add_source("EventService.java", "package demo;\npublic interface EventService { java.util.List<Event> list(EventFilter filter); }");
    d.add_source("Event.java", "package demo;\npublic class Event { private Long id; }");
    d.add_source("OrderLookup.java", "package demo;\nimport java.util.Optional;\npublic interface OrderLookup { Optional<Order> findByCode(String code); }");
    d
}

const HERE: &str = "package demo;\n\npublic class Desk {\n    private final MessageService messageService;\n    private final OrderLookup orderLookup;\n    private final EventService eventService;\n\n    void show(List<Message> messages, List<Payment> payments, Message message, Long id, String name) {\n        CARET\n    }\n}\n";

fn reply(cmd: &str) -> Outcome {
    let offset = HERE.find("CARET").unwrap();
    answer(&decls(), &HERE.replace("CARET", ""), offset, cmd, &[], &NoHabits).expect("a reply").outcome
}

fn code(cmd: &str) -> Code {
    match reply(cmd) {
        Outcome::Code(c) => c,
        other => panic!("«{cmd}» gave {other:?}"),
    }
}

fn written(cmd: &str) -> String {
    let c = code(cmd);
    fill(&c.template, &c.asks, &[])
}

#[test]
fn a_list_filtered_by_a_value_a_negation_a_flag() {
    assert_eq!(written("filtra messaggi priorità alta"), "List<Message> highMessages = messages.stream().filter(m -> m.getPriority() == Priority.HIGH).toList();");
    assert_eq!(written("filtra messaggi non bozza"), "List<Message> notDraftMessages = messages.stream().filter(m -> m.getStatus() != MessageStatus.DRAFT).toList();");
    assert_eq!(written("filtra pagamenti attivi"), "List<Payment> activePayments = payments.stream().filter(payment -> payment.isActive()).toList();");
    assert_eq!(written("filtra messaggi mittente mario"), "List<Message> messages2 = messages.stream().filter(m -> \"mario\".equals(m.getSender())).toList();");
}

#[test]
fn a_filter_with_nothing_to_filter_by_asks_for_a_field() {
    let Outcome::Silent(s) = reply("filtra messaggi") else { panic!() };
    assert!(s.chips.contains(&"status".to_string()));
}

#[test]
fn grouped_counted_indexed_and_deduplicated_by_a_field() {
    assert_eq!(written("raggruppa messaggi per mittente"), "Map<String, List<Message>> messagesBySender = messages.stream().collect(Collectors.groupingBy(Message::getSender));");
    assert_eq!(written("conteggia messaggi per stato"), "Map<MessageStatus, Long> messageCountByStatus = messages.stream().collect(Collectors.groupingBy(Message::getStatus, Collectors.counting()));");
    assert_eq!(written("indicizza messaggi per id"), "Map<Long, Message> messageById = messages.stream().collect(Collectors.toMap(Message::getId, Function.identity(), (a, b) -> a));");
    assert!(written("messaggi distinti per mittente").contains("Collectors.toMap(Message::getSender, Function.identity(), (a, b) -> a, LinkedHashMap::new)).values()"));
    let c = code("raggruppa messaggi per mittente");
    assert!(c.imports.contains(&"java.util.stream.Collectors".to_string()), "{:?}", c.imports);
}

#[test]
fn summed_by_the_number_type() {
    assert_eq!(written("somma importo pagamenti"), "BigDecimal totalAmount = payments.stream().map(Payment::getAmount).reduce(BigDecimal.ZERO, BigDecimal::add);");
    assert_eq!(written("somma cents pagamenti"), "long totalCents = payments.stream().mapToLong(Payment::getCents).sum();");
}

#[test]
fn the_first_the_latest_the_top_ones() {
    assert_eq!(written("primo messaggio bozza"), "Optional<Message> firstMessage = messages.stream().filter(m -> m.getStatus() == MessageStatus.DRAFT).findFirst();");
    assert_eq!(written("messaggio più recente"), "Optional<Message> latestMessage = messages.stream().max(Comparator.comparing(Message::getCreatedAt));");
    assert_eq!(written("primi 5 messaggi per data decrescente"), "List<Message> top5Messages = messages.stream().sorted(Comparator.comparing(Message::getCreatedAt).reversed()).limit(5).toList();");
}

#[test]
fn a_search_verb_keeps_a_value_a_value() {
    // `media` is a priority here, not an average
    assert!(written("lista messaggi priorità alta").contains("messageService.list("));
}

#[test]
fn an_object_made_with_its_builder_or_with_setters() {
    assert_eq!(written("crea customer ref città roma"), "CustomerRef customerRef = CustomerRef.builder().city(\"roma\").build();");
    assert_eq!(written("crea messaggio bozza mittente mario"), "Message draftMessage = new Message();\ndraftMessage.setStatus(MessageStatus.DRAFT);\ndraftMessage.setSender(\"mario\");");
}

#[test]
fn a_field_set_on_the_object_in_scope() {
    assert_eq!(written("imposta stato inviato su messaggio"), "message.setStatus(MessageStatus.SENT);");
}

#[test]
fn a_date_said_in_words() {
    assert_eq!(written("lista eventi ultimi 7 giorni"), "List<Event> events = eventService.list(EventFilter.builder().createdFrom(LocalDate.now().minusDays(7)).build());");
    assert!(written("filtra messaggi ultimi 7 giorni").contains("m.getCreatedAt().isAfter(LocalDate.now().minusDays(7))"));
    assert!(written("lista eventi di oggi").contains(".createdFrom(LocalDate.now())"));
}

#[test]
fn an_absent_value_fails() {
    assert_eq!(written("trova ordine codice abc o errore"), "Order order = orderLookup.findByCode(\"abc\").orElseThrow();");
    let mut d = decls();
    d.add_source("OrderNotFoundException.java", "package demo;\npublic class OrderNotFoundException extends RuntimeException { public OrderNotFoundException(String m) { super(m); } }");
    let offset = HERE.find("CARET").unwrap();
    let Outcome::Code(c) = answer(&d, &HERE.replace("CARET", ""), offset, "trova ordine codice abc altrimenti eccezione", &[], &NoHabits).unwrap().outcome else { panic!() };
    assert_eq!(c.template, "Order order = orderLookup.findByCode(\"abc\").orElseThrow(() -> new OrderNotFoundException(\"Order non trovato\"));");
}

#[test]
fn an_absent_value_fails_with_the_exception_the_project_throws_for_it() {
    // the project's own `orElseThrow`s use an exception whose name says nothing of «not found»
    let mut d = decls();
    d.add_source("Gone.java", "package demo;\npublic class Gone extends RuntimeException { public Gone(String m) { super(m); } }");
    let uses = "package demo;\npublic class Uses {\n    Order a(OrderLookup l) {\n        return l.findByCode(\"x\").orElseThrow(() -> new Gone(\"manca\"));\n    }\n}\n";
    d.add_source("Uses.java", uses);
    let t = crate::templates::Templates::from_sources(&d, [("Uses.java", uses)]);
    let offset = HERE.find("CARET").unwrap();
    let r = crate::engine::answer_in(&d, &t, &HERE.replace("CARET", ""), offset, "trova ordine codice abc o errore", &[], &NoHabits, crate::templates::Site::default());
    let Some(Outcome::Code(c)) = r.map(|r| r.outcome) else { panic!() };
    assert!(c.template.contains(".orElseThrow(() -> new Gone("), "{}", c.template);
    assert_eq!(t.does("Uses", "a"), ["absent.throw"]);
}

#[test]
fn guards_on_a_variable() {
    assert_eq!(written("controlla che id non sia nullo"), "Objects.requireNonNull(id, \"id\");");
    assert!(written("verifica che messaggi non sia vuota").starts_with("if (messages.isEmpty()) {"));
    assert!(written("verifica che name non sia vuoto").starts_with("if (name == null || name.isBlank()) {"));
}

#[test]
fn a_name_with_error_in_it_is_no_fallback_and_the_longest_name_wins() {
    let src = "package demo;\npublic class G {\n    void g(Object onError, Object project, Object projectDep) {\n        CARET\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let w = |cmd: &str| match answer(&decls(), &src.replace("CARET", ""), offset, cmd, &[], &NoHabits).unwrap().outcome {
        Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
        other => panic!("«{cmd}» gave {other:?}"),
    };
    assert_eq!(w("controlla che on error non sia nullo"), "Objects.requireNonNull(onError, \"onError\");");
    assert_eq!(w("controlla che project dep non sia nullo"), "Objects.requireNonNull(projectDep, \"projectDep\");");
}

#[test]
fn every_page_a_batch_a_retry() {
    let pages = written("per ogni pagina di messaggi bozza");
    assert!(pages.starts_with("Pageable page = PageRequest.of(0, 100);\nPage<Message> messagePage;\ndo {\n    messagePage = messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build(), page);"), "{pages}");
    assert!(written("messaggi a blocchi di 50").contains("messages.subList(i, Math.min(i + 50, messages.size()))"));
    let c = code("riprova 3 volte lista messaggi bozza");
    assert!(c.template.contains("retry(() -> messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build()), 3)"), "{}", c.template);
    assert!(c.extra_member.as_deref().is_some_and(|m| m.starts_with("private static <T> T retry(")));
}

#[test]
fn a_chain_on_the_list_just_computed() {
    let w = written("lista messaggi bozza e raggruppali per mittente");
    assert!(w.contains("List<Message> draftMessages = messageService.list("), "{w}");
    assert!(w.contains("draftMessages.stream().collect(Collectors.groupingBy(Message::getSender))"), "{w}");
}

#[test]
fn throw_an_exception_named_in_words() {
    let mut d = sandbox();
    d.add_source("OrderClosedException.java", "package demo;\npublic class OrderClosedException extends RuntimeException { public OrderClosedException(String m) { super(m); } }");
    let src = "package demo;\npublic class X {\n    void show() {\n        CARET\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let code = |cmd: &str| match crate::engine::answer(&d, &src.replace("CARET", ""), offset, cmd, &[], &NoHabits).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => c.template,
        other => panic!("«{cmd}»: {other:?}"),
    };
    assert_eq!(code("lancia eccezione stato non valido messaggio ordine già chiuso"), "throw new IllegalStateException(\"Ordine già chiuso\");");
    assert_eq!(code("throw OrderClosedException"), "throw new OrderClosedException(\"Order closed\");", "its only constructor takes a message");
    assert_eq!(code("lancia eccezione order closed messaggio ordine chiuso"), "throw new OrderClosedException(\"Ordine chiuso\");");
    assert_eq!(code("solleva argomento non valido"), "throw new IllegalArgumentException();");
}

/// The command answered at the caret of [`HERE`], with templates read from `uses` (one more file of the project).
fn written_beside(uses: &str) -> crate::outcome::Code {
    let mut d = decls();
    d.add_source("Uses.java", uses);
    let t = crate::templates::Templates::from_sources(&d, [("Uses.java", uses)]);
    let offset = HERE.find("CARET").unwrap();
    match crate::engine::answer_in(&d, &t, &HERE.replace("CARET", ""), offset, "controlla che id non sia nullo", &[], &NoHabits, crate::templates::Site::default()).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => c,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_null_check_written_the_projects_way() {
    // a library's check method, imported where the project calls it
    let c = written_beside("package demo;\nimport org.springframework.util.Assert;\npublic class Uses {\n    void a(Order o, Long n) {\n        Assert.notNull(o, \"o\");\n        Assert.notNull(n, \"n\");\n    }\n}\n");
    assert_eq!(c.template, "Assert.notNull(id, \"id è nullo\");");
    assert!(c.imports.contains(&"org.springframework.util.Assert".to_string()), "{:?}", c.imports);
    // an `if` that throws the project's exception, which the emptiness checks then throw too
    let c = written_beside("package demo;\npublic class Uses {\n    void a(Order o) {\n        if (o == null) throw new BadInput(\"manca\");\n    }\n}\n");
    assert_eq!(c.template, "if (id == null) {\n    throw new BadInput(\"id è nullo\");\n}");
    // no habit: the JDK's
    let c = written_beside("package demo;\npublic class Uses {\n    void a() {}\n}\n");
    assert_eq!(c.template, "Objects.requireNonNull(id, \"id\");");
}

#[test]
fn an_absent_value_fails_through_the_method_the_project_already_has_for_it() {
    let mut d = decls();
    let helper = "package demo;\npublic class Orders {\n    private OrderLookup lookup;\n    public Order byCode(String code) {\n        return lookup.findByCode(code).orElseThrow(() -> new IllegalStateException(\"manca\"));\n    }\n}\n";
    d.add_source("Orders.java", helper);
    let t = crate::templates::Templates::from_sources(&d, [("Orders.java", helper)]);
    let here = "package demo;\n\npublic class Desk {\n    private final OrderLookup orderLookup;\n    private final Orders orders;\n\n    void show() {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let r = crate::engine::answer_in(&d, &t, &here.replace("CARET", ""), offset, "trova ordine codice abc o errore", &[], &NoHabits, crate::templates::Site::default());
    let Some(Outcome::Code(c)) = r.map(|r| r.outcome) else { panic!() };
    assert_eq!(c.template, "Order order = orders.byCode(\"abc\");");
    assert!(c.why.iter().any(|w| w.text.contains("Orders.byCode")), "{:?}", c.why);
}

#[test]
fn a_method_that_already_fails_is_kept_for_a_command_that_asks_to_fail() {
    let mut d = sandbox();
    let orders = "package demo;\nimport java.util.Optional;\npublic class Orders {\n    private OrderLookup lookup;\n    public Optional<Order> findOrder(String code) {\n        return lookup.findByCode(code);\n    }\n    public Order getOrder(String code) {\n        return lookup.findByCode(code).orElseThrow(() -> new IllegalStateException(\"manca\"));\n    }\n}\n";
    d.add_source("OrderLookup.java", "package demo;\nimport java.util.Optional;\npublic interface OrderLookup { Optional<Order> findByCode(String code); }");
    d.add_source("Orders.java", orders);
    let t = crate::templates::Templates::from_sources(&d, [("Orders.java", orders)]);
    let here = "package demo;\n\npublic class Desk {\n    private final Orders orders;\n\n    void show() {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let code = |cmd: &str| match crate::engine::answer_in(&d, &t, &here.replace("CARET", ""), offset, cmd, &[], &NoHabits, crate::templates::Site::default()).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
        other => panic!("«{cmd}»: {other:?}"),
    };
    assert_eq!(code("trova order codice abc"), "Optional<Order> order = orders.findOrder(\"abc\");");
    assert_eq!(code("trova order codice abc o errore"), "Order order = orders.getOrder(\"abc\");");
}
