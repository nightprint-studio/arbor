//! Where: a folder, a package, a module, a file, a class (`nella cartella X`, `in the X package`, `di OrderService`,
//! `in webapp`); the place of the caret (`questa classe`); the test sources; the libraries.

use super::Reader;
use crate::project_query::model::{Entity, Filter, Here, Tests};
use crate::project_query::vocab::{self, ROLES};
use crate::tok::Shape;

/// The words that say *in*.
const IN: &[&str] = &[
    "in", "nel", "nella", "nello", "nei", "negli", "nelle", "nell'", "sotto", "dentro", "under", "inside", "within", "into", "su", "sul", "sulla", "sui",
    "sugli", "sulle", "on", "at", "da", "dal", "dalla", "dai", "dagli", "dalle", "dall'", "from",
];
/// The words that say *of* — `quanti metodi ha X` too.
const OF: &[&str] = &["di", "del", "della", "dello", "dei", "degli", "delle", "dell'", "d'", "of", "ha", "has", "hanno", "have", "does", "for", "per"];

/// The nouns that announce a place, and what it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lead {
    Folder,
    Package,
    Module,
    File,
    Class,
}

const LEADS: &[(&str, Lead)] = &[
    ("cartella", Lead::Folder), ("folder", Lead::Folder), ("directory", Lead::Folder), ("dir", Lead::Folder), ("cartelle", Lead::Folder),
    ("package", Lead::Package), ("pacchetto", Lead::Package),
    ("modulo", Lead::Module), ("module", Lead::Module), ("sottoprogetto", Lead::Module), ("subproject", Lead::Module),
    ("file", Lead::File),
    ("classe", Lead::Class), ("class", Lead::Class), ("interfaccia", Lead::Class), ("interface", Lead::Class), ("enum", Lead::Class), ("record", Lead::Class),
    ("tipo", Lead::Class), ("type", Lead::Class), ("controller", Lead::Class), ("enumerazione", Lead::Class),
];

/// The words that point at the place of the caret.
const THIS: &[&str] = &["questa", "questo", "quest'", "this", "current", "corrente", "attuale", "presente"];

impl Reader {
    /// The noun at `i` that announces a place, a typo forgiven (`nella cartlla X`) — but never a word of the structure
    /// read as one it is near (`classi` is not `classe`).
    fn lead(&self, i: usize) -> Option<Lead> {
        if !self.free(i) || !matches!(self.shape(i), Some(Shape::Word)) {
            return None;
        }
        let key = self.key(i);
        if let Some((_, l)) = LEADS.iter().find(|(w, _)| *w == key) {
            return Some(*l);
        }
        if vocab::ENTITIES.iter().any(|(w, _)| *w == key) || vocab::ROLES.iter().any(|(w, _)| *w == key) {
            return None;
        }
        vocab::lookup(LEADS, key).map(|(l, _)| l)
    }

    /// The filter a place gives, for what the question is about.
    fn place_filter(&self, lead: Lead, value: String) -> Filter {
        match lead {
            Lead::Folder => Filter::Folder { path: value.trim_matches(['/', '\\']).to_string() },
            Lead::Package => Filter::Package { name: value },
            Lead::Module => Filter::Module { name: value },
            Lead::File => Filter::File { name: value },
            Lead::Class => Filter::Owner { name: value },
        }
    }

    /// `nella cartella X`, `del package X`, `nel modulo X`, `nel file X`, `della classe X`, `in the X package`, and a bare
    /// `in X` read by what X looks like.
    pub(super) fn place(&mut self, i: usize) -> Option<usize> {
        let prep = self.is(i, IN) || self.is(i, OF);
        let j = if prep { self.skip_articles(i + 1, false) } else { i };
        // the lead noun then the value: `nel package service`; a lead without a preposition only after what is asked about
        // and before a value that says what it is (`classi package it.app.service`) — else it is the noun asked about
        if let Some(lead) = self.lead(j) {
            let strong = self.entity.is_some() && matches!(self.shape(j + 1), Some(Shape::Dotted | Shape::Path | Shape::Name | Shape::Quoted));
            if prep || strong {
                if let Some(value) = self.value_at(j + 1, true) {
                    let f = self.place_filter(lead, value);
                    self.push(f);
                    self.take(i, j + 2);
                    return Some(j + 2);
                }
            }
        }
        if !prep {
            return None;
        }
        // `in the service package`, `in the core module`: the value before the noun
        if let (Some(value), Some(lead)) = (self.value_at(j, true), self.lead(j + 1)) {
            if vocab::lookup(ROLES, self.key(j)).is_none() || lead == Lead::Package {
                let f = self.place_filter(lead, value);
                self.push(f);
                self.take(i, j + 2);
                return Some(j + 2);
            }
        }
        // `nei service`, `dei controller`: a role, of the type or of the class a member is in
        if self.entity.is_some() {
            if let Some(role) = self.sense(j, ROLES) {
                self.push(Filter::Role { role });
                self.take(i, j + 1);
                return Some(j + 1);
            }
        }
        // a bare `in X` / `di X`, by what X looks like
        let shape = self.shape(j)?;
        let value = self.value_at(j, false)?;
        let of = self.is(i, OF);
        let members = matches!(self.entity, Some(Entity::Methods | Entity::Constructors | Entity::Fields | Entity::Constants | Entity::Endpoints));
        let capital = self.t[j].capital();
        let f = match shape {
            Shape::Path if self.entity == Some(Entity::Endpoints) => Filter::Path { text: value },
            Shape::Path => Filter::Folder { path: value.trim_matches(['/', '\\']).to_string() },
            Shape::Dotted if has_extension(&value) => Filter::File { name: value },
            Shape::Dotted => Filter::Package { name: value },
            Shape::Name | Shape::Word | Shape::Quoted if members && (capital || shape == Shape::Name) => Filter::Owner { name: value },
            Shape::Name | Shape::Quoted if of => Filter::Owner { name: value },
            // `di X` with a word is no place: `metodi di servizio`, `classi di test` (read before)
            Shape::Word | Shape::Name if !of && !self.knows(j) => Filter::Within { name: value },
            _ => return None,
        };
        self.push(f);
        self.take(i, j + 1);
        Some(j + 1)
    }

    /// Whether a word is one of the layer's own (a noun of the code, a modifier, a facet): never a place's name. The
    /// nouns a folder or a package is often called (`api`, `file`, `dir`) can be.
    fn knows(&self, i: usize) -> bool {
        let k = self.key(i);
        vocab::lookup(vocab::ENTITIES, k).is_some_and(|((e, _), _)| !matches!(e, Entity::Endpoints | Entity::Files | Entity::Folders | Entity::Packages))
            || vocab::lookup(vocab::MODIFIERS, k).is_some()
            || vocab::lookup(vocab::FACET_ADJECTIVES, k).is_some()
            || vocab::lookup(vocab::SIZES, k).is_some()
            || matches!(k, "ordine" | "order" | "base" | "particolare" | "generale" | "totale" | "tutto" | "progetto" | "project")
    }

    /// A class named without a lead, after what is asked about: `metodi OrderService`, `how many methods does OrderService
    /// have` (the `does` and the `have` are glue).
    pub(super) fn owner_by_name(&mut self, i: usize) -> Option<usize> {
        let members = matches!(self.entity, Some(Entity::Methods | Entity::Constructors | Entity::Fields | Entity::Constants | Entity::Endpoints));
        if !members || !self.free(i) || self.shape(i) != Some(Shape::Name) {
            return None;
        }
        let value = self.t[i].value();
        self.push(Filter::Owner { name: value });
        self.take(i, i + 1);
        Some(i + 1)
    }

    /// `questa classe`, `in questo file`, `this folder`, `qui`: where the caret is.
    pub(super) fn here(&mut self, i: usize) -> Option<usize> {
        let prep = self.is(i, IN) || self.is(i, OF);
        let j = if prep { i + 1 } else { i };
        if self.is(j, &["qui", "qua", "here"]) && self.entity.is_some() {
            let place = match self.entity {
                Some(Entity::Files | Entity::Folders) => Here::Folder,
                Some(Entity::Types | Entity::Packages) => Here::Package,
                _ => Here::Class,
            };
            self.push(Filter::Here { place });
            self.take(i, j + 1);
            return Some(j + 1);
        }
        if !self.is(j, THIS) {
            return None;
        }
        // `quanti file ha questo progetto`: the whole project is no place to narrow to — read, and asks for everything
        if self.is(j + 1, &["progetto", "project", "codice", "code", "workspace", "repo", "repository"]) {
            self.take(i, j + 2);
            return Some(j + 2);
        }
        let place = match self.key(j + 1) {
            "classe" | "class" | "interfaccia" | "interface" | "enum" | "tipo" | "type" => Here::Class,
            "file" | "sorgente" => Here::File,
            "cartella" | "folder" | "directory" | "dir" => Here::Folder,
            "package" | "pacchetto" => Here::Package,
            _ => return None,
        };
        self.push(Filter::Here { place });
        self.take(i, j + 2);
        Some(j + 2)
    }

    /// `di test`, `nei test`, `inclusi i test`, `esclusi i test`, `including tests`, `non di test`.
    pub(super) fn tests_scope(&mut self, i: usize) -> Option<usize> {
        const TEST: &[&str] = &["test", "tests", "junit"];
        const INCLUDING: &[&str] = &["inclusi", "incluso", "incluse", "compresi", "compreso", "comprese", "anche", "including", "incl", "plus"];
        const EXCLUDING: &[&str] = &["esclusi", "escluso", "escluse", "escludendo", "tranne", "eccetto", "excluding", "except", "excluded", "fuorche"];
        // `inclusi i test`, `esclusi i test`, `senza contare i test`, `without counting tests`
        let counting = self.is(i, &["senza", "without", "not"]) && self.is(i + 1, &["contare", "counting"]);
        let lead = if counting { 2 } else { 1 };
        if counting || self.is(i, INCLUDING) || self.is(i, EXCLUDING) {
            let j = self.skip_articles(i + lead, false);
            if self.is(j, TEST) {
                self.tests = Some(if self.is(i, INCLUDING) { Tests::Include } else { Tests::Exclude });
                self.take(i, j + 1);
                return Some(j + 1);
            }
            return None;
        }
        // `test inclusi`, `tests included`
        if self.is(i, TEST) && self.entity.is_some() && self.is(i + 1, &["inclusi", "incluse", "compresi", "comprese", "included", "inclusive"]) {
            self.tests = Some(Tests::Include);
            self.take(i, i + 2);
            return Some(i + 2);
        }
        // `di test`, `nei test`, `of the tests`, `test classes` (after the noun: `classi test`)
        if self.entity.is_some() && (self.is(i, IN) || self.is(i, OF)) {
            let j = self.skip_articles(i + 1, false);
            if self.is(j, TEST) {
                self.tests = Some(if std::mem::take(&mut self.negated) { Tests::Exclude } else { Tests::Only });
                self.take(i, j + 1);
                return Some(j + 1);
            }
        }
        // `test methods`, `test classes`: the word before the noun
        if self.entity.is_none() && self.is(i, TEST) && vocab::lookup(vocab::ENTITIES, self.key(i + 1)).is_some() {
            self.tests = Some(Tests::Only);
            self.take(i, i + 1);
            return Some(i + 1);
        }
        None
    }

    /// `delle librerie`, `from the libraries`; `del progetto`, `in the project` (for beans: not the libraries').
    pub(super) fn library(&mut self, i: usize) -> Option<usize> {
        const LIBRARIES: &[&str] = &["librerie", "libreria", "libraries", "library", "jar", "dipendenze", "dependencies"];
        const PROJECT: &[&str] = &["progetto", "project", "applicazione", "application", "app"];
        let prep = self.is(i, IN) || self.is(i, OF);
        let j = if prep { self.skip_articles(i + 1, false) } else { i };
        if self.is(j, LIBRARIES) && (prep || self.entity.is_some()) {
            self.push(Filter::Library);
            self.take(i, j + 1);
            return Some(j + 1);
        }
        // `del progetto`: for beans, the project's own; anything else is in the project anyway
        if prep && self.is(j, PROJECT) {
            if self.entity == Some(Entity::Beans) {
                self.push(Filter::Library.not());
            }
            self.take(i, j + 1);
            return Some(j + 1);
        }
        None
    }
}

/// `pom.xml`, `OrderService.java`: a file name, not a package.
fn has_extension(value: &str) -> bool {
    value.rsplit_once('.').is_some_and(|(_, ext)| vocab::EXTENSIONS.contains(&ext.to_lowercase().as_str()))
}
