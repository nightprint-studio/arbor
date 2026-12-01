//! Words that are the project's own names, and how they name an identifier.
//!
//! With the dictionaries loaded, a word neither Italian nor English nor one of the reader's own —
//! `codfisc`, `idpratica`, `sosp` — is almost certainly a name the project made up: a column, a field,
//! a code. A binder should then look for it among the identifiers first and literally, and a typo
//! corrector should leave it alone.

use crate::lexicon::lexicon;
use crate::number;
use crate::text::fold;
use crate::vocab;

/// Whether `word` is a name of the project rather than a word of a language: unknown to the
/// dictionaries, to the reader's vocabulary and as a number. `false` without the dictionaries —
/// then nothing can be told apart, and saying "name" of every word would be a guess.
pub fn is_project_name(word: &str) -> bool {
    let w = fold(&word.to_lowercase());
    if w.chars().count() < 3 || !w.chars().all(|c| c.is_alphanumeric() || c == '_') || w.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let lx = lexicon();
    lx.has_dictionary()
        && !lx.knows(&w)
        && vocab::concept_of(&w).is_empty()
        && number::italian(&w).is_none()
        && number::english(&[w.as_str()]).is_none()
}

/// The stems a verb form is known by, for finding the noun it names: `ordinato` → `ordin`
/// (`ORDINI`, `dataOrdine`), `spedite` → `sped` (`SPEDIZIONI`, `dataSpedizione`), `inviati` → `invi`
/// (`dataInvio`), `ordered` → `order`. From every verb reading the dictionaries give, so `fatto` is
/// `fa`… too short: stems under three letters are left out.
pub fn verb_stems(word: &str) -> Vec<String> {
    let lx = lexicon();
    let w = fold(&word.to_lowercase());
    let mut out: Vec<String> = Vec::new();
    for a in lx.analyse(&w).into_iter().chain(lx.dictionary_readings(&w)).filter(|a| a.pos == crate::lexicon::Pos::Verb) {
        let lemma = a.lemma;
        let stem = ["are", "ere", "ire", "rre"].iter().find_map(|e| lemma.strip_suffix(e)).unwrap_or(&lemma).to_string();
        if stem.chars().count() >= 3 && !out.contains(&stem) {
            out.push(stem);
        }
    }
    out
}

/// Whether the verb form `word` names `part`, a word of a name: `spedite` names `spedizione`,
/// `inviati` names `invio`, `ordinato` names `ordini`. Stems of four letters or more only, so a short
/// one (`pag`) does not reach every word that happens to start like it.
pub fn names_by_verb(word: &str, part: &str) -> bool {
    let part = fold(&part.to_lowercase());
    verb_stems(word).iter().any(|s| s.chars().count() >= 4 && part.starts_with(s.as_str()))
}

/// An identifier's parts, lower case: `COD_FISCALE` → `cod`, `fiscale`; `idPratica` → `id`, `pratica`;
/// `HTTPServer` → `http`, `server`.
pub fn identifier_parts(identifier: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = identifier.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur).to_lowercase());
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1);
        let boundary = c.is_uppercase()
            && (prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) || (prev.is_some_and(char::is_uppercase) && next.is_some_and(|n| n.is_lowercase())));
        if boundary && !cur.is_empty() {
            out.push(std::mem::take(&mut cur).to_lowercase());
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur.to_lowercase());
    }
    out.into_iter().map(|p| fold(&p)).collect()
}

/// Whether `word`, written as one, names the whole of `identifier`: the identifier run together
/// (`codfiscale` for `COD_FISCALE`), its start (`codfisc`, at least four letters), or the start of each
/// of its parts in turn (`codfisc` for `CODICE_FISCALE`, `idprat` for `idPratica`).
pub fn names_identifier(word: &str, identifier: &str) -> bool {
    let w = fold(&word.to_lowercase());
    let parts = identifier_parts(identifier);
    if w.is_empty() || parts.is_empty() {
        return false;
    }
    let joined: String = parts.concat();
    if w == joined || (w.chars().count() >= 4 && joined.starts_with(&w)) {
        return true;
    }
    parts.len() >= 2 && by_part_starts(&w, &parts)
}

/// `w` is the start of `parts[0]` (two letters at least) followed by the start of the next ones, in
/// order, each part giving at least one letter, and every part used.
fn by_part_starts(w: &str, parts: &[String]) -> bool {
    fn go(w: &str, parts: &[String], first: bool) -> bool {
        let Some((part, rest)) = parts.split_first() else { return w.is_empty() };
        let least = if first { 2 } else { 1 };
        let most = part.len().min(w.len());
        (least..=most).rev().any(|n| part.is_char_boundary(n) && w.is_char_boundary(n) && part[..n] == w[..n] && go(&w[n..], rest, false))
    }
    go(w, parts, true)
}
