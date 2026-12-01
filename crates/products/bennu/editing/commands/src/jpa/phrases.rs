//! The phrases a query command says its conditions with, beyond a field and a value: a relation on a collection
//! (`che hanno ordini`, `con più di 3 ordini`), a span of time, how recent, a number in words — and the entity's date
//! field they apply to.

use super::op::Op;
use crate::decl::simple_type;
use crate::outcome::{Outcome, Silent};
use crate::words::{self, names};

pub(super) fn is_collection(ty: &str) -> bool {
    let base = ty.split('<').next().unwrap_or(ty).trim();
    matches!(simple_type(base).as_str(), "List" | "Set" | "Collection" | "SortedSet" | "Iterable" | "ArrayList" | "HashSet" | "LinkedHashSet")
}

/// `più di`, `meno di`, `more than`, `over` at `j`: the size operator and the tokens it took.
fn more_or_less(tokens: &[String], j: usize) -> Option<(Op, usize)> {
    let w = |k: usize| tokens.get(k).map(String::as_str).unwrap_or("");
    let op = match w(j) {
        "più" | "piu" | "more" | "oltre" | "over" => Op::SizeGreater,
        "meno" | "less" | "fewer" => Op::SizeLess,
        _ => return None,
    };
    Some((op, if matches!(w(j + 1), "di" | "than") { 2 } else { 1 }))
}

/// A relation said in words, on a collection field of the entity: `che hanno ordini` / `con allegati` (rows
/// in it), `senza allegati` / `che non hanno ordini` (none), `con più di 3 ordini` (how many), and a verb
/// naming the collection — `che hanno ordinato` (`ordinato` → `ordini`), `che hanno ordinato più di 5
/// volte`. The field, the operator, and how many tokens it took.
pub(super) fn relation_at<'f>(tokens: &[String], i: usize, fields: &'f [(String, String)]) -> Option<(&'f (String, String), Op, usize)> {
    let w = |k: usize| tokens.get(k).map(String::as_str).unwrap_or("");
    let mut absent = matches!(w(i), "senza" | "without");
    if !absent && !matches!(w(i), "che" | "who" | "that" | "which" | "con" | "with" | "having") {
        return None;
    }
    let collections: Vec<&'f (String, String)> = fields.iter().filter(|(t, _)| is_collection(t)).collect();
    if collections.is_empty() {
        return None;
    }
    let mut j = i + 1;
    loop {
        match w(j) {
            "non" | "not" | "never" | "mai" => absent = true,
            "hanno" | "ha" | "abbiano" | "abbia" | "avevano" | "aveva" | "have" | "has" | "had" | "did" | "do" | "does" => {}
            _ => break,
        }
        j += 1;
    }
    let collection_named = |word: &str| collections.iter().copied().find(|(_, n)| names(word, n));
    // `più di 3 ordini`
    if let Some((op, used)) = more_or_less(tokens, j) {
        count_of(w(j + used))?;
        let f = collection_named(w(j + used + 1))?;
        return Some((f, op, j + used + 2 - i));
    }
    let present = if absent { Op::Empty } else { Op::NotEmpty };
    if let Some(f) = collection_named(w(j)) {
        return Some((f, present, j + 1 - i));
    }
    // a verb naming the collection: `ordinato` → `ordini`, `ordered` → `orders`
    let f = collections.iter().copied().find(|(_, n)| words::subwords(n).iter().any(|s| arbor_phrase::prelude::names_by_verb(w(j), s)))?;
    let mut k = j + 1;
    let mut op = present;
    if let Some((o, used)) = more_or_less(tokens, k).filter(|(_, used)| count_of(w(k + used)).is_some() && matches!(w(k + used + 1), "volte" | "volta" | "times" | "time")) {
        op = o;
        k += used + 2;
    } else if (w(k) == "almeno" && w(k + 1) == "una" && w(k + 2) == "volta") || (w(k) == "at" && w(k + 1) == "least" && w(k + 2) == "once") {
        k += 3;
    } else if w(k) == "once" {
        k += 1;
    }
    Some((f, op, k - i))
}

/// A number written in digits or in words: `10`, `dieci`, `ten`.
pub(super) fn count_of(word: &str) -> Option<u32> {
    word.parse::<u32>()
        .ok()
        .or_else(|| arbor_phrase::prelude::italian_number(word).and_then(|n| u32::try_from(n).ok()))
        .or_else(|| arbor_phrase::prelude::english_number(&[word]).and_then(|(n, _)| u32::try_from(n).ok()))
        .filter(|n| *n > 0)
}

/// A span of time at `tokens[i]`, read by `arbor-phrase`, as the operator a derived query writes it
/// with — its bounds are parameters, because a derived query cannot hold `now()` — and how many
/// tokens it took.
pub(super) fn time_at(tokens: &[String], i: usize) -> Option<(Op, usize)> {
    use arbor_phrase::prelude::{read_time_span, tokenize, TimeSpan};
    let read = tokenize(&tokens[i..].join(" "), false);
    let (span, used) = read_time_span(&read, 0)?;
    let op = match span {
        TimeSpan::Last { .. } | TimeSpan::Since { .. } => Op::After,
        TimeSpan::Until { .. } => Op::Before,
        _ => Op::Between,
    };
    Some((op, used.min(tokens.len() - i)))
}

/// `dal più recente` / `più recenti` / `gli ultimi 20` (with no unit after them) / `newest first`:
/// whether newest first, how many tokens, and how many rows when a number was said.
pub(super) fn recency_at(tokens: &[String], i: usize) -> Option<(bool, usize, Option<u32>)> {
    let w = |k: usize| tokens.get(k).map(String::as_str).unwrap_or("");
    let newest = |s: &str| matches!(s, "recente" | "recenti" | "nuovo" | "nuovi" | "nuova" | "nuove" | "ultimo" | "newest" | "latest" | "recent");
    let oldest = |s: &str| matches!(s, "vecchio" | "vecchi" | "vecchia" | "vecchie" | "antico" | "oldest" | "earliest");
    let more = |s: &str| matches!(s, "più" | "piu" | "most");
    if matches!(w(i), "dal" | "dalla" | "dai" | "dalle") && more(w(i + 1)) {
        if newest(w(i + 2)) {
            return Some((true, 3, None));
        }
        if oldest(w(i + 2)) {
            return Some((false, 3, None));
        }
    }
    if more(w(i)) && newest(w(i + 1)) {
        return Some((true, 2, None));
    }
    if more(w(i)) && oldest(w(i + 1)) {
        return Some((false, 2, None));
    }
    if matches!(w(i), "newest" | "latest") || (matches!(w(i), "oldest") && w(i + 1) == "first") {
        let desc = w(i) != "oldest";
        return Some((desc, 1 + usize::from(w(i + 1) == "first"), None));
    }
    if matches!(w(i), "ultimi" | "ultime" | "last") {
        let n = count_of(w(i + 1))?;
        return Some((true, 2, Some(n)));
    }
    None
}

pub(super) fn is_date_type(ty: &str) -> bool {
    matches!(
        simple_type(ty).as_str(),
        "LocalDate" | "LocalDateTime" | "Date" | "Instant" | "ZonedDateTime" | "OffsetDateTime" | "Timestamp" | "Calendar"
    )
}

/// The entity's date field: the only one, or the one called like a date or a creation.
pub(super) fn date_field(fields: &[(String, String)]) -> Option<&(String, String)> {
    let dates: Vec<&(String, String)> = fields.iter().filter(|(t, _)| is_date_type(t)).collect();
    match dates.as_slice() {
        [one] => Some(*one),
        [] => None,
        many => {
            let named: Vec<&&(String, String)> = many
                .iter()
                .filter(|(_, n)| words::subwords(n).iter().any(|s| matches!(s.as_str(), "data" | "date" | "created" | "creazione" | "creation" | "inserted")))
                .collect();
            match named.as_slice() {
                [one] => Some(**one),
                _ => None,
            }
        }
    }
}

pub(super) fn ask_date(fields: &[(String, String)]) -> Outcome {
    let dates: Vec<String> = fields.iter().filter(|(t, _)| is_date_type(t)).map(|(_, n)| n.clone()).collect();
    if dates.is_empty() {
        return Outcome::Silent(Silent::plain("l’entità non ha un campo data a cui applicare il periodo"));
    }
    Outcome::Silent(Silent::with_chips("su quale data?", "Campi data:", dates, ""))
}
