//! Where a change applies, said at the end of a command: `… solo nei service`, `… in questo file`, `… nel package
//! mapper`, `… nei test`, `… in OrderService`, `… in tutto il progetto`. A replacement opens the structural replace limited
//! to it (its `in` clause), a bulk edit plans only there.

use serde::{Deserialize, Serialize};

use crate::said::Said;

/// The place a change is limited to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Place {
    /// The file open in the editor.
    ThisFile,
    /// The package of the file open in the editor.
    ThisPackage,
    /// A package or a folder, by its path (`it/app/mapper`, `service`): wherever a folder ends like that.
    Folder { path: String },
    /// The classes playing a role: `service`, `controller`, `repository`, `dao`, `mapper`, `entity`.
    Role { role: String },
    /// One class, by its simple name.
    Type { name: String },
    /// The test sources.
    Tests,
    /// The whole project, said (`in tutto il progetto`): no limit, but the words are the place's, not the change's.
    Project,
}

/// The words that open a place.
const OPENERS: &[&str] = &["in", "nel", "nella", "nei", "negli", "nelle", "dei", "degli", "delle", "del", "della", "solo", "only", "within", "inside", "dentro", "of", "di", "ai", "alle", "agli", "al"];

const ROLES: &[(&str, &[&str])] = &[
    ("service", &["service", "services", "servizi", "servizio"]),
    ("controller", &["controller", "controllers", "controllori"]),
    ("repository", &["repository", "repositories", "repo"]),
    ("dao", &["dao", "daos"]),
    ("mapper", &["mapper", "mappers"]),
    ("entity", &["entity", "entities", "entità", "entita"]),
];

impl Place {
    /// The structural search's `in` clause for it: folders by prefix or glob, roles by the names their classes carry.
    /// `@file` / `@package` are the open file and its folder, filled in by the editor.
    pub fn ssr_scopes(&self) -> String {
        match self {
            Place::ThisFile => "@file".into(),
            Place::ThisPackage => "@package".into(),
            Place::Folder { path } => format!("**/{path}/**"),
            Place::Type { name } => format!("{name}.java"),
            Place::Tests => "src/test/**".into(),
            Place::Project => String::new(),
            Place::Role { role } => match role.as_str() {
                "service" => "*Service.java, *ServiceImpl.java",
                "controller" => "*Controller.java, *Resource.java",
                "repository" => "*Repository.java, *Repo.java",
                "dao" => "*Dao.java, *DAO.java, *DaoImpl.java",
                "mapper" => "*Mapper.java",
                _ => "**/entity/**, **/model/**, **/domain/**",
            }
            .into(),
        }
    }

    /// How it reads in a title: `nei service`, `in questo file`.
    pub fn said(&self) -> String {
        match self {
            Place::ThisFile => "in questo file".into(),
            Place::ThisPackage => "in questo package".into(),
            Place::Folder { path } => format!("in {}", path.replace('/', ".")),
            Place::Type { name } => format!("in {name}"),
            Place::Tests => "nei test".into(),
            Place::Project => "in tutto il progetto".into(),
            Place::Role { role } => format!("nei {role}"),
        }
    }
}

/// The role a word names (`servizi` → `service`).
pub(crate) fn role_of(word: &str) -> Option<&'static str> {
    ROLES.iter().find(|(_, words)| words.contains(&word)).map(|(role, _)| *role)
}

/// The place said from word `from` on, and where it starts. `None` when none is said.
pub(crate) fn read(s: &Said, from: usize) -> Option<(usize, Place)> {
    let (mut at, place) = (from..s.low.len()).filter(|&i| OPENERS.contains(&s.low[i].as_str())).find_map(|i| place_at(s, i + 1).map(|p| (i, p)))?;
    // `solo nei service`: the `solo` belongs to the place too
    while at > from && matches!(s.low[at - 1].as_str(), "solo" | "only" | "soltanto" | "just") {
        at -= 1;
    }
    Some((at, place))
}

/// The place starting at word `at`, opener words and articles skipped.
fn place_at(s: &Said, at: usize) -> Option<Place> {
    const SKIP: &[&str] = &["tutti", "tutte", "tutto", "all", "the", "i", "gli", "le", "il", "lo", "la", "solo", "only", "classi", "classes", "file", "files"];
    let start = (at..s.low.len()).find(|&i| !SKIP.contains(&s.low[i].as_str()))?;
    let word = s.low[start].as_str();
    let next = s.low.get(start + 1).map(String::as_str);
    match (word, next) {
        ("questo" | "this", Some("file")) => Some(Place::ThisFile),
        ("questo" | "this", Some("package" | "pacchetto")) => Some(Place::ThisPackage),
        ("package" | "pacchetto" | "cartella" | "folder" | "directory", Some(_)) => {
            Some(Place::Folder { path: s.raw[start + 1].trim_matches(|c| c == '/' || c == '.').replace(['.', '\\'], "/") })
        }
        ("test" | "tests", _) => Some(Place::Tests),
        ("progetto" | "project" | "ovunque" | "everywhere", _) => Some(Place::Project),
        _ => {
            if let Some(role) = role_of(word) {
                return Some(Place::Role { role: role.into() });
            }
            // a class as code names it (`OrderService`): capitalised, letters only
            let raw = s.raw[start];
            (raw.chars().next().is_some_and(char::is_uppercase) && raw.chars().all(|c| c.is_alphanumeric() || c == '_')).then(|| Place::Type { name: raw.to_string() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(text: &str) -> Option<Place> {
        read(&Said::new(text), 0).map(|(_, p)| p)
    }

    #[test]
    fn a_place_by_how_it_is_said() {
        assert_eq!(place("solo nei service"), Some(Place::Role { role: "service".into() }));
        assert_eq!(place("in tutti i controller"), Some(Place::Role { role: "controller".into() }));
        assert_eq!(place("in questo file"), Some(Place::ThisFile));
        assert_eq!(place("solo in questo package"), Some(Place::ThisPackage));
        assert_eq!(place("nel package it.app.mapper"), Some(Place::Folder { path: "it/app/mapper".into() }));
        assert_eq!(place("nei test"), Some(Place::Tests));
        assert_eq!(place("in OrderService"), Some(Place::Type { name: "OrderService".into() }));
        assert_eq!(place("in tutto il progetto"), Some(Place::Project));
        assert_eq!(place("in list"), None, "a word that is no place");
    }

    #[test]
    fn the_structural_search_scope_of_each() {
        assert_eq!(Place::Role { role: "service".into() }.ssr_scopes(), "*Service.java, *ServiceImpl.java");
        assert_eq!(Place::Folder { path: "it/app".into() }.ssr_scopes(), "**/it/app/**");
        assert_eq!(Place::Type { name: "A".into() }.ssr_scopes(), "A.java");
        assert_eq!(Place::ThisFile.ssr_scopes(), "@file");
    }
}
