//! The dictionary: what a word of a command means, in Italian and English, and how a word is matched against an identifier.
//!
//! Generic on purpose: verbs, the words that glue a sentence, and the nouns and values a business codebase is full of
//! (`cliente` → `customer`, `bozza` → `draft`). A project whose classes are named in Italian needs none of the translations —
//! `comunicazioni` meets `ComunicazioneService` through the Italian stem — and one named in English gets them from here.

use crate::grammar::Action;

/// Verbs that ask for code, and what they do.
pub const VERBS: &[(&str, Action)] = &[
    ("lista", Action::Find), ("elenca", Action::Find), ("cerca", Action::Find), ("trova", Action::Find), ("recupera", Action::Find),
    ("leggi", Action::Find), ("carica", Action::Find), ("prendi", Action::Find), ("dammi", Action::Find),
    ("list", Action::Find), ("find", Action::Find), ("search", Action::Find), ("get", Action::Find), ("fetch", Action::Find), ("load", Action::Find),
    ("conta", Action::Count), ("quanti", Action::Count), ("quante", Action::Count), ("count", Action::Count),
    ("esiste", Action::Exists), ("esistono", Action::Exists), ("exists", Action::Exists),
    ("elimina", Action::Delete), ("cancella", Action::Delete), ("rimuovi", Action::Delete), ("delete", Action::Delete), ("remove", Action::Delete),
    ("mappa", Action::Convert), ("converti", Action::Convert), ("trasforma", Action::Convert), ("map", Action::Convert), ("convert", Action::Convert),
    ("salva", Action::Save), ("save", Action::Save),
    // with the pronoun attached: «mappali», «contali» — what they act on is the list just computed
    ("mappali", Action::Convert), ("mappale", Action::Convert), ("convertili", Action::Convert), ("contali", Action::Count), ("eliminali", Action::Delete),
    ("restituisce", Action::Find), ("restituisci", Action::Find), ("ritorna", Action::Find), ("returns", Action::Find), ("return", Action::Find),
    ("trova", Action::Find), ("lists", Action::Find), ("finds", Action::Find), ("counts", Action::Count), ("deletes", Action::Delete), ("maps", Action::Convert),
    // more ways to ask, Italian (imperatives, with the pronoun, infinitives) and English
    ("cercami", Action::Find), ("trovami", Action::Find), ("trovali", Action::Find), ("cercali", Action::Find), ("recuperami", Action::Find), ("recuperali", Action::Find),
    ("prendimi", Action::Find), ("prendili", Action::Find), ("leggimi", Action::Find), ("caricami", Action::Find), ("elencami", Action::Find), ("ottieni", Action::Find),
    ("ottienimi", Action::Find), ("estrai", Action::Find), ("seleziona", Action::Find), ("ricerca", Action::Find), ("ricava", Action::Find), ("preleva", Action::Find),
    ("cercare", Action::Find), ("trovare", Action::Find), ("recuperare", Action::Find), ("leggere", Action::Find), ("caricare", Action::Find), ("ottenere", Action::Find),
    ("restituiscimi", Action::Find), ("ridammi", Action::Find), ("retrieve", Action::Find), ("read", Action::Find), ("query", Action::Find), ("select", Action::Find),
    ("lookup", Action::Find), ("obtain", Action::Find),
    ("conteggia", Action::Count), ("contami", Action::Count), ("contare", Action::Count), ("quanto", Action::Count), ("tally", Action::Count),
    ("esista", Action::Exists), ("esistano", Action::Exists), ("contiene", Action::Exists),
    ("exist", Action::Exists), ("has", Action::Exists), ("contains", Action::Exists),
    ("togli", Action::Delete), ("toglili", Action::Delete), ("cancellali", Action::Delete), ("rimuovili", Action::Delete), ("eliminare", Action::Delete),
    ("cancellare", Action::Delete), ("rimuovere", Action::Delete), ("purge", Action::Delete), ("drop", Action::Delete), ("erase", Action::Delete),
    ("aggiorna", Action::Save), ("modifica", Action::Save), ("inserisci", Action::Save), ("aggiungi", Action::Save), ("registra", Action::Save), ("memorizza", Action::Save),
    ("persisti", Action::Save), ("salvali", Action::Save), ("salvalo", Action::Save), ("salvare", Action::Save), ("aggiornare", Action::Save), ("inserire", Action::Save),
    ("update", Action::Save), ("insert", Action::Save), ("persist", Action::Save), ("modify", Action::Save), ("upsert", Action::Save),
    ("mappalo", Action::Convert), ("mappala", Action::Convert), ("convertilo", Action::Convert), ("convertila", Action::Convert), ("trasformali", Action::Convert),
    ("trasformalo", Action::Convert), ("mappare", Action::Convert), ("convertire", Action::Convert), ("transform", Action::Convert),
];

/// Words that open a request for a whole method, and the words around them that say nothing more.
pub const METHOD_WORDS: &[&str] = &["metodo", "method", "funzione", "function"];
pub const METHOD_FILLERS: &[&str] = &[
    "crea", "un", "una", "che", "create", "a", "an", "that", "which", "nuovo", "new", "fai", "fammi", "scrivi", "scrivimi", "implementa", "make", "write", "di", "del", "of",
];
/// Words that end one statement and start the next.
pub const THEN_WORDS: &[&str] = &["poi", "quindi", "then", "dopodiche"];
pub const PAGED: &[&str] = &["paginati", "paginata", "paginato", "paginate", "pagina", "paged", "page", "pageable"];
pub const FILLERS: &[&str] = &[
    "il", "lo", "la", "i", "gli", "le", "di", "del", "della", "dei", "delle", "dello", "degli", "in", "con", "per", "a", "da", "un", "una", "uno",
    "tutti", "tutte", "nell", "nella", "nello", "nei", "l", "su", "sui", "sul", "sulla", "li", "al", "alla", "ai", "agli", "che", "sono", "è", "e",
    "the", "all", "with", "of", "for", "and", "to", "them", "by", "in", "a", "an", "that", "are", "is", "on",
    // what only carries a request: «voglio», «per favore», articulated prepositions, pronouns
    "voglio", "vorrei", "volevo", "mi", "me", "ci", "ce", "si", "ne", "favore", "prego", "please", "anche", "pure", "dal", "dalla", "dai", "dagli", "dalle", "dallo",
    "col", "coi", "nelle", "negli", "sugli", "sulle", "agli", "alle", "allo", "questo", "questa", "questi", "queste", "quello", "quella", "quelli", "quelle",
    "c", "qui", "qua", "ora", "adesso", "subito", "i", "want", "need", "some", "any", "this", "these", "those", "my", "our", "just",
];
pub const NEGATIONS: &[&str] = &["non", "not", "no", "tranne", "except", "senza", "without"];
pub const DISJUNCTIONS: &[&str] = &["o", "or", "oppure"];

/// Italian (or inflected) word → the English words code would use for it. Generic business vocabulary only.
const WORDS: &[(&str, &[&str])] = &[
    // values a status, a kind, a flag usually takes
    ("bozza", &["draft"]), ("bozze", &["draft"]), ("inviato", &["sent"]), ("inviati", &["sent"]), ("inviata", &["sent"]), ("inviate", &["sent"]),
    ("archiviato", &["archived"]), ("archiviati", &["archived"]), ("archiviata", &["archived"]), ("archiviate", &["archived"]),
    ("fallito", &["failed"]), ("falliti", &["failed"]), ("fallita", &["failed"]), ("fallite", &["failed"]),
    ("pubblico", &["public"]), ("pubblici", &["public"]), ("pubblica", &["public"]), ("pubbliche", &["public"]),
    ("privato", &["private"]), ("privati", &["private"]), ("privata", &["private"]), ("private", &["private"]),
    ("alta", &["high"]), ("alto", &["high"]), ("normale", &["normal"]), ("bassa", &["low"]), ("basso", &["low"]), ("media", &["medium"]), ("medio", &["medium"]),
    ("attivo", &["active", "enabled"]), ("attivi", &["active", "enabled"]), ("attiva", &["active", "enabled"]), ("attive", &["active", "enabled"]),
    ("abilitato", &["enabled"]), ("abilitati", &["enabled"]), ("disabilitato", &["disabled"]), ("disabilitati", &["disabled"]),
    ("chiuso", &["closed"]), ("chiusi", &["closed"]), ("chiusa", &["closed"]), ("chiuse", &["closed"]),
    ("aperto", &["open", "opened"]), ("aperti", &["open", "opened"]), ("aperta", &["open", "opened"]), ("aperte", &["open", "opened"]),
    ("annullato", &["cancelled", "canceled"]), ("annullati", &["cancelled", "canceled"]), ("annullata", &["cancelled", "canceled"]), ("annullate", &["cancelled", "canceled"]),
    ("pagato", &["paid"]), ("pagati", &["paid"]), ("pagata", &["paid"]), ("pagate", &["paid"]),
    ("scaduto", &["expired"]), ("scaduti", &["expired"]), ("scaduta", &["expired"]), ("scadute", &["expired"]),
    ("completato", &["completed", "done"]), ("completati", &["completed", "done"]), ("completata", &["completed", "done"]), ("completate", &["completed", "done"]),
    ("sospeso", &["suspended", "pending"]), ("sospesi", &["suspended", "pending"]), ("sospesa", &["suspended", "pending"]), ("sospese", &["suspended", "pending"]),
    ("attesa", &["pending", "waiting"]), ("approvato", &["approved"]), ("approvati", &["approved"]), ("approvata", &["approved"]), ("approvate", &["approved"]),
    ("rifiutato", &["rejected", "refused"]), ("rifiutati", &["rejected", "refused"]), ("rifiutata", &["rejected", "refused"]), ("rifiutate", &["rejected", "refused"]),
    ("eliminato", &["deleted", "removed"]), ("eliminati", &["deleted", "removed"]), ("eliminata", &["deleted", "removed"]), ("eliminate", &["deleted", "removed"]),
    ("nuovo", &["new"]), ("nuovi", &["new"]), ("nuova", &["new"]), ("nuove", &["new"]), ("bloccato", &["blocked", "locked"]), ("bloccati", &["blocked", "locked"]),
    ("promemoria", &["reminder"]), ("avviso", &["notice", "warning"]), ("avvisi", &["notice", "warning"]), ("errore", &["error"]), ("errori", &["error"]),
    ("vero", &["true"]), ("falso", &["false"]), ("validi", &["valid"]), ("valido", &["valid"]), ("valida", &["valid"]), ("valide", &["valid"]),
    // field words
    ("stato", &["status", "state"]), ("tipo", &["type", "kind"]), ("tipologia", &["type", "kind"]), ("visibilità", &["visibility"]), ("visibilita", &["visibility"]),
    ("priorità", &["priority"]), ("priorita", &["priority"]), ("mittente", &["sender", "from"]), ("destinatario", &["recipient", "to"]),
    ("città", &["city"]), ("citta", &["city"]), ("segmento", &["segment"]), ("nome", &["name"]), ("cognome", &["surname", "lastname"]),
    ("data", &["date"]), ("testo", &["text"]), ("scadenza", &["due", "deadline", "expiry"]), ("codice", &["code"]), ("descrizione", &["description"]), ("categoria", &["category"]), ("telefono", &["phone"]),
    ("importo", &["amount"]), ("prezzo", &["price"]), ("quantità", &["quantity"]), ("quantita", &["quantity"]), ("titolo", &["title"]),
    ("anno", &["year"]), ("mese", &["month"]), ("autore", &["author"]), ("ruolo", &["role"]), ("paese", &["country"]), ("lingua", &["language", "locale"]),
    ("creazione", &["created", "creation"]), ("creato", &["created"]), ("aggiornato", &["updated"]), ("modifica", &["modified", "updated"]),
    ("indirizzo", &["address"]), ("sesso", &["gender"]), ("eta", &["age"]), ("età", &["age"]), ("numero", &["number"]), ("versione", &["version"]),
    // nouns
    ("messaggi", &["message"]), ("messaggio", &["message"]), ("clienti", &["customer", "client"]), ("cliente", &["customer", "client"]),
    ("ordini", &["order"]), ("ordine", &["order"]), ("utenti", &["user"]), ("utente", &["user"]), ("prodotti", &["product"]), ("prodotto", &["product"]),
    ("fatture", &["invoice"]), ("fattura", &["invoice"]), ("documenti", &["document"]), ("documento", &["document"]),
    ("pagamenti", &["payment"]), ("pagamento", &["payment"]), ("indirizzi", &["address"]), ("articoli", &["article", "item"]), ("articolo", &["article", "item"]),
    ("archivio", &["archive"]), ("entità", &["entity"]), ("entita", &["entity"]), ("pratiche", &["practice", "case"]), ("pratica", &["practice", "case"]),
    ("richieste", &["request"]), ("richiesta", &["request"]), ("notifiche", &["notification"]), ("notifica", &["notification"]),
    ("eventi", &["event"]), ("evento", &["event"]), ("allegati", &["attachment"]), ("allegato", &["attachment"]), ("contratti", &["contract"]), ("contratto", &["contract"]),
    ("dipendenti", &["employee"]), ("dipendente", &["employee"]), ("aziende", &["company"]), ("azienda", &["company"]), ("conti", &["account"]), ("conto", &["account"]),
    ("ruoli", &["role"]), ("permessi", &["permission"]), ("permesso", &["permission"]), ("gruppi", &["group"]), ("gruppo", &["group"]),
    ("commenti", &["comment"]), ("commento", &["comment"]), ("file", &["file"]), ("prenotazioni", &["booking", "reservation"]), ("prenotazione", &["booking", "reservation"]),
    // more values: masculine singular only — the other forms are found through it (`scadute` → `scaduto`)
    ("inattivo", &["inactive", "disabled"]), ("disattivato", &["disabled", "deactivated"]), ("attivato", &["activated", "enabled"]), ("ricevuto", &["received"]),
    ("letto", &["read"]), ("consegnato", &["delivered"]), ("spedito", &["shipped", "sent"]), ("rimborsato", &["refunded"]), ("respinto", &["rejected"]),
    ("accettato", &["accepted"]), ("confermato", &["confirmed"]), ("verificato", &["verified", "checked"]), ("validato", &["validated", "valid"]), ("firmato", &["signed"]),
    ("protocollato", &["registered", "protocolled"]), ("pubblicato", &["published"]), ("revocato", &["revoked"]), ("terminato", &["terminated", "ended", "finished"]),
    ("concluso", &["concluded", "closed", "completed"]), ("aggiudicato", &["awarded"]), ("assegnato", &["assigned"]), ("obbligatorio", &["mandatory", "required"]),
    ("facoltativo", &["optional"]), ("visibile", &["visible"]), ("nascosto", &["hidden"]), ("predefinito", &["default"]), ("principale", &["main", "primary"]),
    ("secondario", &["secondary"]), ("temporaneo", &["temporary", "temp"]), ("definitivo", &["final", "definitive"]), ("urgente", &["urgent"]), ("critico", &["critical"]),
    ("sbagliato", &["wrong", "invalid"]), ("corretto", &["correct", "valid"]), ("pieno", &["full"]), ("vuoto", &["empty"]), ("modificato", &["modified", "updated"]),
    ("cancellato", &["deleted", "cancelled"]), ("sospendere", &["suspend"]), ("corso", &["progress", "running", "ongoing"]), ("lavorazione", &["processing", "progress"]),
    ("elaborato", &["processed"]), ("inoltrato", &["forwarded", "sent"]), ("trasmesso", &["transmitted", "sent"]), ("bloccata", &["blocked", "locked"]),
    // more nouns: singular, the plural is found through it
    ("offerta", &["offer", "bid"]), ("gara", &["tender", "bid", "competition"]), ("bando", &["tender", "notice", "call"]), ("fornitore", &["supplier", "vendor"]),
    ("società", &["company"]), ("societa", &["company"]), ("ente", &["organization", "authority", "entity"]), ("ufficio", &["office"]), ("sede", &["site", "office", "branch"]),
    ("progetto", &["project"]), ("attività", &["activity", "task"]), ("attivita", &["activity", "task"]), ("compito", &["task"]), ("registro", &["log", "register", "registry"]),
    ("protocollo", &["protocol"]), ("utenza", &["user", "account"]), ("sessione", &["session"]), ("chiave", &["key"]), ("valore", &["value"]),
    ("impostazione", &["setting"]), ("configurazione", &["configuration", "config"]), ("parametro", &["parameter", "param"]), ("risultato", &["result"]),
    ("elenco", &["list"]), ("rapporto", &["report"]), ("stampa", &["print"]), ("esportazione", &["export"]), ("importazione", &["import"]),
    ("caricamento", &["upload", "load"]), ("scaricamento", &["download"]), ("firma", &["signature", "sign"]), ("certificato", &["certificate"]),
    ("spedizione", &["shipment", "shipping"]), ("consegna", &["delivery"]), ("magazzino", &["warehouse", "stock"]), ("scorta", &["stock"]), ("carrello", &["cart"]),
    ("listino", &["pricelist", "price"]), ("sconto", &["discount"]), ("tassa", &["tax"]), ("iva", &["vat", "tax"]), ("valuta", &["currency"]), ("banca", &["bank"]),
    ("transazione", &["transaction"]), ("movimento", &["movement", "transaction"]), ("saldo", &["balance"]), ("credito", &["credit"]), ("debito", &["debit"]),
    ("rata", &["installment"]), ("abbonamento", &["subscription"]), ("licenza", &["license", "licence"]), ("domanda", &["question", "application"]),
    ("risposta", &["answer", "response", "reply"]), ("candidatura", &["application", "candidacy"]), ("partecipante", &["participant"]), ("busta", &["envelope"]),
    ("lotto", &["lot", "batch"]), ("voce", &["item", "entry"]), ("riga", &["row", "line"]), ("colonna", &["column"]), ("tabella", &["table"]), ("campo", &["field"]),
    ("modulo", &["form", "module"]), ("scheda", &["card", "sheet", "tab"]), ("cartella", &["folder"]), ("percorso", &["path"]), ("immagine", &["image"]),
    ("posta", &["mail"]), ("cellulare", &["mobile", "phone"]), ("sito", &["site", "website"]), ("termine", &["deadline", "term"]), ("inizio", &["start", "begin"]),
    ("fine", &["end"]), ("durata", &["duration"]), ("orario", &["time", "schedule"]), ("giorno", &["day"]), ("settimana", &["week"]), ("minuto", &["minute"]),
    ("storico", &["history"]), ("cronologia", &["history"]), ("amministratore", &["admin", "administrator"]), ("operatore", &["operator"]),
    ("responsabile", &["manager", "owner", "responsible"]), ("proprietario", &["owner"]), ("revisore", &["reviewer"]), ("firmatario", &["signer"]),
    ("comunicazione", &["communication", "message"]), ("segnalazione", &["report", "notice", "issue"]), ("dettaglio", &["detail"]),
    ("imposta", &["set"]), ("setta", &["set"]), ("impostare", &["set"]), ("dove", &["where"]), ("filtro", &["filter", "where"]),
    ("riepilogo", &["summary"]), ("totale", &["total"]), ("somma", &["sum", "total"]), ("conteggio", &["count"]), ("identificativo", &["id", "identifier"]),
    ("eccezione", &["exception"]), ("avvertenza", &["warning"]),
];

/// Words a field is named with that mean the same, Italian, English and the usual shorthands of column names: `tipo` names a
/// `tipologia`, `cod` a `codice`, `desc` a `descrizione`.
const FIELD_SYNONYMS: &[&[&str]] = &[
    &["tipo", "tipologia", "tipi", "type", "kind", "typology", "tp"],
    &["stato", "stati", "status", "state", "situazione", "st"],
    &["codice", "codici", "code", "cod", "cd"],
    &["descrizione", "description", "desc", "descr", "ds"],
    &["numero", "number", "num", "nr", "nro"],
    &["data", "date", "dt", "giorno"],
    &["identificativo", "id", "ident", "identifier"],
    &["utente", "user", "usr", "utenza"],
    &["nome", "name", "denominazione", "nominativo"],
    &["importo", "amount", "imp", "ammontare"],
    &["categoria", "category", "cat"],
    &["anno", "year", "aa"],
    &["ente", "organization", "organizzazione", "org"],
    &["indirizzo", "address", "ind", "addr"],
    &["telefono", "phone", "tel"],
    &["email", "mail", "posta"],
    &["note", "nota", "notes", "remark", "annotazione"],
    &["flag", "indicatore", "flg", "fl"],
    &["oggetto", "subject", "ogg"],
    &["mittente", "sender", "from"],
    &["destinatario", "recipient", "dest"],
];

/// Whether two words name the same field by [`FIELD_SYNONYMS`].
pub fn field_synonyms(a: &str, b: &str) -> bool {
    FIELD_SYNONYMS.iter().any(|g| g.contains(&a) && g.contains(&b))
}

/// Whether a command word names a part of a field's name only approximately: a synonym (`tipo` ~ `tipologia`), the start of
/// it (`desc` → `descrizione`, `tipolog` → `tipologia`), or it misspelt by one letter (`tipolgia`). Weaker than [`names`]:
/// the caller takes it only when one field is named so.
pub fn names_roughly(word: &str, part: &str) -> bool {
    if word.chars().count() < 2 || part.chars().count() < 2 {
        return false;
    }
    meanings(word).iter().any(|m| {
        field_synonyms(m, part)
            || (m.chars().count() >= 4 && part.len() > m.len() && part.starts_with(m.as_str()))
            || (part.chars().count() >= 4 && m.len() > part.len() && m.starts_with(part))
            || (part.chars().count() >= 5 && m.chars().count() >= 5 && crate::fuzzy::distance(m, part) <= 1)
    })
}

/// The user's own words (`.arbor/bennu/glossary.txt`, the profile's): `prot = protocollo`, `sosp = sospesa, suspended`.
fn glossary() -> &'static std::sync::RwLock<std::collections::HashMap<String, Vec<String>>> {
    static G: std::sync::OnceLock<std::sync::RwLock<std::collections::HashMap<String, Vec<String>>>> = std::sync::OnceLock::new();
    G.get_or_init(Default::default)
}

/// Reads the user's glossaries, one `word = meaning, meaning` per line (`#` starts a comment). Replaces the ones before.
pub fn use_glossary(sources: &[String]) {
    let mut map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for line in sources.iter().flat_map(|s| s.lines()).map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let Some((word, means)) = line.split_once('=') else { continue };
        let word = word.trim().to_lowercase();
        let means: Vec<String> = means.split(',').map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty()).collect();
        if !word.is_empty() && !means.is_empty() {
            map.entry(word).or_default().extend(means);
        }
    }
    *glossary().write().unwrap_or_else(|p| p.into_inner()) = map;
}

/// What the user's glossary says a word means.
pub fn glossary_of(w: &str) -> Vec<String> {
    glossary().read().unwrap_or_else(|p| p.into_inner()).get(w).cloned().unwrap_or_default()
}

/// Bennu's own dictionary: every word it knows and what it means, for the page that shows it.
pub fn meanings_table() -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = WORDS.iter().map(|(w, en)| (w.to_string(), en.iter().map(|s| s.to_string()).collect())).collect();
    out.extend(ABBREVIATIONS.iter().map(|(a, full)| (a.to_string(), vec![full.to_string()])));
    out.extend(VERBS.iter().map(|(v, a)| (v.to_string(), vec![format!("{a:?}").to_lowercase()])));
    out
}

pub fn translations(w: &str) -> &'static [&'static str] {
    let find = |x: &str| WORDS.iter().find(|(it, _)| *it == x).map(|(_, en)| *en);
    if let Some(en) = find(w) {
        return en;
    }
    // an inflected form through the one listed: `scadute`, `scaduta`, `scaduti` → `scaduto`; `comunicazioni` → `comunicazione`;
    // `offerte` → `offerta`; `pratiche` → `pratica` — not a verb, nor a word that asks for a construct (`ordina` is no `ordine`)
    if is_verb(w) || crate::catalog::Catalog::bennu().knows(w) || matches!(w, "ordina" | "ordinare" | "ordinati" | "ordinate" | "ordinata" | "ordinato" | "riordina") {
        return &[];
    }
    for cand in inflections(w) {
        if let Some(en) = find(&cand) {
            return en;
        }
    }
    &[]
}

/// The other forms an Italian noun or adjective may be listed under.
fn inflections(w: &str) -> Vec<String> {
    let Some(last) = w.chars().last().filter(|c| matches!(c, 'a' | 'e' | 'i' | 'o')) else { return Vec::new() };
    let stem = &w[..w.len() - 1];
    let mut out: Vec<String> = Vec::new();
    for end in ["o", "a", "e", "i"] {
        if !end.starts_with(last) {
            out.push(format!("{stem}{end}"));
        }
    }
    // `pratiche`, `dialoghi`: the h of the plural is spelling
    if let Some(s) = stem.strip_suffix('h').filter(|s| s.ends_with(['c', 'g'])) {
        out.extend(["a", "o"].iter().map(|e| format!("{s}{e}")));
    }
    // `messaggi`: the -io singular lost its i
    if last == 'i' {
        out.push(format!("{stem}io"));
    }
    out
}

/// The Italian words the dictionary translates to `en` (`draft` → `bozza`, `bozze`): what a hint offers for an English
/// constant.
pub fn italian_for(en: &str) -> Vec<&'static str> {
    WORDS.iter().filter(|(_, tr)| tr.contains(&en)).map(|(it, _)| *it).collect()
}

/// The word itself and what it translates to: what an identifier may spell it as.
pub fn meanings(w: &str) -> Vec<String> {
    let mut out = vec![w.to_string()];
    out.extend(translations(w).iter().map(|s| s.to_string()));
    // the user's words, and what the dictionary makes of them (`sosp` → `sospesa` → `suspended`)
    for g in glossary_of(w) {
        out.extend(translations(&g).iter().map(|s| s.to_string()));
        out.push(g);
    }
    out
}

/// English singular (`messages` → `message`, `statuses` → `status`, `companies` → `company`).
pub(crate) fn singular(w: &str) -> String {
    if let Some(s) = w.strip_suffix("ies").filter(|s| s.len() > 2) {
        return format!("{s}y");
    }
    if let Some(s) = w.strip_suffix("ses").filter(|s| s.ends_with("tu") || s.ends_with("ss")) {
        return format!("{s}s");
    }
    if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") {
        return w[..w.len() - 1].to_string();
    }
    w.to_string()
}

/// The Italian stem: `comunicazioni`, `comunicazione` → `comunicazion`; `messaggi`, `messaggio` → `messagg`. Short words keep their
/// vowel, or `ora` and `ore` would meet everything.
pub(crate) fn stem_it(w: &str) -> &str {
    if w.chars().count() <= 4 || !w.ends_with(['a', 'e', 'i', 'o']) {
        return w;
    }
    // `pratiche` / `pratica`, `dialoghi` / `dialogo`: the plural's h is spelling, not stem
    for hard in ["che", "chi", "ghe", "ghi"] {
        if w.ends_with(hard) {
            return &w[..w.len() - 2];
        }
    }
    let s = &w[..w.len() - 1];
    // `messaggio` / `messaggi`: the -io singular loses its i in the plural
    if w.ends_with('o') && s.ends_with('i') && s.chars().count() > 4 {
        &s[..s.len() - 1]
    } else {
        s
    }
}

fn ends_in_vowel(w: &str) -> bool {
    w.ends_with(['a', 'e', 'i', 'o'])
}

/// Whether two words (already lower case) are the same word: equal, the same singular, or the same Italian stem.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    // the Italian stem only between two Italian-looking words: `retail` and `retaile` are not one word
    a == b || singular(&a) == singular(&b) || (a.chars().count() > 4 && b.chars().count() > 4 && ends_in_vowel(&a) && ends_in_vowel(&b) && stem_it(&a) == stem_it(&b))
}

/// Whether a command word names an identifier's word, directly or through its translations.
pub fn names(word: &str, ident: &str) -> bool {
    meanings(word).iter().any(|m| same(m, ident))
}

/// `messageService` → `message`, `service`; `IN_BOZZA` → `in`, `bozza`; `HTTPServer` → `http`, `server`.
pub fn subwords(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '_' || !ch.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur).to_lowercase());
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1);
        let boundary = ch.is_uppercase()
            && (prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) || (prev.is_some_and(|p| p.is_uppercase()) && next.is_some_and(|n| n.is_lowercase())));
        if boundary && !cur.is_empty() {
            out.push(std::mem::take(&mut cur).to_lowercase());
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        out.push(cur.to_lowercase());
    }
    out
}

pub fn capital(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// `IN_BOZZA` → `InBozza`, `draft` → `Draft`.
pub fn camel_of_constant(k: &str) -> String {
    subwords(k).iter().map(|w| capital(w)).collect()
}

pub fn lower_camel(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

thread_local! {
    /// The command's words as typed, by their lower-case form: a word that becomes a text keeps its case (`A100`).
    static CASED: std::cell::RefCell<std::collections::HashMap<String, String>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Remembers how the words of `text` were typed, for [`cased`].
pub fn remember_case(text: &str) {
    let map = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && w.chars().any(char::is_uppercase))
        .map(|w| (w.to_lowercase(), w.to_string()))
        .collect();
    CASED.with(|c| *c.borrow_mut() = map);
}

/// A word as the command typed it.
pub fn cased(w: &str) -> String {
    CASED.with(|c| c.borrow().get(w).cloned()).unwrap_or_else(|| w.to_string())
}

/// The command's words: lower case, split at anything that is not a letter or a digit (accents kept) and where a camelCase
/// name starts a word.
pub fn tokens(text: &str) -> Vec<String> {
    // a name typed as code (`isTenderExpired`) is its words
    let mut split = String::with_capacity(text.len() + 8);
    let mut prev: Option<char> = None;
    for c in text.chars() {
        if c.is_uppercase() && prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) {
            split.push(' ');
        }
        split.push(c);
        prev = Some(c);
    }
    split.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            // a shorthand of the user's own that stands for one word is that word
            match glossary_of(w).as_slice() {
                [one] if !one.contains(' ') => one.clone(),
                _ => expand(w).to_string(),
            }
        })
        .collect()
}

/// Shorthands written as one writes a quick note: `x` is `per`, `nn` is `non`, `msg` is `messaggio`.
const ABBREVIATIONS: &[(&str, &str)] = &[
    ("x", "per"), ("cn", "con"), ("nn", "non"), ("k", "che"), ("ke", "che"), ("ch", "che"), ("tt", "tutti"), ("qnd", "quando"),
    ("cmq", "comunque"), ("sl", "solo"), ("qlc", "qualche"), ("dx", "destra"), ("sx", "sinistra"), ("msg", "messaggio"), ("msgs", "messaggi"),
    ("mtd", "metodo"), ("fn", "funzione"), ("ord", "ordina"), ("decr", "decrescente"), ("cresc", "crescente"), ("w", "with"), ("wo", "without"),
];

/// A word as written, or what its shorthand stands for.
pub fn expand(w: &str) -> &str {
    ABBREVIATIONS.iter().find(|(a, _)| *a == w).map_or(w, |(_, full)| full)
}

/// Words that open a command asking for everything of a kind: `tutte le comunicazioni`, `all orders`.
pub const ALL_WORDS: &[&str] = &["tutti", "tutte", "tutto", "tutta", "all", "every"];

/// Verbs that ask for a list rather than a search: with one of them a collection is wanted, whatever number the noun is in.
pub const LIST_VERBS: &[&str] = &["lista", "elenca", "elencami", "list", "lists", "tutti", "tutte", "all"];

/// A command with no verb that starts by asking for everything (`tutte le comunicazioni in bozza`) is a list: the `tutte`
/// becomes `lista`. With a verb said (`elimina tutti i messaggi`) the words stay as they are.
pub fn all_means_list(mut tokens: Vec<String>) -> Vec<String> {
    if tokens.first().is_some_and(|w| ALL_WORDS.contains(&w.as_str())) && !tokens.iter().any(|w| is_verb(w)) && tokens.len() > 1 {
        tokens[0] = "lista".to_string();
    }
    tokens
}

/// Whether the command asks for a list (`lista`, `elenca`, `tutti i …`): a collection over one value.
pub fn asks_for_many(tokens: &[String]) -> bool {
    tokens.iter().any(|w| LIST_VERBS.contains(&w.as_str()))
}

pub fn is_verb(w: &str) -> bool {
    VERBS.iter().any(|(v, _)| *v == w)
}

pub fn verb(w: &str) -> Option<Action> {
    VERBS.iter().find(|(v, _)| *v == w).map(|(_, a)| *a)
}

pub fn is_filler(w: &str) -> bool {
    FILLERS.contains(&w)
}

/// A singular noun in the plural, Italian or English: `messaggio` → `messaggi`, `pratica` → `pratiche`, `comunicazione` →
/// `comunicazioni`, `order` → `orders`, `company` → `companies`.
pub fn plural_of(w: &str) -> String {
    let italian = w.ends_with(['a', 'e', 'o']);
    if !italian {
        if let Some(s) = w.strip_suffix('y').filter(|s| !s.ends_with(['a', 'e', 'o', 'u'])) {
            return format!("{s}ies");
        }
        return if w.ends_with('s') { w.to_string() } else { format!("{w}s") };
    }
    for (from, to) in [("io", "i"), ("ca", "che"), ("ga", "ghe"), ("co", "chi"), ("go", "ghi"), ("a", "e"), ("e", "i"), ("o", "i")] {
        if let Some(s) = w.strip_suffix(from) {
            return format!("{s}{to}");
        }
    }
    w.to_string()
}

/// Whether a noun said in a command is plural (`Some(true)`), singular, or cannot tell — the user's rules first, then the
/// endings: Italian `-i` plural, `-o`/`-a` singular, `-e` singular after `-ione`/`-ore`/`-ale`/`-ente`/`-ice`/`-ine`…, plural
/// otherwise (`pratiche`, `richieste`); English `-s` plural.
pub fn number(w: &str) -> Option<bool> {
    if let Some(p) = crate::rules::number_of(w) {
        return Some(p);
    }
    if w.chars().count() < 3 || !w.chars().all(char::is_alphabetic) {
        return None;
    }
    if w.ends_with('i') {
        return Some(true);
    }
    if w.ends_with(['o', 'a']) {
        return Some(false);
    }
    if w.ends_with('e') {
        let singular = ["ione", "one", "ore", "ale", "ente", "ante", "ice", "ese", "ile", "ine", "ome", "ere"].iter().any(|e| w.ends_with(e));
        return Some(!singular);
    }
    if w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
        return Some(true);
    }
    Some(false)
}

/// Every word the dictionary knows as written.
pub fn dictionary() -> impl Iterator<Item = &'static str> {
    VERBS
        .iter()
        .map(|(w, _)| *w)
        .chain(WORDS.iter().flat_map(|(a, b)| std::iter::once(*a).chain(b.iter().copied())))
        .chain(PAGED.iter().chain(FILLERS).chain(NEGATIONS).chain(DISJUNCTIONS).chain(METHOD_WORDS).chain(THEN_WORDS).copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subwords_split_camel_snake_and_acronyms() {
        assert_eq!(subwords("messageService"), ["message", "service"]);
        assert_eq!(subwords("IN_BOZZA"), ["in", "bozza"]);
        assert_eq!(subwords("HTTPServer"), ["http", "server"]);
        assert_eq!(subwords("ComunicazioneService"), ["comunicazione", "service"]);
        assert_eq!(subwords("a11"), ["a11"]);
    }

    #[test]
    fn plurals_and_numbers() {
        for (one, many) in [("messaggio", "messaggi"), ("pratica", "pratiche"), ("comunicazione", "comunicazioni"), ("ordine", "ordini"), ("order", "orders"), ("company", "companies")] {
            assert_eq!(plural_of(one), many);
            assert_eq!(number(one), Some(false), "{one}");
            assert_eq!(number(many), Some(true), "{many}");
        }
    }

    #[test]
    fn same_word_through_plural_and_italian_stem() {
        assert!(same("messages", "message"));
        assert!(same("statuses", "status"));
        assert!(same("companies", "company"));
        assert!(same("comunicazioni", "comunicazione"));
        assert!(same("messaggi", "messaggio"));
        assert!(same("pratiche", "pratica"));
        assert!(same("dialoghi", "dialogo"));
        assert!(!same("ora", "ore"), "short words keep their vowel");
        assert!(!same("status", "state"));
        assert!(!same("retail", "retaile"), "an English word is not stemmed");
    }

    #[test]
    fn a_word_names_an_identifier_through_its_translation() {
        assert!(names("bozza", "draft"));
        assert!(names("clienti", "customer"));
        assert!(names("clienti", "client"));
        assert!(names("comunicazioni", "comunicazione"));
        assert!(!names("bozza", "sent"));
    }

    #[test]
    fn the_users_glossary_adds_words_and_shorthands() {
        use_glossary(&["# ufficio\nprot = protocollo\nsosp = sospesa, suspended\n".to_string()]);
        assert_eq!(tokens("lista prot"), ["lista", "protocollo"]);
        assert!(meanings("sosp").contains(&"suspended".to_string()));
        use_glossary(&[]);
        assert_eq!(tokens("lista prot"), ["lista", "prot"]);
    }

    #[test]
    fn tokens_keep_accents_and_drop_punctuation() {
        assert_eq!(tokens("Lista messaggi, priorità ALTA!"), ["lista", "messaggi", "priorità", "alta"]);
    }

    #[test]
    fn shorthands_are_expanded() {
        assert_eq!(tokens("lista msg x stato nn bozza"), ["lista", "messaggio", "per", "stato", "non", "bozza"]);
    }

    #[test]
    fn constants_become_camel_words() {
        assert_eq!(camel_of_constant("IN_BOZZA"), "InBozza");
        assert_eq!(camel_of_constant("DRAFT"), "Draft");
    }
}
