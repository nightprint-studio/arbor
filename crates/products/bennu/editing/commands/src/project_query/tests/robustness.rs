//! The same question typed many ways — in capitals, with a typo in a word of the structure (two letters swapped, one
//! dropped), in shorthand, politely, with a question mark — is always the same question.

use crate::project_query::{names_structure, read};

/// Questions the layer reads, Italian and English; each variant of one must read as it does.
const QUESTIONS: &[&str] = &[
    "contami la lista di interfacce",
    "conta i file nella cartella docs",
    "quante interfacce nel package service",
    "elenca gli enum senza costanti",
    "conta i file .jsp in webapp",
    "classi che estendono BaseService nel modulo core",
    "metodi pubblici senza javadoc",
    "how many interfaces are there",
    "quanti service ci sono",
    "elenca i controller",
    "classi astratte nel package model",
    "campi statici non final",
    "metodi con più di 5 parametri",
    "metodi più lunghi di 80 righe nei service",
    "classi con almeno 20 metodi",
    "file più grandi di 100 kb",
    "interfacce senza implementazioni",
    "cartelle vuote",
    "classi per package",
    "conta i metodi per classe",
    "le classi più lunghe",
    "i primi 10 file più grandi",
    "le 5 classi con più metodi",
    "classi che iniziano con Abstract",
    "classi che finiscono con Impl",
    "classi con Order nel nome",
    "metodi con @Transactional",
    "classi senza @Service nei service",
    "endpoint POST senza @PreAuthorize",
    "endpoint con parametro di tipo Long",
    "campi di tipo Date",
    "metodi che restituiscono List",
    "quanti metodi ha OrderService",
    "costanti di OrderState",
    "service senza test",
    "classi di test",
    "bean delle librerie",
    "costruttori con più di 3 parametri",
    "conta le annotazioni",
    "elenca i record",
    "count the enums",
    "list all records",
    "classes in the service package",
    "methods without javadoc",
    "public methods with more than five parameters",
    "which classes extend BaseService",
    "files bigger than 1 mb",
    "count files grouped by extension",
    "fields annotated with @Autowired",
    "untested services",
];

/// Two letters in the middle swapped: `interfacce` → `intefracce`.
fn swapped(w: &str) -> String {
    let mut c: Vec<char> = w.chars().collect();
    let mid = c.len() / 2;
    c.swap(mid - 1, mid);
    c.into_iter().collect()
}

/// The letter in the middle dropped: `interfacce` → `interacce`.
fn dropped(w: &str) -> String {
    let mut c: Vec<char> = w.chars().collect();
    c.remove(c.len() / 2);
    c.into_iter().collect()
}

/// The sentence with its first long word of the structure changed by `typo` — when the typo leaves one word it can be
/// (`fileds` is as near `fields` as `files`: no reader could say which, and none should guess).
fn with_typo(s: &str, typo: fn(&str) -> String) -> Option<String> {
    use crate::project_query::vocab::{lookup, ENTITIES, ROLES};
    let words: Vec<&str> = s.split(' ').collect();
    let at = words.iter().position(|w| w.chars().count() >= 6 && w.chars().all(|c| c.is_ascii_lowercase()) && names_structure(w))?;
    let wrong = typo(words[at]);
    if lookup(ENTITIES, &wrong).is_none() && lookup(ROLES, &wrong).is_none() {
        return None;
    }
    let mut out: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    out[at] = wrong;
    Some(out.join(" "))
}

/// A question compared case aside: `nel package SERVICE` asks what `nel package service` does (the project's names are
/// matched case aside).
fn folded(q: &crate::project_query::ProjectQuery) -> String {
    serde_json::to_string(q).expect("serializes").to_lowercase()
}

/// The ways a sentence is typed in a hurry.
fn variants(s: &str) -> Vec<String> {
    let mut out = vec![format!("{s}?"), format!("per favore {s}"), format!("puoi dirmi {s}"), format!("  {s}  "), s.to_uppercase()];
    out.extend(with_typo(s, swapped));
    out.extend(with_typo(s, dropped));
    let shorthand: String = s
        .split(' ')
        .map(|w| match w {
            "per" => "x",
            "con" => "cn",
            "non" => "nn",
            "che" => "ke",
            "quante" => "qnte",
            "quanti" => "qnti",
            "package" => "pkg",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" ");
    if shorthand != s {
        out.push(shorthand);
    }
    out
}

#[test]
fn every_way_of_typing_a_question_reads_as_the_question() {
    let mut cases = 0;
    let mut wrong = Vec::new();
    for s in QUESTIONS {
        let want = read(s).unwrap_or_else(|| panic!("«{s}» is not read"));
        for v in variants(s) {
            cases += 1;
            if read(&v).map(|q| folded(&q)) != Some(folded(&want)) {
                wrong.push(format!("«{v}» (from «{s}»): {:?}", read(&v)));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {cases} variants read differently:\n{}", wrong.len(), wrong.join("\n"));
    assert!(cases > 300, "{cases}");
}

#[test]
fn a_typo_in_a_value_is_left_to_the_project() {
    // `BaseServise` is kept as said: the executor reads it as the project's nearest name, and says so
    let q = read("classi che estendono BaseServise").expect("read");
    assert_eq!(q.filters.last(), Some(&crate::project_query::Filter::Extends { name: "BaseServise".into() }));
}

#[test]
fn reading_is_fast() {
    // what the app builds once at start-up (the dictionaries, the learned reading) is not a sentence's cost
    for s in QUESTIONS {
        let _ = read(s);
    }
    // the best of a few rounds: the reading's own cost, not the load of the tests running beside it
    let each = (0..5)
        .map(|_| {
            let started = std::time::Instant::now();
            for _ in 0..4 {
                for s in QUESTIONS {
                    let _ = read(s);
                }
            }
            started.elapsed() / (4 * QUESTIONS.len() as u32)
        })
        .min()
        .expect("rounds");
    assert!(each < std::time::Duration::from_millis(3), "{each:?} per sentence (debug build)");
}
