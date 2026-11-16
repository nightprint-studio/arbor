//! Questions about the project, answered in words: `statistiche`, `quanti service ci sono`, `quanti metodi ha MessageService`,
//! `cos'è Pratica`, `cos'è sospesa`. A name it does not know gets its best guess, and the user can teach it: `pratica è
//! Fascicolo` makes the word mean that name in this project from then on (the editor stores it on ↵).

use crate::decl::{Class, Decls, Kind};
use crate::fuzzy::distance;
use crate::outcome::{reason, Outcome};
use crate::templates::Templates;
use crate::words::{self, names, subwords};

/// What kind of class it is, in words.
fn kind_of(c: &Class) -> &'static str {
    let last = subwords(&c.name).last().cloned().unwrap_or_default();
    let ann = |a: &str| c.annotations.iter().any(|x| x == a);
    if ann("Entity") || ann("Document") || ann("Table") {
        "entità"
    } else if ann("RestController") || ann("Controller") {
        "controller"
    } else if c.supertypes.iter().any(|s| s.contains("Repository")) || last == "repository" {
        "repository"
    } else if ann("Service") || last == "service" {
        "service"
    } else {
        match c.kind {
            Kind::Enum => "enum",
            Kind::Interface => "interfaccia",
            Kind::Record => "record",
            Kind::Class => "classe",
        }
    }
}

fn answer(title: impl Into<String>, lines: Vec<String>) -> Outcome {
    Outcome::Answer { title: title.into(), lines, learn: None, why: vec![reason("una domanda sul progetto", 1.0)] }
}

/// A list of names, at most `n`, with how many more.
fn some(names: impl Iterator<Item = String>, n: usize) -> String {
    let all: Vec<String> = names.collect();
    let shown = all.iter().take(n).cloned().collect::<Vec<_>>().join(", ");
    if all.len() > n { format!("{shown} … (+{})", all.len() - n) } else { shown }
}

/// The answer to a question about the project, if the words ask one.
pub fn read(decls: &Decls, templates: &Templates, tokens: &[String], text: &str) -> Option<Outcome> {
    teach(decls, text).or_else(|| what_is(decls, templates, tokens)).or_else(|| stats(decls, tokens))
}

/// The class, constant, field or method a name means: `(what it is, the name to learn)`.
fn resolve(decls: &Decls, said: &str) -> Option<(String, String)> {
    let plain = said.to_lowercase().replace([' ', '_'], "");
    if let Some(c) = decls.all().find(|c| c.name.to_lowercase() == plain) {
        return Some((format!("{} ({})", c.name, kind_of(c)), c.name.clone()));
    }
    for c in decls.all() {
        if let Some(k) = c.constants.iter().chain(c.statics.iter().map(|s| &s.1)).find(|k| k.to_lowercase().replace('_', "") == plain) {
            return Some((format!("{}.{k}", c.name), k.clone()));
        }
    }
    for c in decls.all() {
        if let Some((_, f)) = c.fields.iter().find(|(_, f)| f.to_lowercase() == plain) {
            return Some((format!("{}.{f}", c.name), f.clone()));
        }
        if let Some(m) = c.methods.iter().find(|m| m.name.to_lowercase() == plain) {
            return Some((format!("{}.{}()", c.name, m.name), m.name.clone()));
        }
    }
    None
}

/// `pratica è Fascicolo`, `sosp significa SOSPESA_TEMP`, `x means Y`: the word means that name here.
fn teach(decls: &Decls, text: &str) -> Option<Outcome> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let at = raw.iter().position(|w| matches!(w.to_lowercase().as_str(), "è" | "e'" | "significa" | "means" | "="))?;
    // `vuol dire` is two words
    let (word_part, target_part) = (&raw[..at], &raw[at + 1..]);
    if word_part.is_empty() || word_part.len() > 2 || target_part.is_empty() || target_part.len() > 3 {
        return None;
    }
    let first = word_part[0].to_lowercase();
    if first.starts_with("cos") || matches!(first.as_str(), "cosa" | "che" | "chi" | "what") || words::verb(&first).is_some() {
        return None;
    }
    let (what, name) = resolve(decls, &target_part.join(" "))?;
    let word = word_part.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join(" ");
    Some(Outcome::Answer {
        title: format!("«{word}» → {what}"),
        lines: vec![format!("Con ↵ «{word}» vorrà dire {name} in questo progetto, in ogni comando."), "Si dimentica da «Imparato», come le altre correzioni.".into()],
        learn: Some((word, name)),
        why: vec![reason("una parola insegnata", 1.0)],
    })
}

/// `cos'è X`, `che cos'è X`, `what is X`.
fn what_is(decls: &Decls, templates: &Templates, tokens: &[String]) -> Option<Outcome> {
    let start = match tokens {
        [a, b, ..] if (a == "cos" || a == "cosa") && b == "è" => 2,
        [a, b, c, ..] if a == "che" && (b == "cos" || b == "cosa") && c == "è" => 3,
        [a, b, ..] if a == "what" && (b == "is" || b == "are") => 2,
        [a, b, ..] if a == "chi" && b == "è" => 2,
        _ => return None,
    };
    let rest: Vec<String> = tokens[start..].iter().filter(|w| !words::is_filler(w)).cloned().collect();
    if rest.is_empty() {
        return Some(answer("Cosa?", vec!["Scrivi il nome: «cos'è MessageService», «cos'è bozza».".into()]));
    }
    let joined = rest.concat();
    // a class by its name, or by the words of its name
    let said = |p: &String| rest.iter().any(|w| names(w, p));
    let class = decls
        .all()
        .find(|c| c.name.to_lowercase() == joined)
        .or_else(|| decls.all().filter(|c| subwords(&c.name).iter().all(said)).max_by_key(|c| subwords(&c.name).len()));
    if let Some(c) = class {
        return Some(describe(decls, templates, c));
    }
    // a value: a constant by its name or its label
    let (_, hits) = crate::expr::constants_for(decls, &rest, 0);
    if !hits.is_empty() {
        let lines = hits
            .iter()
            .take(6)
            .map(|(c, k, ty, full)| {
                let label = c.aliases.get(k).map(|a| format!(" — «{}»", a.join(" "))).unwrap_or_default();
                format!("{}.{k}: un valore di {ty}{label}{}", crate::expr::written_owner(c), if *full { "" } else { " (il nome finisce con la parola)" })
            })
            .collect();
        return Some(answer(format!("«{}» è un valore", rest.join(" ")), lines));
    }
    // a field or a method somewhere
    let members: Vec<String> = decls
        .all()
        .flat_map(|c| {
            let fields = c.fields.iter().filter(|(_, f)| f.to_lowercase() == joined).map(move |(t, f)| format!("{}.{f}: campo {t}", c.name));
            let methods = c.methods.iter().filter(|m| m.name.to_lowercase() == joined).map(move |m| format!("{}.{}(…): metodo, restituisce {}", c.name, m.name, m.full_ret));
            fields.chain(methods).collect::<Vec<_>>()
        })
        .take(8)
        .collect();
    if !members.is_empty() {
        return Some(answer(format!("«{}» nel progetto", rest.join(" ")), members));
    }
    // not known: the closest name, and how to teach it
    let best = decls.all().map(|c| (distance(&c.name.to_lowercase(), &joined), c)).min_by_key(|(d, _)| *d).filter(|(d, _)| *d <= joined.len().max(3) / 3 + 1);
    let mut lines = vec![match best {
        Some((_, c)) => format!("Non lo conosco come nome. Forse {} ({})?", c.name, kind_of(c)),
        None => "Non lo conosco: nessun nome del progetto gli somiglia.".to_string(),
    }];
    lines.push(format!("Se è un’altra cosa, insegnamelo: «{} è NomeGiusto».", rest.join(" ")));
    Some(answer(format!("«{}»?", rest.join(" ")), lines))
}

/// What a class is: its kind, where, what it holds and does, who calls it, who extends it.
fn describe(decls: &Decls, templates: &Templates, c: &Class) -> Outcome {
    let mut lines = vec![format!("{} — {}{}", c.fqcn, kind_of(c), if c.annotations.is_empty() { String::new() } else { format!(" (@{})", c.annotations.join(", @")) })];
    if !c.file.is_empty() {
        lines.push(format!("file: {}", c.file));
    }
    if let Some(doc) = c.aliases.get("").or_else(|| c.aliases.get(&c.name)) {
        lines.push(format!("dice: {}", doc.join(" ")));
    }
    if c.is_enum() {
        lines.push(format!("valori: {}", some(c.constants.iter().map(|k| match c.aliases.get(k) { Some(a) => format!("{k} «{}»", a.join(" ")), None => k.clone() }), 12)));
    }
    if !c.fields.is_empty() {
        lines.push(format!("campi ({}): {}", c.fields.len(), some(c.fields.iter().map(|(t, n)| format!("{n}: {t}")), 10)));
    }
    if !c.methods.is_empty() {
        lines.push(format!("metodi ({}): {}", c.methods.len(), some(c.methods.iter().map(|m| m.name.clone()), 10)));
    }
    let used: Vec<(String, usize)> = {
        let mut by_method: Vec<(String, usize)> = Vec::new();
        for s in templates.shapes.iter().filter(|s| !s.synthetic && s.receiver_type == c.name) {
            match by_method.iter_mut().find(|(m, _)| *m == s.method) {
                Some(e) => e.1 += s.count,
                None => by_method.push((s.method.clone(), s.count)),
            }
        }
        by_method.sort_by_key(|m| std::cmp::Reverse(m.1));
        by_method
    };
    if !used.is_empty() {
        let total: usize = used.iter().map(|u| u.1).sum();
        lines.push(format!("chiamato {total} volte con valori: {}", some(used.iter().map(|(m, n)| format!("{m} {n}×")), 6)));
    }
    let subs: Vec<String> = decls.all().filter(|x| x.supertypes.iter().any(|s| crate::decl::simple_type(s) == c.name)).map(|x| x.name.clone()).collect();
    if !subs.is_empty() {
        lines.push(format!("estesa o implementata da: {}", some(subs.into_iter(), 6)));
    }
    answer(c.name.clone(), lines)
}

/// The structure words a count can be about.
const COUNTED: &[(&[&str], &str)] = &[
    (&["classi", "classe", "classes", "class"], "class"),
    (&["service", "servizi", "servizio", "services"], "service"),
    (&["entità", "entita", "entity", "entities"], "entità"),
    (&["enum", "enumerazioni"], "enum"),
    (&["repository", "repositories"], "repository"),
    (&["controller", "controllers"], "controller"),
    (&["interfacce", "interfaccia", "interfaces"], "interfaccia"),
    (&["record", "records"], "record"),
    (&["test"], "test"),
];

/// `statistiche`, `quanti service ci sono`, `quanti metodi ha MessageService`, `campi di Message`.
fn stats(decls: &Decls, tokens: &[String]) -> Option<Outcome> {
    let asks = tokens.first().is_some_and(|w| matches!(w.as_str(), "statistiche" | "stats" | "statistics" | "riepilogo" | "summary"));
    let counts = tokens.first().is_some_and(|w| matches!(w.as_str(), "quanti" | "quante" | "quanto" | "how"));
    if !asks && !counts {
        return None;
    }
    let classes: Vec<&Class> = decls.all().collect();
    let of_kind = |k: &str| -> Vec<&Class> {
        classes
            .iter()
            .copied()
            .filter(|c| match k {
                "class" => c.kind == Kind::Class,
                "test" => c.file.contains("/test/") || c.name.ends_with("Test") || c.name.ends_with("Tests"),
                other => kind_of(c) == other,
            })
            .collect()
    };
    // members of a class: `quanti metodi ha X`, `campi di X`
    let members = tokens.iter().find(|w| matches!(w.as_str(), "metodi" | "methods" | "campi" | "fields" | "valori" | "values"));
    if let Some(m) = members {
        let rest: Vec<&String> = tokens.iter().filter(|w| !words::is_filler(w) && *w != m && !matches!(w.as_str(), "quanti" | "quante" | "ha" | "hanno" | "has" | "how" | "many" | "does" | "have")).collect();
        let joined: String = rest.iter().map(|s| s.as_str()).collect();
        let said = |p: &String| rest.iter().any(|w| names(w, p));
        let c = classes.iter().copied().find(|c| c.name.to_lowercase() == joined).or_else(|| classes.iter().copied().filter(|c| subwords(&c.name).iter().all(said)).max_by_key(|c| subwords(&c.name).len()))?;
        let (title, list): (String, Vec<String>) = match m.as_str() {
            "metodi" | "methods" => (format!("{}: {} metodi", c.name, c.methods.len()), c.methods.iter().map(|x| format!("{}({}) → {}", x.name, x.params.iter().map(|p| p.0.clone()).collect::<Vec<_>>().join(", "), x.full_ret)).collect()),
            "campi" | "fields" => (format!("{}: {} campi", c.name, c.fields.len()), c.fields.iter().map(|(t, n)| format!("{n}: {t}")).collect()),
            _ => (format!("{}: {} valori", c.name, c.constants.len()), c.constants.clone()),
        };
        return Some(answer(title, list.into_iter().take(20).collect()));
    }
    // a count of one kind
    if let Some((_, k)) = COUNTED.iter().find(|(ws, _)| tokens.iter().any(|t| ws.contains(&t.as_str()))) {
        let found = of_kind(k);
        let title = format!("{} {}", found.len(), match *k { "class" => "classi", "test" => "classi di test", other => other });
        return Some(answer(title, vec![some(found.iter().map(|c| c.name.clone()), 15)]));
    }
    if !asks {
        return None;
    }
    let methods: usize = classes.iter().map(|c| c.methods.len()).sum();
    let lines = vec![
        format!("{} tipi: {} classi, {} interfacce, {} enum, {} record", classes.len(), of_kind("class").len(), classes.iter().filter(|c| c.kind == Kind::Interface).count(), classes.iter().filter(|c| c.is_enum()).count(), classes.iter().filter(|c| c.kind == Kind::Record).count()),
        format!("{} service, {} repository, {} entità, {} controller", of_kind("service").len(), of_kind("repository").len(), of_kind("entità").len(), of_kind("controller").len()),
        format!("{} metodi, {} classi di test", methods, of_kind("test").len()),
    ];
    Some(answer("Il progetto", lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;

    fn ask(cmd: &str) -> (String, Vec<String>, Option<(String, String)>) {
        match read(&sandbox(), &Templates::synthesized(&sandbox()), &words::tokens(cmd), cmd) {
            Some(Outcome::Answer { title, lines, learn, .. }) => (title, lines, learn),
            other => panic!("«{cmd}» gave {other:?}"),
        }
    }

    #[test]
    fn what_a_class_or_a_value_is() {
        let (title, lines, _) = ask("cos'è MessageService");
        assert_eq!(title, "MessageService");
        assert!(lines[0].contains("service"), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("metodi (4)")), "{lines:?}");
        let (title, lines, _) = ask("cos'è bozza");
        assert!(title.contains("valore"));
        assert!(lines[0].starts_with("MessageStatus.DRAFT"), "{lines:?}");
    }

    #[test]
    fn an_unknown_name_gets_a_guess_and_how_to_teach_it() {
        let (_, lines, _) = ask("cos'è MesageServise");
        assert!(lines[0].contains("MessageService"), "{lines:?}");
        assert!(lines[1].contains("insegnamelo"));
    }

    #[test]
    fn a_word_is_taught() {
        let (_, _, learn) = ask("comunicazione è Message");
        assert_eq!(learn, Some(("comunicazione".into(), "Message".into())));
        assert!(read(&sandbox(), &Templates::default(), &words::tokens("comunicazione è astronave"), "comunicazione è astronave").is_none());
    }

    #[test]
    fn counts_and_statistics() {
        let (title, _, _) = ask("quanti service ci sono");
        assert!(title.ends_with("service"), "{title}");
        let (title, lines, _) = ask("quanti metodi ha MessageService");
        assert_eq!(title, "MessageService: 4 metodi");
        assert_eq!(lines.len(), 4);
        let (title, lines, _) = ask("statistiche");
        assert_eq!(title, "Il progetto");
        assert_eq!(lines.len(), 3);
        assert!(read(&sandbox(), &Templates::default(), &words::tokens("quanti messaggi falliti"), "quanti messaggi falliti").is_none(), "a count of data is code");
    }
}
