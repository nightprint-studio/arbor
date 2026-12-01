//! The values a word can be: a constant (by its name, the tail of its name, the code it carries), a date said in words, a
//! number for a numeric slot — and what a slot's name and type say about the values it takes.

use crate::decl::{Class, Decls};
use crate::words::{self, same};

/// A value word (or two adjacent words, `a 11`) read as a constant: how many words, and the `(owner, constant, value type,
/// named in full)` it can be. A constant named in full comes first; then, for one word, the constants whose name ends with it
/// (`bozza` for `STATO_BOZZA`) — the caller keeps those only when no constant named in full fits.
pub fn constants_for<'a>(decls: &'a Decls, words: &[String], at: usize) -> (usize, Vec<(&'a Class, String, String, bool)>) {
    for len in [2usize, 1] {
        if at + len > words.len() {
            continue;
        }
        let joined: String = words[at..at + len].concat();
        let first = &words[at];
        let full = |k: &str| {
            let plain = k.to_lowercase().replace('_', "");
            plain == joined || (len == 1 && (words::meanings(first).iter().any(|m| m.replace(' ', "") == plain) || plain.len() > 4 && same(&plain, first)))
        };
        // the candidates by key (the word, its meanings, its singular and stem), then the exact rule on each
        let ix = decls.constants();
        let mut keys: Vec<String> = vec![joined.clone()];
        if len == 1 {
            keys.extend(words::meanings(first).iter().map(|m| m.replace(' ', "")));
            keys.push(words::singular(first));
            keys.push(words::stem_it(first).to_string());
        }
        let mut ids: Vec<usize> = keys.iter().filter_map(|k| ix.by_key.get(k)).flatten().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let mut hits: Vec<(&Class, String, String, bool)> = ids
            .into_iter()
            .map(|i| &ix.entries[i])
            .filter(|(_, k, _)| full(k))
            .filter_map(|(o, k, t)| decls.class(o).map(|c| (c, k.clone(), t.clone(), true)))
            .collect();
        // the value an enum constant carries (`AMMINISTRATIVA("XXX")` for `xxx`): named in full as much as its name
        for i in ix.by_value.get(&crate::decl::value_key(&joined)).into_iter().flatten() {
            let (o, k, t) = &ix.entries[*i];
            if let Some(c) = decls.class(o).filter(|c| !hits.iter().any(|h| h.0.name == c.name && h.1 == *k)) {
                hits.push((c, k.clone(), t.clone(), true));
            }
        }
        if len == 1 || hits.is_empty() {
            hits.extend(tail_constants(decls, words, at, len));
        }
        if !hits.is_empty() {
            return (len, hits);
        }
    }
    (0, Vec::new())
}

/// The constants whose name ends with the word: `STATO_BOZZA`, `TIPO_FS11`.
fn tail_constants<'a>(decls: &'a Decls, words: &[String], at: usize, len: usize) -> Vec<(&'a Class, String, String, bool)> {
    let Some(first) = words.get(at).filter(|w| len == 1 && w.chars().count() > 2 && !words::is_filler(w)) else { return Vec::new() };
    let ix = decls.constants();
    let mut keys = words::meanings(first);
    keys.push(words::stem_it(first).to_string());
    let mut ids: Vec<usize> = keys.iter().filter_map(|m| ix.by_tail.get(m)).flatten().copied().collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().map(|i| &ix.entries[i]).filter_map(|(o, k, t)| decls.class(o).map(|c| (c, k.clone(), t.clone(), false))).collect()
}

/// How an owner is written to reach its constant: `Outer.Inner` for a nested type.
pub(crate) fn written_owner(c: &Class) -> String {
    match &c.outer {
        Some(o) => format!("{o}.{}", c.name),
        None => c.name.clone(),
    }
}

/// The date types a date said in words can be written for.
pub(super) fn is_date(ty: &str) -> bool {
    matches!(ty, "LocalDate" | "LocalDateTime" | "ZonedDateTime" | "OffsetDateTime")
}

/// The words of a field's name that say a range starts there.
pub(super) const RANGE_START: &[&str] = &["from", "after", "since", "start", "begin", "min", "dal", "da", "inizio", "dopo"];
/// The words that open a span back from today.
const LAST: &[&str] = &["ultimi", "ultime", "ultimo", "ultima", "last", "past"];

/// A date at `at`: `oggi`, `ieri`, `ultimi 7 giorni`, `ultima settimana` — how many words, the catalog's entry, the number.
pub(super) fn date_said(words: &[String], at: usize) -> Option<(usize, &'static crate::catalog::Entry, String)> {
    let catalog = crate::catalog::Catalog::bennu();
    let one = catalog.for_word("date", &words[at]).filter(|e| e.id == "date.today" || e.id == "date.yesterday");
    if let Some(e) = one {
        return Some((1, e, String::new()));
    }
    if !LAST.contains(&words[at].as_str()) {
        return None;
    }
    let (n, unit_at) = match words.get(at + 1).and_then(|w| w.parse::<u32>().ok()) {
        Some(n) => (n.to_string(), at + 2),
        None => ("1".to_string(), at + 1),
    };
    let unit = catalog.for_word("date", words.get(unit_at)?).filter(|e| e.id != "date.today" && e.id != "date.yesterday")?;
    Some((unit_at + 1 - at, unit, n))
}

pub(super) fn is_bool(ty: &str) -> bool {
    ty == "boolean" || ty == "Boolean"
}

/// A number said for a numeric slot, as Java writes it for the slot's type: `5L` for a `Long`, `5` for an `int`,
/// `BigDecimal.valueOf(5)`, `5.5` for a `double`. `None` for a word that is no number, or a slot that takes none.
pub(crate) fn number_literal(word: &str, ty: &str) -> Option<String> {
    let whole = word.parse::<i64>().ok();
    let decimal = word.replace(',', ".").parse::<f64>().ok().filter(|_| word.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ','));
    match ty {
        "long" | "Long" => whole.map(|n| format!("{n}L")),
        "int" | "Integer" | "short" | "Short" | "byte" | "Byte" => whole.map(|n| n.to_string()),
        "double" | "Double" | "float" | "Float" => decimal.map(|d| if d.fract() == 0.0 { format!("{d:.1}") } else { d.to_string() }),
        "BigDecimal" => whole.map(|n| format!("BigDecimal.valueOf({n})")).or_else(|| decimal.map(|_| format!("new BigDecimal(\"{}\")", word.replace(',', ".")))),
        _ => None,
    }
}

/// A setter that excludes rather than selects: `statusNot`, `notStatus`, `excludeStatus`, `statusNotIn`.
pub fn negating(setter: &str) -> bool {
    let s = setter.to_lowercase();
    s.starts_with("not") || s.starts_with("exclud") || s.ends_with("not") || s.ends_with("notin")
}

pub(super) fn collection_of(t: &str, el: &str) -> Option<&'static str> {
    ["List", "Set", "Collection", "Iterable"].into_iter().find(|c| t == format!("{c}<{el}>")).map(|c| if c == "Set" { "Set" } else { "List" })
}

