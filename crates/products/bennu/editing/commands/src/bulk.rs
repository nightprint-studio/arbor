//! A change to many declarations at once, said in words: `aggiungi @Transactional(readOnly = true) ai metodi find dei
//! service`, `togli @Deprecated dai metodi di OrderService`, `passa da field injection a constructor injection`, `migra i
//! test a JUnit 5`, `sposta OrderMapper nel package mapper`.
//!
//! Nothing is changed here: the command names the change (a [`BulkEdit`]), the backend plans its edits across the project
//! and the window shows them file by file before anything is written.

use serde::{Deserialize, Serialize};

use crate::outcome::{reason, ActionHit, Outcome};
use crate::place::{self, Place};
use crate::said::Said;

/// What declarations an annotation goes on, or comes off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    Methods,
    Classes,
    Fields,
    /// Wherever it is (only for taking one off).
    Any,
}

/// A change the backend plans across the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum BulkEdit {
    /// An annotation added to (or taken off) every declaration that fits: its target, a name that starts with `name`, a
    /// visibility, a place.
    Annotate {
        /// As it is written, `@` and arguments included: `@Transactional(readOnly = true)`.
        annotation: String,
        remove: bool,
        target: Target,
        name: Option<String>,
        visibility: Option<String>,
        place: Option<Place>,
    },
    /// `@Autowired` fields become `final` ones set by a constructor.
    ConstructorInjection { place: Option<Place> },
    /// JUnit 4's annotations, imports and assertions become JUnit 5's.
    Junit5 { place: Option<Place> },
    /// A class to another package: its `package`, its folder, the imports that name it.
    MovePackage {
        /// The class by its simple name; `None` for the file open in the editor.
        class: Option<String>,
        /// The package as said: whole (`it.app.mapper`) or its last part (`mapper`), resolved against the project's.
        package: String,
    },
}

impl BulkEdit {
    /// How the window's preview titles it.
    pub fn title(&self) -> String {
        let at = |p: &Option<Place>| p.as_ref().filter(|p| **p != Place::Project).map(|p| format!(" {}", p.said())).unwrap_or_default();
        match self {
            BulkEdit::Annotate { annotation, remove, target, name, visibility, place } => {
                let what = match target {
                    Target::Methods => "ai metodi",
                    Target::Classes => "alle classi",
                    Target::Fields => "ai campi",
                    Target::Any => "ovunque",
                };
                let mut said = if *remove { format!("Togli {annotation} {}", what.replace("ai ", "dai ").replace("alle ", "dalle ")) } else { format!("Aggiungi {annotation} {what}") };
                if let Some(v) = visibility {
                    said.push_str(&format!(" {v}"));
                }
                if let Some(n) = name {
                    said.push_str(&format!(" {n}…"));
                }
                said + &at(place)
            }
            BulkEdit::ConstructorInjection { place } => format!("Da field injection a constructor injection{}", at(place)),
            BulkEdit::Junit5 { place } => format!("Migra i test da JUnit 4 a JUnit 5{}", at(place)),
            BulkEdit::MovePackage { class, package } => format!("Sposta {} nel package {package}", class.as_deref().unwrap_or("questa classe")),
        }
    }

    /// The short command's answer: the window plans it and shows the preview.
    pub fn outcome(&self, why: &str) -> Outcome {
        let arg = serde_json::to_string(self).unwrap_or_default();
        Outcome::Actions {
            hits: vec![ActionHit { id: "bulk-edit".into(), title: format!("{} (anteprima prima di applicare)", self.title()), score: 1.0, arg: Some(arg) }],
            why: vec![reason(why, 0.95)],
            confidence: 0.95,
        }
    }
}

const ADD: &[&str] = &["aggiungi", "metti", "annota", "add", "annotate", "put", "apponi"];
const REMOVE: &[&str] = &["togli", "rimuovi", "elimina", "leva", "cancella", "remove", "drop", "delete", "strip"];

/// The change, when the command is one of these.
pub fn read(text: &str) -> Option<Outcome> {
    let s = Said::new(text);
    if s.low.is_empty() {
        return None;
    }
    if let Some(edit) = constructor_injection(&s).or_else(|| junit5(&s)).or_else(|| annotate(&s)) {
        return Some(edit.outcome("una modifica in blocco: l’anteprima mostra ogni file prima di scrivere"));
    }
    None
}

/// `aggiungi @Transactional(readOnly = true) ai metodi find dei service` · `togli @Deprecated da OrderService` · `annota
/// con @Slf4j le classi dei service` · `add @Override to the methods of OrderDao`.
fn annotate(s: &Said) -> Option<BulkEdit> {
    let remove = s.starts(REMOVE);
    if !(remove || s.starts(ADD)) {
        return None;
    }
    let annotation = annotation_in(s)?;
    let at = s.low.iter().position(|w| target_of(w).is_some());
    let target = at.and_then(|i| target_of(&s.low[i])).unwrap_or(if remove { Target::Any } else { Target::Methods });
    // `ai metodi find` / `ai metodi che iniziano con find`: the word after the target, when it is a name's start
    let name = at.and_then(|i| {
        let next = s.low.get(i + 1)?;
        let candidate = if matches!(next.as_str(), "che" | "starting" | "whose") { s.after(&["con", "with"])? } else { s.raw[i + 1] };
        let low = candidate.to_lowercase();
        let plain = candidate.chars().next().is_some_and(char::is_lowercase) && candidate.chars().all(|c| c.is_alphanumeric() || c == '_');
        (plain && visibility_of(&low).is_none() && place::role_of(&low).is_none() && !is_opener(&low)).then(|| candidate.to_string())
    });
    let visibility = s.low.iter().find_map(|w| visibility_of(w)).map(str::to_string);
    // `togli @Deprecated da OrderService`: what it comes off is a place too
    let from_type = || {
        let w = s.after(&["da", "dalla", "dal", "from"])?;
        (w.chars().next().is_some_and(char::is_uppercase) && w.chars().all(|c| c.is_alphanumeric() || c == '_')).then(|| Place::Type { name: w.to_string() })
    };
    let place = place::read(s, at.unwrap_or(1)).map(|(_, p)| p).or_else(from_type);
    Some(BulkEdit::Annotate { annotation, remove, target, name, visibility, place })
}

fn is_opener(w: &str) -> bool {
    matches!(w, "in" | "nel" | "nei" | "nelle" | "dei" | "delle" | "di" | "del" | "della" | "of" | "solo" | "only")
}

/// The annotation as written, from its `@` to its closing parenthesis (`@Transactional(readOnly = true)` spans words).
fn annotation_in(s: &Said) -> Option<String> {
    let start = s.raw.iter().position(|w| w.starts_with('@') && w.len() > 1)?;
    let mut out = String::new();
    let mut depth = 0i32;
    for w in &s.raw[start..] {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
        depth += w.matches('(').count() as i32 - w.matches(')').count() as i32;
        if depth <= 0 {
            break;
        }
    }
    let out = out.replace("( ", "(").replace(" )", ")");
    let name = out[1..].split('(').next().unwrap_or("");
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))).then_some(out)
}

fn target_of(w: &str) -> Option<Target> {
    match w {
        "metodi" | "metodo" | "methods" | "method" | "funzioni" => Some(Target::Methods),
        "classi" | "classe" | "classes" | "class" | "tipi" | "types" => Some(Target::Classes),
        "campi" | "campo" | "fields" | "field" | "attributi" | "proprietà" => Some(Target::Fields),
        _ => None,
    }
}

fn visibility_of(w: &str) -> Option<&'static str> {
    match w {
        "pubblici" | "pubblico" | "pubbliche" | "public" => Some("public"),
        "privati" | "privato" | "private" => Some("private"),
        "protetti" | "protected" => Some("protected"),
        _ => None,
    }
}

/// `passa da field injection a constructor injection` · `converti gli @Autowired in iniezione da costruttore` · `use
/// constructor injection in the services`.
fn constructor_injection(s: &Said) -> Option<BulkEdit> {
    let constructor = s.has(&["constructor", "costruttore", "costruttori"]);
    let injection = s.has(&["injection", "iniezione", "@autowired", "autowired", "inject", "injected", "iniettati", "iniettate"]);
    (constructor && injection).then(|| BulkEdit::ConstructorInjection { place: place::read(s, 1).map(|(_, p)| p).filter(|p| *p != Place::Project) })
}

/// `migra i test a JUnit 5` · `da junit 4 a junit 5` · `migrate tests to junit5`.
fn junit5(s: &Said) -> Option<BulkEdit> {
    let says_5 = s.low.iter().any(|w| w == "junit5" || w == "jupiter") || s.low.windows(2).any(|w| w[0] == "junit" && w[1] == "5");
    let moves = s.has(&["migra", "migrare", "passa", "porta", "converti", "aggiorna", "migrate", "convert", "upgrade", "move", "a", "to"]);
    (says_5 && moves).then(|| BulkEdit::Junit5 { place: place::read(s, 1).map(|(_, p)| p).filter(|p| !matches!(p, Place::Project | Place::Tests)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str) -> Option<BulkEdit> {
        match read(text)? {
            Outcome::Actions { hits, .. } => serde_json::from_str(hits[0].arg.as_deref()?).ok(),
            _ => None,
        }
    }

    #[test]
    fn an_annotation_on_the_methods_that_fit() {
        assert_eq!(
            edit("aggiungi @Transactional(readOnly = true) ai metodi find dei service"),
            Some(BulkEdit::Annotate {
                annotation: "@Transactional(readOnly = true)".into(),
                remove: false,
                target: Target::Methods,
                name: Some("find".into()),
                visibility: None,
                place: Some(Place::Role { role: "service".into() }),
            })
        );
        let Some(BulkEdit::Annotate { name, visibility, place, .. }) = edit("aggiungi @Override ai metodi pubblici di OrderDao") else { panic!() };
        assert_eq!((name, visibility, place), (None, Some("public".into()), Some(Place::Type { name: "OrderDao".into() })));
    }

    #[test]
    fn an_annotation_taken_off() {
        let Some(BulkEdit::Annotate { remove, target, place, annotation, .. }) = edit("togli @Deprecated da OrderService") else { panic!() };
        assert!(remove);
        assert_eq!((target, place, annotation.as_str()), (Target::Any, Some(Place::Type { name: "OrderService".into() }), "@Deprecated"));
        let Some(BulkEdit::Annotate { target, place, .. }) = edit("rimuovi @Deprecated dalle classi nel package it.app.old") else { panic!() };
        assert_eq!((target, place), (Target::Classes, Some(Place::Folder { path: "it/app/old".into() })));
    }

    #[test]
    fn the_named_migrations() {
        assert_eq!(edit("passa da field injection a constructor injection"), Some(BulkEdit::ConstructorInjection { place: None }));
        assert_eq!(edit("converti gli @Autowired in iniezione da costruttore nei service"), Some(BulkEdit::ConstructorInjection { place: Some(Place::Role { role: "service".into() }) }));
        assert_eq!(edit("migra i test a JUnit 5"), Some(BulkEdit::Junit5 { place: None }));
        assert_eq!(edit("da junit 4 a junit 5"), Some(BulkEdit::Junit5 { place: None }));
    }

    #[test]
    fn not_a_bulk_change() {
        assert_eq!(edit("aggiungi parametro String note"), None);
        assert_eq!(edit("rimuovi le chiamate a flush"), None);
        assert_eq!(edit("lista ordini attivi"), None);
    }

    #[test]
    fn its_title() {
        let e = edit("aggiungi @Transactional ai metodi find dei service").unwrap();
        assert_eq!(e.title(), "Aggiungi @Transactional ai metodi find… nei service");
    }
}
