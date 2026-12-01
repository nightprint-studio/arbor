//! `cosa puoi fare?` · `cosa sai fare` · `what can you do` · `esempi`: what the short command can be asked, as examples
//! written with the project's own names (a service of it, an entity, an enum). Each is a row: picking one types it into
//! the field, to send as it is or to change first.

use crate::decl::{Class, Decls, Kind};
use crate::outcome::{reason, ActionHit, Outcome};

/// Whether the command asks what the field can do.
pub fn asks(text: &str) -> bool {
    let t = text.trim().trim_end_matches(['?', '!', '.']).trim().to_lowercase().replace('’', "'");
    if matches!(t.as_str(), "esempi" | "esempi di comandi" | "aiuto comando" | "examples" | "help me") {
        return true;
    }
    let words: Vec<&str> = t.split(|c: char| c.is_whitespace() || c == '\'').filter(|w| !w.is_empty()).collect();
    // `cosa (si) può / puoi / posso / sai fare …`, `che cosa posso chiederti`, `what can you do / I ask`
    const OPEN: &[&str] = &["cosa", "che", "what"];
    const CAN: &[&str] = &["puoi", "può", "puo", "posso", "sai", "si", "can", "could", "do"];
    const DO: &[&str] = &["fare", "chiedere", "chiederti", "scrivere", "dire", "do", "ask", "say", "write", "type"];
    // what may follow without making it a question about something in particular
    const PLACE: &[&str] = &["in", "bennu", "arbor", "qui", "con", "col", "il", "lo", "la", "comando", "comandi", "breve", "brevi", "questo", "campo", "nel", "ora", "adesso", "you", "i", "here", "with", "the", "short", "command", "field", "cosa", "che", "ti", "me", "mi"];
    let Some(at) = words.iter().position(|w| DO.contains(w)) else { return false };
    OPEN.contains(&words[0]) && words[1..at].iter().any(|w| CAN.contains(w)) && words[1..at].iter().all(|w| CAN.contains(w) || PLACE.contains(w)) && words[at + 1..].iter().all(|w| PLACE.contains(w))
}

/// The examples, with the project's names where it has some.
pub fn read(decls: &Decls, text: &str) -> Option<Outcome> {
    if !asks(text) {
        return None;
    }
    let mine = |c: &&Class| !c.library;
    let service = decls.all().filter(mine).find(|c| c.name.ends_with("Service")).map(|c| c.name.as_str()).unwrap_or("OrderService");
    let method = decls.all().filter(mine).find(|c| c.name == service).and_then(|c| c.methods.first()).map(|m| m.name.as_str()).unwrap_or("save");
    let entity = decls.all().filter(mine).find(|c| c.annotations.iter().any(|a| a.trim_start_matches('@').starts_with("Entity"))).map(|c| c.name.as_str()).unwrap_or("Ordine");
    let an_enum = decls.all().filter(mine).find(|c| c.kind == Kind::Enum).map(|c| c.name.as_str()).unwrap_or("StatoOrdine");
    let subject = entity.to_lowercase();
    // the last part of a package the project has, for a question that names one
    let package = decls.all().filter(mine).find(|c| c.name == service).and_then(|c| c.fqcn.rsplit_once('.')).and_then(|(p, _)| p.rsplit('.').next()).unwrap_or("service").to_string();
    let examples: Vec<(&str, String)> = vec![
        ("Codice", format!("lista {subject} ordinati per data")),
        ("Domanda sul progetto", "endpoint senza @PreAuthorize".into()),
        ("Domanda sul progetto", format!("chi chiama {method}")),
        ("Domanda sul progetto", "metodi più lunghi di 80 righe".into()),
        ("Domanda sul progetto", format!("quante interfacce nel package {package}")),
        ("Domanda sul progetto", "metodi pubblici senza javadoc nei service".into()),
        ("Domanda sul progetto", "conta i file per estensione".into()),
        ("Refactoring", "estrai le righe 10-20 in un metodo calcola".into()),
        ("Refactoring", format!("sposta {service} nel package service")),
        ("Modifica in blocco", "aggiungi @Transactional(readOnly = true) ai metodi find dei service".into()),
        ("Modifica in blocco", "sostituisci new Date() con LocalDateTime.now() solo nei service".into()),
        ("Git", "confronta questo file con develop".into()),
        ("Git", format!("commit su {service} della settimana scorsa")),
        ("Dati", format!("? quanti {subject} oggi")),
        ("Dati", format!("valori nel db che non esistono nell'enum {an_enum}")),
        ("Osservazione", "avvisami quando finisce la build".into()),
        ("Sequenza", "formatta, ottimizza gli import e poi esegui i test".into()),
        ("Manuale", "come rinomino un metodo?".into()),
    ];
    let hits = examples.into_iter().map(|(kind, text)| ActionHit { id: "prefill-command".into(), title: format!("{kind} · {text}"), score: 1.0, arg: Some(text) }).collect();
    Some(Outcome::Actions { hits, why: vec![reason("cosa si può chiedere, con i nomi del progetto: ↵ lo scrive nel campo", 1.0)], confidence: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_with_the_projects_names() {
        let decls = Decls::from_sources([
            ("MessageService.java", "package a;\n@Service public class MessageService { public void send() {} }"),
            ("Pratica.java", "package a;\n@Entity public class Pratica {}"),
            ("Stato.java", "package a;\npublic enum Stato { APERTA }"),
        ]);
        let Some(Outcome::Actions { hits, .. }) = read(&decls, "cosa puoi fare?") else { panic!() };
        let all: Vec<&str> = hits.iter().filter_map(|h| h.arg.as_deref()).collect();
        assert!(all.contains(&"chi chiama send"), "{all:?}");
        assert!(all.contains(&"? quanti pratica oggi"), "{all:?}");
        assert!(all.iter().any(|t| t.ends_with("enum Stato")), "{all:?}");
        assert!(hits.iter().all(|h| h.id == "prefill-command"));
        assert!(read(&decls, "cosa fa questo metodo").is_none());
    }

    /// An example that the field would not understand is worse than none: every question shown is one it reads.
    #[test]
    fn every_question_shown_is_one_it_reads() {
        let decls = Decls::from_sources([("MessageService.java", "package it.app.service;\n@Service public class MessageService { public void send() {} }")]);
        let Some(Outcome::Actions { hits, .. }) = read(&decls, "cosa puoi fare?") else { panic!() };
        let questions: Vec<&str> = hits.iter().filter(|h| h.title.starts_with("Domanda sul progetto")).filter_map(|h| h.arg.as_deref()).collect();
        assert!(questions.contains(&"quante interfacce nel package service"), "{questions:?}");
        // the ones about the structure, read by the generic layer (`chi chiama …` is an action's)
        for q in questions.iter().filter(|q| !q.starts_with("chi ")) {
            assert!(crate::project_query::read(q).is_some(), "«{q}» is shown but not read");
        }
    }

    #[test]
    fn the_ways_it_is_asked() {
        for t in ["cosa si può fare in bennu?", "cosa puoi fare", "Che cosa posso chiederti?", "cosa posso scrivere qui", "cosa sai fare col comando breve", "cosa si puo fare", "what can you do?", "what can I ask here", "esempi"] {
            assert!(asks(t), "{t}");
        }
        for t in ["cosa posso fare con un metodo?", "cosa fa questo metodo", "cosa è OrderService", "come posso fare il rebase?", "cosa si può fare per velocizzare la build"] {
            assert!(!asks(t), "{t}");
        }
    }
}
