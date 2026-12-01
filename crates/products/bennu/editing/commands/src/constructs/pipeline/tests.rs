//! Whole requests on a list: an expression on a list in scope, and a new method written from a sentence.

use crate::decl::tests::sandbox;
use crate::decl::Decls;
use crate::engine::answer;
use crate::habits::NoHabits;
use crate::outcome::{fill, Outcome};

/// A shop: orders with an enum state, amounts and dates; clients with flags, a city and their orders. Shared with the
/// conditional's tests.
pub(crate) fn decls() -> Decls {
    let mut d = sandbox();
    d.add_source("StatoOrdine.java", "package shop;\npublic enum StatoOrdine { APERTO, EVASO, ANNULLATO }");
    d.add_source(
        "Ordine.java",
        "package shop;\nimport lombok.Data;\nimport java.math.BigDecimal;\nimport java.time.LocalDate;\n@Data\npublic class Ordine { private Long id; private BigDecimal importo; private LocalDate dataOrdine; private StatoOrdine stato; }",
    );
    d.add_source(
        "Cliente.java",
        "package shop;\nimport lombok.Data;\nimport java.util.List;\nimport java.time.LocalDate;\n@Data\npublic class Cliente { private Long id; private String nome; private String citta; private boolean attivo; private boolean archiviato; private LocalDate dataRegistrazione; private List<Ordine> ordini; }",
    );
    d.add_source("ClienteRepository.java", "package shop;\nimport java.util.List;\npublic interface ClienteRepository { List<Cliente> findAll(); }");
    d
}

const DESK: &str = "package shop;\n\npublic class Desk {\n    void show(List<Cliente> clienti, List<Ordine> ordini) {\n        CARET\n    }\n}\n";
const SERVICE: &str = "package shop;\n\npublic class ClienteService {\n    private final ClienteRepository clienteRepository;\n\n    CARET\n}\n";
const PLAIN: &str = "package shop;\n\npublic class Report {\n    CARET\n}\n";

fn written_in(src: &str, cmd: &str) -> String {
    let offset = src.find("CARET").unwrap();
    match answer(&decls(), &src.replace("CARET", ""), offset, cmd, &[], &NoHabits).expect("a reply").outcome {
        Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
        other => panic!("«{cmd}» gave {other:?}"),
    }
}

fn refused_in(src: &str, cmd: &str) -> String {
    let offset = src.find("CARET").unwrap();
    match answer(&decls(), &src.replace("CARET", ""), offset, cmd, &[], &NoHabits).expect("a reply").outcome {
        Outcome::Silent(s) => s.why,
        other => panic!("«{cmd}» should be refused, gave {other:?}"),
    }
}

#[test]
fn a_filter_an_order_and_a_limit_are_one_pipeline() {
    let w = written_in(DESK, "clienti attivi con più di 5 ordini ordinati per nome i primi 10");
    assert!(
        w.contains("clienti.stream().filter(cliente -> cliente.isAttivo() && cliente.getOrdini().size() > 5).sorted(Comparator.comparing(Cliente::getNome)).limit(10).toList()"),
        "{w}"
    );
    assert!(w.starts_with("List<Cliente> "), "{w}");
}

#[test]
fn alternatives_and_a_period() {
    let w = written_in(DESK, "ordini evasi o annullati negli ultimi 30 giorni");
    assert!(w.contains("(ordine.getStato() == StatoOrdine.EVASO || ordine.getStato() == StatoOrdine.ANNULLATO)"), "{w}");
    assert!(w.contains("!ordine.getDataOrdine().isBefore(LocalDate.now().minusDays(30))"), "{w}");
}

#[test]
fn a_count_with_a_comparison_on_an_amount() {
    let w = written_in(DESK, "quanti ordini con importo maggiore di 100");
    assert!(w.contains("ordini.stream().filter(ordine -> ordine.getImporto().compareTo(new BigDecimal(\"100\")) > 0).count()"), "{w}");
    assert!(w.starts_with("long "), "{w}");
}

#[test]
fn a_sum_of_the_filtered_ones() {
    let w = written_in(DESK, "somma importo degli ordini evasi negli ultimi 30 giorni");
    assert!(w.contains(".map(Ordine::getImporto).reduce(BigDecimal.ZERO, BigDecimal::add)"), "{w}");
    assert!(w.contains("ordine.getStato() == StatoOrdine.EVASO"), "{w}");
    assert!(w.starts_with("BigDecimal "), "{w}");
}

#[test]
fn what_the_rows_did_looks_into_their_collection() {
    let w = written_in(DESK, "clienti che hanno ordinato negli ultimi 30 giorni");
    assert!(w.contains("cliente.getOrdini().stream().anyMatch(o -> !o.getDataOrdine().isBefore(LocalDate.now().minusDays(30)))"), "{w}");
    let w = written_in(DESK, "clienti che hanno speso più di 1000 euro");
    assert!(w.contains("cliente.getOrdini().stream().map(Ordine::getImporto).reduce(BigDecimal.ZERO, BigDecimal::add).compareTo(new BigDecimal(\"1000\")) > 0"), "{w}");
}

#[test]
fn a_new_method_reads_the_repository_and_takes_what_is_given() {
    let w = written_in(SERVICE, "metodo che trova i clienti attivi di una città ordinati per nome");
    assert!(w.contains("(String citta)"), "{w}");
    assert!(
        w.contains("return clienteRepository.findAll().stream().filter(cliente -> cliente.isAttivo() && citta.equals(cliente.getCitta())).sorted(Comparator.comparing(Cliente::getNome)).toList();"),
        "{w}"
    );
    assert!(w.contains("List<Cliente> find"), "{w}");
}

#[test]
fn with_no_repository_the_list_is_a_parameter() {
    let w = written_in(PLAIN, "metodo che conta i clienti registrati nel 2025");
    assert!(w.contains("long count"), "{w}");
    assert!(w.contains("List<Cliente> clienti"), "{w}");
    assert!(w.contains("!cliente.getDataRegistrazione().isBefore(LocalDate.parse(\"2025-01-01\"))"), "{w}");
    assert!(w.contains("cliente.getDataRegistrazione().isBefore(LocalDate.parse(\"2026-01-01\"))"), "{w}");
}

#[test]
fn what_does_not_bind_is_refused_with_its_reason() {
    let why = refused_in(DESK, "ordini con colore maggiore di 3 ordinati per data");
    assert!(why.contains("colore"), "{why}");
}

#[test]
fn the_method_is_named_by_its_state_subject_and_parameters() {
    let w = written_in(SERVICE, "metodo che trova i clienti attivi di una città ordinati per nome");
    assert!(w.contains("List<Cliente> findAttivoClientiByCitta(String citta)"), "{w}");
}

#[test]
fn filtered_then_grouped() {
    let w = written_in(DESK, "ordini evasi raggruppati per stato");
    assert!(w.contains("ordini.stream().filter(ordine -> ordine.getStato() == StatoOrdine.EVASO).collect(Collectors.groupingBy(Ordine::getStato))"), "{w}");
    assert!(w.starts_with("Map<StatoOrdine, List<Ordine>> ordiniByStato"), "{w}");
}

#[test]
fn the_fields_asked_for_are_what_comes_back() {
    let w = written_in(DESK, "nome dei clienti attivi");
    assert!(w.contains("clienti.stream().filter(cliente -> cliente.isAttivo()).map(Cliente::getNome).toList()"), "{w}");
    assert!(w.starts_with("List<String> nomi"), "{w}");
    // a collection: the rows it holds, as one list — said on the list (`seleziona`): without it the project's own call for
    // orders of active customers answers, as it should
    assert!(written_in(DESK, "ordini dei clienti attivi").contains("orderService.list("));
    let w = written_in(DESK, "seleziona ordini dei clienti attivi");
    assert!(w.contains(".flatMap(cliente -> cliente.getOrdini().stream())"), "{w}");
    assert!(w.starts_with("List<Ordine> ordini"), "{w}");
    // two fields have no type to come back as
    let why = refused_in(DESK, "nome e citta dei clienti attivi");
    assert!(why.contains("DTO"), "{why}");
}

#[test]
fn ordered_by_how_many_a_collection_holds() {
    let w = written_in(DESK, "i 5 clienti con più ordini");
    assert!(w.contains(".sorted(Comparator.comparingInt((Cliente cliente) -> cliente.getOrdini().size()).reversed()).limit(5)"), "{w}");
}

#[test]
fn a_total_per_group() {
    let w = written_in(DESK, "somma importo degli ordini per stato");
    assert!(w.contains(".collect(Collectors.groupingBy(Ordine::getStato, Collectors.reducing(BigDecimal.ZERO, Ordine::getImporto, BigDecimal::add)))"), "{w}");
    assert!(w.starts_with("Map<StatoOrdine, BigDecimal> "), "{w}");
}

#[test]
fn a_capitalised_word_is_a_value() {
    let w = written_in(DESK, "clienti attivi di Milano ordinati per nome");
    assert!(w.contains("\"Milano\".equalsIgnoreCase(cliente.getCitta())"), "{w}");
}
