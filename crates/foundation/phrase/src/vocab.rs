//! The words a request is built from, by what they do — and the vocabulary of data, in both
//! languages, for binding a phrase to a name.
//!
//! Lemmas, folded (no accents): the reader compares against the lemmas of what was typed.

/// What a request asks to be done.
pub const FIND: &[&str] = &[
    "trovare", "mostrare", "elencare", "cercare", "dare", "vedere", "estrarre", "selezionare", "prendere",
    "recuperare", "visualizzare", "leggere", "lista", "elenco", "quale", "find", "show", "list", "get", "give",
    "select", "fetch", "display", "retrieve", "which", "what", "search", "look",
];
pub const COUNT: &[&str] = &["contare", "conteggio", "numero", "quanto", "count", "how many", "number"];
pub const SUM: &[&str] = &["somma", "sommare", "totale", "sum", "total"];
pub const AVG: &[&str] = &["media", "medio", "average", "avg", "mean"];
pub const MAX: &[&str] = &["massimo", "max", "maximum"];
pub const MIN: &[&str] = &["minimo", "min", "minimum"];
pub const EXISTS: &[&str] = &["esistere", "exist", "esiste", "esistono"];

/// Words that only make a request polite, never change it.
pub const POLITE: &[&str] = &[
    "per", "favore", "piacere", "cortesia", "please", "mi", "me", "potere", "volere", "can", "could", "would",
    "you", "i", "want", "like", "puoi", "potresti", "vorrei", "voglio", "fammi", "fare", "dimmi", "dire", "dammi",
    "tutto", "all", "the", "il", "un", "a", "ci", "essere", "be", "avere", "have", "there",
];

/// "the newest first" / "dal più recente": a time ordering with a direction.
pub const NEWEST: &[&str] = &["recente", "nuovo", "ultimo", "newest", "latest", "recent", "new"];
pub const OLDEST: &[&str] = &["vecchio", "antico", "primo", "oldest", "earliest", "old", "first"];
pub const DESC: &[&str] = &["decrescente", "discendente", "desc", "descending", "giu"];
pub const ASC: &[&str] = &["crescente", "ascendente", "asc", "ascending", "su"];
pub const HIGH: &[&str] = &["alto", "grande", "caro", "costoso", "high", "highest", "big", "biggest", "largest", "expensive"];
pub const LOW: &[&str] = &["basso", "piccolo", "economico", "low", "lowest", "small", "smallest", "cheap", "cheapest"];
pub const ALPHABETICAL: &[&str] = &["alfabetico", "alphabetical", "alphabetically"];

/// Time units, with their length in days for spans that need one.
pub const UNITS: &[(&str, TimeUnit)] = &[
    ("giorno", TimeUnit::Day), ("giorni", TimeUnit::Day), ("gg", TimeUnit::Day), ("day", TimeUnit::Day), ("days", TimeUnit::Day),
    ("settimana", TimeUnit::Week), ("settimane", TimeUnit::Week), ("week", TimeUnit::Week), ("weeks", TimeUnit::Week),
    ("mese", TimeUnit::Month), ("mesi", TimeUnit::Month), ("month", TimeUnit::Month), ("months", TimeUnit::Month),
    ("anno", TimeUnit::Year), ("anni", TimeUnit::Year), ("year", TimeUnit::Year), ("years", TimeUnit::Year),
    ("ora", TimeUnit::Hour), ("ore", TimeUnit::Hour), ("hour", TimeUnit::Hour), ("hours", TimeUnit::Hour),
    ("minuto", TimeUnit::Minute), ("minuti", TimeUnit::Minute), ("minute", TimeUnit::Minute), ("minutes", TimeUnit::Minute),
];

pub use crate::time::TimeUnit;

/// Month names, Italian and English, 1-based.
pub const MONTHS: &[(&str, u32)] = &[
    ("gennaio", 1), ("febbraio", 2), ("marzo", 3), ("aprile", 4), ("maggio", 5), ("giugno", 6), ("luglio", 7),
    ("agosto", 8), ("settembre", 9), ("ottobre", 10), ("novembre", 11), ("dicembre", 12),
    ("january", 1), ("february", 2), ("march", 3), ("april", 4), ("may", 5), ("june", 6), ("july", 7),
    ("august", 8), ("september", 9), ("october", 10), ("november", 11), ("december", 12),
];

/// The vocabulary of data: one row per concept, its Italian and English words and the usual
/// abbreviations of a column name. A binder matches a phrase to a name through any of them.
pub const CONCEPTS: &[&[&str]] = &[
    &["cliente", "customer", "client", "cli", "cust"],
    &["ordine", "order", "ord"],
    &["prodotto", "product", "articolo", "item", "prod", "art"],
    &["fattura", "invoice", "bill", "fatt", "inv"],
    &["utente", "user", "usr", "account"],
    &["data", "date", "dt", "giorno", "day"],
    &["importo", "amount", "totale", "total", "imp", "amt", "valore", "value"],
    &["prezzo", "price", "costo", "cost"],
    &["quantita", "quantity", "qty", "qta", "pezzi", "pieces"],
    &["nome", "name", "nominativo", "denominazione", "ragione_sociale", "descr"],
    &["cognome", "surname", "last_name", "lastname"],
    &["citta", "city", "town", "comune", "localita", "location"],
    &["indirizzo", "address", "via", "street", "addr"],
    &["provincia", "province", "prov", "county"],
    &["regione", "region", "state"],
    &["nazione", "paese", "country", "stato_estero", "nation"],
    &["cap", "zip", "postal_code", "zipcode", "postcode"],
    &["stato", "status", "state", "stat"],
    &["tipo", "type", "tipologia", "kind", "category_type"],
    &["categoria", "category", "cat"],
    &["codice", "code", "cod"],
    &["descrizione", "description", "desc", "descr"],
    &["telefono", "phone", "tel", "telephone", "cellulare", "mobile"],
    &["email", "mail", "e_mail", "posta"],
    &["fornitore", "supplier", "vendor", "forn"],
    &["dipendente", "employee", "emp", "dip", "impiegato"],
    &["reparto", "department", "dept", "ufficio", "office"],
    &["pagamento", "payment", "pag", "pay"],
    &["spedizione", "shipment", "shipping", "sped", "consegna", "delivery"],
    &["creazione", "creato", "created", "creation", "inserimento", "inserted", "ins"],
    &["modifica", "modificato", "updated", "modified", "aggiornamento", "aggiornato", "upd", "last_modified"],
    &["attivo", "active", "enabled", "abilitato", "flag_attivo"],
    &["cancellato", "eliminato", "deleted", "removed"],
    &["scadenza", "expiry", "expiration", "due", "deadline"],
    &["inizio", "start", "begin", "dal", "from"],
    &["fine", "end", "al", "to"],
    &["anno", "year", "anno_competenza"],
    &["mese", "month"],
    &["autore", "author", "committer"],
    &["messaggio", "message", "msg", "testo", "text"],
    &["ramo", "branch"],
    &["file", "path", "percorso"],
    &["sconto", "discount"],
    &["iva", "vat", "tax", "imposta", "tassa"],
    &["numero", "number", "num", "nr", "no"],
    &["riga", "row", "line", "linea"],
    &["ruolo", "role"],
    &["gruppo", "group", "grp"],
    &["saldo", "balance"],
    &["conto", "account", "acct"],
    &["valuta", "currency", "divisa"],
    &["peso", "weight"],
    &["evaso", "fulfilled", "processed", "shipped", "spedito"],
    &["consegnato", "delivered"],
    &["annullato", "cancelled", "canceled"],
    &["pagato", "paid"],
    &["aperto", "open"],
    &["chiuso", "closed"],
    &["vendita", "sale", "sales", "venduto", "sold"],
    &["acquisto", "purchase", "bought", "comprato"],
    &["magazzino", "warehouse", "stock", "giacenza", "inventory"],
    &["note", "nota", "notes", "remark", "comment", "commento"],
    &["id", "identificativo", "identifier", "key", "chiave"],
];

/// Columns a bare place name is usually compared against: `clienti di Milano`.
pub const PLACE_FIELDS: &[&str] = &["citta", "city", "comune", "localita", "provincia", "regione", "nazione", "country", "town"];

/// Words a field that keeps an amount is named with — what money spent is added up on, in SQL and in Java alike.
pub const AMOUNT_FIELDS: &[&str] = &["importo", "totale", "amount", "total", "prezzo", "price", "valore", "value", "costo", "cost", "spesa"];

/// Words a row's own date is named with, when it has several dates.
pub const DATE_FIELDS: &[&str] = &["data", "date", "creazione", "created", "inserimento", "inserted"];

/// The words of the concept `word` belongs to (itself included), or just itself.
pub fn concept_of(word: &str) -> Vec<&'static str> {
    let w = crate::text::fold(&word.to_lowercase());
    CONCEPTS
        .iter()
        .find(|row| row.iter().any(|c| *c == w))
        .map(|row| row.to_vec())
        .unwrap_or_default()
}

/// Whether `word` is one of `list`, through its lemmas.
pub fn is_one_of(word: &str, list: &[&str]) -> bool {
    let w = crate::text::fold(&word.to_lowercase());
    if list.contains(&w.as_str()) {
        return true;
    }
    crate::lexicon::lexicon().lemmas(&w).iter().any(|l| list.contains(&l.as_str()))
}
