use super::*;
use crate::words;
use crate::decl::tests::sandbox;
use crate::outcome::fill;
use crate::scope::scope_at;

const REPO: &str = "package demo;\nimport org.springframework.data.jpa.repository.JpaRepository;\npublic interface MessageRepository extends JpaRepository<Message, Long> {\n    \n}\n";

fn ask(cmd: &str) -> Outcome {
    let scope = scope_at(REPO, REPO.find("{\n").unwrap() + 3);
    query(&sandbox(), &scope, &words::tokens(cmd)).expect("a repository")
}

fn code(cmd: &str) -> String {
    match ask(cmd) {
        Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
        other => panic!("{cmd}: {other:?}"),
    }
}

#[test]
fn the_entity_is_the_first_type_argument() {
    let scope = scope_at(REPO, REPO.find("{\n").unwrap() + 3);
    assert_eq!(repository_entity(&scope).as_deref(), Some("Message"));
}

#[test]
fn fields_named_become_parameters() {
    assert_eq!(code("messaggi per stato e tipo"), "List<Message> findByStatusAndKind(MessageStatus status, MessageKind kind);");
}

#[test]
fn a_value_names_its_field_and_becomes_a_parameter() {
    assert_eq!(code("lista messaggi in bozza"), "List<Message> findByStatus(MessageStatus status);");
}

#[test]
fn negation_is_not() {
    assert_eq!(code("messaggi non in bozza"), "List<Message> findByStatusNot(MessageStatus status);");
}

#[test]
fn counting_existence_and_deleting() {
    assert_eq!(code("conta messaggi per stato"), "long countByStatus(MessageStatus status);");
    assert_eq!(code("esistono messaggi per mittente"), "boolean existsBySender(String sender);");
    assert_eq!(code("elimina messaggi per stato"), "void deleteByStatus(MessageStatus status);");
    assert!(matches!(ask("elimina messaggi"), Outcome::Code(c) if c.danger));
}

#[test]
fn operators_order_top_and_paging() {
    assert_eq!(code("messaggi mittente contiene"), "List<Message> findBySenderContaining(String sender);");
    assert_eq!(code("messaggi per stato ordinati per data decrescente"), "List<Message> findByStatusOrderByCreatedAtDesc(MessageStatus status);");
    assert_eq!(code("primi 10 messaggi per priorità"), "List<Message> findTop10ByPriority(Priority priority);");
    assert_eq!(code("primo messaggio per mittente"), "Optional<Message> findFirstBySender(String sender);");
    assert_eq!(code("messaggi per stato paginati"), "Page<Message> findByStatus(MessageStatus status, Pageable pageable);");
    assert_eq!(code("messaggi data tra"), "List<Message> findByCreatedAtBetween(LocalDate createdAtFrom, LocalDate createdAtTo);");
    assert_eq!(code("messaggi ordinati per data"), "List<Message> findAllByOrderByCreatedAtAsc();");
    assert_eq!(code("messaggi per stato o tipo"), "List<Message> findByStatusOrKind(MessageStatus status, MessageKind kind);");
}

#[test]
fn jpql_writes_the_query_too() {
    assert_eq!(
        code("query jpql messaggi per stato ordinati per data decrescente"),
        "@Query(\"select m from Message m where m.status = :status order by m.createdAt desc\")\nList<Message> findByStatusOrderByCreatedAtDesc(@Param(\"status\") MessageStatus status);"
    );
    assert_eq!(code("conta messaggi mittente contiene con query"), "@Query(\"select count(m) from Message m where m.sender like concat('%', :sender, '%')\")\nlong countBySenderContaining(@Param(\"sender\") String sender);");
}

#[test]
fn imports_are_asked_for_what_the_file_does_not_see() {
    match ask("query jpql messaggi per stato paginati") {
        Outcome::Code(c) => {
            assert!(c.imports.contains(&"org.springframework.data.jpa.repository.Query".to_string()));
            assert!(c.imports.contains(&"org.springframework.data.repository.query.Param".to_string()));
            assert!(!c.imports.iter().any(|i| i.ends_with(".Page")), "the sandbox declares its own Page in the same package");
            assert!(!c.imports.iter().any(|i| i.ends_with("MessageStatus")), "same package");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn unknown_words_name_the_fields_instead() {
    match ask("messaggi per astronave") {
        Outcome::Silent(s) => assert!(s.chips.contains(&"status".to_string())),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_time_span_is_a_date_parameter_on_the_entitys_date() {
    assert_eq!(code("messaggi degli ultimi 30 giorni"), "List<Message> findByCreatedAtAfter(LocalDate createdAt);");
    assert!(code("messaggi del mese scorso per stato").contains("findByCreatedAtBetweenAndStatus("), "{}", code("messaggi del mese scorso per stato"));
    assert!(code("messaggi creati prima del 2024").contains("findByCreatedAtBefore("));
}

#[test]
fn recency_orders_by_the_date_and_a_number_in_words_is_a_number() {
    assert_eq!(code("gli ultimi 20 messaggi"), "List<Message> findTop20ByOrderByCreatedAtDesc();");
    assert!(code("messaggi per stato dal più recente").ends_with("OrderByCreatedAtDesc(MessageStatus status);"), "{}", code("messaggi per stato dal più recente"));
    assert!(code("primi dieci messaggi per stato").starts_with("List<Message> findTop10ByStatus("), "{}", code("primi dieci messaggi per stato"));
}

#[test]
fn english_reads_the_same_way() {
    assert_eq!(code("messages by status and kind"), "List<Message> findByStatusAndKind(MessageStatus status, MessageKind kind);");
    assert_eq!(code("count messages by status"), "long countByStatus(MessageStatus status);");
    assert_eq!(code("top 5 messages by priority"), "List<Message> findTop5ByPriority(Priority priority);");
    assert_eq!(code("messages from the last 7 days"), "List<Message> findByCreatedAtAfter(LocalDate createdAt);");
    assert_eq!(code("delete messages by status"), "void deleteByStatus(MessageStatus status);");
}

#[test]
fn inflections_and_articles_do_not_change_the_method() {
    let base = code("messaggi per stato");
    for variant in ["i messaggi per stato", "tutti i messaggi per stato", "messaggio per stato", "trova i messaggi per lo stato"] {
        assert_eq!(code(variant), base, "{variant}");
    }
}

#[test]
fn comparisons_in_words_after_a_date() {
    assert_eq!(code("messaggi data dopo"), "List<Message> findByCreatedAtAfter(LocalDate createdAt);");
    assert_eq!(code("messaggi data prima"), "List<Message> findByCreatedAtBefore(LocalDate createdAt);");
}

const CLIENTI: &str = "package demo;\nimport org.springframework.data.jpa.repository.JpaRepository;\npublic interface ClienteRepository extends JpaRepository<Cliente, Long> {\n    \n}\n";

/// A client with collections, two flags and two dates.
fn clienti(cmd: &str) -> String {
    let mut d = sandbox();
    d.add_source("Ordine.java", "package demo;\npublic class Ordine { private Long id; }");
    d.add_source("Allegato.java", "package demo;\npublic class Allegato { private Long id; }");
    d.add_source(
        "Cliente.java",
        "package demo;\nimport java.util.*;\nimport java.time.LocalDate;\n@Entity\npublic class Cliente { private Long id; private String nome; private boolean attivo; private boolean archiviato; private LocalDate dataCreazione; private LocalDate dataInvio; private List<Ordine> ordini; private Set<Allegato> allegati; }",
    );
    let scope = scope_at(CLIENTI, CLIENTI.find("{\n").unwrap() + 3);
    match query(&d, &scope, &words::tokens(cmd)).expect("a repository") {
        Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
        other => panic!("{cmd}: {other:?}"),
    }
}

#[test]
fn a_collection_with_rows_or_without() {
    assert_eq!(clienti("clienti che hanno ordini"), "List<Cliente> findByOrdiniIsNotEmpty();");
    assert_eq!(clienti("clienti con allegati"), "List<Cliente> findByAllegatiIsNotEmpty();");
    assert_eq!(clienti("clienti senza allegati"), "List<Cliente> findByAllegatiIsEmpty();");
    assert_eq!(clienti("clienti che non hanno ordini"), "List<Cliente> findByOrdiniIsEmpty();");
}

#[test]
fn how_many_rows_a_collection_holds_needs_a_query() {
    assert_eq!(
        clienti("clienti con più di 3 ordini"),
        "@Query(\"select c from Cliente c where size(c.ordini) > :ordiniSize\")\nList<Cliente> findByOrdiniSizeGreaterThan(@Param(\"ordiniSize\") int ordiniSize);"
    );
    assert!(clienti("clienti con meno di 2 allegati").contains("size(c.allegati) < :allegatiSize"));
}

#[test]
fn a_verb_names_the_collection() {
    assert_eq!(clienti("clienti che hanno ordinato"), "List<Cliente> findByOrdiniIsNotEmpty();");
    assert_eq!(clienti("clienti che non hanno mai ordinato"), "List<Cliente> findByOrdiniIsEmpty();");
    assert!(clienti("clienti che hanno ordinato più di 5 volte").contains("findByOrdiniSizeGreaterThan("));
}

#[test]
fn states_joined_by_but() {
    assert_eq!(clienti("clienti attivi ma non archiviati"), "List<Cliente> findByAttivoTrueAndArchiviatoFalse();");
}

#[test]
fn a_verb_names_its_date() {
    // `inviati` is no word of `dataInvio`, but `inviare` is what `invio` is the noun of
    assert_eq!(clienti("clienti inviati negli ultimi 30 giorni"), "List<Cliente> findByDataInvioAfter(LocalDate dataInvio);");
}

#[test]
fn not_a_repository_is_none() {
    let src = "package demo;\npublic class X {\n  \n}\n";
    assert!(query(&sandbox(), &scope_at(src, 28), &words::tokens("messaggi per stato")).is_none());
}
