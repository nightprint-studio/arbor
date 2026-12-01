//! Questions about the project that only its index can answer, read here and answered by the backend:
//!
//! - the project's structure, by the generic layer ([`crate::project_query`]): what there is (classes, interfaces, enums,
//!   methods, fields, endpoints, beans, files, folders, packages), counted, listed, grouped, filtered by place,
//!   annotation, name, supertype, modifier, what it has or lacks — `quante interfacce nel package service`, `metodi
//!   pubblici senza javadoc`, `endpoint POST senza @PreAuthorize`, `conta i file .jsp in webapp`;
//! - forms (Struts form beans, `ActionForm`s, JSP forms): `trovami i form con parametro codiceFiscale`, `form di tipo
//!   OrdineForm`, `form con campo data di tipo Date`, `forms with property name`;
//! - git history: `trova i commit dove è stato modificato calcolaTotale`, `chi ha modificato OrderService`, `storia di
//!   pom.xml`, `commits that changed findByStatus`;
//! - and what has a logic of its own ([`code`]): injections, scopes, JPA, TODOs, Struts wiring, reachability, the
//!   libraries' configuration and deprecations, the profiler's recordings.
//!
//! The reading is pure: it gives a [`Lookup`]; what it finds is the backend's, which has the code, the index and the
//! files.

use serde::{Deserialize, Serialize};

mod code;

use crate::outcome::{reason, Outcome};
use crate::project_query::ProjectQuery;

/// A question for the index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Lookup {
    /// A question about the project's structure, read by the generic layer.
    Query { query: ProjectQuery },
    Forms {
        property: Option<String>,
        of_type: Option<String>,
    },
    /// The commits that changed `target`: a file, a class, a method (`Class.method` or a method of the open file).
    History {
        target: String,
        /// Only one author's commits (part of the name): `commit di Mario su OrderService`.
        #[serde(default)]
        author: Option<String>,
        /// Only the last days: `la settimana scorsa`, `negli ultimi 30 giorni`.
        #[serde(default)]
        days: Option<u32>,
    },
    /// The commits that added or removed a name — where it came in: `quando è stato aggiunto il campo codiceFiscale`.
    Introduced { target: String },
    /// Where a type is injected: fields and constructor parameters of that type.
    Injected { of_type: String },
    /// Beans of a scope: `@Scope("prototype")` on a class or a `@Bean` method.
    Scoped { scope: String },
    /// JPA relations fetched eagerly — `FetchType.EAGER`, or a `@ManyToOne` / `@OneToOne` left at its eager default.
    EagerRelations,
    /// Native queries, of a table when one is named.
    NativeQueries { table: Option<String> },
    /// Files with the most `TODO` / `FIXME`.
    Todos,
    /// Struts: the JSPs that submit a form bean (by its name or type).
    StrutsJsps { form: String },
    /// Struts: form properties no `validation.xml` rule checks, of one form or all.
    StrutsUnvalidated { form: Option<String> },
    /// Struts: actions with no `<forward>` and no `input`.
    StrutsBareActions,
    /// The endpoints whose handler reaches `target` (`OrderRepository.delete`, `OrderRepository`) through the
    /// classes it uses.
    Reaching { target: String },
    /// The configuration keys that exist — set in the project's and its own libraries' property files, bound by
    /// `@ConfigurationProperties`, read by `@Value` — with a word or a prefix: `property che contengono timeout`.
    Properties {
        word: Option<String>,
        libraries_only: bool,
    },
    /// The deprecated classes and methods of the libraries the project uses, of one library when named.
    Deprecated { library: Option<String> },
    /// What the last profiler recording says: the bottlenecks, who uses the CPU, who allocates memory, lock
    /// contention, GC pauses, waits — or what got slower since the recording before.
    Profile { focus: ProfileFocus },
}

/// What a [`Lookup::Profile`] looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileFocus {
    /// The diagnosis: what stands out, whatever it is.
    Summary,
    Cpu,
    Memory,
    Locks,
    Gc,
    Waits,
    /// Slower than in the recording before.
    Regressions,
}

/// Words that ask to see what there is, and the place questions (`dove`, `where`) the history readers take too.
const FIND: &[&str] = &["trova", "trovami", "cerca", "cercami", "mostra", "mostrami", "elenca", "elencami", "lista", "quali", "dammi", "find", "show", "list", "which", "search", "get", "dove", "where"];
const FORM: &[&str] = &["form", "forms", "formbean", "formbeans", "actionform", "actionforms", "moduli", "modulo"];
const PARAM: &[&str] = &["parametro", "parametri", "param", "params", "parameter", "parameters", "campo", "campi", "field", "fields", "proprietà", "proprieta", "property", "properties", "attributo", "attributi"];
const TYPE: &[&str] = &["tipo", "type"];
/// The glue of a relative clause (`che hanno`, `that have`): with the articles and the prepositions every reader shares,
/// the words a value is never.
const RELATIVE: &[&str] = &["che", "hanno", "ha", "have", "has", "that"];

fn filler(w: &str) -> bool {
    is(w, crate::vocab::ARTICLES) || is(w, crate::vocab::PREPOSITIONS) || is(w, RELATIVE)
}
const CHANGED: &[&str] = &["modificato", "modificata", "modificati", "cambiato", "cambiata", "toccato", "toccata", "toccano", "toccato", "changed", "modified", "touched", "touch", "modifiche"];
const COMMIT: &[&str] = &["commit", "commits", "storia", "history", "cronologia"];

/// The words as written (case kept) and folded to compare.
fn split(text: &str) -> Vec<(String, String)> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '?' | '!' | '\'' | '’'))
        .filter(|w| !w.is_empty())
        .map(|w| (w.to_string(), w.to_lowercase()))
        .collect()
}

fn is(w: &str, list: &[&str]) -> bool {
    list.contains(&w)
}

/// The first word (as written) after the first of `lead`, fillers skipped — and stopping at a word of `stop`.
fn after(words: &[(String, String)], lead: &[&str], stop: &[&str]) -> Option<String> {
    let at = words.iter().position(|(_, l)| is(l, lead))?;
    words[at + 1..].iter().take_while(|(_, l)| !is(l, stop)).find(|(_, l)| !filler(l)).map(|(raw, _)| raw.trim_start_matches('@').to_string())
}

/// The question, if the command is one. `None` lets the rest of the reader have it.
///
/// The readers with a logic of their own go first: their words (`commit`, `profiler`, `deprecati`, `jsp … usano`) are
/// words the generic layer does not know, so it would refuse them anyway — and asking them first keeps a question of
/// theirs theirs. Then the generic layer, then forms and the rest.
pub fn read(text: &str) -> Option<Outcome> {
    let words = split(text);
    let mut why = Vec::new();
    let lookup = history(&words)
        .or_else(|| code::read_early(&words))
        .or_else(|| {
            let reading = crate::project_query::read_with(text)?;
            why.extend(reading.corrected.iter().map(|(from, to)| reason(format!("«{from}» letto come «{to}»"), 0.9)));
            Some(Lookup::Query { query: reading.query })
        })
        .or_else(|| forms(&words))
        .or_else(|| code::read_late(&words))?;
    why.insert(0, reason(format!("una domanda sul progetto: {}", said(&lookup)), 0.9));
    Some(Outcome::Lookup { lookup, why })
}

fn asks(words: &[(String, String)]) -> bool {
    words.first().is_some_and(|(_, l)| is(l, FIND)) || words.iter().take(2).any(|(_, l)| is(l, &["quali", "which", "what"]))
}

fn forms(words: &[(String, String)]) -> Option<Lookup> {
    let named = words.iter().any(|(_, l)| is(l, FORM));
    if !named || !(asks(words) || words.first().is_some_and(|(_, l)| is(l, FORM))) {
        return None;
    }
    let property = after(words, PARAM, TYPE).filter(|p| !is(&p.to_lowercase(), TYPE));
    let of_type = after(words, TYPE, &[]);
    Some(Lookup::Forms { property, of_type })
}

const ADDED: &[&str] = &["aggiunto", "aggiunta", "aggiunti", "introdotto", "introdotta", "comparso", "comparsa", "apparso", "nato", "added", "introduced", "appeared"];
/// Words of a history question that are never what it is about.
const QUESTION: &[&str] = &["dove", "where", "chi", "who", "è", "e", "stato", "stata", "stati", "was", "were", "been", "sono", "ha", "quando", "when", "in", "che", "quale", "which", "campo", "metodo", "classe", "file", "field", "method", "class", "fatti", "fatte", "fatto", "made"];

/// The period a question narrows to, in days, and the words it took: `la settimana scorsa` → 14 (the week before and
/// this one), `negli ultimi 30 giorni` → 30, `oggi` → 1.
fn period(text: &str) -> Option<(u32, Vec<String>)> {
    use arbor_phrase::prelude::{read_time_span, tokenize, TimeSpan, TimeUnit};
    let tokens = tokenize(text, false);
    let days = |unit: TimeUnit| match unit {
        TimeUnit::Minute | TimeUnit::Hour | TimeUnit::Day => 1,
        TimeUnit::Week => 7,
        TimeUnit::Month => 31,
        TimeUnit::Year => 366,
    };
    (0..tokens.len()).find_map(|at| {
        let (span, used) = read_time_span(&tokens, at)?;
        let n = match span {
            TimeSpan::Last { n, unit } => n * days(unit),
            TimeSpan::Current { unit } => days(unit),
            TimeSpan::Previous { unit } => 2 * days(unit),
            _ => return None,
        };
        Some((n, tokens[at..at + used].iter().map(|t| t.norm.clone()).collect()))
    })
}

fn history(words: &[(String, String)]) -> Option<Lookup> {
    let low: Vec<&str> = words.iter().map(|(_, l)| l.as_str()).collect();
    let about_commits = low.iter().any(|w| is(w, COMMIT));
    let changed = low.iter().any(|w| is(w, CHANGED));
    let added = low.iter().any(|w| is(w, ADDED)) && (low.contains(&"quando") || low.contains(&"when") || low.contains(&"chi") || low.contains(&"who") || about_commits);
    let who = low.windows(2).any(|p| matches!(p, ["chi", "ha"] | ["who", "changed"] | ["who", "modified"]));
    if !(added || about_commits && (changed || asks(words) || low.first() == Some(&"storia")) || who && changed) {
        return None;
    }
    let text: String = words.iter().map(|(raw, _)| raw.as_str()).collect::<Vec<_>>().join(" ");
    let (days, period_words) = period(&text).map_or((None, Vec::new()), |(d, w)| (Some(d), w));
    // `commit di Mario`, `fatti da Mario`, `by Mario`: a capitalised name after `di` / `da` / `by`
    let author = words.windows(2).enumerate().find_map(|(i, p)| {
        let lead = is(&p[0].1, &["da", "by"]) || (p[0].1 == "di" && i > 0 && is(&words[i - 1].1, &["commit", "commits", "modifiche", "fatti", "fatte"]));
        (lead && p[1].0.chars().next().is_some_and(char::is_uppercase)).then(|| p[1].0.clone())
    });
    // the target: the last word that is none of the question's, the period's or the author's
    let target = words
        .iter()
        .rev()
        .find(|(raw, l)| {
            !filler(l) && !is(l, CHANGED) && !is(l, COMMIT) && !is(l, FIND) && !is(l, ADDED) && !is(l, QUESTION)
                && !period_words.contains(l) && author.as_deref() != Some(raw.as_str())
        })
        .map(|(raw, _)| raw.trim_matches(|c: char| matches!(c, '`' | '"' | '«' | '»')).to_string())?;
    if added {
        return Some(Lookup::Introduced { target });
    }
    Some(Lookup::History { target, author, days })
}

fn said(lookup: &Lookup) -> String {
    match lookup {
        Lookup::Query { query } => crate::project_query::understood(query),
        Lookup::Forms { property, of_type } => {
            let mut s = String::from("form");
            if let Some(p) = property { s += &format!(" con proprietà «{p}»"); }
            if let Some(t) = of_type { s += &format!(" di tipo {t}"); }
            s
        }
        Lookup::History { target, author, days } => format!(
            "i commit che hanno modificato «{target}»{}{}",
            author.as_deref().map(|a| format!(" di {a}")).unwrap_or_default(),
            days.map(|d| format!(" negli ultimi {d} giorni")).unwrap_or_default()
        ),
        Lookup::Introduced { target } => format!("dove è comparso «{target}»"),
        other => code::said(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(text: &str) -> Lookup {
        match read(text) {
            Some(Outcome::Lookup { lookup, .. }) => lookup,
            other => panic!("`{text}` → {other:?}"),
        }
    }

    /// What the generic layer read a question as.
    fn query(text: &str) -> crate::project_query::ProjectQuery {
        match lookup(text) {
            Lookup::Query { query } => query,
            other => panic!("`{text}` → {other:?}"),
        }
    }

    #[test]
    fn endpoints_by_parameter_type_annotation_method_path() {
        use crate::project_query::{Entity, Filter};
        let q = query("trovami gli endpoint con parametro idCliente");
        assert_eq!((q.entity, q.filters), (Entity::Endpoints, vec![Filter::Param { name: Some("idCliente".into()), of_type: None }]));
        assert_eq!(query("endpoint con parametro di tipo Long").filters, vec![Filter::Param { name: None, of_type: Some("Long".into()) }]);
        assert_eq!(query("trova endpoint con annotation @PreAuthorize").filters, vec![Filter::Annotated { name: "PreAuthorize".into() }]);
        assert_eq!(query("mostra gli endpoint POST su /ordini").filters, vec![Filter::Http { method: "POST".into() }, Filter::Path { text: "/ordini".into() }]);
        assert_eq!(query("find endpoints with param id").filters, vec![Filter::Param { name: Some("id".into()), of_type: None }]);
    }

    #[test]
    fn a_question_about_the_structure_says_what_it_understood() {
        match read("quante interfacie nel package service") {
            Some(Outcome::Lookup { why, .. }) => {
                assert_eq!(why[0].text, "una domanda sul progetto: conta: interfacce nel package service");
                assert!(why.iter().any(|w| w.text == "«interfacie» letto come «interfacce»"), "{why:?}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn forms_by_property_or_type() {
        assert_eq!(lookup("trovami i form con parametro codiceFiscale"), Lookup::Forms { property: Some("codiceFiscale".into()), of_type: None });
        assert_eq!(lookup("trova i form di tipo OrdineForm"), Lookup::Forms { property: None, of_type: Some("OrdineForm".into()) });
        assert_eq!(lookup("form con campo data di tipo Date"), Lookup::Forms { property: Some("data".into()), of_type: Some("Date".into()) });
    }

    #[test]
    fn commits_that_changed_something() {
        assert_eq!(lookup("trova i commit dove è stato modificato calcolaTotale"), Lookup::History { target: "calcolaTotale".into(), author: None, days: None });
        assert_eq!(lookup("chi ha modificato OrderService"), Lookup::History { target: "OrderService".into(), author: None, days: None });
        assert_eq!(lookup("storia di pom.xml"), Lookup::History { target: "pom.xml".into(), author: None, days: None });
        assert_eq!(
            lookup("trova i commit di Mario su OrderService la settimana scorsa"),
            Lookup::History { target: "OrderService".into(), author: Some("Mario".into()), days: Some(14) }
        );
        assert_eq!(lookup("chi ha modificato calcolaTotale negli ultimi 30 giorni"), Lookup::History { target: "calcolaTotale".into(), author: None, days: Some(30) });
        assert_eq!(lookup("quando è stato aggiunto il campo codiceFiscale"), Lookup::Introduced { target: "codiceFiscale".into() });
        assert_eq!(lookup("chi ha introdotto findByStatus"), Lookup::Introduced { target: "findByStatus".into() });
    }

    #[test]
    fn code_is_left_alone() {
        assert!(read("trova ordini attivi").is_none());
        assert!(read("lista clienti per città").is_none());
        assert!(read("form.setNome(nome)").is_none());
    }
}
