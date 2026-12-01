//! The questions about the code that have a logic of their own: injections, scopes, JPA relations and native queries,
//! TODOs, Struts wiring, the endpoints that reach a method, the libraries' configuration and deprecations, the
//! profiler's recordings. Everything that is only *what there is, where, with what* is the generic layer's
//! ([`crate::project_query`]).

use super::{is, Lookup, ProfileFocus};
use crate::vocab::{ARTICLES, NEGATIONS};

type Words = [(String, String)];

const FIELDS: &[&str] = &["campi", "campo", "fields", "field", "attributi", "proprietà", "properties"];
const FIND_WORDS: &[&str] = &["trova", "trovami", "cerca", "mostra", "mostrami", "elenca", "quali", "dammi", "find", "show", "list", "which", "dove", "where", "chi"];
/// What says a thing is missing: the negations, and `missing` / `mancante`.
const NOT: &[&str] = &["missing", "mancante"];

fn asks(words: &Words) -> bool {
    words.first().is_some_and(|(_, l)| is(l, FIND_WORDS)) || words.iter().take(2).any(|(_, l)| is(l, &["quali", "which", "what"]))
}

fn has(words: &Words, list: &[&str]) -> bool {
    words.iter().any(|(_, l)| is(l, list))
}

fn negated(words: &Words) -> bool {
    has(words, NEGATIONS) || has(words, NOT)
}

/// The word (as written) after the first of `lead`, articles and `di` skipped.
fn after(words: &Words, lead: &[&str]) -> Option<String> {
    let at = words.iter().position(|(_, l)| is(l, lead))?;
    words[at + 1..].iter().find(|(_, l)| !is(l, ARTICLES) && !is(l, &["di", "del", "della", "dei", "of"])).map(|(raw, _)| raw.clone())
}

/// The questions read before the plain endpoint and form ones, which their words would also fit.
pub(super) fn read_early(words: &Words) -> Option<Lookup> {
    profile(words).or_else(|| deprecated(words)).or_else(|| reaching(words)).or_else(|| struts(words))
}

/// `colli di bottiglia`, `chi consuma più RAM`, `chi consuma CPU`, `chi alloca di più`, `lock contesi`, `pause del
/// GC`, `dove aspetta`, `cosa è peggiorato rispetto alla registrazione precedente` — about the last recording.
fn profile(words: &Words) -> Option<Lookup> {
    let low: Vec<&str> = words.iter().map(|(_, l)| l.as_str()).collect();
    let says = |list: &[&str]| low.iter().any(|w| list.contains(w));
    let context = says(&["profiler", "profilo", "profilazione", "registrazione", "recording", "profile", "jfr"]);
    let bottleneck = low.windows(2).any(|p| matches!(p, ["colli", "di"] | ["collo", "di"])) || says(&["bottleneck", "bottlenecks", "hotspot", "hotspots"]);
    let consumes = says(&["consuma", "consumano", "consumes", "uses", "occupa", "occupano", "alloca", "allocano", "allocates", "pesa", "pesano"]);
    let memory = says(&["ram", "memoria", "memory", "heap", "allocazioni", "allocations", "alloca", "allocano", "allocates", "oggetti", "objects"]);
    let cpu = says(&["cpu", "tempo", "time", "lento", "lenti", "lenta", "slow", "slowest", "caldi", "hot"]);
    let focus = if says(&["peggiorato", "peggiorati", "peggiorata", "regressioni", "regressions", "slower", "rallentato", "rallentati"]) && (context || says(&["rispetto", "than", "prima", "before"])) {
        ProfileFocus::Regressions
    } else if (consumes || context) && memory {
        ProfileFocus::Memory
    } else if says(&["lock", "locks", "contesi", "contesa", "contention", "monitor", "synchronized"]) && (context || consumes || says(&["contesi", "contesa", "contention"])) {
        ProfileFocus::Locks
    } else if says(&["gc", "garbage"]) && (context || says(&["pause", "pausa", "pauses", "ferma"])) {
        ProfileFocus::Gc
    } else if says(&["attese", "aspetta", "aspettano", "waits", "waiting", "waiting"]) && (context || says(&["dove", "where", "cosa", "what"])) {
        ProfileFocus::Waits
    } else if bottleneck || (context && says(&["analizza", "analyze", "analyse", "analisi", "diagnosi", "riassunto", "summary"])) {
        ProfileFocus::Summary
    } else if (consumes || context) && cpu {
        ProfileFocus::Cpu
    } else if context && asks(words) {
        ProfileFocus::Summary
    } else {
        return None;
    };
    Some(Lookup::Profile { focus })
}

/// The rest — after the generic layer and the forms, whose questions name fields too (`form con campo data`).
pub(super) fn read_late(words: &Words) -> Option<Lookup> {
    properties(words).or_else(|| injected(words)).or_else(|| scoped(words)).or_else(|| jpa(words)).or_else(|| todos(words))
}

/// `quali endpoint arrivano a OrderRepository.delete`, `endpoint che chiamano OrderService`, `endpoints reaching X`.
fn reaching(words: &Words) -> Option<Lookup> {
    if !has(words, &["endpoint", "endpoints", "api", "rotte", "routes"]) {
        return None;
    }
    let target = after(words, &["arrivano", "arriva", "raggiungono", "chiamano", "usano", "reaching", "reach", "call", "calls", "use", "touch", "toccano"])
        .map(|t| t.trim_start_matches(|c: char| !c.is_alphanumeric()).to_string())?;
    Some(Lookup::Reaching { target })
}

fn struts(words: &Words) -> Option<Lookup> {
    // `quali jsp usano OrdineForm`
    if has(words, &["jsp", "jsps", "pagine", "pages"]) && has(words, &["usano", "usa", "use", "uses", "inviano", "submit"]) {
        let form = words.iter().rev().find(|(raw, l)| raw.chars().next().is_some_and(|c| c.is_alphabetic()) && !is(l, &["usano", "usa", "use", "uses", "inviano", "submit", "jsp", "jsps", "pagine", "pages", "quali", "which", "il", "lo", "la", "form", "the"])).map(|(raw, _)| raw.clone())?;
        return Some(Lookup::StrutsJsps { form });
    }
    // `campi del form OrdineForm senza validazione`, `proprietà senza validazione`
    if has(words, &["validazione", "validazioni", "validation", "validati", "validated", "convalida"]) && negated(words) && (has(words, FIELDS) || has(words, &["form", "forms"])) {
        let form = after(words, &["form"]).filter(|f| !is(&f.to_lowercase(), NEGATIONS) && !is(&f.to_lowercase(), NOT));
        return Some(Lookup::StrutsUnvalidated { form });
    }
    // `action senza forward`
    if has(words, &["action", "actions", "azioni"]) && negated(words) && has(words, &["forward", "forwards", "result", "results"]) {
        return Some(Lookup::StrutsBareActions);
    }
    None
}

/// `dove viene iniettato OrderService`, `chi inietta OrderService`, `where is OrderService injected`.
fn injected(words: &Words) -> Option<Lookup> {
    let lead = &["iniettato", "iniettata", "iniettati", "inietta", "iniettano", "injected", "injects", "inject", "autowired"];
    if !has(words, lead) {
        return None;
    }
    let of_type = words.iter().find(|(raw, l)| raw.chars().next().is_some_and(char::is_uppercase) && !is(l, lead)).map(|(raw, _)| raw.clone())?;
    Some(Lookup::Injected { of_type })
}

const LIBRARIES: &[&str] = &["librerie", "libreria", "libraries", "library", "jar", "dipendenze", "dependencies"];

/// `metodi deprecati usati`, `api deprecate`, `cosa uso di deprecato`, `deprecated usages`, `deprecati di commons-lang`.
fn deprecated(words: &Words) -> Option<Lookup> {
    if !has(words, &["deprecati", "deprecato", "deprecate", "deprecata", "deprecated", "deprecations", "obsoleti", "obsolete"]) {
        return None;
    }
    // `di commons-lang`, `della libreria utils`: a word with a dash or after `libreria`
    let library = words
        .iter()
        .find(|(raw, _)| raw.contains('-') && raw.len() > 2)
        .map(|(raw, _)| raw.clone())
        .or_else(|| after(words, &["libreria", "library"]));
    Some(Lookup::Deprecated { library })
}

/// `trova le property`, `property che contengono timeout`, `chiavi di configurazione con mail`, `property delle
/// librerie`, `config keys containing url`.
fn properties(words: &Words) -> Option<Lookup> {
    let named = has(words, &["property", "properties", "proprietà", "proprieta", "chiavi", "keys", "configurazione", "configuration", "config", "settings"]);
    let config = has(words, &["configurazione", "configuration", "config", "application", "chiavi", "keys", "prefisso", "prefix", "contengono", "containing", "contiene", "contains"])
        || has(words, LIBRARIES)
        || words.first().is_some_and(|(_, l)| is(l, &["property", "properties"]));
    if !named || !config || has(words, &["form", "forms", "endpoint", "endpoints"]) || words.iter().any(|(raw, _)| raw.starts_with('@')) {
        return None;
    }
    let word = after(words, &["contengono", "contiene", "containing", "contains", "prefisso", "prefix", "con", "with", "su", "about", "per"])
        .filter(|w| !is(&w.to_lowercase(), LIBRARIES) && !is(&w.to_lowercase(), &["configurazione", "configuration", "prefisso", "prefix"]));
    Some(Lookup::Properties { word, libraries_only: has(words, LIBRARIES) })
}

/// `bean con scope prototype`, `beans with scope request`.
fn scoped(words: &Words) -> Option<Lookup> {
    let scope = after(words, &["scope"])?;
    Some(Lookup::Scoped { scope: scope.trim_matches('"').to_lowercase() })
}

/// `relazioni eager`, `fetch eager`; `query native che toccano ORDINI`, `native queries on orders`.
fn jpa(words: &Words) -> Option<Lookup> {
    if has(words, &["eager"]) {
        return Some(Lookup::EagerRelations);
    }
    if has(words, &["native", "nativa", "nativi", "nativo"]) && has(words, &["query", "queries", "sql"]) {
        let table = after(words, &["toccano", "tocca", "su", "sulla", "on", "touching", "touch", "di", "della", "of", "in"]).filter(|t| !is(&t.to_lowercase(), &["query", "native"]));
        return Some(Lookup::NativeQueries { table });
    }
    None
}

/// `file con più todo`, `trova i todo`, `files with most todos`.
fn todos(words: &Words) -> Option<Lookup> {
    // a ranking, not a search: `cerca nei file TODO` looks for the word, `file con più todo` counts them
    (has(words, &["todo", "todos", "fixme"]) && has(words, &["più", "most", "quanti", "molti", "many"])).then_some(Lookup::Todos)
}

/// What a code question was read as, in words.
pub(super) fn said(lookup: &Lookup) -> String {
    match lookup {
        Lookup::Injected { of_type } => format!("dove viene iniettato {of_type}"),
        Lookup::Scoped { scope } => format!("bean con scope {scope}"),
        Lookup::EagerRelations => "le relazioni JPA caricate eager".into(),
        Lookup::NativeQueries { table } => match table {
            Some(t) => format!("le query native su {t}"),
            None => "le query native".into(),
        },
        Lookup::Todos => "i file con più TODO".into(),
        Lookup::StrutsJsps { form } => format!("le JSP che inviano {form}"),
        Lookup::StrutsUnvalidated { form } => format!("i campi senza validazione{}", form.as_deref().map(|f| format!(" di {f}")).unwrap_or_default()),
        Lookup::StrutsBareActions => "le action senza forward".into(),
        Lookup::Reaching { target } => format!("gli endpoint che arrivano a {target}"),
        Lookup::Properties { word, libraries_only } => format!(
            "le property{}{}",
            word.as_deref().map(|w| format!(" con «{w}»")).unwrap_or_default(),
            if *libraries_only { " delle librerie" } else { "" }
        ),
        Lookup::Deprecated { library } => format!("le API deprecate usate{}", library.as_deref().map(|l| format!(" di {l}")).unwrap_or_default()),
        Lookup::Profile { focus } => match focus {
            ProfileFocus::Summary => "i colli di bottiglia dell’ultima registrazione del profiler",
            ProfileFocus::Cpu => "chi consuma più CPU nell’ultima registrazione",
            ProfileFocus::Memory => "chi alloca più memoria nell’ultima registrazione",
            ProfileFocus::Locks => "i lock più contesi nell’ultima registrazione",
            ProfileFocus::Gc => "le pause del GC nell’ultima registrazione",
            ProfileFocus::Waits => "dove l’applicazione aspetta, nell’ultima registrazione",
            ProfileFocus::Regressions => "cosa è peggiorato rispetto alla registrazione precedente",
        }
        .into(),
        Lookup::Query { .. } | Lookup::Forms { .. } | Lookup::History { .. } | Lookup::Introduced { .. } => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    fn lookup(text: &str) -> Lookup {
        match read(text) {
            Some(Outcome::Lookup { lookup, .. }) => lookup,
            other => panic!("`{text}` → {other:?}"),
        }
    }

    /// The filters the generic layer read a question with.
    fn filters(text: &str) -> (crate::project_query::Entity, Vec<crate::project_query::Filter>) {
        match lookup(text) {
            Lookup::Query { query } => (query.entity, query.filters),
            other => panic!("`{text}` → {other:?}"),
        }
    }

    #[test]
    fn endpoints_lacking_an_annotation() {
        use crate::project_query::Filter;
        let without = |a: &str| Filter::Annotated { name: a.into() }.not();
        assert_eq!(filters("trova gli endpoint senza @PreAuthorize").1, vec![without("PreAuthorize")]);
        assert_eq!(filters("endpoint POST senza @Valid").1, vec![Filter::Http { method: "POST".into() }, without("Valid")]);
    }

    /// What the members question used to read, now the generic layer's: the same sentences, the same meaning.
    #[test]
    fn members_by_what_they_carry() {
        use crate::project_query::{Cmp, Entity, Filter, Kind, Measure, Modifier, Role};
        assert_eq!(
            filters("trova i metodi privati con @Transactional"),
            (Entity::Methods, vec![Filter::Modifier { modifier: Modifier::Private }, Filter::Annotated { name: "Transactional".into() }])
        );
        assert_eq!(
            filters("metodi più lunghi di 80 righe nei service").1,
            vec![Filter::Measure { measure: Measure::Lines, cmp: Cmp::Gt, n: 80 }, Filter::Role { role: Role::Service }]
        );
        assert_eq!(filters("trova i campi con @Autowired"), (Entity::Fields, vec![Filter::Annotated { name: "Autowired".into() }]));
        assert_eq!(filters("campi di tipo Date"), (Entity::Fields, vec![Filter::OfType { name: "Date".into() }]));
        assert_eq!(
            filters("classi senza @Service nei service").1,
            vec![Filter::Kinds { kinds: vec![Kind::Class] }, Filter::Annotated { name: "Service".into() }.not(), Filter::Role { role: Role::Service }]
        );
    }

    #[test]
    fn spring_jpa_and_the_rest() {
        use crate::project_query::{Entity, Facet, Filter, Role};
        assert_eq!(lookup("dove viene iniettato OrderService"), Lookup::Injected { of_type: "OrderService".into() });
        assert_eq!(lookup("bean con scope prototype"), Lookup::Scoped { scope: "prototype".into() });
        assert_eq!(filters("service senza test"), (Entity::Types, vec![Filter::Role { role: Role::Service }, Filter::Has { facet: Facet::Tests }.not()]));
        assert_eq!(lookup("trova le relazioni eager"), Lookup::EagerRelations);
        assert_eq!(lookup("query native che toccano ORDINI"), Lookup::NativeQueries { table: Some("ORDINI".into()) });
        assert_eq!(lookup("file con più todo"), Lookup::Todos);
    }

    #[test]
    fn struts_wiring() {
        assert_eq!(lookup("quali jsp usano OrdineForm"), Lookup::StrutsJsps { form: "OrdineForm".into() });
        assert_eq!(lookup("campi del form ordineForm senza validazione"), Lookup::StrutsUnvalidated { form: Some("ordineForm".into()) });
        assert_eq!(lookup("trova le action senza forward"), Lookup::StrutsBareActions);
    }

    #[test]
    fn endpoints_that_reach_a_method() {
        assert_eq!(lookup("quali endpoint arrivano a OrderRepository.delete"), Lookup::Reaching { target: "OrderRepository.delete".into() });
        assert_eq!(lookup("endpoint che chiamano OrderService"), Lookup::Reaching { target: "OrderService".into() });
    }

    #[test]
    fn beans_properties_and_deprecations() {
        use crate::project_query::{Entity, Filter};
        assert_eq!(filters("trova i bean di tipo DataSource"), (Entity::Beans, vec![Filter::OfType { name: "DataSource".into() }]));
        assert_eq!(filters("bean delle librerie"), (Entity::Beans, vec![Filter::Library]));
        assert_eq!(lookup("bean con scope prototype"), Lookup::Scoped { scope: "prototype".into() }, "a scope is its own question");
        assert_eq!(lookup("trova le property che contengono timeout"), Lookup::Properties { word: Some("timeout".into()), libraries_only: false });
        assert_eq!(lookup("property delle librerie"), Lookup::Properties { word: None, libraries_only: true });
        assert_eq!(lookup("trova i metodi deprecati usati"), Lookup::Deprecated { library: None });
        assert_eq!(lookup("api deprecate di commons-lang"), Lookup::Deprecated { library: Some("commons-lang".into()) });
        assert_eq!(filters("trova i campi di tipo Date").0, Entity::Fields, "fields stay fields");
    }

    #[test]
    fn questions_about_the_last_recording() {
        let focus = |t: &str| match lookup(t) {
            Lookup::Profile { focus } => focus,
            other => panic!("`{t}` → {other:?}"),
        };
        assert_eq!(focus("quali sono i colli di bottiglia"), ProfileFocus::Summary);
        assert_eq!(focus("chi consuma più RAM"), ProfileFocus::Memory);
        assert_eq!(focus("chi alloca più memoria"), ProfileFocus::Memory);
        assert_eq!(focus("chi consuma più CPU"), ProfileFocus::Cpu);
        assert_eq!(focus("trova i lock contesi"), ProfileFocus::Locks);
        assert_eq!(focus("pause del GC nel profilo"), ProfileFocus::Gc);
        assert_eq!(focus("dove aspetta l'applicazione"), ProfileFocus::Waits);
        assert_eq!(focus("cosa è peggiorato rispetto alla registrazione precedente"), ProfileFocus::Regressions);
        assert_eq!(focus("analizza il profilo"), ProfileFocus::Summary);
    }

    #[test]
    fn code_is_still_left_alone() {
        assert!(read("metodi").is_none());
        assert!(read("trova ordini con stato aperto").is_none());
        assert!(read("aggiungi un campo di tipo Date").is_none());
    }
}
