//! How the words of a command are coloured, and which reader each kind of request reaches, on a small project of its own.

use super::*;

fn decls() -> Decls {
    Decls::from_sources([
        ("Comunicazione.java", "package a;
public class Comunicazione { private TipoComunicazione tipologiaComunicazione; private String testo; }"),
        ("TipoComunicazione.java", "package a;
public enum TipoComunicazione { AMMINISTRATIVA(\"Amministrativa\", \"FS11\"), TECNICA(\"Tecnica\", \"FS12\"); private final String d; private final String c; TipoComunicazione(String d, String c) { this.d = d; this.c = c; } }"),
        ("ComunicazioneService.java", "package a;
import java.util.List;
public class ComunicazioneService { public List<Comunicazione> list(ComunicazioneFilter f) { return null; } }"),
        ("ComunicazioneFilter.java", "package a;
import lombok.Builder;
@Builder public class ComunicazioneFilter { private TipoComunicazione tipologiaComunicazione; }"),
    ])
}

fn reply(cmd: &str) -> Reply {
    let src = "class X { ComunicazioneService comunicazioneService; void m() {
  
} }";
    let at = src.find("
  
").unwrap() + 3;
    answer(&decls(), src, at, cmd, &[], &crate::habits::NoHabits).unwrap()
}

fn role(cmd: &str, word: &str) -> (String, String) {
    let r = reply(cmd);
    let w = r.words.iter().find(|w| w.text == word).unwrap();
    (w.role.to_string(), w.note.clone())
}

#[test]
fn a_field_said_roughly_is_coloured_as_the_field() {
    assert_eq!(role("lista comunicazioni con tipo", "tipo"), ("field".into(), "tipologiaComunicazione".into()));
    assert_eq!(role("lista comunicazioni con tipocomunicazione amministrativa", "tipocomunicazione"), ("field".into(), "tipologiaComunicazione".into()));
}

#[test]
fn the_engine_routes_each_kind_of_request_to_its_reader() {
    let src = "public class Impresa {\n    private String nome;\n    void m() {\n        \n    }\n}\n";
    let at = src.find("        \n").unwrap() + 8;
    let ask = |cmd: &str| answer(&decls(), src, at, cmd, &[], &crate::habits::NoHabits).unwrap().outcome;
    assert!(matches!(ask("quali getter mancano nella classe?"), Outcome::Actions { ref hits, .. } if hits[0].id == "generate-members"), "{:?}", ask("quali getter mancano nella classe?"));
    assert!(matches!(ask("crea metodo fibonacci"), Outcome::Code(ref c) if c.template.contains("long fibonacci(int n)")));
    assert!(matches!(ask("crea metodo merge sort"), Outcome::Code(ref c) if c.template.contains("mergeSort(")));
    assert!(matches!(ask("nome classe corrente"), Outcome::Code(ref c) if c.template == "getClass().getSimpleName()"));
    assert!(matches!(ask("data di oggi"), Outcome::Code(ref c) if c.template.contains("LocalDate.now()")));
    assert!(matches!(ask("cos'è imber"), Outcome::Docs { .. } | Outcome::Answer { .. }), "a word that is not the project's");
}

#[test]
fn a_constant_by_the_code_it_carries() {
    assert_eq!(role("lista comunicazioni FS11", "fs11").0, "value");
    match reply("lista comunicazioni FS11").outcome {
        Outcome::Code(c) => assert!(c.template.contains("TipoComunicazione.AMMINISTRATIVA"), "{}", c.template),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_unread_sentence_says_what_it_looks_like() {
    // no manual loaded here: a question for it stays silent, but says it is one
    match reply("non capisco proprio a cosa servono le osservazioni").outcome {
        Outcome::Docs { .. } => {}
        Outcome::Silent(s) => assert!(s.hint.contains("documentazione"), "{s:?}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn code_requests_are_not_taken_by_the_learned_reading() {
    for cmd in ["lista comunicazioni con tipo amministrativa", "lista comunicazioni"] {
        assert!(matches!(reply(cmd).outcome, Outcome::Code(_)), "{cmd}");
    }
}
