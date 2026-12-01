//! Plural and singular — the one place they are decided, for every crate that names, matches or reads
//! words: `messaggio` ↔ `messaggi`, `uomo` ↔ `uomini`, `child` ↔ `children`, `entry` ↔ `entries`.
//!
//! The dictionaries answer first, irregular forms included. The endings answer for the words they do not
//! have — a project's own names, mostly — with the rules the crates used to keep each a copy of: Italian
//! (`-io` → `-i`, `-ca` → `-che`, `-a` → `-e`, `-e`/`-o` → `-i`) and English (`-y` → `-ies`, `-s`/`-x`/`-ch`/`-sh`
//! → `-es`, else `-s`).
//!
//! What is deliberately **not** here: Lombok's `@Singular` rule. It is not a language's: it is what Lombok
//! does, and an analysis that knew better than Lombok would predict methods Lombok never writes.

use crate::lexicon::lexicon;

/// The plural of a noun: the dictionaries', else the endings'.
pub fn plural(word: &str) -> String {
    if word.chars().all(char::is_lowercase) {
        if let Some(p) = lexicon().plural(word) {
            return p;
        }
    }
    plural_by_endings(word)
}

/// The singular of a plural noun; `None` for a word that is no plural (`status`, `messaggio`), or one whose
/// number cannot be told (an Italian word no dictionary has: `-i` may be anything).
pub fn singular(word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    match lexicon().noun_number(&lower) {
        Some(true) => return lexicon().singular(&lower),
        Some(false) => return None,
        None if lexicon().singular(&lower).is_some() => return None, // a noun that does not change
        None => {}
    }
    english_singular(word)
}

/// Whether a noun is plural (`Some(true)`), singular, or cannot be told: the dictionaries, else the endings —
/// Italian `-i` plural, `-o`/`-a` singular, `-e` singular after `-ione`/`-ore`/`-ale`/`-ente`… and plural otherwise
/// (`pratiche`, `richieste`); English `-s` plural.
pub fn is_plural(word: &str) -> Option<bool> {
    if let Some(p) = lexicon().noun_number(word) {
        return Some(p);
    }
    // a noun the dictionaries have that does not change (`attività`, `analisi`): no number to tell
    if lexicon().singular(word).is_some() {
        return None;
    }
    let w = word;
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

/// The plural of a name, on its last word: `orderLine` → `orderLines`, `messaggio` → `messaggi`,
/// `pendingChild` → `pendingChildren`.
pub fn plural_name(name: &str) -> String {
    let (head, last) = split_last(name);
    if last.is_empty() {
        return name.to_string();
    }
    format!("{head}{}", recase(&plural(&last.to_lowercase()), last))
}

/// The singular of a name, on its last word: `pendingOrders` → `pendingOrder`, `messaggi` → `messaggio`; `None`
/// when the last word is no plural.
pub fn singular_name(name: &str) -> Option<String> {
    let (head, last) = split_last(name);
    // two letters are too few to be sure of; `ids` → `id` is not
    if last.chars().count() < 3 || !last.chars().all(char::is_alphabetic) {
        return None;
    }
    singular(&last.to_lowercase()).map(|s| format!("{head}{}", recase(&s, last)))
}

// ── the endings ──────────────────────────────────────────────────────────────────────────────────

fn plural_by_endings(w: &str) -> String {
    let italian = w.ends_with(['a', 'e', 'o']);
    if italian {
        for (from, to) in [("io", "i"), ("ca", "che"), ("ga", "ghe"), ("co", "chi"), ("go", "ghi"), ("a", "e"), ("e", "i"), ("o", "i")] {
            if let Some(s) = w.strip_suffix(from) {
                return format!("{s}{to}");
            }
        }
    }
    if let Some(stem) = w.strip_suffix('y') {
        if !stem.is_empty() && !stem.ends_with(['a', 'e', 'i', 'o', 'u']) {
            return format!("{stem}ies");
        }
    }
    if w.ends_with("ss") || w.ends_with('x') || w.ends_with("ch") || w.ends_with("sh") {
        return format!("{w}es");
    }
    if w.ends_with('s') {
        return w.to_string();
    }
    format!("{w}s")
}

/// `orders` → `order`, `entries` → `entry`, `addresses` → `address`, `statuses` → `status`; `None` for a word that
/// does not read as an English plural.
fn english_singular(w: &str) -> Option<String> {
    if let Some(stem) = w.strip_suffix("ies").filter(|s| s.chars().count() > 1) {
        return Some(format!("{stem}y"));
    }
    if ["sses", "xes", "ches", "shes", "uses"].iter().any(|suffix| w.ends_with(suffix)) {
        return Some(w[..w.len() - 2].to_string());
    }
    let stem = w.strip_suffix('s')?;
    (stem.chars().count() > 2 && !stem.ends_with(['s', 'u', 'i'])).then(|| stem.to_string())
}

/// A name split before its last word: `pendingOrders` → (`pending`, `Orders`), `orders` → (``, `orders`),
/// `ORDER_LINES` → (`ORDER_`, `LINES`).
fn split_last(name: &str) -> (&str, &str) {
    let after_separator = name.rfind(['_', '-']).map_or(0, |i| i + 1);
    let camel = name[after_separator..].char_indices().filter(|(i, c)| *i > 0 && c.is_uppercase()).map(|(i, _)| after_separator + i).last();
    // an acronym or a name in capitals keeps its last word whole
    let at = match camel {
        Some(i) if !name[after_separator..].chars().all(|c| c.is_uppercase() || !c.is_alphabetic()) => i,
        _ => after_separator,
    };
    name.split_at(at)
}

/// `form` written with the case of `like`: `children` like `Child` → `Children`, like `CHILD` → `CHILDREN`.
fn recase(form: &str, like: &str) -> String {
    if like.chars().count() > 1 && like.chars().all(|c| c.is_uppercase() || !c.is_alphabetic()) {
        return form.to_uppercase();
    }
    let mut chars = form.chars();
    match (chars.next(), like.chars().next()) {
        (Some(f), Some(l)) if l.is_uppercase() => f.to_uppercase().chain(chars).collect(),
        _ => form.to_string(),
    }
}
