//! A value left in the wrong language: `login.title=Sign in` in `messages_it.properties`.
//!
//! The usual way a translation goes missing is not a missing key — that one the catalog already
//! reports — but a key copied over with its text and never translated: the screen shows English to
//! an Italian user, and nothing anywhere says so. The Italian and English dictionaries of
//! `arbor-phrase` tell which language a text is written in, word by word.
//!
//! Under-report, as everywhere in this crate: a value is flagged only when it reads **clearly** as
//! the other language — two words of it at least, and the locale's own language far behind. Italian
//! text full of `email`, `password` and `online` stays Italian; a code, a number, a placeholder or a
//! single word says nothing.

use arbor_phrase::prelude::{lexicon, ENGLISH, ITALIAN};
use bennu_proto::prelude::Diagnostic;

use crate::bundle::Bundle;
use crate::catalog::BundleCatalog;

/// The diagnostic code, for a host that lets it be switched off.
pub const CODE: &str = "messages.untranslated-value";

/// The values of the bundle file at `path` written in a language other than its locale's. Only for a
/// file the catalog holds as a bundle, and only for Italian and English locales — the two the
/// dictionaries know.
pub fn check(cat: &BundleCatalog, path: &str, source: &str) -> Vec<Diagnostic> {
    let bundle = Bundle::parse(path, source);
    if !cat.bundles().iter().any(|b| b.path == bundle.path) {
        return Vec::new();
    }
    let Some(expected) = locale_language(&bundle.locale) else { return Vec::new() };
    bundle
        .entries
        .iter()
        .filter_map(|e| {
            let found = text_language(&e.value)?;
            (found != expected).then(|| Diagnostic {
                message: format!(
                    "`{}` reads as {} in the {} bundle — not translated yet?",
                    shown(&e.value),
                    language_name(found),
                    language_name(expected)
                ),
                severity: "warning".to_string(),
                code: CODE.to_string(),
                start: e.start,
                end: e.end,
            })
        })
        .collect()
}

/// `it`, `it_IT` → Italian; `en`, `en_GB` → English; anything else (and the default file) → `None`.
pub fn locale_language(locale: &str) -> Option<u8> {
    match locale.split(['_', '-']).next()?.to_ascii_lowercase().as_str() {
        "it" => Some(ITALIAN),
        "en" => Some(ENGLISH),
        _ => None,
    }
}

/// The language `text` is clearly written in: at least two words only that language has, and at least
/// three times as many as the other's. `None` when it does not say — too short, mixed, codes.
pub fn text_language(text: &str) -> Option<u8> {
    let lx = lexicon();
    if !lx.has_dictionary() {
        return None;
    }
    let text = unescape(text);
    let (mut italian, mut english) = (0usize, 0usize);
    for word in words(&text) {
        match lx.languages(&word) {
            ITALIAN => italian += 1,
            ENGLISH => english += 1,
            _ => {}
        }
    }
    if italian >= 2 && english * 3 <= italian {
        Some(ITALIAN)
    } else if english >= 2 && italian * 3 <= english {
        Some(ENGLISH)
    } else {
        None
    }
}

/// The words of a value, placeholders (`{0}`, `${user}`, `%s`) and markup (`<b>`, `&nbsp;`) left out.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut skip_until: Option<char> = None;
    for c in text.chars() {
        if let Some(end) = skip_until {
            if c == end {
                skip_until = None;
            }
            continue;
        }
        match c {
            '{' => skip_until = Some('}'),
            '<' => skip_until = Some('>'),
            '&' => skip_until = Some(';'),
            c if c.is_alphabetic() || c == '\'' => {
                cur.push(c);
                continue;
            }
            _ => {}
        }
        push(&mut out, &mut cur);
    }
    push(&mut out, &mut cur);
    out
}

fn push(out: &mut Vec<String>, cur: &mut String) {
    let w = std::mem::take(cur);
    let w = w.trim_matches('\'');
    // a single letter or a code in capitals says nothing about a language
    if w.chars().count() >= 2 && !w.chars().all(char::is_uppercase) {
        out.push(w.to_lowercase());
    }
}

/// `à` → `à`: a legacy bundle writes its accents so.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("\\u") {
        out.push_str(&rest[..at]);
        let hex = rest.get(at + 2..at + 6).filter(|h| h.chars().all(|c| c.is_ascii_hexdigit()));
        match hex.and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32) {
            Some(c) => {
                out.push(c);
                rest = &rest[at + 6..];
            }
            None => {
                out.push_str("\\u");
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn language_name(language: u8) -> &'static str {
    if language == ITALIAN { "Italian" } else { "English" }
}

fn shown(value: &str) -> String {
    if value.chars().count() > 40 {
        format!("{}…", value.chars().take(39).collect::<String>())
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_says_its_language_when_it_says_it_clearly() {
        assert_eq!(text_language("Accedi al tuo profilo"), Some(ITALIAN));
        assert_eq!(text_language("Sign in to your account"), Some(ENGLISH));
        assert_eq!(text_language("La password è scaduta, inserisci una nuova password"), Some(ITALIAN), "English loanwords stay Italian");
        assert_eq!(text_language("Gli ordini di {0} sono stati spediti il {1,date}"), Some(ITALIAN));
        assert_eq!(text_language("citt\\u00e0 di residenza obbligatoria"), Some(ITALIAN));
    }

    #[test]
    fn short_mixed_or_coded_text_says_nothing() {
        for text in ["OK", "Login", "ERR_42", "{0} / {1}", "<b>Email</b>", "Home", "%s"] {
            assert_eq!(text_language(text), None, "{text}");
        }
    }

    #[test]
    fn locales_name_their_language() {
        assert_eq!(locale_language("it"), Some(ITALIAN));
        assert_eq!(locale_language("it_IT"), Some(ITALIAN));
        assert_eq!(locale_language("en_GB"), Some(ENGLISH));
        assert_eq!(locale_language("de"), None);
        assert_eq!(locale_language(""), None);
    }

    fn catalog() -> BundleCatalog {
        BundleCatalog::build(&[
            ("/p/messages.properties".into(), "login.title=Sign in to your account\n".into()),
            ("/p/messages_it.properties".into(), it_source().into()),
        ])
    }

    fn it_source() -> &'static str {
        "login.title=Accedi al tuo profilo\nlogin.help=Forgot your password? Contact the administrator\nlogin.ok=OK\n"
    }

    #[test]
    fn an_english_value_in_the_italian_bundle_is_flagged_on_its_key() {
        let found = check(&catalog(), "/p/messages_it.properties", it_source());
        assert_eq!(found.len(), 1, "{found:?}");
        let d = &found[0];
        assert_eq!(&it_source()[d.start..d.end], "login.help");
        assert!(d.message.contains("English") && d.message.contains("Italian"), "{}", d.message);
        assert_eq!(d.code, CODE);
    }

    #[test]
    fn the_default_bundle_and_files_that_are_no_bundle_are_left_alone() {
        assert!(check(&catalog(), "/p/messages.properties", "login.title=Sign in to your account\n").is_empty());
        assert!(check(&catalog(), "/p/logging_it.properties", "handlers=Forgot your password? Contact the administrator\n").is_empty());
    }
}
