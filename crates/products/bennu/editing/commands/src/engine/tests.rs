//! The engine, end to end: commands typed in the classes of the sandbox, and what each becomes.

use super::*;
use crate::decl::tests::sandbox;
use crate::habits::{Learned, NoHabits};
use crate::outcome::{fill, Code, Placement};

/// The class the commands are typed in: two services held, a mapper, variables of the same type twice.
const INBOX: &str = "package demo;\n\nimport java.util.List;\n\npublic class InboxScreen {\n    private final MessageService messageService;\n    private final MessageMapper messageMapper;\n\n    void show(List<Message> messages, MessageStatus a, MessageStatus b, Priority min, Priority max) {\n        CARET\n    }\n}\n";
const CUSTOMERS: &str = "package demo;\n\npublic class CustomerScreen {\n    private CustomerService customers;\n\n    void show() {\n        CARET\n    }\n}\n";
const BOTH: &str = "package demo;\n\npublic class BothScreen {\n    private MessageService messageService;\n    private MessageArchiveService archive;\n\n    void show() {\n        CARET\n    }\n}\n";
const EMPTY: &str = "package demo;\n\npublic class EmptyScreen {\n    void show() {\n        CARET\n    }\n}\n";

fn reply_in(class: &str, cmd: &str, habits: &dyn Habits) -> Reply {
    let offset = class.find("CARET").unwrap();
    let src = class.replace("CARET", "");
    answer(&sandbox(), &src, offset, cmd, &[], habits).expect("a reply")
}

fn code_in(class: &str, cmd: &str) -> Code {
    match reply_in(class, cmd, &NoHabits).outcome {
        Outcome::Code(c) => c,
        other => panic!("«{cmd}» gave {other:?}"),
    }
}

/// The code with every question answered by its first option.
fn written(class: &str, cmd: &str) -> String {
    let c = code_in(class, cmd);
    fill(&c.template, &c.asks, &[])
}

fn silent(class: &str, cmd: &str) -> Silent {
    match reply_in(class, cmd, &NoHabits).outcome {
        Outcome::Silent(s) => s,
        other => panic!("«{cmd}» should stay silent, gave {other:?}"),
    }
}

const LIST: &str = "List<Message> ";

#[test]
fn values_without_naming_the_fields() {
    assert_eq!(written(INBOX, "lista messaggi bozza a11"), format!("{LIST}draftA11Messages = messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).kind(MessageKind.A11).build());"));
}

#[test]
fn fields_named_and_valued() {
    assert_eq!(written(INBOX, "lista messaggi stato bozza tipo a11"), format!("{LIST}draftA11Messages = messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).kind(MessageKind.A11).build());"));
}

#[test]
fn english_shuffled_and_upper_case() {
    assert!(written(INBOX, "LIST MESSAGES A11 DRAFT").contains("MessageFilter.builder().status(MessageStatus.DRAFT).kind(MessageKind.A11).build()"));
}

#[test]
fn after_an_assignment_it_is_a_bare_expression() {
    let src = "package demo;\npublic class InboxScreen {\n    private final MessageService messageService;\n    void show() {\n        var x = CARET\n    }\n}\n";
    assert_eq!(written(src, "conta messaggi inviati"), "messageService.count(MessageFilter.builder().status(MessageStatus.SENT).build())");
}

#[test]
fn counting_and_deleting() {
    assert_eq!(written(INBOX, "conta messaggi falliti"), "long failedMessageCount = messageService.count(MessageFilter.builder().status(MessageStatus.FAILED).build());");
    assert_eq!(written(INBOX, "elimina messaggi falliti"), "messageService.deleteAll(MessageFilter.builder().status(MessageStatus.FAILED).build());");
}

#[test]
fn deleting_everything_is_dangerous_and_less_sure() {
    let c = code_in(INBOX, "elimina messaggi");
    assert!(c.danger);
    assert!(c.confidence <= 0.5);
}

#[test]
fn a_field_without_value_and_two_variables_of_its_type_is_a_question() {
    let c = code_in(INBOX, "lista messaggi dello stato");
    assert_eq!(c.asks.len(), 1);
    assert_eq!(c.asks[0].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    assert!(fill(&c.template, &c.asks, &[1]).contains(".status(b)"));
}

#[test]
fn two_questions_at_once() {
    let c = code_in(INBOX, "lista messaggi archiviati per priorità");
    assert_eq!(c.asks.len(), 2, "{:?}", c.asks);
    let both = fill(&c.template, &c.asks, &[1, 1]);
    assert!(both.contains(".visibility(Visibility.ARCHIVED).priority(max)"), "{both}");
    let first = fill(&c.template, &c.asks, &[0, 0]);
    assert!(first.contains(".status(MessageStatus.ARCHIVED).priority(min)"), "{first}");
}

#[test]
fn a_remembered_answer_is_not_asked_again() {
    let mut h = Learned::default();
    h.choices.insert("value:archiviati@MessageFilter".into(), ("visibility".into(), true));
    let r = reply_in(INBOX, "elimina messaggi archiviati", &h);
    let Outcome::Code(c) = r.outcome else { panic!() };
    assert!(c.asks.is_empty());
    assert!(c.template.contains(".visibility(Visibility.ARCHIVED)"));
    assert!(c.why.iter().any(|w| w.text.contains("ricordare")));
}

#[test]
fn a_last_choice_is_offered_first_but_still_asked() {
    let mut h = Learned::default();
    h.choices.insert("value:archiviati@MessageFilter".into(), ("visibility".into(), false));
    let Outcome::Code(c) = reply_in(INBOX, "elimina messaggi archiviati", &h).outcome else { panic!() };
    assert_eq!(c.asks.len(), 1);
    assert_eq!(c.asks[0].options[c.asks[0].preselect].label, "visibility");
}

#[test]
fn a_variable_named_like_the_field_is_taken_without_asking() {
    let src = "package demo;\npublic class X {\n    private final MessageService messageService;\n    void show(MessageStatus status, MessageStatus other) {\n        CARET\n    }\n}\n";
    let c = code_in(src, "lista messaggi per stato");
    assert!(c.asks.is_empty());
    assert!(c.template.contains(".status(status)"));
}

#[test]
fn typos_are_corrected_and_paid_for() {
    let c = code_in(INBOX, "lsita mesaggi bozza");
    assert!(c.template.contains(".status(MessageStatus.DRAFT)"));
    assert!(c.confidence < 0.7);
    let r = reply_in(INBOX, "lsita mesaggi bozza", &NoHabits);
    assert!(r.words.iter().any(|w| w.role == "fixed" && w.text == "lsita"));
}

#[test]
fn codes_are_never_corrected() {
    let s = silent(INBOX, "lista messaggi a12");
    assert_eq!(s.chips, ["a11"]);
    assert_eq!(s.replace, "a12");
}

#[test]
fn an_unknown_value_after_a_field_lists_the_values() {
    let s = silent(INBOX, "lista messaggi priorità urgentissima");
    assert_eq!(s.chips, ["high", "normal", "low"]);
}

#[test]
fn two_words_equally_near_are_offered_not_guessed() {
    let s = silent(CUSTOMERS, "lista clienti retaile");
    assert!(s.chips.contains(&"retail".to_string()) && s.chips.contains(&"retailer".to_string()), "{s:?}");
}

#[test]
fn negation_with_a_setter_that_excludes() {
    assert!(written(INBOX, "lista messaggi non in bozza").contains("MessageFilter.builder().statusNot(MessageStatus.DRAFT).build()"));
    assert!(written(INBOX, "lista messaggi a11 tranne le bozze").contains(".kind(MessageKind.A11).statusNot(MessageStatus.DRAFT)"));
}

#[test]
fn negation_with_a_setter_taking_several() {
    assert!(written(CUSTOMERS, "lista clienti non business").contains(".segmentIn(List.of(Segment.RETAIL, Segment.RETAILER, Segment.PUBLIC))"));
}

#[test]
fn negation_the_filter_cannot_say_is_refused_with_the_other_values() {
    let s = silent(INBOX, "lista messaggi non priorità alta");
    assert_eq!(s.chips, ["normal", "low"]);
    assert_eq!(s.replace, "non priorità alta");
    assert_eq!(s.into, "priorità {chip}");
}

#[test]
fn negated_boolean_is_false() {
    assert!(written(CUSTOMERS, "lista clienti non attivi").contains("CustomerQuery.builder().active(false).build()"));
}

#[test]
fn strings_take_the_words_after_their_field() {
    assert!(written(CUSTOMERS, "lista clienti città san marino").contains(".city(\"san marino\")"));
}

#[test]
fn the_service_at_hand_wins_and_says_so() {
    let c = code_in(INBOX, "lista messaggi bozza");
    assert!(c.template.contains("messageService.list("));
    assert!(c.why.iter().any(|w| w.text.contains("già un campo")));
}

#[test]
fn two_services_at_hand_is_a_question_between_whole_calls() {
    let c = code_in(BOTH, "lista messaggi bozza");
    assert_eq!(c.asks.len(), 1);
    let labels: Vec<&str> = c.asks[0].options.iter().map(|o| o.label.as_str()).collect();
    assert!(labels.contains(&"MessageService") && labels.contains(&"MessageArchiveService"), "{labels:?}");
}

#[test]
fn the_service_named_settles_it() {
    assert!(written(BOTH, "cerca nell archivio messaggi bozza").contains("archive.search("));
}

#[test]
fn a_service_not_at_hand_is_injected() {
    let c = code_in(EMPTY, "lista clienti attivi");
    assert_eq!(c.inject.as_deref(), Some("private final CustomerService customerService;"));
    assert!(c.template.contains("customerService.find(CustomerQuery.builder().active(true).build())"));
}

#[test]
fn an_injected_field_follows_how_the_class_takes_its_dependencies() {
    let lombok = "package demo;\n@RequiredArgsConstructor\npublic class X {\n    void show() {\n        CARET\n    }\n}\n";
    let c = code_in(lombok, "lista clienti attivi");
    assert_eq!(c.inject.as_deref(), Some("private final CustomerService customerService;"));
    assert!(!c.why.iter().any(|w| w.text.contains("costruttore")));
    let autowired = "package demo;\npublic class X {\n    @Autowired\n    private MessageService messageService;\n    void show() {\n        CARET\n    }\n}\n";
    assert_eq!(code_in(autowired, "lista clienti attivi").inject.as_deref(), Some("@Autowired\nprivate CustomerService customerService;"));
    let inject = "package demo;\npublic class X {\n    @Inject\n    private MessageService messageService;\n    void show() {\n        CARET\n    }\n}\n";
    assert_eq!(code_in(inject, "lista clienti attivi").inject.as_deref(), Some("@Inject\nprivate CustomerService customerService;"));
    let plain = code_in(EMPTY, "lista clienti attivi");
    assert!(plain.why.iter().any(|w| w.text.contains("non ha un costruttore")));
    assert!(plain.extra_edits.is_empty());
}

#[test]
fn one_constructor_storing_its_parameters_takes_the_new_one() {
    let src = "package demo;\npublic class X {\n    private final MessageService messageService;\n\n    public X(MessageService messageService) {\n        this.messageService = messageService;\n    }\n\n    void show() {\n        CARET\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let clean = src.replace("CARET", "");
    let Outcome::Code(c) = answer(&sandbox(), &clean, offset, "lista clienti attivi", &[], &NoHabits).unwrap().outcome else { panic!() };
    let mut out = clean.clone();
    let mut edits = c.extra_edits.clone();
    edits.sort_by_key(|e| std::cmp::Reverse(e.at));
    for e in edits {
        out.insert_str(e.at, &e.text);
    }
    assert!(out.contains("public X(MessageService messageService, CustomerService customerService) {\n        this.messageService = messageService;\n        this.customerService = customerService;\n    }"), "{out}");
}

#[test]
fn several_constructors_or_one_that_does_more_are_only_said() {
    let two = "package demo;\npublic class X {\n    private final MessageService m;\n    public X() { this.m = null; }\n    public X(MessageService m) { this.m = m; }\n    void show() {\n        CARET\n    }\n}\n";
    let c = code_in(two, "lista clienti attivi");
    assert!(c.extra_edits.is_empty());
    assert!(c.why.iter().any(|w| w.text.contains("2 costruttori")));
    let busy = "package demo;\npublic class X {\n    private final MessageService m;\n    public X(MessageService m) { this.m = m; init(); }\n    void show() {\n        CARET\n    }\n}\n";
    let c = code_in(busy, "lista clienti attivi");
    assert!(c.extra_edits.is_empty() || c.extra_edits.len() == 2, "a call besides the assignments is still the same shape");
}

const ORDERS: &str = "package demo;\npublic class OrderScreen {\n    private final OrderService orderService;\n    void show() {\n        var x = CARET;\n    }\n}\n";

#[test]
fn a_field_of_a_nested_object_gets_its_own_builder() {
    assert_eq!(
        written(ORDERS, "lista ordini pagati cliente città roma"),
        "orderService.list(OrderFilter.builder().status(OrderStatus.PAID).customer(CustomerRef.builder().city(\"roma\").build()).build())"
    );
}

#[test]
fn a_value_only_a_nested_field_takes_goes_there() {
    assert_eq!(written(ORDERS, "lista ordini business attivi"), "orderService.list(OrderFilter.builder().customer(CustomerRef.builder().segment(Segment.BUSINESS).active(true).build()).build())");
}

#[test]
fn the_first_level_wins_unless_the_object_is_named() {
    let src = "package demo;\npublic class S {\n    private final OrderService orderService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    assert!(written(src, "lista ordini priorità alta").contains(".priority(Priority.HIGH)"));
    let c = code_in(ORDERS, "lista ordini cliente business");
    assert!(c.understood.contains("customer.segment = BUSINESS"), "{}", c.understood);
}

#[test]
fn a_field_named_in_several_words() {
    let src = "package demo;\npublic class X {\n    private final MessageRepository repo;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    // `findBySenderAndKind(String sender, MessageKind kind)`: a string after its parameter's name
    assert_eq!(written(src, "trova messaggi sender rossi a11"), "repo.findBySenderAndKind(\"rossi\", MessageKind.A11)");
    let mut d = sandbox();
    d.add_source("Event.java", "package demo;\nimport lombok.Builder;\n@Builder\npublic class EventFilter { private String creationPlace; private boolean openAir; }");
    d.add_source("EventService.java", "package demo;\npublic interface EventService { java.util.List<Event> list(EventFilter f); }");
    let src = "package demo;\npublic class X {\n    private final EventService eventService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let clean = src.replace("CARET", "");
    let Outcome::Code(c) = answer(&d, &clean, offset, "lista eventi creation place roma open air", &[], &NoHabits).unwrap().outcome else { panic!() };
    assert_eq!(c.template, "eventService.list(EventFilter.builder().creationPlace(\"roma\").openAir(true).build())");
}

#[test]
fn a_page_in_a_method_name_is_no_request_for_paging() {
    let mut d = sandbox();
    d.add_source("ReportService.java", "package demo;\npublic interface ReportService { java.util.List<Report> findPage(String author); }");
    let src = "package demo;\npublic class X {\n    private final ReportService reportService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let clean = src.replace("CARET", "");
    let Outcome::Code(c) = answer(&d, &clean, offset, "trova report page author rossi", &[], &NoHabits).unwrap().outcome else { panic!() };
    assert_eq!(fill(&c.template, &c.asks, &[]), "reportService.findPage(\"rossi\")");
    // a Pageable method asked for a page still needs one
    assert!(matches!(answer(&sandbox(), &clean, offset, "trova report paginati", &[], &NoHabits).unwrap().outcome, Outcome::Silent(_) | Outcome::Actions { .. }));
}

/// Legacy code: string constants where newer code has enums.
fn legacy() -> crate::decl::Decls {
    let mut d = sandbox();
    d.add_source("Costanti.java", "package demo;\npublic final class Costanti {\n  public static final String STATO_BOZZA = \"B\";\n  public static final String STATO_INVIATA = \"I\";\n  public static final String TIPO_FS11 = \"FS11\";\n  private Costanti() {}\n}");
    d.add_source("Stati.java", "package demo;\npublic interface Stati { String ARCHIVIATA = \"A\"; }");
    d.add_source("PraticaFilter.java", "package demo;\nimport lombok.Builder;\n@Builder\npublic class PraticaFilter { private String stato; private String tipo; }");
    d.add_source("PraticaService.java", "package demo;\npublic interface PraticaService { java.util.List<Pratica> cerca(PraticaFilter f); }");
    d
}

fn legacy_code(cmd: &str) -> Code {
    let src = "package demo;\npublic class X {\n    private final PraticaService praticaService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    match answer(&legacy(), &src.replace("CARET", ""), offset, cmd, &[], &NoHabits).unwrap().outcome {
        Outcome::Code(c) => c,
        other => panic!("«{cmd}»: {other:?}"),
    }
}

#[test]
fn string_constants_are_values_too() {
    let c = legacy_code("cerca pratiche stato bozza");
    assert_eq!(c.template, "praticaService.cerca(PraticaFilter.builder().stato(Costanti.STATO_BOZZA).build())");
}

#[test]
fn an_interface_constant_and_a_full_name_count() {
    let c = legacy_code("cerca pratiche stato archiviata tipo tipofs11");
    assert_eq!(c.template, "praticaService.cerca(PraticaFilter.builder().stato(Stati.ARCHIVIATA).tipo(Costanti.TIPO_FS11).build())");
}

#[test]
fn a_string_constant_goes_to_the_field_its_name_says() {
    // both fields take a String; `STATO_BOZZA` says which
    let c = legacy_code("cerca pratiche bozza");
    assert_eq!(c.template, "praticaService.cerca(PraticaFilter.builder().stato(Costanti.STATO_BOZZA).build())");
}

#[test]
fn a_string_constant_naming_no_field_fills_none() {
    // a text kept in a constant that speaks of no field is no value of any: no guess, said with confidence or asked
    let mut d = legacy();
    d.add_source("Valori.java", "package demo;\npublic final class Valori { public static final String NESSUNO = \"\"; }");
    let src = "package demo;\npublic class X {\n    private final PraticaService praticaService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let o = answer(&d, &src.replace("CARET", ""), offset, "cerca pratiche nessuno", &[], &NoHabits).unwrap().outcome;
    assert!(!matches!(&o, Outcome::Code(c) if c.template.contains("NESSUNO")), "{o:?}");
}

#[test]
fn a_text_constant_goes_only_where_it_speaks_of_the_field() {
    let mut d = legacy();
    d.add_source("PraticaRepo.java", "package demo;\npublic interface PraticaRepo { java.util.List<Pratica> findByStato(String stato); java.util.List<Pratica> findByTipo(String tipo); }");
    let src = "package demo;\npublic class X {\n    private final PraticaRepo repo;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let ans = |cmd: &str| answer(&d, &src.replace("CARET", ""), offset, cmd, &[], &NoHabits).unwrap().outcome;
    // `STATO_BOZZA` names the field: findByStato, no question
    let Outcome::Code(c) = ans("trova pratiche bozza") else { panic!() };
    assert_eq!(c.template, "repo.findByStato(Costanti.STATO_BOZZA)");
    // a constant that names neither goes into neither
    d.add_source("Valori.java", "package demo;\npublic final class Valori { public static final String NESSUNO = \"\"; }");
    let offset = src.find("CARET").unwrap();
    let o = answer(&d, &src.replace("CARET", ""), offset, "trova pratiche nessuno", &[], &NoHabits).unwrap().outcome;
    assert!(!matches!(&o, Outcome::Code(c) if c.template.contains("NESSUNO")), "{o:?}");
}

#[test]
fn plain_parameters_are_filled_by_type() {
    let src = "package demo;\npublic class X {\n    private final MessageRepository repo;\n    void show() {\n        CARET\n    }\n}\n";
    assert_eq!(written(src, "trova messaggi bozza"), "List<Message> draftMessages = repo.findByStatus(MessageStatus.DRAFT);");
}

#[test]
fn paging_needs_a_page() {
    let src = "package demo;\npublic class X {\n    private final MessageService messageService;\n    void show(Pageable pageable) {\n        CARET\n    }\n}\n";
    assert!(written(src, "lista messaggi bozza paginati").contains(".build(), pageable)"));
    assert!(silent(INBOX, "lista messaggi bozza paginati").why.contains("pagina"));
}

#[test]
fn two_statements_pass_the_list_on() {
    assert_eq!(
        written(INBOX, "lista messaggi bozza e mappali in dto"),
        "List<Message> draftMessages = messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\nList<MessageDto> messageDtos = draftMessages.stream().map(messageMapper::toDto).toList();"
    );
}

#[test]
fn the_project_way_of_closing_a_stream() {
    let h = Learned { collect_to_list: true, ..Default::default() };
    let Outcome::Code(c) = reply_in(INBOX, "lista messaggi bozza e mappali in dto", &h).outcome else { panic!() };
    assert!(c.template.contains(".collect(Collectors.toList())"));
    assert!(c.imports.contains(&"java.util.stream.Collectors".to_string()));
}

#[test]
fn a_method_with_a_parameter() {
    let c = code_in(INBOX, "metodo che conta i messaggi per stato");
    assert_eq!(c.placement, Placement::Member);
    assert_eq!(fill(&c.template, &c.asks, &[]), "public long countMessagesByStatus(MessageStatus status) {\n    return messageService.count(MessageFilter.builder().status(status).build());\n}");
}

#[test]
fn a_method_of_two_statements() {
    assert_eq!(
        written(INBOX, "metodo che restituisce i messaggi in bozza come dto"),
        "public List<MessageDto> findDraftMessagesAsDto() {\n    List<Message> draftMessages = messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\n    return draftMessages.stream().map(messageMapper::toDto).toList();\n}"
    );
}

#[test]
fn a_void_method() {
    assert_eq!(written(INBOX, "metodo che elimina i messaggi falliti"), "public void deleteFailedMessages() {\n    messageService.deleteAll(MessageFilter.builder().status(MessageStatus.FAILED).build());\n}");
}

#[test]
fn a_method_is_placed_after_the_current_one() {
    let offset = INBOX.find("CARET").unwrap();
    let src = INBOX.replace("CARET", "");
    let Outcome::Code(c) = answer(&sandbox(), &src, offset, "metodo che conta i messaggi", &[], &NoHabits).unwrap().outcome else { panic!() };
    assert!(src[..c.member_at].trim_end().ends_with('}'));
    assert!(src[c.member_at..].trim_start().starts_with('}'), "right before the class's closing brace");
}

#[test]
fn alternatives_are_refused() {
    assert!(silent(INBOX, "lista messaggi bozza o inviati").why.contains("alternative"));
}

#[test]
fn nonsense_is_silent() {
    silent(INBOX, "lista astronavi");
    silent(INBOX, "fai qualcosa di bello");
}

#[test]
fn a_statement_between_members_becomes_a_method_at_the_caret() {
    let src = "package demo;\npublic class X {\n    private final MessageService messageService;\n    CARET\n}\n";
    let c = code_in(src, "lista messaggi bozza");
    assert_eq!(c.template, "public List<Message> findDraftMessages() {\n    return messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\n}");
    assert_eq!(c.placement, Placement::Here);
    assert!(matches!(reply_in(src, "metodo che lista i messaggi bozza", &NoHabits).outcome, Outcome::Code(_)));
}

#[test]
fn imports_for_types_from_other_packages() {
    let src = "package app;\npublic class X {\n    private final demo.MessageService messageService;\n    void show() {\n        CARET\n    }\n}\n";
    let c = code_in(src, "conta messaggi bozza");
    assert!(c.imports.contains(&"demo.MessageFilter".to_string()), "{:?}", c.imports);
    assert!(c.imports.contains(&"demo.MessageStatus".to_string()));
}

#[test]
fn words_are_coloured_by_role() {
    let r = reply_in(INBOX, "lista messaggi stato bozza", &NoHabits);
    let roles: Vec<&str> = r.words.iter().map(|w| w.role).collect();
    assert_eq!(roles, ["verb", "entity", "field", "value"]);
}

#[test]
fn an_action_verb_first_is_an_action() {
    let actions = vec![ActionItem { id: "vulnerabilities".into(), title: "Vulnerabilities…".into(), keywords: vec![] }];
    let offset = INBOX.find("CARET").unwrap();
    let r = answer(&sandbox(), &INBOX.replace("CARET", ""), offset, "apri lista cve", &actions, &NoHabits).unwrap();
    assert!(matches!(r.outcome, Outcome::Actions { ref hits, .. } if hits[0].id == "vulnerabilities"));
}

#[test]
fn code_that_finds_nothing_falls_back_on_an_action() {
    let actions = vec![ActionItem { id: "problems".into(), title: "Show problems".into(), keywords: vec![] }];
    let offset = INBOX.find("CARET").unwrap();
    let r = answer(&sandbox(), &INBOX.replace("CARET", ""), offset, "problemi", &actions, &NoHabits).unwrap();
    assert!(matches!(r.outcome, Outcome::Actions { .. }), "{:?}", r.outcome);
}

#[test]
fn genera_prefers_a_generator() {
    let actions = vec![ActionItem { id: "generate-builder".into(), title: "Generate builder".into(), keywords: vec![] }];
    let offset = INBOX.find("CARET").unwrap();
    let r = answer(&sandbox(), &INBOX.replace("CARET", ""), offset, "genera builder", &actions, &NoHabits).unwrap();
    assert!(matches!(r.outcome, Outcome::Actions { ref hits, .. } if hits[0].id == "generate-builder"));
}

#[test]
fn in_a_repository_it_writes_a_query_method() {
    let src = "package demo;\npublic interface MessageRepository extends JpaRepository<Message, Long> {\n    CARET\n}\n";
    assert_eq!(written(src, "messaggi per stato"), "List<Message> findByStatus(MessageStatus status);");
}

#[test]
fn habits_choose_between_methods_of_one_service() {
    // two methods find: `list` and the paged overload are split by paging; here two plain finders
    let src = "package demo;\npublic class X {\n    private final MessageRepository repo;\n    void show() {\n        CARET\n    }\n}\n";
    let mut h = Learned::default();
    h.calls.insert("MessageRepository.findByStatus".into(), (2, 9));
    let Outcome::Code(c) = reply_in(src, "trova messaggi bozza", &h).outcome else { panic!() };
    assert!(c.why.iter().any(|w| w.text.contains("usato 9 volte")), "{:?}", c.why);
}

#[test]
fn a_list_named_by_its_translated_name_is_the_one_mapped() {
    let src = "package demo;\npublic class X {\n    private final MessageMapper messageMapper;\n    void show(List<Message> drafts, List<Message> sent) {\n        var x = CARET;\n    }\n}\n";
    assert_eq!(written(src, "mappa le bozze in dto"), "drafts.stream().map(messageMapper::toDto).toList()");
}

#[test]
fn two_lists_and_no_name_is_a_choice_between_them() {
    let src = "package demo;\npublic class X {\n    private final MessageMapper messageMapper;\n    void show(List<Message> a, List<Message> b) {\n        CARET\n    }\n}\n";
    assert_eq!(silent(src, "mappa messaggi in dto").chips, ["a", "b"]);
}

#[test]
fn counting_the_list_just_computed() {
    let w = written(INBOX, "lista messaggi bozza e mappali in dto e contali");
    assert!(w.ends_with("int messageDtoCount = messageDtos.size();"), "{w}");
}

#[test]
fn a_mapper_not_at_hand_is_injected() {
    let src = "package demo;\npublic class X {\n    void show(List<Message> messages) {\n        CARET\n    }\n}\n";
    let c = code_in(src, "mappa messaggi in dto");
    assert_eq!(c.inject.as_deref(), Some("private final MessageMapper messageMapper;"));
}

#[test]
fn a_merge_sort_method_by_id_said_with_a_shorthand() {
    let c = code_in(INBOX, "fai un metodo di merge sort che ordina la lista di messaggi x id");
    assert_eq!(c.placement, Placement::Member);
    assert_eq!(c.template, "public List<Message> sortMessagesById(List<Message> messages) {\n    return mergeSort(messages, Comparator.comparing(Message::getId));\n}");
    assert!(c.extra_member.as_deref().is_some_and(|m| m.contains("List<T> mergeSort(List<T> items, Comparator<? super T> order)")));
}

#[test]
fn sorting_a_list_in_scope_in_place() {
    assert_eq!(written(INBOX, "ordina i messaggi per data decrescente"), "messages.sort(Comparator.comparing(Message::getCreatedAt).reversed());");
}

#[test]
fn empty_command_is_no_reply() {
    assert!(answer(&sandbox(), "", 0, "  ", &[], &NoHabits).is_none());
}

#[test]
fn outside_an_editor_everything_but_code() {
    let kind = |t: &str| answer_outside(&sandbox(), t, &[ActionItem { id: "fetch".into(), title: "Fetch".into(), keywords: Vec::new() }], &NoHabits).map(|r| r.outcome);
    assert!(matches!(kind("avvisami quando finisce la build"), Some(Outcome::Watch { .. })));
    assert!(matches!(kind("endpoint senza @PreAuthorize"), Some(Outcome::Lookup { .. })));
    assert!(matches!(kind("apri fetch"), Some(Outcome::Actions { .. })));
    assert!(matches!(kind("cosa puoi fare"), Some(Outcome::Actions { .. })));
    assert!(matches!(kind("lista messaggi bozza"), Some(Outcome::Silent(_))), "no caret, no code");
}

#[test]
fn a_question_about_the_structure_reaches_the_generic_layer_in_and_out_of_the_editor() {
    use crate::lookups::Lookup;
    use crate::project_query::{Entity, Op};
    let query = |o: Outcome| match o {
        Outcome::Lookup { lookup: Lookup::Query { query }, .. } => (query.entity, query.op),
        other => panic!("{other:?}"),
    };
    assert_eq!(query(reply_in(INBOX, "quante interfacce nel package service", &NoHabits).outcome), (Entity::Types, Op::Count));
    assert_eq!(query(reply_in(INBOX, "metodi pubblici senza javadoc", &NoHabits).outcome), (Entity::Methods, Op::List));
    let outside = |t: &str| answer_outside(&sandbox(), t, &[], &NoHabits).map(|r| r.outcome).expect("a reply");
    assert_eq!(query(outside("conta i file .jsp in webapp")), (Entity::Files, Op::Count));
    assert_eq!(query(outside("how many interfaces are there")), (Entity::Types, Op::Count));
    assert_eq!(query(reply_in(INBOX, "Quanti file ha questo progetto", &NoHabits).outcome), (Entity::Files, Op::Count));
    assert_eq!(query(outside("Quanti file ha questo progetto")), (Entity::Files, Op::Count));
}

#[test]
fn a_build_with_its_goals_and_where_reaches_the_window() {
    for text in ["clean install di geneweb-repo", "clean install del progetto geneweb-repo"] {
        match reply_in(INBOX, text, &NoHabits).outcome {
            Outcome::Actions { hits, .. } => assert_eq!((hits[0].id.as_str(), hits[0].arg.as_deref()), ("build-goals", Some(r#"{"goals":["clean","install"],"target":"geneweb-repo"}"#))),
            other => panic!("{text}: {other:?}"),
        }
    }
}

#[test]
fn a_question_about_the_structure_not_read_whole_names_the_words_it_could_not_read() {
    let outside = |t: &str| answer_outside(&sandbox(), t, &[], &NoHabits).map(|r| r.outcome).expect("a reply");
    match outside("conta le interfacce colorate") {
        Outcome::Silent(s) => assert!(s.hint.contains("«colorate»") && s.hint.contains("progetto"), "{s:?}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn code_said_with_words_of_the_structure_stays_code() {
    // a method described, a field to declare, a count of data: the code's, not the structure's
    assert!(matches!(reply_in(INBOX, "metodo che conta i messaggi per stato", &NoHabits).outcome, Outcome::Code(_)));
    assert!(matches!(reply_in(INBOX, "metodo che restituisce i messaggi in bozza come dto", &NoHabits).outcome, Outcome::Code(_)));
    assert!(matches!(reply_in(INBOX, "conta messaggi falliti", &NoHabits).outcome, Outcome::Code(_)));
    assert!(matches!(reply_in(INBOX, "lista messaggi bozza", &NoHabits).outcome, Outcome::Code(_)));
}
