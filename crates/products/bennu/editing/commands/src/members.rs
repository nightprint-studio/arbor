//! What is written between members: `campo MessageService` (the dependency injected the way the class takes them),
//! `campo lista messaggi`, `campo stringa note`, `costante stato sospesa = S` → `private static final String STATO_SOSPESA =
//! "S";`. The code is the catalog's (`member.field`, `member.constant`).

use crate::catalog::{render, Catalog};
use crate::compose::{imports_for, injection};
use crate::decl::{subject_of, Class, Decls};
use crate::grammar::action_of;
use crate::outcome::{confidence, reason, Code, Outcome, Placement, Silent};
use crate::scope::Scope;
use crate::words::{self, capital, lower_camel, names, subwords};

/// Words that name a type of the language, and the type.
const TYPES: &[(&str, &str)] = &[
    ("stringa", "String"), ("string", "String"), ("testo", "String"), ("text", "String"), ("intero", "int"), ("int", "int"), ("integer", "Integer"),
    ("lungo", "long"), ("long", "long"), ("decimale", "double"), ("double", "double"), ("booleano", "boolean"), ("boolean", "boolean"), ("flag", "boolean"),
    ("data", "LocalDate"), ("date", "LocalDate"), ("datetime", "LocalDateTime"), ("importo", "BigDecimal"), ("bigdecimal", "BigDecimal"),
];
const LIST: &[&str] = &["lista", "list", "elenco"];

/// A class the project calls through: a service, a repository, a mapper, a client.
fn is_dependency(c: &Class) -> bool {
    let last = subwords(&c.name).last().cloned().unwrap_or_default();
    matches!(last.as_str(), "service" | "repository" | "mapper" | "client" | "dao" | "gateway" | "facade" | "manager" | "helper" | "converter")
        || c.methods.iter().any(|m| action_of(&m.name).is_some())
}

/// The class the words name: its whole name said, the longest one.
fn class_said<'a>(decls: &'a Decls, words: &[String]) -> Option<&'a Class> {
    let said = |p: &String| words.iter().any(|w| names(w, p) || w == &p.to_lowercase());
    decls.all().filter(|c| !subwords(&c.name).is_empty() && subwords(&c.name).iter().all(said)).max_by_key(|c| subwords(&c.name).len())
}

fn code(scope: &Scope, decls: &Decls, template: String, why: Vec<crate::outcome::Reason>, extra_edits: Vec<crate::outcome::Insert>, understood: String) -> Outcome {
    let imports = imports_for(&template, decls, scope);
    Outcome::Code(Code {
        template,
        asks: Vec::new(),
        placement: Placement::Here,
        member_at: scope.member_at,
        extra_edits,
        extra_member: None,
        inject: None,
        inject_at: scope.field_at,
        imports,
        import_at: scope.import_at,
        danger: false,
        understood,
        confidence: confidence(&why),
        why,
        learn_key: "member".into(),
    })
}

/// A member asked for between members, if the words ask for one.
pub fn read(decls: &Decls, scope: &Scope, tokens: &[String], text: &str) -> Option<Outcome> {
    if scope.in_body {
        return None;
    }
    let catalog = Catalog::bennu();
    if tokens.iter().any(|w| catalog.get("member.constant").words.contains(w)) {
        return Some(constant(decls, scope, text));
    }
    if !tokens.first().is_some_and(|w| catalog.get("member.field").words.contains(w)) {
        return None;
    }
    let rest: Vec<String> = tokens[1..].iter().filter(|w| !words::is_filler(w)).cloned().collect();
    let list = rest.first().is_some_and(|w| LIST.contains(&w.as_str()));
    let rest: Vec<String> = if list { rest[1..].to_vec() } else { rest };
    // a type of the language, or a class of the project
    let (ty, name_words, dependency) = if let Some((_, t)) = rest.first().and_then(|w| TYPES.iter().find(|(x, _)| x == w)) {
        (t.to_string(), rest[1..].to_vec(), false)
    } else if let Some(c) = class_said(decls, &rest) {
        let used: Vec<String> = subwords(&c.name).into_iter().chain(subject_of(&c.name)).collect();
        let left: Vec<String> = rest.iter().filter(|w| !used.iter().any(|u| names(w, u) || **w == *u)).cloned().collect();
        (c.name.clone(), left, is_dependency(c) && !list)
    } else {
        return Some(Outcome::Silent(Silent::plain("un campo di che tipo? Nomina una classe del progetto o un tipo (stringa, intero, data, lista …)")));
    };
    let ty = if list { format!("List<{ty}>") } else { ty };
    let base = crate::constructs::element_of(&ty).unwrap_or(&ty).to_string();
    let name = if name_words.is_empty() {
        let n = lower_camel(&base);
        if list { format!("{n}s") } else { n }
    } else {
        lower_camel(&name_words.iter().map(|w| capital(w)).collect::<String>())
    };
    if scope.fields.iter().any(|(_, n)| *n == name) {
        return Some(Outcome::Silent(Silent::plain(format!("la classe ha già un campo «{name}»"))));
    }
    if dependency {
        let (line, edits, mut why) = injection(scope, &ty, &name);
        why.insert(0, reason(format!("{ty} è una dipendenza: iniettata come le altre della classe"), 0.95));
        return Some(code(scope, decls, line, why, edits, format!("campo {name}: {ty}, iniettato")));
    }
    let line = render("member.field", &[("type", &ty), ("name", &name)]);
    Some(code(scope, decls, line, vec![reason(format!("un campo {ty}"), 0.95)], Vec::new(), format!("campo {name}: {ty}")))
}

/// `costante stato sospesa = S`, `costante max tentativi 3`: the name in capitals, the type from the value.
fn constant(decls: &Decls, scope: &Scope, text: &str) -> Outcome {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let Some(at) = raw.iter().position(|w| Catalog::bennu().get("member.constant").words.contains(&w.to_lowercase())) else {
        return Outcome::Silent(Silent::plain("una costante, ma senza nome"));
    };
    let after: Vec<&str> = raw[at + 1..].to_vec();
    // the value after `=` or `valore`, else the last word
    let split = after.iter().position(|w| matches!(w.to_lowercase().as_str(), "=" | "valore" | "value" | "uguale"));
    let (name_part, value_part): (Vec<&str>, Vec<&str>) = match split {
        Some(i) => (after[..i].to_vec(), after[i + 1..].to_vec()),
        None if after.len() >= 2 => (after[..after.len() - 1].to_vec(), vec![after[after.len() - 1]]),
        None => return Outcome::Silent(Silent::plain("una costante: il nome e poi il valore (costante max tentativi = 3)")),
    };
    let name = name_part.iter().flat_map(|w| subwords(w)).map(|w| w.to_uppercase()).collect::<Vec<_>>().join("_");
    let value = value_part.join(" ");
    if name.is_empty() || value.is_empty() {
        return Outcome::Silent(Silent::plain("una costante: il nome e poi il valore (costante max tentativi = 3)"));
    }
    let (ty, written) = if value.parse::<i32>().is_ok() {
        ("int", value.clone())
    } else if value.trim_end_matches(['L', 'l']).parse::<i64>().is_ok() {
        ("long", format!("{}L", value.trim_end_matches(['L', 'l'])))
    } else if value.parse::<f64>().is_ok() {
        ("double", value.clone())
    } else if value == "true" || value == "false" || value == "vero" || value == "falso" {
        ("boolean", (value == "true" || value == "vero").to_string())
    } else {
        ("String", format!("\"{}\"", value.trim_matches('"')))
    };
    let line = render("member.constant", &[("type", ty), ("name", &name), ("value", &written)]);
    code(scope, decls, line, vec![reason(format!("una costante {ty}"), 0.95)], Vec::new(), format!("costante {name} = {written}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;
    use crate::scope::scope_at;

    fn written(src: &str, cmd: &str) -> String {
        let offset = src.find("CARET").unwrap();
        let clean = src.replace("CARET", "");
        match read(&sandbox(), &scope_at(&clean, offset), &words::tokens(cmd), cmd) {
            Some(Outcome::Code(c)) => c.template,
            other => panic!("«{cmd}» gave {other:?}"),
        }
    }

    const LOMBOK: &str = "package demo;\n@RequiredArgsConstructor\npublic class X {\n    private final MessageMapper mapper;\n    CARET\n}\n";
    const PLAIN: &str = "package demo;\npublic class X {\n    CARET\n}\n";

    #[test]
    fn a_dependency_is_injected_the_classs_way() {
        assert_eq!(written(LOMBOK, "campo message service"), "private final MessageService messageService;");
    }

    #[test]
    fn fields_of_the_languages_types_and_lists() {
        assert_eq!(written(PLAIN, "campo stringa note interne"), "private String noteInterne;");
        assert_eq!(written(PLAIN, "campo lista messaggi"), "private List<Message> messages;");
        assert_eq!(written(PLAIN, "campo data scadenza"), "private LocalDate scadenza;");
    }

    #[test]
    fn constants_take_their_type_from_the_value() {
        assert_eq!(written(PLAIN, "costante stato sospesa = S"), "private static final String STATO_SOSPESA = \"S\";");
        assert_eq!(written(PLAIN, "costante max tentativi 3"), "private static final int MAX_TENTATIVI = 3;");
    }

    #[test]
    fn nothing_inside_a_method() {
        let src = "package demo;\npublic class X {\n    void f() {\n        CARET\n    }\n}\n";
        assert!(read(&sandbox(), &scope_at(&src.replace("CARET", ""), src.find("CARET").unwrap()), &words::tokens("campo stringa x"), "campo stringa x").is_none());
    }
}
