//! `quali getter mancano nella classe?` · `getter mancanti` · `campi senza setter` · `which getters are missing`: the
//! fields of the class at the caret that have no getter (or setter), read from the file as it is — with Lombok counted
//! (`@Data`, `@Getter` / `@Setter` on the class or on the field, `@Value`), records left out (their accessors are the
//! language's), `static` fields left out, and a `final` field never missing a setter.
//!
//! The answer names them and offers the generator, which writes them.

use bennu_java::prelude::{extract_symbols, FieldDecl, TypeDecl, TypeKind};

use crate::outcome::{reason, ActionHit, Outcome};
use crate::words::capital;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Getter,
    Setter,
}

/// What the question asks for: getters, setters, or both (`accessor`, `getter e setter`).
fn asked(tokens: &[String]) -> Option<(bool, bool)> {
    let has = |ws: &[&str]| tokens.iter().any(|t| ws.contains(&t.as_str()));
    let getters = has(&["getter", "getters", "get"]);
    let setters = has(&["setter", "setters", "set"]);
    let both = has(&["accessor", "accessors", "accessori", "accessi"]);
    let missing = has(&["mancano", "mancanti", "manca", "mancante", "missing", "senza", "without", "lack", "lacking", "assenti", "mancare"]) || tokens.windows(2).any(|w| w[0] == "non" && matches!(w[1].as_str(), "hanno" | "ha"));
    if !missing || !(getters || setters || both) {
        return None;
    }
    Some((getters || both || (!setters), setters || both))
}

/// The answer, when the command asks which accessors the class at `offset` of `src` lacks.
pub fn read(tokens: &[String], src: &str, offset: usize) -> Option<Outcome> {
    let (getters, setters) = asked(tokens)?;
    let symbols = extract_symbols(src);
    let class = symbols.types.iter().filter(|t| !t.is_anonymous && t.span.is_some_and(|s| s.start <= offset && offset <= s.end)).min_by_key(|t| t.span.map_or(usize::MAX, |s| s.end - s.start));
    let Some(t) = class else {
        return Some(answer("Nessuna classe al cursore", vec!["Metti il cursore dentro la classe di cui vuoi sapere i getter e i setter.".into()], None));
    };
    if t.kind == TypeKind::Record {
        return Some(answer(format!("{} è un record", t.name), vec!["I suoi componenti hanno già gli accessori: li scrive il linguaggio.".into()], None));
    }
    let mut lines = Vec::new();
    let mut missing_any = false;
    for (wanted, kind) in [(getters, Kind::Getter), (setters, Kind::Setter)] {
        if !wanted {
            continue;
        }
        let names = missing(t, kind);
        let word = if kind == Kind::Getter { "getter" } else { "setter" };
        if names.is_empty() {
            lines.push(format!("Nessun {word} manca in {}.", t.name));
        } else {
            missing_any = true;
            lines.push(format!("Mancano {} {word}: {}", names.len(), names.join(", ")));
        }
    }
    let title = format!("{}: accessori mancanti", t.name);
    Some(answer(title, lines, missing_any.then_some((getters, setters))))
}

/// The fields of `t` with no accessor of that kind, as `name` (`getName()` / `setName(…)`).
fn missing(t: &TypeDecl, kind: Kind) -> Vec<String> {
    let lombok = |names: &[&str]| t.annotations.iter().any(|a| names.contains(&a.name.as_str()));
    let class_gives = match kind {
        Kind::Getter => lombok(&["Data", "Getter", "Value"]),
        Kind::Setter => lombok(&["Data", "Setter"]),
    };
    if class_gives {
        return Vec::new();
    }
    t.fields
        .iter()
        .filter(|f| !f.is_static && f.span.is_some())
        .filter(|f| kind == Kind::Getter || !f.is_final)
        .filter(|f| !field_gives(f, kind))
        .filter(|f| !has_accessor(t, f, kind))
        .map(|f| f.name.clone())
        .collect()
}

fn field_gives(f: &FieldDecl, kind: Kind) -> bool {
    let wanted = if kind == Kind::Getter { "Getter" } else { "Setter" };
    f.annotations.iter().any(|a| a.name == wanted)
}

/// `getName()` / `isActive()` for a getter, `setName(x)` for a setter — any of the project's methods by that name.
fn has_accessor(t: &TypeDecl, f: &FieldDecl, kind: Kind) -> bool {
    let cap = capital(&f.name);
    let names: Vec<String> = match kind {
        Kind::Getter => {
            let mut n = vec![format!("get{cap}")];
            if matches!(f.type_text.as_str(), "boolean" | "Boolean") {
                n.push(format!("is{cap}"));
                // `isActive` named field: `isActive()` reads it
                if f.name.starts_with("is") && f.name.chars().nth(2).is_some_and(char::is_uppercase) {
                    n.push(f.name.clone());
                }
            }
            n
        }
        Kind::Setter => vec![format!("set{cap}")],
    };
    let arity = if kind == Kind::Getter { 0 } else { 1 };
    t.methods.iter().any(|m| names.contains(&m.name) && m.params.len() == arity)
}

fn answer(title: impl Into<String>, lines: Vec<String>, generate: Option<(bool, bool)>) -> Outcome {
    let title = title.into();
    match generate {
        // what is missing can be written: the generator, the list in its title
        Some(_) => Outcome::Actions {
            hits: vec![ActionHit { id: "generate-members".into(), title: format!("{} — genera quelli mancanti", lines.join(" · ")), score: 1.0, arg: Some("getters-setters".into()) }],
            why: vec![reason(title, 1.0)],
            confidence: 1.0,
        },
        None => Outcome::Answer { title, lines, learn: None, why: vec![reason("letto dal file com’è ora", 1.0)] },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(cmd: &str, src: &str) -> Option<Outcome> {
        let at = src.find("CARET").expect("CARET");
        let src = src.replace("CARET", "");
        read(&crate::words::tokens(cmd), &src, at)
    }

    fn said(o: Option<Outcome>) -> String {
        match o {
            Some(Outcome::Actions { hits, .. }) => hits[0].title.clone(),
            Some(Outcome::Answer { title, lines, .. }) => format!("{title} | {}", lines.join(" | ")),
            other => format!("{other:?}"),
        }
    }

    const PLAIN: &str = "public class Impresa {\n    private String nome;\n    private boolean attiva;\n    private final String codice;\n    private static final int MAX = 3;\n    private Long id;\n    public String getNome() { return nome; }\n    public boolean isAttiva() { return attiva; }\n    public void setNome(String nome) { this.nome = nome; }\n    CARET\n}\n";

    #[test]
    fn the_getters_a_class_lacks() {
        let s = said(ask("quali getter mancano nella classe?", PLAIN));
        assert!(s.starts_with("Mancano 2 getter: codice, id"), "{s}");
        assert!(!s.contains("MAX"), "static fields have none");
        assert!(!s.contains("attiva"), "a boolean's `is…` counts: {s}");
    }

    #[test]
    fn the_setters_a_class_lacks_never_a_final_field() {
        let s = said(ask("campi senza setter", PLAIN));
        assert!(s.starts_with("Mancano 2 setter: attiva, id"), "{s}");
        assert!(!s.contains("codice"), "a final field never has a setter: {s}");
    }

    #[test]
    fn both_when_asked_for_accessors() {
        let s = said(ask("which accessors are missing", PLAIN));
        assert!(s.contains("getter") && s.contains("setter"), "{s}");
        let s = said(ask("getter e setter mancanti", PLAIN));
        assert!(s.contains("Mancano 2 getter") && s.contains("Mancano 2 setter"), "{s}");
    }

    #[test]
    fn lombok_gives_them() {
        let src = "@Data\npublic class A {\n    private String nome;\n    CARET\n}\n";
        assert!(said(ask("quali getter mancano", src)).contains("Nessun getter manca"));
        let src = "@Getter\npublic class A {\n    private String nome;\n    CARET\n}\n";
        assert!(said(ask("quali setter mancano", src)).starts_with("Mancano 1 setter: nome"));
        let src = "public class A {\n    @Getter private String nome;\n    private String altro;\n    CARET\n}\n";
        assert!(said(ask("getter mancanti", src)).starts_with("Mancano 1 getter: altro"));
    }

    #[test]
    fn records_nested_classes_and_nothing_missing() {
        assert!(said(ask("quali getter mancano", "public record R(String a) {\n    CARET\n}\n")).contains("è un record"));
        let nested = "public class Out {\n    private int x;\n    public int getX() { return x; }\n    static class In {\n        private int y;\n        CARET\n    }\n}\n";
        assert!(said(ask("getter mancanti", nested)).starts_with("Mancano 1 getter: y"), "the innermost class: {}", said(ask("getter mancanti", nested)));
        let full = "public class A {\n    private int x;\n    public int getX() { return x; }\n    CARET\n}\n";
        assert!(said(ask("quali getter mancano?", full)).contains("Nessun getter manca"));
    }

    #[test]
    fn the_generator_is_offered() {
        match ask("quali getter mancano nella classe?", PLAIN) {
            Some(Outcome::Actions { hits, .. }) => assert_eq!(hits[0].id, "generate-members"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn not_this_question() {
        assert!(ask("genera getter e setter", PLAIN).is_none(), "a generator, not a question");
        assert!(ask("lista messaggi mancanti", PLAIN).is_none());
        assert!(ask("come genero i getter?", PLAIN).is_none(), "a question for the manual");
    }
}
