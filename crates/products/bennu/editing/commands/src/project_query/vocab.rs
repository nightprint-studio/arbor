//! The words of the project's structure, Italian and English, in their forms: what a question can be about (`classi`,
//! `interfacce`, `metodi`, `file`), the roles a type plays (`service`, `controller`), modifiers, what a declaration has or
//! lacks, what can be measured, what a count is grouped by. Every reader that speaks of the project's structure reads
//! these lists — the lookups, the questions, the hints — so a word added here is understood everywhere.
//!
//! Keys are folded (lower case, no accents): [`lookup`] compares a word folded the same way, and reads a typo as the one
//! word of a table it is near.

use super::model::{Entity, Facet, GroupKey, Kind, Measure, Modifier, Role};

/// The nouns a question is about.
pub(crate) const ENTITIES: &[(&str, (Entity, Option<Kind>))] = &[
    ("classe", (Entity::Types, Some(Kind::Class))), ("classi", (Entity::Types, Some(Kind::Class))), ("class", (Entity::Types, Some(Kind::Class))),
    ("classes", (Entity::Types, Some(Kind::Class))),
    ("interfaccia", (Entity::Types, Some(Kind::Interface))), ("interfacce", (Entity::Types, Some(Kind::Interface))),
    ("interfaccie", (Entity::Types, Some(Kind::Interface))), ("interface", (Entity::Types, Some(Kind::Interface))),
    ("interfaces", (Entity::Types, Some(Kind::Interface))),
    ("enum", (Entity::Types, Some(Kind::Enum))), ("enums", (Entity::Types, Some(Kind::Enum))), ("enumerazione", (Entity::Types, Some(Kind::Enum))),
    ("enumerazioni", (Entity::Types, Some(Kind::Enum))), ("enumeration", (Entity::Types, Some(Kind::Enum))), ("enumerations", (Entity::Types, Some(Kind::Enum))),
    ("enumerati", (Entity::Types, Some(Kind::Enum))), ("enumerativi", (Entity::Types, Some(Kind::Enum))),
    ("record", (Entity::Types, Some(Kind::Record))), ("records", (Entity::Types, Some(Kind::Record))),
    ("annotazioni", (Entity::Types, Some(Kind::Annotation))), ("annotations", (Entity::Types, Some(Kind::Annotation))),
    ("tipi", (Entity::Types, None)), ("types", (Entity::Types, None)),
    ("metodo", (Entity::Methods, None)), ("metodi", (Entity::Methods, None)), ("method", (Entity::Methods, None)), ("methods", (Entity::Methods, None)),
    ("funzioni", (Entity::Methods, None)), ("functions", (Entity::Methods, None)),
    ("costruttore", (Entity::Constructors, None)), ("costruttori", (Entity::Constructors, None)), ("constructor", (Entity::Constructors, None)),
    ("constructors", (Entity::Constructors, None)),
    ("campo", (Entity::Fields, None)), ("campi", (Entity::Fields, None)), ("field", (Entity::Fields, None)), ("fields", (Entity::Fields, None)),
    ("attributo", (Entity::Fields, None)), ("attributi", (Entity::Fields, None)), ("attribute", (Entity::Fields, None)), ("attributes", (Entity::Fields, None)),
    ("costante", (Entity::Constants, None)), ("costanti", (Entity::Constants, None)), ("constant", (Entity::Constants, None)),
    ("constants", (Entity::Constants, None)), ("valori", (Entity::Constants, None)), ("values", (Entity::Constants, None)),
    ("endpoint", (Entity::Endpoints, None)), ("endpoints", (Entity::Endpoints, None)), ("api", (Entity::Endpoints, None)), ("apis", (Entity::Endpoints, None)),
    ("rotta", (Entity::Endpoints, None)), ("rotte", (Entity::Endpoints, None)), ("route", (Entity::Endpoints, None)), ("routes", (Entity::Endpoints, None)),
    ("mapping", (Entity::Endpoints, None)), ("mappings", (Entity::Endpoints, None)),
    ("bean", (Entity::Beans, None)), ("beans", (Entity::Beans, None)),
    ("file", (Entity::Files, None)), ("files", (Entity::Files, None)), ("sorgenti", (Entity::Files, None)), ("sources", (Entity::Files, None)),
    ("cartella", (Entity::Folders, None)), ("cartelle", (Entity::Folders, None)), ("folder", (Entity::Folders, None)), ("folders", (Entity::Folders, None)),
    ("directory", (Entity::Folders, None)), ("directories", (Entity::Folders, None)), ("dir", (Entity::Folders, None)), ("dirs", (Entity::Folders, None)),
    ("package", (Entity::Packages, None)), ("packages", (Entity::Packages, None)), ("pacchetto", (Entity::Packages, None)), ("pacchetti", (Entity::Packages, None)),
];

/// The roles a type plays, said as nouns (`i service`, `nei controller`).
pub(crate) const ROLES: &[(&str, Role)] = &[
    ("service", Role::Service), ("services", Role::Service), ("servizio", Role::Service), ("servizi", Role::Service),
    ("controller", Role::Controller), ("controllers", Role::Controller), ("resource", Role::Controller), ("resources", Role::Controller),
    ("repository", Role::Repository), ("repositories", Role::Repository), ("repo", Role::Repository), ("repos", Role::Repository),
    ("dao", Role::Dao), ("daos", Role::Dao),
    ("mapper", Role::Mapper), ("mappers", Role::Mapper),
    ("entita", Role::Entity), ("entity", Role::Entity), ("entities", Role::Entity),
    ("dto", Role::Dto), ("dtos", Role::Dto),
    ("configurazione", Role::Config), ("configurazioni", Role::Config), ("config", Role::Config), ("configuration", Role::Config), ("configurations", Role::Config),
    ("componente", Role::Component), ("componenti", Role::Component), ("component", Role::Component), ("components", Role::Component),
    ("eccezione", Role::Exception), ("eccezioni", Role::Exception), ("exception", Role::Exception), ("exceptions", Role::Exception),
    ("action", Role::Action), ("actions", Role::Action),
    ("util", Role::Util), ("utils", Role::Util), ("utility", Role::Util), ("utilities", Role::Util), ("utilita", Role::Util),
];

/// Modifiers, in every form an adjective takes.
pub(crate) const MODIFIERS: &[(&str, Modifier)] = &[
    ("pubblico", Modifier::Public), ("pubblica", Modifier::Public), ("pubblici", Modifier::Public), ("pubbliche", Modifier::Public), ("public", Modifier::Public),
    ("privato", Modifier::Private), ("privata", Modifier::Private), ("privati", Modifier::Private), ("private", Modifier::Private),
    ("protetto", Modifier::Protected), ("protetta", Modifier::Protected), ("protetti", Modifier::Protected), ("protette", Modifier::Protected),
    ("protected", Modifier::Protected),
    ("statico", Modifier::Static), ("statica", Modifier::Static), ("statici", Modifier::Static), ("statiche", Modifier::Static), ("static", Modifier::Static),
    ("astratto", Modifier::Abstract), ("astratta", Modifier::Abstract), ("astratti", Modifier::Abstract), ("astratte", Modifier::Abstract),
    ("abstract", Modifier::Abstract),
    ("final", Modifier::Final), ("finale", Modifier::Final), ("finali", Modifier::Final),
    ("default", Modifier::Default),
];

/// What a declaration has or lacks, said after `senza` / `con` / `without` / `with`.
pub(crate) const FACETS: &[(&str, Facet)] = &[
    ("javadoc", Facet::Javadoc), ("documentazione", Facet::Javadoc), ("doc", Facet::Javadoc), ("docs", Facet::Javadoc), ("commenti", Facet::Javadoc),
    ("commento", Facet::Javadoc), ("documentation", Facet::Javadoc), ("comments", Facet::Javadoc), ("comment", Facet::Javadoc),
    ("costanti", Facet::Constants), ("valori", Facet::Constants), ("constants", Facet::Constants), ("values", Facet::Constants),
    ("metodi", Facet::Methods), ("methods", Facet::Methods),
    ("campi", Facet::Fields), ("attributi", Facet::Fields), ("fields", Facet::Fields), ("attributes", Facet::Fields),
    ("test", Facet::Tests), ("tests", Facet::Tests), ("unit", Facet::Tests),
    ("parametri", Facet::Params), ("argomenti", Facet::Params), ("parameters", Facet::Params), ("params", Facet::Params), ("arguments", Facet::Params),
    ("annotazioni", Facet::Annotations), ("annotations", Facet::Annotations),
    ("implementazioni", Facet::Implementations), ("implementazione", Facet::Implementations), ("implementations", Facet::Implementations),
    ("sottoclassi", Facet::Implementations), ("subclasses", Facet::Implementations), ("implementors", Facet::Implementations),
    ("corpo", Facet::Body), ("body", Facet::Body),
    ("contenuto", Facet::Content), ("content", Facet::Content),
];

/// Adjectives that say a facet is there (`true`) or not: `documentati`, `non testati`, `vuote`, `untested`.
pub(crate) const FACET_ADJECTIVES: &[(&str, (Facet, bool))] = &[
    ("documentato", (Facet::Javadoc, true)), ("documentata", (Facet::Javadoc, true)), ("documentati", (Facet::Javadoc, true)),
    ("documentate", (Facet::Javadoc, true)), ("documented", (Facet::Javadoc, true)), ("undocumented", (Facet::Javadoc, false)),
    ("testato", (Facet::Tests, true)), ("testata", (Facet::Tests, true)), ("testati", (Facet::Tests, true)), ("testate", (Facet::Tests, true)),
    ("tested", (Facet::Tests, true)), ("untested", (Facet::Tests, false)),
    ("vuoto", (Facet::Content, false)), ("vuota", (Facet::Content, false)), ("vuoti", (Facet::Content, false)), ("vuote", (Facet::Content, false)),
    ("empty", (Facet::Content, false)),
    ("implementati", (Facet::Implementations, true)), ("implementate", (Facet::Implementations, true)), ("implemented", (Facet::Implementations, true)),
    ("unimplemented", (Facet::Implementations, false)),
];

/// What a number counts (`più di 5 parametri`, `oltre 80 righe`, `bigger than 100 kb`), and the unit's factor.
pub(crate) const MEASURES: &[(&str, (Measure, u64))] = &[
    ("righe", (Measure::Lines, 1)), ("riga", (Measure::Lines, 1)), ("linee", (Measure::Lines, 1)), ("linea", (Measure::Lines, 1)), ("lines", (Measure::Lines, 1)),
    ("line", (Measure::Lines, 1)), ("loc", (Measure::Lines, 1)),
    ("metodi", (Measure::Methods, 1)), ("metodo", (Measure::Methods, 1)), ("methods", (Measure::Methods, 1)), ("method", (Measure::Methods, 1)),
    ("campi", (Measure::Fields, 1)), ("campo", (Measure::Fields, 1)), ("attributi", (Measure::Fields, 1)), ("fields", (Measure::Fields, 1)),
    ("field", (Measure::Fields, 1)),
    ("parametri", (Measure::Params, 1)), ("parametro", (Measure::Params, 1)), ("argomenti", (Measure::Params, 1)), ("parameters", (Measure::Params, 1)),
    ("parameter", (Measure::Params, 1)), ("params", (Measure::Params, 1)), ("arguments", (Measure::Params, 1)), ("args", (Measure::Params, 1)),
    ("costanti", (Measure::Constants, 1)), ("valori", (Measure::Constants, 1)), ("constants", (Measure::Constants, 1)), ("values", (Measure::Constants, 1)),
    ("byte", (Measure::Size, 1)), ("bytes", (Measure::Size, 1)), ("kb", (Measure::Size, 1024)), ("k", (Measure::Size, 1024)), ("mb", (Measure::Size, 1024 * 1024)),
    ("file", (Measure::Files, 1)), ("files", (Measure::Files, 1)),
    ("classi", (Measure::Types, 1)), ("tipi", (Measure::Types, 1)), ("classes", (Measure::Types, 1)), ("types", (Measure::Types, 1)),
];

/// What a count is grouped by (`per package`, `by folder`).
pub(crate) const GROUPS: &[(&str, GroupKey)] = &[
    ("package", GroupKey::Package), ("packages", GroupKey::Package), ("pacchetto", GroupKey::Package), ("pacchetti", GroupKey::Package),
    ("cartella", GroupKey::Folder), ("cartelle", GroupKey::Folder), ("folder", GroupKey::Folder), ("folders", GroupKey::Folder),
    ("directory", GroupKey::Folder), ("dir", GroupKey::Folder),
    ("modulo", GroupKey::Module), ("moduli", GroupKey::Module), ("module", GroupKey::Module), ("modules", GroupKey::Module),
    ("tipo", GroupKey::Kind), ("tipologia", GroupKey::Kind), ("kind", GroupKey::Kind), ("type", GroupKey::Kind),
    ("estensione", GroupKey::Extension), ("estensioni", GroupKey::Extension), ("extension", GroupKey::Extension), ("ext", GroupKey::Extension),
    ("classe", GroupKey::Owner), ("class", GroupKey::Owner), ("controller", GroupKey::Owner),
    ("annotazione", GroupKey::Annotation), ("annotation", GroupKey::Annotation),
    ("ruolo", GroupKey::Role), ("role", GroupKey::Role), ("stereotipo", GroupKey::Role), ("stereotype", GroupKey::Role),
];

/// How a size word orders: `più lunghi` (lines, descending), `più piccoli` (ascending).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Size {
    Long,
    Short,
    Big,
    Small,
    Recent,
    Old,
}

/// The adjectives an order is said with, after `più` / `most`, or alone in English (`longest`).
pub(crate) const SIZES: &[(&str, Size)] = &[
    ("lunghi", Size::Long), ("lunghe", Size::Long), ("lungo", Size::Long), ("lunga", Size::Long), ("long", Size::Long),
    ("corti", Size::Short), ("corte", Size::Short), ("corto", Size::Short), ("corta", Size::Short), ("brevi", Size::Short), ("short", Size::Short),
    ("grandi", Size::Big), ("grande", Size::Big), ("grossi", Size::Big), ("grosse", Size::Big), ("pesanti", Size::Big), ("big", Size::Big),
    ("large", Size::Big),
    ("piccoli", Size::Small), ("piccole", Size::Small), ("piccolo", Size::Small), ("piccola", Size::Small), ("leggeri", Size::Small),
    ("small", Size::Small),
    ("recenti", Size::Recent), ("recente", Size::Recent), ("nuovi", Size::Recent), ("recent", Size::Recent), ("new", Size::Recent),
    ("vecchi", Size::Old), ("vecchie", Size::Old), ("vecchio", Size::Old), ("old", Size::Old),
];

/// English superlatives, which need no `most`: `longest`, `largest`, `newest`.
pub(crate) const SUPERLATIVES: &[(&str, Size)] = &[
    ("longest", Size::Long), ("shortest", Size::Short), ("biggest", Size::Big), ("largest", Size::Big), ("heaviest", Size::Big),
    ("smallest", Size::Small), ("newest", Size::Recent), ("latest", Size::Recent), ("oldest", Size::Old),
];

/// File extensions said as words (`i file jsp`, `quanti xml`).
pub(crate) const EXTENSIONS: &[&str] = &[
    "java", "jsp", "jspx", "jspf", "xml", "xsd", "wsdl", "properties", "yml", "yaml", "json", "sql", "js", "mjs", "ts", "tsx", "jsx", "html", "htm",
    "css", "scss", "less", "md", "txt", "gradle", "kts", "kt", "groovy", "sh", "bat", "cmd", "ps1", "tld", "vm", "ftl", "csv", "toml", "rs", "py",
    "go", "svelte", "vue", "jar", "war", "ear", "png", "jpg", "jpeg", "gif", "svg", "pdf", "log", "ini", "cfg", "conf", "jrxml", "xhtml", "tag",
];

/// The HTTP methods an endpoint answers.
pub(crate) const HTTP: &[&str] = &["get", "post", "put", "delete", "patch", "head", "options"];

/// The word of `table` that `key` is, exactly or — a typo — the one it is near (`interfacie`, `metdoi`): the value, and
/// the word it was read as when it was corrected. Two forms equally near that mean the same (`pubblci`: `pubblici`,
/// `pubblica`) are one answer; two that mean different things are none.
pub(crate) fn lookup<T: Copy + PartialEq>(table: &'static [(&'static str, T)], key: &str) -> Option<(T, Option<&'static str>)> {
    if let Some((_, v)) = table.iter().find(|(w, _)| *w == key) {
        return Some((*v, None));
    }
    use arbor_phrase::prelude::{distance, tolerance};
    // a typo only on a word long enough to have one, and never on a word that has a digit (a code)
    let allowed = tolerance(key);
    if allowed == 0 {
        return None;
    }
    let mut best: Option<(usize, T, &'static str)> = None;
    let mut tied = false;
    for (w, v) in table {
        let t = allowed.min(tolerance(w));
        let d = distance(key, w);
        if t == 0 || d > t {
            continue;
        }
        match best {
            Some((bd, _, _)) if d > bd => {}
            Some((bd, bv, _)) if d == bd => tied |= bv != *v,
            _ => {
                best = Some((d, *v, w));
                tied = false;
            }
        }
    }
    if tied { None } else { best.map(|(_, v, w)| (v, Some(w))) }
}

/// Whether `key` is, exactly, a word some list of the readers knows: such a word is never read as another it is near
/// (`classi` is not a typo of `classe`, `file` not of `files`).
pub(crate) fn known(key: &str) -> bool {
    fn has<T>(table: &[(&str, T)], key: &str) -> bool {
        table.iter().any(|(w, _)| *w == key)
    }
    has(ENTITIES, key)
        || has(ROLES, key)
        || has(MODIFIERS, key)
        || has(FACETS, key)
        || has(FACET_ADJECTIVES, key)
        || has(MEASURES, key)
        || has(GROUPS, key)
        || has(SIZES, key)
        || has(SUPERLATIVES, key)
        || EXTENSIONS.contains(&key)
        || HTTP.contains(&key)
        || [crate::vocab::ARTICLES, crate::vocab::PREPOSITIONS, crate::vocab::FIND, crate::vocab::COUNT, crate::vocab::NEGATIONS, crate::vocab::POLITE].iter().any(|l| l.contains(&key))
}

/// Whether a word is a noun of the project's structure: what a question about it is about.
pub fn names_structure(key: &str) -> bool {
    lookup(ENTITIES, key).is_some() || lookup(ROLES, key).is_some() || matches!(key, "test" | "tests")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos_are_read_as_the_one_word_they_are_near() {
        assert_eq!(lookup(ENTITIES, "interfacie"), Some(((Entity::Types, Some(Kind::Interface)), Some("interfacce"))));
        assert_eq!(lookup(ENTITIES, "metdoi"), Some(((Entity::Methods, None), Some("metodi"))));
        assert_eq!(lookup(ENTITIES, "classi"), Some(((Entity::Types, Some(Kind::Class)), None)));
        assert!(matches!(lookup(MODIFIERS, "pubblci"), Some((Modifier::Public, Some(_)))));
        assert!(lookup(ENTITIES, "ordini").is_none(), "a word of the domain is no structure");
        assert!(lookup(ENTITIES, "clas").is_none(), "too short to correct");
    }

    #[test]
    fn keys_are_folded_and_unique_per_table() {
        fn check<T>(table: &[(&str, T)]) {
            let mut seen = std::collections::HashSet::new();
            for (w, _) in table {
                assert_eq!(*w, arbor_phrase::prelude::fold(&w.to_lowercase()), "{w} is not folded");
                assert!(seen.insert(*w), "{w} twice");
            }
        }
        check(ENTITIES);
        check(ROLES);
        check(MODIFIERS);
        check(FACETS);
        check(FACET_ADJECTIVES);
        check(MEASURES);
        check(GROUPS);
        check(SIZES);
        check(SUPERLATIVES);
    }

    #[test]
    fn structure_nouns_are_told_from_the_domain() {
        for w in ["classi", "interfacce", "service", "test", "endpoint", "cartelle", "package"] {
            assert!(names_structure(w), "{w}");
        }
        for w in ["messaggi", "clienti", "ordini", "bozza"] {
            assert!(!names_structure(w), "{w}");
        }
    }
}
