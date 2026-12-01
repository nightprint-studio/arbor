//! What the code around the caret and the project's types say when the words do not: the type the caret's place wants
//! (`long n = messaggi bozza` counts), the service a value belongs to (`elimina le bozze`), what a Spring Data repository
//! inherits (`trova il messaggio con id 5`), existence said by a count, a question the command did not invite.

use super::*;
use crate::decl::tests::sandbox;
use crate::habits::NoHabits;
use crate::outcome::fill;

/// A screen holding the message service and the repository; `CARET` is where the command is typed.
const SCREEN: &str = "package demo;\n\npublic class InboxScreen {\n    private final MessageService messageService;\n    private final MessageRepository messageRepository;\n\n    long total(Message message) {\n        CARET\n    }\n}\n";

/// What `cmd` writes at `CARET` of `class` (the questions answered by their first option), or why nothing.
fn written_in(class: &str, cmd: &str) -> Result<String, String> {
    let offset = class.find("CARET").unwrap();
    let src = class.replace("CARET", "");
    match answer(&sandbox(), &src, offset, cmd, &[], &NoHabits).expect("a reply").outcome {
        Outcome::Code(c) => Ok(fill(&c.template, &c.asks, &[])),
        Outcome::Silent(s) => Err(s.why),
        other => Err(format!("{other:?}")),
    }
}

fn at(prefix: &str, cmd: &str) -> String {
    written_in(&SCREEN.replace("CARET", &format!("{prefix}CARET")), cmd).unwrap_or_else(|why| panic!("«{prefix}» + «{cmd}»: {why}"))
}

#[test]
fn a_number_wanted_is_a_count() {
    assert_eq!(at("long n = ", "messaggi bozza"), "messageService.count(MessageFilter.builder().status(MessageStatus.DRAFT).build())");
    assert_eq!(at("int n = ", "messaggi falliti"), "messageService.count(MessageFilter.builder().status(MessageStatus.FAILED).build())");
    assert_eq!(at("return ", "messaggi bozza"), "messageService.count(MessageFilter.builder().status(MessageStatus.DRAFT).build())", "the method returns a long");
}

#[test]
fn a_list_wanted_is_a_search_and_a_said_verb_still_decides() {
    assert!(at("List<Message> drafts = ", "messaggi bozza").ends_with("(MessageStatus.DRAFT)"), "a search");
    // the verb said wins over the place: `lista` lists, whatever the variable
    assert!(at("long n = ", "lista messaggi bozza").contains(".list(") || at("long n = ", "lista messaggi bozza").contains(".findByStatus("));
}

#[test]
fn a_flag_wanted_is_whether_any_exist() {
    assert_eq!(at("boolean any = ", "messaggi falliti"), "messageService.count(MessageFilter.builder().status(MessageStatus.FAILED).build()) > 0");
}

#[test]
fn whether_any_exist_is_a_count_when_no_method_says_it() {
    assert_eq!(at("", "esistono messaggi falliti"), "boolean failedMessageExists = messageService.count(MessageFilter.builder().status(MessageStatus.FAILED).build()) > 0;");
    assert_eq!(at("if (", "ci sono messaggi falliti"), "messageService.count(MessageFilter.builder().status(MessageStatus.FAILED).build()) > 0", "an expression inside a condition");
}

#[test]
fn the_service_a_value_belongs_to_when_none_is_named() {
    assert_eq!(at("", "elimina le bozze"), "messageService.deleteAll(MessageFilter.builder().status(MessageStatus.DRAFT).build());");
    assert_eq!(at("", "conta le bozze"), "long draftMessageCount = messageService.count(MessageFilter.builder().status(MessageStatus.DRAFT).build());");
    assert_eq!(at("", "quante bozze ci sono"), "long draftMessageCount = messageService.count(MessageFilter.builder().status(MessageStatus.DRAFT).build());");
}

#[test]
fn a_number_of_is_a_count() {
    assert_eq!(at("", "numero di messaggi falliti"), "long failedMessageCount = messageService.count(MessageFilter.builder().status(MessageStatus.FAILED).build());");
    assert_eq!(at("", "il numero dei messaggi in bozza"), "long draftMessageCount = messageService.count(MessageFilter.builder().status(MessageStatus.DRAFT).build());");
    let w = |s: &str| crate::words::request_words(crate::words::tokens(s));
    assert_eq!(w("numero di messaggi falliti"), ["conta", "messaggi", "falliti"]);
    assert_eq!(w("lista ordini per numero"), ["lista", "ordini", "per", "numero"], "a field called number stays one");
    assert_eq!(w("elimina il numero di"), ["elimina", "il", "numero", "di"], "a verb said is the verb");
}

#[test]
fn ad_and_ed_glue_like_a_and_e() {
    assert_eq!(at("", "messaggi ad alta priorità"), "List<Message> highMessages = messageService.list(MessageFilter.builder().priority(Priority.HIGH).build());");
}

#[test]
fn a_call_that_asks_what_was_not_said_steps_aside() {
    // `findBySenderAndKind` would ask for the kind nobody said; the filter takes the sender alone
    assert_eq!(at("", "messaggi del mittente rossi"), "List<Message> messages = messageService.list(MessageFilter.builder().sender(\"rossi\").build());");
}

#[test]
fn what_a_spring_data_repository_inherits() {
    // the method has a `message` already: the new local takes the next name
    assert_eq!(at("", "trova il messaggio con id 5"), "Optional<Message> message2 = messageRepository.findById(5L);");
    assert_eq!(at("", "elimina il messaggio con id 3"), "messageRepository.deleteById(3L);");
    assert_eq!(at("", "esiste il messaggio con id 7"), "boolean messageExists = messageRepository.existsById(7L);");
    assert_eq!(at("", "salva il messaggio"), "Message message2 = messageRepository.save(message);", "the message at hand, saved");
    let method = at("", "metodo che trova un messaggio per id");
    assert!(method.contains("Optional<Message> findMessageById(Long id)") && method.contains("return messageRepository.findById(id);"), "{method}");
}

#[test]
fn the_inherited_methods_are_shapes_of_the_repository_only() {
    let t = crate::templates::Templates::synthesized(&sandbox());
    let inherited: Vec<&str> = t.shapes.iter().filter(|s| s.receiver_type == "MessageRepository").map(|s| s.method.as_str()).collect();
    for m in ["findById", "findAll", "save", "deleteById", "delete", "existsById", "count", "findByStatus"] {
        assert!(inherited.contains(&m), "{m}: {inherited:?}");
    }
    assert!(!t.shapes.iter().any(|s| s.receiver_type == "MessageService" && s.method == "findById"), "a service extends no repository");
    let find = t.shapes.iter().find(|s| s.receiver_type == "MessageRepository" && s.method == "findById").unwrap();
    assert_eq!((find.ret.as_str(), find.slots.as_slice()), ("Optional<Message>", &[("id".to_string(), "Long".to_string())][..]));
}

#[test]
fn numbers_are_written_as_their_slot_takes_them() {
    use crate::expr::number_literal;
    assert_eq!(number_literal("5", "Long").as_deref(), Some("5L"));
    assert_eq!(number_literal("5", "int").as_deref(), Some("5"));
    assert_eq!(number_literal("5", "double").as_deref(), Some("5.0"));
    assert_eq!(number_literal("2,5", "Double").as_deref(), Some("2.5"));
    assert_eq!(number_literal("12", "BigDecimal").as_deref(), Some("BigDecimal.valueOf(12)"));
    assert_eq!(number_literal("1.5", "BigDecimal").as_deref(), Some("new BigDecimal(\"1.5\")"));
    assert_eq!(number_literal("abc", "Long"), None);
    assert_eq!(number_literal("5", "String"), None, "a text slot takes no number");
}

#[test]
fn how_a_result_fits_the_place() {
    use crate::templates::type_fit;
    assert_eq!(type_fit("long", Some("long")), 1.0);
    assert_eq!(type_fit("List<Message>", Some("List<Message>")), 1.0);
    assert_eq!(type_fit("long", Some("int")), 0.5, "another number");
    assert_eq!(type_fit("List<Message>", Some("Collection<Message>")), 0.5, "another collection");
    assert_eq!(type_fit("List<Message>", Some("long")), -1.0);
    assert_eq!(type_fit("Optional<Message>", Some("List<Message>")), -1.0);
    assert_eq!(type_fit("Message", Some("long")), 0.0, "a class of the project: nothing to say");
    assert_eq!(type_fit("long", None), 0.0);
}

#[test]
fn an_assignment_begun_at_the_caret_keeps_the_class_around_it() {
    // nothing after `=` on its line: the class is still read, its fields and the method's variables with it
    let src = "package demo;\npublic class X {\n    private final MessageService messageService;\n    private long drafts;\n    void show() {\n        this.drafts = CARET\n    }\n}\n";
    assert_eq!(written_in(src, "messaggi bozza").unwrap(), "messageService.count(MessageFilter.builder().status(MessageStatus.DRAFT).build())");
    let s = crate::scope::scope_at(&src.replace("CARET", ""), src.find("CARET").unwrap());
    assert_eq!(s.expected.as_deref(), Some("long"));
    assert!(src.replace("CARET", "")[..s.member_at].trim_end().ends_with('}'), "places after the caret are where they were");
}

#[test]
fn a_call_then_what_it_gives_sorted() {
    let both = "List<Message> draftMessages = messageRepository.findByStatus(MessageStatus.DRAFT);\ndraftMessages.sort(Comparator.comparing(Message::getCreatedAt));";
    // no list of messages at hand: the call, declared, then sorted in place
    assert_eq!(at("", "lista messaggi bozza ordinati per data"), both);
    assert_eq!(at("", "lista messaggi bozza e ordinali per data"), both);
    assert_eq!(
        at("", "lista messaggi bozza poi ordinali per data decrescente"),
        "List<Message> draftMessages = messageRepository.findByStatus(MessageStatus.DRAFT);\ndraftMessages.sort(Comparator.comparing(Message::getCreatedAt).reversed());"
    );
    // a list at hand is sorted where it is, as before
    let with_list = SCREEN.replace("long total(Message message)", "long total(java.util.List<Message> messages)");
    assert_eq!(written_in(&with_list, "ordina i messaggi per data").unwrap(), "messages.sort(Comparator.comparing(Message::getCreatedAt));");
}
