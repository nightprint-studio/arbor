//! The words of a question about the manual: what the Italian ones are in the English the pages are written in, the
//! ones that say nothing, and the typing errors read back to a word the manual or the dictionary knows.

use crate::words;

/// The IDE's words, Italian to the English the manual is written in (the commands' dictionary has the business ones).
/// Infinitives and nouns: a question's `formatto`, `rinominando` reach them through their lemma.
pub(super) const IDE_WORDS: &[(&str, &[&str])] = &[
    ("rinomina", &["rename"]), ("rinominare", &["rename"]), ("rinomino", &["rename"]),
    ("estrai", &["extract"]), ("estrarre", &["extract"]), ("estraggo", &["extract"]),
    ("sposta", &["move"]), ("spostare", &["move"]), ("sposto", &["move"]),
    ("formatta", &["format", "formatter"]), ("formattare", &["format", "formatter"]), ("formattazione", &["format", "formatter"]), ("formatto", &["format", "formatter"]),
    ("esegui", &["run"]), ("eseguo", &["run"]), ("avvia", &["run", "start"]), ("lancia", &["run", "launch"]), ("lanciare", &["run", "launch"]), ("lancio", &["run", "launch"]),
    ("compila", &["build", "compile"]), ("compilare", &["build", "compile"]), ("compilazione", &["build", "compile"]),
    ("cerca", &["search", "find"]), ("ricerca", &["search"]), ("trova", &["find"]), ("trovare", &["find"]), ("trovo", &["find"]),
    ("sostituisci", &["replace"]), ("sostituire", &["replace"]), ("sostituisco", &["replace"]), ("apri", &["open"]), ("aprire", &["open"]), ("apro", &["open"]), ("chiudi", &["close"]),
    ("genera", &["generate", "generator"]), ("generare", &["generate", "generator"]), ("genero", &["generate", "generator"]), ("crea", &["create", "new"]), ("creare", &["create", "new"]), ("creo", &["create", "new"]),
    ("completamento", &["completion"]), ("suggerimenti", &["suggestion", "completion"]), ("suggerimento", &["suggestion", "completion"]),
    ("scorciatoia", &["shortcut", "key"]), ("scorciatoie", &["shortcut", "key"]), ("tasto", &["key", "shortcut"]), ("tasti", &["key", "shortcut"]),
    ("interfaccia", &["interface"]), ("metodo", &["method"]), ("metodi", &["method"]), ("classe", &["class"]), ("classi", &["class"]),
    ("campo", &["field"]), ("campi", &["field"]), ("variabile", &["variable"]), ("variabili", &["variable", "environment"]), ("costruttore", &["constructor"]),
    ("annotazione", &["annotation"]), ("annotazioni", &["annotation"]), ("eccezione", &["exception"]), ("pacchetto", &["package"]),
    ("dipendenza", &["dependency"]), ("dipendenze", &["dependency", "dependencies"]), ("progetto", &["project"]), ("progetti", &["project"]),
    ("cartella", &["folder", "directory"]), ("albero", &["tree"]), ("struttura", &["structure", "outline"]), ("simbolo", &["symbol"]),
    ("errore", &["error", "problem"]), ("errori", &["error", "problem"]), ("problemi", &["problem"]), ("avvisi", &["warning"]),
    ("impostazioni", &["settings"]), ("impostazione", &["settings", "setting"]), ("tema", &["theme", "appearance"]), ("colori", &["color", "colour", "theme"]),
    ("cronologia", &["history"]), ("storia", &["history"]), ("terminale", &["terminal"]), ("interruzione", &["breakpoint"]),
    ("comando", &["command"]), ("comandi", &["command"]), ("breve", &["short"]), ("brevi", &["short"]),
    ("navigare", &["navigation", "navigate"]), ("navigo", &["navigation", "navigate"]), ("vai", &["go"]), ("andare", &["go"]), ("riga", &["line"]), ("righe", &["line"]),
    ("tabella", &["table"]), ("tabelle", &["table"]), ("entità", &["entity"]), ("entita", &["entity"]), ("database", &["database", "db"]),
    ("modello", &["template", "model"]), ("modelli", &["template"]), ("schermata", &["window", "panel"]), ("finestra", &["window"]),
    ("pannello", &["panel"]), ("anteprima", &["preview"]), ("vista", &["view"]), ("divisa", &["split"]), ("dividi", &["split"]),
    ("modifica", &["edit", "change"]), ("modificare", &["edit", "change"]), ("salva", &["save"]), ("salvare", &["save"]),
    ("annulla", &["undo"]), ("copia", &["copy"]), ("incolla", &["paste"]), ("cancella", &["delete"]), ("elimina", &["delete", "remove"]),
    ("importa", &["import"]), ("importare", &["import"]), ("esporta", &["export"]), ("esportare", &["export"]),
    ("verifica", &["check", "validation"]), ("controlla", &["check"]), ("validazione", &["validation"]), ("prova", &["test"]),
    ("ordina", &["sort", "order"]), ("ordinare", &["sort", "order"]), ("evidenzia", &["highlight"]), ("evidenziazione", &["highlight"]),
    ("piega", &["fold"]), ("piegatura", &["folding"]), ("raggruppa", &["group"]), ("codifica", &["encoding"]), ("aggiorna", &["update", "refresh"]),
    // what the first list did not reach: the verbs and nouns of the questions people actually ask
    ("piegare", &["fold", "folding"]), ("piego", &["fold", "folding"]), ("codice", &["code"]), ("vulnerabilità", &["vulnerability", "vulnerabilities", "security"]),
    ("vulnerabilita", &["vulnerability", "security"]), ("saltare", &["skip"]), ("salto", &["skip"]), ("profilo", &["profile"]), ("profili", &["profile"]),
    ("attivare", &["activate", "enable"]), ("attivo", &["activate", "enable"]), ("disattivare", &["disable", "turn"]), ("disattivo", &["disable", "turn"]),
    ("ambiente", &["environment"]), ("uscita", &["output"]), ("programma", &["program", "console"]), ("applicazione", &["application", "launch"]),
    ("avviare", &["start", "run", "launch"]), ("avvio", &["start", "run", "launch"]), ("grafo", &["graph"]), ("modulo", &["module"]), ("moduli", &["module"]),
    ("carattere", &["character", "encoding"]), ("caratteri", &["character", "encoding"]), ("rotto", &["broken"]), ("rotti", &["broken"]),
    ("recuperare", &["recover", "restore", "deleted"]), ("recupero", &["recover", "restore", "deleted"]), ("ripristinare", &["restore"]),
    ("cancellato", &["deleted"]), ("cancellati", &["deleted"]), ("espressione", &["expression", "pattern"]), ("abbreviazione", &["abbreviation"]),
    ("abbreviazioni", &["abbreviation", "abbreviations"]), ("etichetta", &["label"]), ("etichette", &["label", "labels"]), ("validare", &["validate", "validation"]),
    ("convalidare", &["validate", "validation", "validating"]), ("convalido", &["validate", "validation", "validating"]), ("controllo", &["check"]), ("controlli", &["check"]),
    ("registrare", &["record", "recording"]), ("registro", &["record", "recording"]), ("registrazione", &["recording", "record"]), ("leggere", &["read", "reading"]),
    ("leggo", &["read", "reading"]), ("voce", &["voice", "speak"]), ("chiave", &["key"]), ("costo", &["cost", "price"]), ("costa", &["cost", "price"]),
    ("costare", &["cost", "price"]), ("schedulazione", &["schedule"]), ("schedulazioni", &["schedule", "schedules"]), ("pianificazione", &["schedule"]),
    ("permesso", &["permission"]), ("permessi", &["permission", "permissions"]), ("inviare", &["send", "leave", "leaves"]), ("invia", &["send", "leave", "leaves"]),
    ("annullare", &["undo", "revert"]), ("gerarchia", &["hierarchy"]), ("chiamate", &["call", "request", "http"]), ("posizione", &["position", "back", "been"]),
    ("precedente", &["previous", "back"]), ("dichiarazione", &["declaration"]), ("implementazione", &["implementation"]), ("usi", &["usage", "usages"]),
    ("utilizzi", &["usage", "usages"]), ("condizionale", &["condition", "conditions"]), ("condizione", &["condition"]), ("osservazione", &["watch"]),
    ("osservazioni", &["watch", "watches"]), ("installare", &["install", "installing"]), ("installo", &["install", "installing"]),
    ("configurare", &["configure", "setup", "configuration"]), ("configuro", &["configure", "setup", "configuration"]), ("configurazione", &["configuration", "config"]),
    ("lingua", &["language"]), ("linguaggio", &["language"]), ("nuovo", &["new"]), ("affiancati", &["side", "split"]), ("affiancato", &["side", "split"]),
    ("traduzione", &["translation", "i18n", "label"]), ("traduzioni", &["translation", "i18n", "label"]), ("pagina", &["page"]), ("pagine", &["page"]),
    ("dati", &["data", "database"]), ("modifiche", &["change", "changes"]), ("differenze", &["diff", "difference", "compare"]),
    ("confrontare", &["compare"]), ("unire", &["merge"]), ("ramo", &["branch"]), ("commento", &["comment"]), ("commenti", &["comment"]),
    ("lento", &["slow", "hot"]), ("memoria", &["memory", "heap"]), ("prestazioni", &["performance", "profiler"]), ("servizio", &["service"]), ("servizi", &["service"]),
    ("barra", &["bar"]), ("schermo", &["screen"]), ("trascinare", &["drag"]), ("dimensione", &["size"]), ("testo", &["text"]),
    ("distrazioni", &["distraction"]), ("distrazione", &["distraction"]), ("intenzione", &["intention"]), ("intenzioni", &["intention", "intentions"]),
    ("invertire", &["invert"]), ("inverto", &["invert"]), ("parametro", &["parameter"]), ("parametri", &["parameter"]), ("aggiungo", &["add"]),
    ("macro", &["macro"]), ("salvo", &["save"]), ("osservare", &["watch"]), ("avvisare", &["notify", "watch"]), ("chiavi", &["key", "keys"]),
    ("strutturale", &["structural"]), ("modalità", &["mode"]), ("modalita", &["mode"]), ("senza", &["without", "free"]), ("esecuzione", &["run", "execution"]),
    ("tastiera", &["keyboard"]), ("escludere", &["exclude", "exclusion"]), ("escludo", &["exclude", "exclusion"]), ("transitiva", &["transitive"]),
    ("transitive", &["transitive"]), ("conflitto", &["conflict"]), ("conflitti", &["conflict", "conflicts"]), ("dentro", &["inside"]),
    ("nome", &["name"]), ("usa", &["use", "usage", "uses"]), ("sottoclasse", &["subclass", "subtype", "hierarchy"]), ("sottoclassi", &["subclass", "subtype", "hierarchy"]),
    ("ciclo", &["loop", "loops"]), ("cicli", &["loop", "loops"]), ("filtro", &["filter", "filters"]), ("filtri", &["filter", "filters"]),
    ("partire", &["start", "run"]), ("insieme", &["together", "several", "once"]), ("processo", &["process"]), ("processi", &["process", "processes"]),
    ("richiesta", &["request"]), ("richieste", &["request", "requests"]), ("confronto", &["compare", "comparing"]), ("parte", &["start", "starting"]),
    ("sicurezza", &["safely", "security"]), ("cancello", &["delete", "deleting"]), ("nascondere", &["hide"]), ("nascondo", &["hide"]),
    ("laterale", &["rail", "side"]), ("laterali", &["rail", "rails", "side"]), ("compattare", &["compact", "compacting"]), ("compatto", &["compact", "compacting"]),
    ("parallelo", &["parallel", "several", "agent"]), ("lavorare", &["work"]), ("succede", &["happen", "happens"]), ("manca", &["missing"]),
    ("mancante", &["missing"]), ("valore", &["value"]), ("valori", &["value", "values"]), ("iterazione", &["iteration", "nth", "time"]),
    ("scrivere", &["write", "writing"]), ("scrivo", &["write", "writing"]), ("funziona", &["work", "works", "how"]),
    ("funzionano", &["work", "works", "how"]), ("aspetta", &["wait", "waits", "waiting"]), ("aspettare", &["wait", "waiting"]), ("chiamata", &["call", "request"]), ("lentezza", &["slow"]),
    ("fermare", &["stop"]), ("fermarsi", &["stop"]), ("ferma", &["stop", "stopped"]), ("fermarmi", &["stop"]), ("scrive", &["write", "log"]), ("eseguire", &["run"]), ("aggiungere", &["add"]), ("cercare", &["search", "find", "go"]), ("cerco", &["search", "find", "go"]),
];

/// Words of a question that say nothing about what is asked.
pub(super) const STOP: &[&str] = &[
    "come", "dove", "cosa", "cos", "quando", "perche", "perché", "quale", "quali", "qual", "posso", "puoi", "si", "fa", "fare", "faccio", "c", "e", "è",
    "how", "where", "what", "when", "why", "which", "can", "does", "do", "is", "are", "i", "the", "a", "an", "to", "of", "in", "on", "it", "my",
    "help", "aiuto", "docs", "doc", "documentazione", "manuale", "guida", "spiegami", "spiega", "bennu", "arbor", "funziona", "funzionano", "work", "works",
    "sono", "serve", "servono", "mio", "mia", "miei", "un", "una", "uno", "il", "lo", "la", "gli", "le", "di", "del", "della", "dei", "da", "con",
    "per", "su", "nel", "nella", "alla", "al", "ai", "che", "non", "mi", "ci", "vi", "ne", "devo", "bisogna", "riesco", "modo", "there", "way",
];

/// The words a question opens with, a typo away: `como`, `cme`, `doev` are still `come`, `dove`.
pub(super) const OPENERS: &[&str] = &["come", "dove", "cosa", "perche", "quale", "quali", "quanto", "how", "where", "what", "which", "why"];

/// A word of a question read back to the word it was meant as: an opener (`como` → `come`), the IDE's Italian
/// (`rinomno` → `rinomino`), or a word of the manual itself (`tset` → `test`) — one letter off, or two swapped.
/// `manual` says whether the manual has a word; a word it already has is never corrected.
pub(super) fn corrected(word: &str, manual: &dyn Fn(&str) -> bool) -> Option<String> {
    if manual(word) || IDE_WORDS.iter().any(|(it, _)| *it == word) || STOP.contains(&word) {
        return None;
    }
    if let Some(o) = OPENERS.iter().find(|o| near(word, o)) {
        return Some(o.to_string());
    }
    if word.chars().count() < 4 {
        return None;
    }
    if let Some((it, _)) = IDE_WORDS.iter().find(|(it, _)| near(word, it)) {
        return Some(it.to_string());
    }
    // the manual's own words: tried by the swaps and single deletions of the word, not by walking a vocabulary
    candidates(word).into_iter().find(|c| manual(c))
}

/// One letter off (inserted, missing, changed) or two neighbours swapped.
fn near(a: &str, b: &str) -> bool {
    if a == b {
        return false;
    }
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if x.len() == y.len() {
        let diff: Vec<usize> = (0..x.len()).filter(|i| x[*i] != y[*i]).collect();
        return diff.len() == 1 || (diff.len() == 2 && diff[1] == diff[0] + 1 && x[diff[0]] == y[diff[1]] && x[diff[1]] == y[diff[0]]);
    }
    x.len().abs_diff(y.len()) == 1 && crate::fuzzy::distance(a, b) == 1
}

/// The words one swap or one deletion away from `word` — enough for the typos people make, few enough to try each.
fn candidates(word: &str) -> Vec<String> {
    let c: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    for i in 0..c.len().saturating_sub(1) {
        let mut s = c.clone();
        s.swap(i, i + 1);
        out.push(s.iter().collect());
    }
    for i in 0..c.len() {
        let mut s = c.clone();
        s.remove(i);
        out.push(s.iter().collect());
    }
    out.retain(|s: &String| s != word && s.chars().count() >= 3);
    out
}

/// What a question word may be written as in the manual: itself, its translations, its English singular
/// — and the same for each of its lemmas, so `rinominato`, `rinominando` and `rinomini` find what
/// `rinomina` does without each form being listed.
pub(super) fn forms(w: &str) -> Vec<String> {
    let mut out = words::meanings(w);
    let lemmas = arbor_phrase::prelude::lexicon().lemmas(w);
    for form in std::iter::once(w.to_string()).chain(lemmas) {
        if let Some((_, en)) = IDE_WORDS.iter().find(|(it, _)| *it == form) {
            out.extend(en.iter().map(|s| s.to_string()));
        }
    }
    out.push(words::singular(w));
    out.sort();
    out.dedup();
    out.retain(|f| f.chars().count() >= 2);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos_are_read_back() {
        let manual = |w: &str| w == "test";
        assert_eq!(corrected("como", &manual).as_deref(), Some("come"));
        assert_eq!(corrected("rinomno", &manual).as_deref(), Some("rinomino"));
        assert_eq!(corrected("tset", &manual).as_deref(), Some("test"));
        assert_eq!(corrected("xyz", &manual), None);
        assert_eq!(corrected("formatter", &|w: &str| w == "formatter"), None, "a word that is right is not corrected");
    }

    #[test]
    fn italian_finds_the_english_of_the_pages() {
        assert!(forms("formatto").iter().any(|f| f == "format"), "{:?}", forms("formatto"));
        assert!(forms("dipendenze").iter().any(|f| f == "dependency"));
        assert!(forms("piego").iter().any(|f| f == "fold"));
    }
}
