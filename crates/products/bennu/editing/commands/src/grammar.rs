//! What a method does, read from its name: `findByStatus` finds, `countMessages` counts, `deleteAll` deletes. The verb of a
//! command is matched against this, so a service's methods are recognised whatever the project calls them (`list`, `search`,
//! `findAll`, `cerca` is not English and does not count).

use serde::Serialize;

use crate::words::subwords;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Find,
    Count,
    Exists,
    Delete,
    Save,
    Convert,
}

const ACTIONS: &[(&str, Action)] = &[
    ("find", Action::Find), ("get", Action::Find), ("load", Action::Find), ("list", Action::Find), ("search", Action::Find), ("read", Action::Find),
    ("fetch", Action::Find), ("query", Action::Find), ("select", Action::Find), ("retrieve", Action::Find), ("lookup", Action::Find),
    ("cerca", Action::Find), ("trova", Action::Find), ("lista", Action::Find), ("elenca", Action::Find), ("recupera", Action::Find),
    ("count", Action::Count), ("conta", Action::Count),
    ("exists", Action::Exists), ("esiste", Action::Exists), ("is", Action::Exists), ("has", Action::Exists), ("contains", Action::Exists),
    ("delete", Action::Delete), ("remove", Action::Delete), ("elimina", Action::Delete), ("cancella", Action::Delete),
    ("save", Action::Save), ("create", Action::Save), ("update", Action::Save), ("insert", Action::Save), ("persist", Action::Save), ("salva", Action::Save),
    ("to", Action::Convert), ("convert", Action::Convert), ("map", Action::Convert), ("as", Action::Convert), ("from", Action::Convert),
    // a project that names its methods in Italian
    ("ottieni", Action::Find), ("prendi", Action::Find), ("leggi", Action::Find), ("carica", Action::Find), ("ricerca", Action::Find), ("estrai", Action::Find),
    ("seleziona", Action::Find), ("dammi", Action::Find), ("restituisci", Action::Find), ("conteggia", Action::Count), ("rimuovi", Action::Delete),
    ("aggiorna", Action::Save), ("modifica", Action::Save), ("inserisci", Action::Save), ("crea", Action::Save), ("registra", Action::Save), ("memorizza", Action::Save),
    ("converti", Action::Convert), ("mappa", Action::Convert), ("trasforma", Action::Convert),
];

/// The action a method's name starts with.
pub fn action_of(method: &str) -> Option<Action> {
    let w = subwords(method);
    ACTIONS.iter().find(|(a, _)| Some(*a) == w.first().map(String::as_str)).map(|(_, a)| *a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_word_of_a_method_says_what_it_does() {
        assert_eq!(action_of("findByStatus"), Some(Action::Find));
        assert_eq!(action_of("list"), Some(Action::Find));
        assert_eq!(action_of("countMessages"), Some(Action::Count));
        assert_eq!(action_of("deleteAll"), Some(Action::Delete));
        assert_eq!(action_of("existsByCode"), Some(Action::Exists));
        assert_eq!(action_of("toDto"), Some(Action::Convert));
        assert_eq!(action_of("cercaComunicazioni"), Some(Action::Find));
        assert_eq!(action_of("isPresent"), Some(Action::Exists));
        assert_eq!(action_of("handle"), None);
        assert_eq!(action_of("aggiorna_bozza"), Some(Action::Save), "Italian, and snake case");
        assert_eq!(action_of("ottieniPratiche"), Some(Action::Find));
    }
}
