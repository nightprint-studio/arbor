//! A reason written in words for "not this one" (`non ho chiesto le archiviate`), read against the call it rejects and the
//! command it answered: the words of the reason that name the call — its service, its method, a value it passes — and that
//! the command did not say are what the call is *for*. The rule that comes out says when the call is used
//! (`OrderArchiveService solo con archiviate`), so the next command that says the word gets it and the others do not; it
//! does not just take the call away. A reason that names nothing of the call teaches no rule, and says so.

use serde::Serialize;

use crate::decl::{subject_of, Decls};
use crate::outcome::Word;
use crate::words::{self, names, subwords, NEGATIONS};

#[derive(Debug, Clone, Serialize)]
pub struct ReasonReading {
    /// The reason's words, each with what it was read as: `neg`, `names` (note: what of the call), `number`, `filler`,
    /// `unknown`.
    pub words: Vec<Word>,
    /// The rule it teaches, as a sentence for the rules file; none when the reason names nothing of the call.
    pub rule: Option<String>,
    /// What the rule means, or why there is none, in words.
    pub explain: String,
}

/// Words of a reason that only carry it (`ho`, `chiesto`, `voglio`, `the`, `asked`).
const CARRIERS: &[&str] = &[
    "ho", "hai", "chiesto", "chiesta", "chiesti", "chieste", "voglio", "volevo", "detto", "serve", "servono", "dovrebbe", "era", "sono", "è",
    "i", "asked", "wanted", "want", "said", "is", "was", "it", "these", "those", "questo", "questa", "questi", "queste", "quello", "quella",
];

/// Reads `reason` against the rejected call `label` (`Type.method`) whose code is `code`, for the command `command`.
pub fn read_reason(decls: &Decls, label: &str, code: &str, command: &str, reason: &str) -> ReasonReading {
    let said = words::tokens(command);
    let tokens = words::tokens(reason);
    let (receiver, method) = label.rsplit_once('.').unwrap_or((label, ""));
    // the call's parts a word can name: the service's words, the method's, the constants its code passes
    let constants: Vec<String> = code
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .filter_map(|t| t.rsplit_once('.'))
        .filter(|(_, k)| k.len() > 1 && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
        .map(|(_, k)| k.to_string())
        .collect();
    let names_constant = |w: &str| {
        let (len, hits) = crate::expr::constants_for(decls, &[w.to_string()], 0);
        len > 0 && hits.iter().any(|h| constants.contains(&h.1))
    };
    let mut out = Vec::new();
    let mut teaches: Option<(String, String)> = None; // (target, word)
    let mut number: Option<bool> = None;
    let never = tokens.iter().any(|t| matches!(t.as_str(), "mai" | "never"));
    for t in &tokens {
        let w = t.as_str();
        let word = if NEGATIONS.contains(&w) || w == "mai" || w == "never" {
            Word::new(w, "neg", "")
        } else if matches!(w, "singolare" | "singular" | "plurale" | "plural") {
            number = Some(matches!(w, "plurale" | "plural"));
            Word::new(w, "number", "")
        } else if CARRIERS.contains(&w) || words::is_filler(w) {
            Word::new(w, "filler", "")
        } else if subject_of(receiver).iter().any(|s| names(w, s)) {
            if !said.iter().any(|s| names(s, w)) && teaches.is_none() {
                teaches = Some((receiver.to_string(), w.to_string()));
            }
            Word::new(w, "names", format!("il service {receiver}"))
        } else if subwords(method).iter().any(|s| names(w, s)) {
            if !said.iter().any(|s| names(s, w)) && teaches.is_none() {
                teaches = Some((label.to_string(), w.to_string()));
            }
            Word::new(w, "names", format!("il metodo {method}"))
        } else if names_constant(w) {
            if !said.iter().any(|s| names(s, w)) && teaches.is_none() {
                teaches = Some((label.to_string(), w.to_string()));
            }
            Word::new(w, "names", "un valore che passa")
        } else {
            Word::new(w, "unknown", "")
        };
        out.push(word);
    }
    // «messaggio è singolare»: the number of a word of the command
    if let Some(plural) = number {
        let subject = said.iter().find(|s| tokens.contains(s)).or_else(|| said.iter().find(|s| words::number(s).is_some() && !words::is_verb(s) && !words::is_filler(s)));
        if let Some(s) = subject {
            let n = if plural { "plurale" } else { "singolare" };
            return ReasonReading { words: out, rule: Some(format!("{s} è {n}")), explain: format!("«{s}» è {n}: le chiamate che danno {} risultati non saranno proposte per «{s}»", if plural { "un solo risultato invece di più" } else { "più risultati invece di uno" }) };
        }
    }
    match teaches {
        Some((target, w)) if never => ReasonReading {
            rule: Some(format!("per {w} non usare {target}")),
            explain: format!("quando il comando dice «{w}», {target} non sarà mai proposta"),
            words: out,
        },
        Some((target, w)) => ReasonReading {
            rule: Some(format!("{target} solo con {w}")),
            explain: format!("«{w}» è ciò per cui si usa {target}: verrà proposta quando il comando dice «{w}», e non altrimenti"),
            words: out,
        },
        None => ReasonReading { words: out, rule: None, explain: format!("nessuna parola del motivo nomina {label} (il service, il metodo o un valore che passa) senza che il comando la dicesse: resta come correzione, senza regola") },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;

    #[test]
    fn a_reason_that_names_the_call_says_when_it_is_used() {
        let d = sandbox();
        let r = read_reason(&d, "MessageArchiveService.search", "messageArchiveService.search(MessageFilter.builder().status(MessageStatus.DRAFT).build())", "cerca messaggi bozza", "non ho chiesto l'archivio");
        assert_eq!(r.rule.as_deref(), Some("MessageArchiveService solo con archivio"), "{r:?}");
        assert!(r.words.iter().any(|w| w.role == "neg"));
    }

    #[test]
    fn never_and_number_and_nothing() {
        let d = sandbox();
        let r = read_reason(&d, "MessageArchiveService.search", "messageArchiveService.search(x)", "cerca messaggi bozza", "mai l'archivio");
        assert_eq!(r.rule.as_deref(), Some("per archivio non usare MessageArchiveService"));
        let r = read_reason(&d, "MessageService.list", "messageService.list(x)", "cerca messaggio bozza", "messaggio è singolare");
        assert_eq!(r.rule.as_deref(), Some("messaggio è singolare"));
        let r = read_reason(&d, "MessageService.list", "messageService.list(x)", "cerca messaggi bozza", "boh non mi piace");
        assert!(r.rule.is_none());
    }
}
