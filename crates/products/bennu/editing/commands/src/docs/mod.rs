//! Questions about the IDE answered from its documentation: `come rinomino un metodo?`, `dove vedo i problemi`, `help
//! formatter`. The pages are English, the questions mostly Italian: each word of the question is looked for as itself, as
//! what the dictionaries translate it to (the commands' own and the IDE's words below), as its English singular and as the
//! start of a longer word — and a section is ranked by how many of the question's words it covers, its title counting
//! more than its body.
//!
//! The sections come from the backend (the same index the assistant searches, built from the Svelte pages by
//! `scripts/build-help-index.mjs`); the tests give their own.

use std::collections::BTreeMap;
use std::sync::RwLock;

use serde::Serialize;

mod vocab;

use crate::words;
use vocab::{forms, STOP};

/// One section of a documentation page.
#[derive(Debug, Clone, Default)]
pub struct DocSection {
    /// The page's id in the docs panel (`refactoring`), when known.
    pub id: Option<String>,
    /// The page's title (`Refactoring & intentions`).
    pub page: String,
    /// The section's heading.
    pub title: String,
    pub text: String,
}

/// A section that answers, as the command field shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocHit {
    /// What opens it: the page's id when known, else its title (the editor finds the page by it).
    pub page_id: String,
    /// The program whose manual it is: `Bennu`, or `Arbor` for the pages every window shares (opened in Arbor's panel).
    pub program: String,
    pub page: String,
    pub title: String,
    /// The lines of the section that say most about the question — for a shortcut question the line
    /// with the key, for "what is" the section's opening sentence.
    pub snippet: String,
    /// The key combination that answers a shortcut question (`Shift+F6`), when the line has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<String>,
    pub score: f32,
}

/// What a question asks for, which decides which line of a section answers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    /// `con quale tasto`, `scorciatoia per`, `shortcut for`.
    Shortcut,
    /// `cos'è`, `cosa sono`, `what is`.
    Definition,
    /// `come`, `how` — and anything else.
    HowTo,
}

/// What `tokens` ask for.
pub fn asks(tokens: &[String]) -> Asks {
    let any = |list: &[&str]| tokens.iter().any(|t| list.contains(&t.as_str()));
    if any(&["scorciatoia", "scorciatoie", "tasto", "tasti", "shortcut", "shortcuts", "keybinding", "keybindings", "combinazione", "key", "keys", "hotkey"]) {
        return Asks::Shortcut;
    }
    let first_two: Vec<&str> = tokens.iter().take(2).map(String::as_str).collect();
    if matches!(first_two.as_slice(), ["cos", ..] | ["cosa", "e" | "è" | "sono" | "significa" | "fa"] | ["what", "is" | "are" | "does"] | ["che", "cos"]) {
        return Asks::Definition;
    }
    Asks::HowTo
}

/// A key combination in a line: `Shift+F6`, `Ctrl+Alt+L`, `F2`, `⌘K`.
pub fn key_combination(line: &str) -> Option<String> {
    const MODS: &[&str] = &["ctrl", "alt", "shift", "cmd", "meta", "win", "option", "⌘", "⇧", "⌥"];
    for word in line.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '·' | '—')) {
        let w = word.trim_matches(|c: char| matches!(c, '.' | ':' | '\'' | '"' | '`'));
        let lower = w.to_lowercase();
        let parts: Vec<&str> = lower.split('+').collect();
        let modded = parts.len() >= 2 && parts[..parts.len() - 1].iter().all(|p| MODS.contains(p)) && !parts[parts.len() - 1].is_empty();
        let function = lower.len() <= 3 && lower.starts_with('f') && lower[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n));
        if modded || function {
            return Some(w.to_string());
        }
    }
    None
}

/// A section prepared for search: lower case, once — its prose apart from the code it quotes (`` `come rinomino` ``,
/// an example, is not what the page is about).
struct Indexed {
    section: DocSection,
    title: String,
    page: String,
    prose: String,
    /// What a word found in the prose is worth: less in a long section, which holds most words somewhere.
    body_weight: f32,
    code: String,
}

/// The sections, and in how many of them each word of their prose appears: what makes a word that is everywhere
/// (`code`, `file`, `project`) count less than one that names the page (`fold`, `breakpoint`).
#[derive(Default)]
struct Docs {
    sections: Vec<Indexed>,
    df: BTreeMap<String, usize>,
}

static DOCS: RwLock<Docs> = RwLock::new(Docs { sections: Vec::new(), df: BTreeMap::new() });

/// `text` split into prose and the code it quotes between backticks.
fn split_code(text: &str) -> (String, String) {
    let (mut prose, mut code) = (String::new(), String::new());
    for (i, part) in text.split('`').enumerate() {
        let into = if i % 2 == 1 { &mut code } else { &mut prose };
        into.push_str(part);
        into.push(' ');
    }
    (prose, code)
}

fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 2)
}

/// The sections answers are looked for in. Replaces the ones before.
pub fn use_docs(sections: Vec<DocSection>) {
    let mut df: BTreeMap<String, usize> = BTreeMap::new();
    let indexed: Vec<Indexed> = sections
        .into_iter()
        .map(|s| {
            let (prose, code) = split_code(&s.text.to_lowercase());
            let (title, page) = (s.title.to_lowercase(), s.page.to_lowercase());
            let mut seen = std::collections::HashSet::new();
            for w in words_of(&title).chain(words_of(&page)).chain(words_of(&prose)) {
                if seen.insert(w.to_string()) {
                    *df.entry(w.to_string()).or_default() += 1;
                }
            }
            let body_weight = 1.0 / (1.0 + 0.35 * (prose.len() as f32 / 1500.0).max(1.0).ln());
            Indexed { title, page, prose, code, body_weight, section: s }
        })
        .collect();
    *DOCS.write().unwrap_or_else(|p| p.into_inner()) = Docs { sections: indexed, df };
}

/// Whether sections have been given.
pub fn has_docs() -> bool {
    !DOCS.read().unwrap_or_else(|p| p.into_inner()).sections.is_empty()
}

/// The tools and frameworks a page can be about: a page named after one answers questions that name it.
const SPECIFIC: &[&str] = &["imber", "mybatis", "bevy", "patina", "jakarta", "jax", "mapstruct", "mockito", "assertj", "merula", "geode", "shaders", "plugin"];

/// The words that name the short command, in a question about it.
const SHORT_COMMAND_WORDS: &[&str] = &["comando", "comandi", "breve", "brevi", "command", "commands", "short", "osservazione", "osservazioni", "macro", "macros", "watch", "watches"];

/// Words that open a question (`come`, `dove`, `how`), or ask for the manual outright (`help`, `aiuto`, `docs`).
const QUESTION_WORDS: &[&str] = &[
    "come", "dove", "cosa", "cos", "quando", "perche", "perché", "quale", "quali", "qual", "quanto", "quanta", "posso", "si", "puoi", "esiste", "c",
    "how", "where", "what", "when", "why", "which", "can", "does", "is", "are",
];
const MANUAL_WORDS: &[&str] = &["help", "aiuto", "docs", "doc", "documentazione", "manuale", "guida", "spiegami", "spiega"];
/// What follows a question word when the question is for the manual: `cos'è`, `cosa sono`, `quali sono`, `quanto costa`,
/// `what are`, `which is`.
const ASKING_VERBS: &[&str] = &["e", "è", "sono", "significa", "significano", "serve", "servono", "costa", "costano", "fa", "fanno", "invia", "manda", "succede", "legge", "vede", "is", "are", "does", "do", "means", "costs", "happens"];

/// Whether a command is a question for the manual: it ends with `?`, starts with a word that asks (`come`, `dove`, `how`,
/// a typo of one too), asks what something is (`cos'è`, `cosa sono`, `quali sono`, `what are`), or names the manual
/// (`help formatter`, `aiuto rinomina`).
pub fn is_question(tokens: &[String], text: &str) -> bool {
    let Some(first) = tokens.first() else { return false };
    if MANUAL_WORDS.contains(&first.as_str()) && tokens.len() > 1 {
        return true;
    }
    let opener = vocab::corrected(first, &|_| false).unwrap_or_else(|| first.clone());
    // `cosa`, `si`, `è` alone start too many commands: a question word first and a question mark, or a word that only asks
    let only_asks = matches!(opener.as_str(), "come" | "dove" | "perche" | "perché" | "how" | "where" | "why");
    let what_is = matches!(opener.as_str(), "cos" | "cosa" | "quali" | "quale" | "qual" | "quanto" | "what" | "which")
        && tokens.get(1).is_some_and(|w| ASKING_VERBS.contains(&w.as_str()));
    let asked = text.trim_end().ends_with('?');
    // `con quale tasto formatto`, `which key renames`: a shortcut asked for is a question with or without its `?`
    let which_key = tokens.windows(2).any(|w| matches!(w[0].as_str(), "quale" | "qual" | "che" | "which" | "what") && matches!(w[1].as_str(), "tasto" | "tasti" | "scorciatoia" | "combinazione" | "key" | "keys" | "shortcut"));
    // `posso fare il debug di …`, `can I …`: asking whether it can be done
    let may_i = matches!(opener.as_str(), "posso" | "puoi" | "can" | "could") && tokens.len() >= 3;
    // `quale jdk usa la build`, `which jdk does the build use`, `quale application.yml viene usato`
    let which_does = matches!(opener.as_str(), "quale" | "quali" | "which") && tokens.len() >= 3
        && tokens[1..].iter().any(|w| matches!(w.as_str(), "usa" | "usano" | "viene" | "vengono" | "does" | "do" | "uses" | "is" | "are" | "used"));
    only_asks || what_is || which_key || may_i || which_does || (asked && (QUESTION_WORDS.contains(&opener.as_str()) || tokens.len() > 2))
}

/// Whether `text` holds the word `form` (as a word, or as the start of one of five letters and more: `rename` in `renaming`).
fn holds(text: &str, form: &str) -> usize {
    /// The English endings a short word takes and is still itself: `skip` in `skipping`, `test` in `tests`.
    const ENDINGS: &[&str] = &["s", "es", "ed", "ing", "er", "ers", "est", "ping", "ped", "ting", "ted", "ning", "ned", "d"];
    text.match_indices(form)
        .filter(|(at, _)| {
            let before = text[..*at].chars().next_back();
            let rest = &text[at + form.len()..];
            let tail: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
            before.map_or(true, |c| !c.is_alphanumeric())
                && (form.chars().count() >= 5 || tail.is_empty() || (form.chars().count() >= 3 && ENDINGS.contains(&tail.as_str())))
        })
        .count()
}

/// The sections that answer `tokens`, best first, at most `limit`. A section must cover at least half the question's words.
/// A word the manual does not have, read as two it has (`gitblame` → `git` `blame`): the split whose shorter half is
/// longest, each half at least three letters.
fn split_compound(word: &str, known: &dyn Fn(&str) -> bool) -> Option<(String, String)> {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() < 6 || known(word) || !chars.iter().all(|c| c.is_alphabetic()) {
        return None;
    }
    (3..=chars.len() - 3)
        .map(|i| (chars[..i].iter().collect::<String>(), chars[i..].iter().collect::<String>()))
        .filter(|(a, b)| known(a) && known(b))
        .max_by_key(|(a, b)| a.chars().count().min(b.chars().count()))
}

/// One of Arbor's own pages, shared by every window, rather than Bennu's.
fn is_arbor(s: &DocSection) -> bool {
    s.id.as_deref().map_or(true, |id| id.starts_with("arbor:")) || s.page.starts_with("Arbor › ")
}

pub fn search(tokens: &[String], limit: usize) -> Vec<DocHit> {
    let docs = DOCS.read().unwrap_or_else(|p| p.into_inner());
    // typing errors read back to a word the manual or the IDE's dictionary has (`rinomno`, `tset`)
    let known = |w: &str| docs.df.contains_key(w);
    // two words written as one (`gitblame`, `cleaninstall`) are the two words, when the manual has both and not the one;
    // before the typo reading, which would bend the joined word into some other one
    let tokens: Vec<String> = tokens
        .iter()
        .flat_map(|t| match split_compound(t, &known) {
            Some((a, b)) => vec![a, b],
            None => vec![vocab::corrected(t, &known).unwrap_or_else(|| t.clone())],
        })
        .collect();
    let terms: Vec<Vec<String>> = tokens.iter().filter(|t| !STOP.contains(&t.as_str()) && !words::is_filler(t)).map(|t| forms(t)).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let asked = asks(&tokens);
    let need = terms.len().div_ceil(2);
    let content: Vec<&String> = tokens.iter().filter(|t| !STOP.contains(&t.as_str()) && !words::is_filler(t)).collect();
    // how rare each form is: a word in every section says nothing about which one is meant
    let n = docs.sections.len().max(1) as f32;
    let df = |form: &str| -> usize {
        if form.chars().count() >= 5 {
            docs.df.range(form.to_string()..).take_while(|(k, _)| k.starts_with(form)).map(|(_, v)| *v).sum::<usize>()
        } else {
            docs.df.get(form).copied().unwrap_or(0)
        }
    };
    let weights: Vec<Vec<(String, f32)>> = terms.iter().map(|alts| alts.iter().map(|f| (f.clone(), ((n + 1.0) / (df(f) as f32 + 1.0)).ln().max(0.1))).collect()).collect();
    // two words the question puts side by side, as the manual might too — as written (`clean install`) or translated, in
    // either order (`dimensione del testo` → `text size`), worth as much as the two words are rare
    let pairs: Vec<(String, f32)> = weights
        .windows(2)
        .flat_map(|w| {
            let (a, b) = (&w[0], &w[1]);
            a.iter().take(4).flat_map(move |(fa, ia)| b.iter().take(4).flat_map(move |(fb, ib)| [(format!("{fa} {fb}"), ia + ib), (format!("{fb} {fa}"), ia + ib)]))
        })
        .chain(content.windows(2).map(|w| (format!("{} {}", w[0], w[1]), 2.0)))
        .collect();
    let mut scored: Vec<(f32, &Indexed)> = docs
        .sections
        .iter()
        .filter_map(|d| {
            let mut score = 0f32;
            let mut covered = 0usize;
            for alts in &weights {
                let best = alts
                    .iter()
                    .map(|(f, idf)| {
                        let found = (usize::from(holds(&d.title, f) > 0) * 3 + usize::from(holds(&d.page, f) > 0) * 2) as f32 + holds(&d.prose, f).min(3) as f32 * d.body_weight;
                        // only in the code the page quotes: there, but barely
                        let quoted = if found == 0.0 && holds(&d.code, f) > 0 { 0.3 } else { 0.0 };
                        found * idf + quoted
                    })
                    .fold(0f32, f32::max);
                if best > 0.0 {
                    covered += 1;
                }
                score += best;
            }
            // A shortcut question is best answered by a section that has a key in it.
            // — a key on a line about what is asked, not any key of a page full of them
            let keyed = asked == Asks::Shortcut
                && d.section.text.lines().any(|l| {
                    let low = l.to_lowercase();
                    key_combination(l).is_some() && weights.iter().any(|alts| alts.iter().any(|(f, _)| !matches!(f.as_str(), "key" | "shortcut" | "tasto") && holds(&low, f) > 0))
                });
            // a heading that says the whole question (`Renaming a file` for `come rinomino un file`) is the answer
            let headed = terms.len() > 1 && weights.iter().all(|alts| alts.iter().any(|(f, _)| holds(&d.title, f) > 0));
            // Arbor's own pages answer too, but asked from the editor, the editor's page comes first
            let arbor = if is_arbor(&d.section) { 0.8 } else { 1.0 };
            // a page about one tool or framework (Imber, MyBatis, Bevy…) answers a question that names it; one that does
            // not is about the editor
            let elsewhere = if SPECIFIC.iter().any(|s| d.page.contains(s) && !tokens.iter().any(|t| t == s)) { 0.8 } else { 1.0 };
            // the short command's pages say every feature again as a command (`endpoint con …`): they answer a question
            // that names the command, and stand behind the feature's own page otherwise
            let elsewhere = if d.page.contains("short command") && !tokens.iter().any(|t| SHORT_COMMAND_WORDS.contains(&t.as_str())) { elsewhere * 0.8 } else { elsewhere };
            // the question's words as written together (`clean install`), found together
            let phrased: f32 = pairs.iter().filter(|(p, _)| d.prose.contains(p.as_str()) || d.title.contains(p.as_str())).map(|(_, w)| w.min(4.0)).fold(0f32, f32::max);
            let total = (score + covered as f32 * 2.0 + phrased + if keyed { 3.0 } else { 0.0 } + if headed { 4.0 } else { 0.0 }) * arbor * elsewhere;
            (covered >= need).then_some((total, d))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(limit);
    scored
        .into_iter()
        .map(|(score, d)| {
            let snippet = answer_line(&d.section.text, &terms, asked);
            let keys = (asked == Asks::Shortcut).then(|| key_combination(&snippet)).flatten();
            DocHit {
                page_id: d.section.id.clone().unwrap_or_else(|| d.section.page.clone()),
                program: if is_arbor(&d.section) { "Arbor" } else { "Bennu" }.to_string(),
                page: d.section.page.strip_prefix("Arbor › ").unwrap_or(&d.section.page).to_string(),
                title: d.section.title.clone(),
                snippet,
                keys,
                score,
            }
        })
        .collect()
}

/// The line that answers what was asked: the line with a key for a shortcut, the opening sentence for
/// a definition, else the lines that hold most of the question's words.
fn answer_line(text: &str, terms: &[Vec<String>], asked: Asks) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| l.chars().count() > 3).collect();
    match asked {
        Asks::Shortcut => {
            let hits = |l: &str| {
                let low = l.to_lowercase();
                terms.iter().filter(|alts| alts.iter().any(|f| holds(&low, f) > 0)).count()
            };
            if let Some(line) = lines.iter().filter(|l| key_combination(l).is_some()).max_by_key(|l| hits(l)) {
                return cut(line);
            }
        }
        Asks::Definition => {
            if let Some(first) = lines.first() {
                let sentence = first.split_inclusive(". ").next().unwrap_or(first).trim();
                return cut(sentence);
            }
        }
        Asks::HowTo => {}
    }
    snippet(text, terms)
}

fn cut(line: &str) -> String {
    if line.chars().count() > 220 {
        format!("{}…", line.chars().take(219).collect::<String>())
    } else {
        line.to_string()
    }
}

/// The two lines of a section that hold most of the question's words, cut to a readable length.
fn snippet(text: &str, terms: &[Vec<String>]) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| l.chars().count() > 3).collect();
    let hits = |l: &str| {
        let low = l.to_lowercase();
        terms.iter().filter(|alts| alts.iter().any(|f| holds(&low, f) > 0)).count()
    };
    let best = (0..lines.len()).max_by_key(|i| (hits(lines[*i]), std::cmp::Reverse(*i))).unwrap_or(0);
    let mut out = lines.get(best).copied().unwrap_or("").to_string();
    if let Some(next) = lines.get(best + 1).filter(|_| out.chars().count() < 120) {
        out.push(' ');
        out.push_str(next);
    }
    if out.chars().count() > 220 {
        out = format!("{}…", out.chars().take(219).collect::<String>());
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample() -> Vec<DocSection> {
        let s = |id: &str, page: &str, title: &str, text: &str| DocSection { id: Some(id.into()), page: page.into(), title: title.into(), text: text.into() };
        vec![
            s("refactoring", "Refactoring & intentions", "Rename", "Shift+F6 renames a symbol and every reference to it.\nIn a comment too, if you ask."),
            s("refactoring", "Refactoring & intentions", "Extract interface", "Extract an interface from a class: pick the methods, the interface is written beside it."),
            s("formatter", "Formatter", "Formatting a file", "Ctrl+Alt+L formats the file with the project's style."),
            s("completion-commands", "Short commands", "The command field", "Alt+Shift+K opens the field: a command in words becomes code."),
            s("imber-start", "Imber", "Imber", "Imber is the assistant: it reads the project and answers in the side panel."),
        ]
    }

    #[test]
    fn two_words_written_as_one() {
        let known = |w: &str| ["git", "blame", "clean", "install", "gitblame2"].contains(&w);
        assert_eq!(split_compound("gitblame", &known), Some(("git".into(), "blame".into())));
        assert_eq!(split_compound("cleaninstall", &known), Some(("clean".into(), "install".into())));
        assert_eq!(split_compound("blame", &known), None, "too short to be two");
        assert_eq!(split_compound("gitxyzzy", &known), None, "only one half known");
    }

    #[test]
    fn what_a_question_asks_for() {
        let t = |s: &str| words::tokens(s);
        assert_eq!(asks(&t("con quale tasto rinomino?")), Asks::Shortcut);
        assert_eq!(asks(&t("scorciatoia per formattare")), Asks::Shortcut);
        assert_eq!(asks(&t("shortcut for rename")), Asks::Shortcut);
        assert_eq!(asks(&t("cos'è il comando breve")), Asks::Definition);
        assert_eq!(asks(&t("cosa sono le intention")), Asks::Definition);
        assert_eq!(asks(&t("what is a short command")), Asks::Definition);
        assert_eq!(asks(&t("come rinomino un metodo")), Asks::HowTo);
    }

    #[test]
    fn key_combinations_are_found_in_a_line() {
        for (line, keys) in [
            ("Shift+F6 renames a symbol", Some("Shift+F6")),
            ("Press Ctrl+Alt+L to format.", Some("Ctrl+Alt+L")),
            ("F2 jumps to the next problem", Some("F2")),
            ("Use (Alt+Shift+K) to open it", Some("Alt+Shift+K")),
            ("⌘+K opens it on a Mac", Some("⌘+K")),
            ("The formatter keeps the style", None),
            ("Field F99 and a+b are not keys", None),
        ] {
            assert_eq!(key_combination(line).as_deref(), keys, "{line}");
        }
    }

    #[test]
    fn a_shortcut_question_is_answered_by_the_key() {
        use_docs(sample());
        let hits = search(&words::tokens("con quale tasto rinomino un simbolo?"), 3);
        assert_eq!(hits[0].title, "Rename", "{hits:?}");
        assert_eq!(hits[0].keys.as_deref(), Some("Shift+F6"));
        let hits = search(&words::tokens("scorciatoia per formattare"), 3);
        assert_eq!(hits[0].keys.as_deref(), Some("Ctrl+Alt+L"), "{hits:?}");
    }

    #[test]
    fn inflected_questions_find_the_same_section() {
        use_docs(sample());
        for q in ["come si rinomina un simbolo", "rinominando un simbolo", "come rinominare un simbolo?", "how do I rename a symbol?"] {
            let hits = search(&words::tokens(q), 3);
            assert_eq!(hits.first().map(|h| h.title.as_str()), Some("Rename"), "{q}: {hits:?}");
        }
    }

    #[test]
    fn a_definition_is_the_opening_sentence() {
        use_docs(sample());
        let hits = search(&words::tokens("cos'è il comando breve?"), 3);
        assert_eq!(hits[0].title, "The command field", "{hits:?}");
        assert!(hits[0].snippet.starts_with("Alt+Shift+K opens the field"), "{hits:?}");
    }

    #[test]
    fn questions_are_told_from_commands() {
        let t = |s: &str| words::tokens(s);
        assert!(is_question(&t("come rinomino un metodo?"), "come rinomino un metodo?"));
        assert!(is_question(&t("come rinomino un metodo"), "come rinomino un metodo"));
        assert!(is_question(&t("help formatter"), "help formatter"));
        assert!(is_question(&t("dove sono i comandi brevi"), "dove sono i comandi brevi"));
        assert!(!is_question(&t("lista messaggi bozza"), "lista messaggi bozza"));
        assert!(!is_question(&t("cosa"), "cosa"));
        assert!(!is_question(&t("help"), "help"), "the manual named with nothing to look for");
    }

    #[test]
    fn an_italian_question_finds_the_english_section() {
        use_docs(sample());
        let hits = search(&words::tokens("come rinomino un simbolo?"), 3);
        assert_eq!(hits.first().map(|h| h.title.as_str()), Some("Rename"), "{hits:?}");
        assert_eq!(hits[0].page_id, "refactoring");
        assert!(hits[0].snippet.contains("Shift+F6"));
        let hits = search(&words::tokens("come estraggo un'interfaccia"), 3);
        assert_eq!(hits.first().map(|h| h.title.as_str()), Some("Extract interface"), "{hits:?}");
        let hits = search(&words::tokens("help formattazione"), 3);
        assert_eq!(hits.first().map(|h| h.page.as_str()), Some("Formatter"), "{hits:?}");
    }

    #[test]
    fn the_engine_answers_a_question_from_the_manual_and_a_command_as_a_command() {
        use crate::habits::NoHabits;
        use crate::outcome::Outcome;
        use_docs(sample());
        let r = crate::engine::answer(&crate::decl::tests::sandbox(), "", 0, "come rinomino un simbolo?", &[], &NoHabits).unwrap();
        assert!(matches!(&r.outcome, Outcome::Docs { hits, .. } if hits[0].page_id == "refactoring"), "{:?}", r.outcome);
        let r = crate::engine::answer(&crate::decl::tests::sandbox(), "", 0, "lista messaggi bozza", &[], &NoHabits).unwrap();
        assert!(!matches!(r.outcome, Outcome::Docs { .. }));
        // `dove si usa X` asks for the usages, not for the manual
        let r = crate::engine::answer(&crate::decl::tests::sandbox(), "", 0, "dove si usa findByStatus", &[], &NoHabits).unwrap();
        assert!(matches!(&r.outcome, Outcome::Actions { hits, .. } if hits[0].id == "usages"), "{:?}", r.outcome);
    }

    #[test]
    fn nothing_matching_is_nothing() {
        use_docs(sample());
        assert!(search(&words::tokens("come cucino la pasta"), 3).is_empty());
        assert!(search(&words::tokens("come"), 3).is_empty());
    }

    #[test]
    fn a_word_is_matched_whole_or_as_the_start_of_a_longer_one() {
        assert_eq!(holds("renames a symbol", "rename"), 1);
        assert_eq!(holds("the key", "ke"), 0, "a short form only as a whole word");
        assert_eq!(holds("unrename", "rename"), 0);
    }
}
