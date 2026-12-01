//! A question that asks what something is, in the many ways it is asked — and the words it asks about:
//!
//! `cos'è X` · `che cos'è X` · `cos e X` · `cosa sono X` · `cosa significa X` · `che vuol dire X` · `cosa rappresenta X` ·
//! `a cosa serve X` · `cosa fa X` · `che roba è X` · `spiegami X` · `descrivi X` · `parlami di X` · `info su X` ·
//! `dimmi cos'è X` · `sai cos'è X?` · `mi spieghi X` · `X cos'è?` · `X cosa significa` · `chi è X` ·
//! `what is X` · `what's X` · `what are X` · `what does X mean` · `what does X do` · `explain X` · `describe X` ·
//! `tell me about X` · `who is X`.
//!
//! The words are tokens (lower case, `cos'è` read as `cos` `è`); what is returned is where the subject lies among them.

/// Words a question may open with before it asks: `dimmi`, `scusa`, `per favore`, `sai`, `mi puoi dire`…
const LEAD: &[&str] = &[
    "dimmi", "dimmelo", "mi", "dici", "dire", "puoi", "potresti", "sai", "sapresti", "scusa", "scusami", "per", "favore", "ciao", "ehi", "ok", "allora",
    "ma", "e", "please", "can", "could", "you", "tell", "me", "do", "know", "hey",
];

/// One way of asking: the words that come before the subject (each position a set of alternatives), and the ones after.
struct Form {
    before: &'static [&'static [&'static str]],
    after: &'static [&'static [&'static str]],
}

const IS: &[&str] = &["è", "e", "é", "sono", "sarebbe", "sarebbero"];
const WHAT: &[&str] = &["cos", "cosa", "cose"];

/// The forms, most specific first: a longer opening is tried before one it begins with.
const FORMS: &[Form] = &[
    Form { before: &[&["che"], WHAT, IS], after: &[] },
    Form { before: &[&["che"], &["roba", "cosa"], IS], after: &[] },
    Form { before: &[WHAT, &["vuol", "vuole"], &["dire"]], after: &[] },
    Form { before: &[&["che"], &["vuol", "vuole"], &["dire"]], after: &[] },
    Form { before: &[WHAT, &["significa", "significano", "rappresenta", "rappresentano", "indica", "intendi", "intende"]], after: &[] },
    Form { before: &[&["che"], &["significa", "significano"]], after: &[] },
    Form { before: &[&["a", "per"], WHAT, &["serve", "servono"]], after: &[] },
    Form { before: &[WHAT, &["fa", "fanno", "serve", "servono"]], after: &[] },
    Form { before: &[&["che"], &["fa", "fanno"]], after: &[] },
    Form { before: &[WHAT, IS], after: &[] },
    Form { before: &[&["chi"], IS], after: &[] },
    Form { before: &[&["parlami", "parlarmi", "raccontami"], &["di", "del", "della", "dello", "dei", "degli", "delle"]], after: &[] },
    Form { before: &[&["info", "informazioni", "dettagli"], &["su", "sul", "sulla", "sullo", "di", "del", "della"]], after: &[] },
    Form { before: &[&["spiegami", "spiega", "spiegare", "spieghi", "descrivi", "descrivimi", "descrivere", "illustrami", "definisci"]], after: &[] },
    // English
    Form { before: &[&["what"], &["does", "do"]], after: &[&["mean", "do", "means"]] },
    Form { before: &[&["what"], &["is", "are", "s"], &["the"], &["meaning", "purpose"], &["of"]], after: &[] },
    Form { before: &[&["what"], &["is", "are", "s"]], after: &[] },
    Form { before: &[&["who"], &["is", "are", "s"]], after: &[] },
    Form { before: &[&["tell"], &["me"], &["about"]], after: &[] },
    Form { before: &[&["about"]], after: &[] },
    Form { before: &[&["explain", "describe", "define"]], after: &[] },
    Form { before: &[&["meaning"], &["of"]], after: &[] },
];

/// The question asked after the subject: `X cos'è`, `X cosa significa`, `X che cos'è`, `X what is it`.
const TRAILING: &[&[&[&str]]] = &[
    &[&["che"], WHAT, IS],
    &[WHAT, IS],
    &[WHAT, &["significa", "vuol", "rappresenta", "fa"]],
    &[&["what"], &["is", "s"], &["it", "that"]],
];

/// Words of no weight around the subject: articles, and what only points (`questo`, `the`).
const ARTICLES: &[&str] = &["il", "lo", "la", "l", "i", "gli", "le", "un", "una", "uno", "the", "a", "an", "di", "questo", "questa", "quel", "quello", "quella"];

/// Where the subject of a "what is" question lies among `tokens` (start and end, end excluded), articles left out.
pub fn subject(tokens: &[String]) -> Option<(usize, usize)> {
    let words: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let mut start = 0;
    while start < words.len() && LEAD.contains(&words[start]) {
        start += 1;
    }
    for form in FORMS {
        let Some(after_open) = matches_at(&words, start, form.before) else { continue };
        let end = match form.after {
            [] => words.len(),
            closing => (after_open..words.len()).rev().find(|&e| matches_at(&words, e, closing) == Some(words.len()))?,
        };
        return trimmed(&words, after_open, end);
    }
    // the question after the subject
    for closing in TRAILING {
        for at in (start + 1..words.len()).rev() {
            if matches_at(&words, at, closing) == Some(words.len()) {
                return trimmed(&words, start, at);
            }
        }
    }
    None
}

/// Where the words after a sequence of alternatives start, when the sequence is found at `at`.
fn matches_at(words: &[&str], at: usize, seq: &[&[&str]]) -> Option<usize> {
    let mut i = at;
    for alts in seq {
        if !alts.contains(words.get(i)?) {
            return None;
        }
        i += 1;
    }
    Some(i)
}

fn trimmed(words: &[&str], mut start: usize, mut end: usize) -> Option<(usize, usize)> {
    while start < end && ARTICLES.contains(&words[start]) {
        start += 1;
    }
    while end > start && ARTICLES.contains(&words[end - 1]) {
        end -= 1;
    }
    (start < end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(text: &str) -> Option<String> {
        let t = crate::words::tokens(text);
        subject(&t).map(|(a, b)| t[a..b].join(" "))
    }

    #[test]
    fn the_italian_ways() {
        for (q, s) in [
            ("cos'è imber", "imber"),
            ("Cos'è il ghost text?", "ghost text"),
            ("che cos'è un DTO", "dto"),
            ("cos e la palette", "palette"),
            ("cosa sono le osservazioni", "osservazioni"),
            ("cosa significa SSR", "ssr"),
            ("che vuol dire lombok", "lombok"),
            ("cosa vuol dire bozza", "bozza"),
            ("cosa rappresenta OrderStatus", "order status"),
            ("a cosa serve il profiler", "profiler"),
            ("per cosa serve imber?", "imber"),
            ("cosa fa MessageService", "message service"),
            ("che roba è picus", "picus"),
            ("spiegami il comando breve", "comando breve"),
            ("descrivi OrderService", "order service"),
            ("parlami di imber", "imber"),
            ("info su bennu", "bennu"),
            ("dimmi cos'è imber", "imber"),
            ("sai cos'è Corvus?", "corvus"),
            ("mi spieghi la ricerca strutturale", "ricerca strutturale"),
            ("imber cos'è?", "imber"),
            ("ghost text cosa significa", "ghost text"),
            ("chi è Mario", "mario"),
        ] {
            assert_eq!(asked(q).as_deref(), Some(s), "{q}");
        }
    }

    #[test]
    fn the_english_ways() {
        for (q, s) in [
            ("what is imber", "imber"),
            ("what's the ghost text?", "ghost text"),
            ("what are watches", "watches"),
            ("what does SSR mean", "ssr"),
            ("what does OrderService do", "order service"),
            ("what is the meaning of bozza", "bozza"),
            ("explain the short command", "short command"),
            ("tell me about Corvus", "corvus"),
            ("can you tell me what is imber", "imber"),
        ] {
            assert_eq!(asked(q).as_deref(), Some(s), "{q}");
        }
    }

    #[test]
    fn not_a_question_of_what_something_is() {
        for q in ["lista messaggi bozza", "cos'è", "come rinomino un metodo", "cosa posso fare in bennu", "ordina i clienti per nome", "che bello"] {
            assert_eq!(asked(q), None, "{q}");
        }
    }
}
