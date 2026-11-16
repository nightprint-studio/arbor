//! What the project says beside the names: javadoc, labels, column names, label files, test names.

use crate::decl::Decls;
use crate::engine::{answer, answer_in};
use crate::habits::NoHabits;
use crate::outcome::{fill, Outcome};
use crate::templates::{Site, Templates};

const FILES: &[(&str, &str)] = &[
    ("Stato.java", "package p;\npublic enum Stato {\n  APERTA,\n  /** pratica sospesa in attesa di documenti */\n  SOSP_DOC,\n  BZ\n}"),
    ("Esito.java", "package p;\npublic enum Esito { OK(\"Positivo\"), KO(\"Negativo\"); Esito(String label) {} }"),
    ("PraticaFilter.java", "package p;\nimport lombok.Builder;\n@Builder\npublic class PraticaFilter {\n  private Stato stato;\n  private Esito esito;\n  @Column(name = \"COD_FISCALE\")\n  private String taxCode;\n}"),
    ("PraticaService.java", "package p;\nimport java.util.List;\npublic interface PraticaService {\n  List<Pratica> list(PraticaFilter filter);\n  /** Restituisce le pratiche scadute ieri */\n  List<Pratica> findOverdue();\n  List<Pratica> findAll();\n}"),
    ("Pratica.java", "package p;\npublic class Pratica { private Long id; }"),
];

const HERE: &str = "package p;\npublic class Ufficio {\n    private final PraticaService praticaService;\n    void f() {\n        var x = CARET;\n    }\n}\n";

fn written_with(d: &Decls, cmd: &str) -> String {
    let offset = HERE.find("CARET").unwrap();
    match answer(d, &HERE.replace("CARET", ""), offset, cmd, &[], &NoHabits).unwrap().outcome {
        Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
        other => panic!("«{cmd}» gave {other:?}"),
    }
}

fn written(cmd: &str) -> String {
    written_with(&Decls::from_sources(FILES.iter().copied()), cmd)
}

#[test]
fn a_constant_is_found_by_its_documentation_and_its_label() {
    assert_eq!(written("lista pratiche sospesa"), "praticaService.list(PraticaFilter.builder().stato(Stato.SOSP_DOC).build())");
    assert_eq!(written("lista pratiche negativo"), "praticaService.list(PraticaFilter.builder().esito(Esito.KO).build())");
}

#[test]
fn a_field_is_named_by_its_column() {
    assert_eq!(written("lista pratiche fiscale rssmra"), "praticaService.list(PraticaFilter.builder().taxCode(\"rssmra\").build())");
}

#[test]
fn a_method_is_reached_by_its_documentation() {
    assert_eq!(written("trova pratiche scadute"), "praticaService.findOverdue()");
}

#[test]
fn a_label_file_names_a_constant() {
    let mut d = Decls::from_sources(FILES.iter().copied());
    d.add_labels("# stati\nstato.BZ = Bozza da completare\n");
    assert_eq!(written_with(&d, "lista pratiche bozza"), "praticaService.list(PraticaFilter.builder().stato(Stato.BZ).build())");
}

#[test]
fn a_test_name_says_what_its_call_does() {
    let test = "package p;\nclass PraticaServiceTest {\n  private PraticaService praticaService;\n  void dovrebbeElencarePraticheChiuse() { praticaService.list(PraticaFilter.builder().stato(Stato.APERTA).build()); }\n}";
    let d = Decls::from_sources(FILES.iter().copied().chain([("src/test/java/p/PraticaServiceTest.java", test)]));
    let t = Templates::from_sources(&d, [("src/test/java/p/PraticaServiceTest.java", test)]);
    let shape = t.shapes.iter().find(|s| !s.synthetic && s.method == "list").unwrap();
    assert!(shape.aliases.contains(&"chiuse".to_string()), "{:?}", shape.aliases);
    assert!(!shape.aliases.contains(&"dovrebbe".to_string()));
    let offset = HERE.find("CARET").unwrap();
    assert!(answer_in(&d, &t, &HERE.replace("CARET", ""), offset, "lista pratiche aperta", &[], &NoHabits, Site::default()).is_some());
}
