//! What a declaration carries, is called, extends, returns or takes: `con @X` / `senza javadoc`, `che iniziano con
//! Abstract`, `che estendono BaseService`, `di tipo Long`, `che restituiscono List`, modifiers, `documentati`, and the
//! words whose shape says what they are (`@Service`, `.jsp`, `*Impl`, `/ordini`, `POST`).

use super::Reader;
use crate::project_query::model::{Entity, Filter, NameMatch};
use crate::project_query::vocab::{self, ENTITIES, EXTENSIONS, FACETS, FACET_ADJECTIVES, HTTP, MODIFIERS};
use crate::tok::Shape;

const WITH: &[&str] = &["con", "col", "coi", "with", "w/", "aventi", "avente", "having"];
const WITHOUT: &[&str] = &["senza", "without", "w/o", "privi", "prive", "privo", "priva", "mancanti"];
/// The words of a relative clause before its verb: `che`, `che non`, `that`, `which do not`.
const RELATIVE: &[&str] = &["che", "that", "which", "who", "whose"];
const PARAMS: &[&str] = &["parametro", "parametri", "param", "params", "parameter", "parameters", "argomento", "argomenti", "argument", "arguments", "arg", "args"];
const ANNOTATION_WORDS: &[&str] = &["annotazione", "annotation", "annotazioni", "annotations"];

/// How a name is matched, by the verb that says it.
const NAME_VERBS: &[(&str, NameMatch)] = &[
    ("iniziano", NameMatch::Starts), ("inizia", NameMatch::Starts), ("iniziante", NameMatch::Starts), ("inizianti", NameMatch::Starts),
    ("cominciano", NameMatch::Starts), ("comincia", NameMatch::Starts), ("partono", NameMatch::Starts), ("start", NameMatch::Starts),
    ("starts", NameMatch::Starts), ("starting", NameMatch::Starts), ("begin", NameMatch::Starts), ("begins", NameMatch::Starts),
    ("beginning", NameMatch::Starts), ("prefisso", NameMatch::Starts), ("prefix", NameMatch::Starts),
    ("finiscono", NameMatch::Ends), ("finisce", NameMatch::Ends), ("terminano", NameMatch::Ends), ("termina", NameMatch::Ends),
    ("terminanti", NameMatch::Ends), ("end", NameMatch::Ends), ("ends", NameMatch::Ends), ("ending", NameMatch::Ends),
    ("suffisso", NameMatch::Ends), ("suffix", NameMatch::Ends),
    ("contengono", NameMatch::Contains), ("contiene", NameMatch::Contains), ("contenenti", NameMatch::Contains), ("contenente", NameMatch::Contains),
    ("containing", NameMatch::Contains), ("contain", NameMatch::Contains), ("contains", NameMatch::Contains), ("includono", NameMatch::Contains),
    ("like", NameMatch::Contains), ("simili", NameMatch::Contains),
    ("chiamati", NameMatch::Equals), ("chiamate", NameMatch::Equals), ("chiamato", NameMatch::Equals), ("chiamata", NameMatch::Equals),
    ("named", NameMatch::Equals), ("called", NameMatch::Equals),
];
/// The words before a name's verb that say nothing more: `il cui nome inizia`, `con nome che inizia`, `whose name starts`.
const NAME_PREAMBLE: &[&str] = &["che", "that", "which", "il", "cui", "nome", "nomi", "name", "names", "whose", "con", "col", "with", "a", "the", "loro", "their", "its", "il"];
/// What may stand between a name's verb and the name: `inizia con`, `comincia per`, `finisce in`.
const NAME_LINKS: &[&str] = &["con", "per", "da", "in", "with", "by", "a", "the", "il", "lo", "la", "le", "i"];

/// Verbs of a supertype, and what they say.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Super {
    Extends,
    Implements,
    Either,
}

const SUPER_VERBS: &[(&str, Super)] = &[
    ("estendono", Super::Extends), ("estende", Super::Extends), ("estendenti", Super::Extends), ("estendente", Super::Extends), ("extend", Super::Extends),
    ("extends", Super::Extends), ("extending", Super::Extends), ("ereditano", Super::Extends), ("eredita", Super::Extends), ("inherit", Super::Extends),
    ("inherits", Super::Extends), ("inheriting", Super::Extends), ("figlie", Super::Extends), ("figli", Super::Extends), ("sottoclassi", Super::Extends),
    ("subclasses", Super::Extends), ("estensioni", Super::Extends),
    ("implementano", Super::Implements), ("implementa", Super::Implements), ("implementanti", Super::Implements), ("implement", Super::Implements),
    ("implements", Super::Implements), ("implementing", Super::Implements), ("implementazioni", Super::Implements), ("implementations", Super::Implements),
    ("implementors", Super::Implements),
    ("derivano", Super::Either), ("deriva", Super::Either), ("derivate", Super::Either), ("derivati", Super::Either), ("derived", Super::Either),
    ("sottotipi", Super::Either), ("subtypes", Super::Either), ("discendono", Super::Either),
];

const RETURNS: &[&str] = &["restituiscono", "restituisce", "ritornano", "ritorna", "tornano", "torna", "returning", "return", "returns", "restituenti"];
const TAKES: &[&str] = &["prendono", "prende", "accettano", "accetta", "ricevono", "riceve", "taking", "take", "takes", "accepting", "accept", "accepts"];

impl Reader {
    /// `che` / `that` (and a `non` after it, which negates what follows).
    fn relative(&mut self, i: usize) -> usize {
        let mut j = i;
        if self.is(j, RELATIVE) {
            j += 1;
        }
        j
    }

    /// `con @X` / `senza @X`, `con javadoc` / `senza costanti`, `con parametro X`, `che hanno …` / `che non hanno …`,
    /// `with no …`.
    pub(super) fn with_or_without(&mut self, i: usize) -> Option<usize> {
        let mut j = self.relative(i);
        let relative = j > i;
        let mut without = false;
        if relative && self.is(j, &["non", "not", "don't", "doesn't"]) {
            without = true;
            j += 1;
        }
        if relative {
            // `che hanno`, `che non hanno`, `that have`, `which don't have`
            if !self.is(j, &["hanno", "ha", "have", "has", "contengono", "contain", "possiedono"]) {
                return None;
            }
            j += 1;
        } else if self.is(j, WITHOUT) {
            without = true;
            j += 1;
            // `privi di`
            if self.is(j, &["di", "of"]) {
                j += 1;
            }
        } else if self.is(j, WITH) {
            j += 1;
            // `with no`
            if self.is(j, &["no", "nessun", "nessuna", "nessuno"]) {
                without = true;
                j += 1;
            }
        } else {
            return None;
        }
        let k = self.skip_articles(j, false);
        let filter = self.with_target(k, without)?;
        let (filter, end) = filter;
        self.push(filter);
        self.take(i, end);
        Some(end)
    }

    /// What follows `con` / `senza`, and where it ends.
    fn with_target(&mut self, k: usize, without: bool) -> Option<(Filter, usize)> {
        let wrap = |f: Filter| if without { f.not() } else { f };
        // `@X`
        if self.shape(k) == Some(Shape::Annotation) && self.free(k) {
            return Some((wrap(Filter::Annotated { name: self.t[k].value() }), k + 1));
        }
        // `l'annotazione X`, `the X annotation`
        if self.is(k, ANNOTATION_WORDS) {
            if let Some(v) = self.value_at(k + 1, true).filter(|_| !self.is(k + 1, ENTITY_KEYS)) {
                return Some((wrap(Filter::Annotated { name: v }), k + 2));
            }
        }
        if let Some(v) = self.value_at(k, true).filter(|_| matches!(self.shape(k), Some(Shape::Name | Shape::Word)) && self.is(k + 1, ANNOTATION_WORDS)) {
            return Some((wrap(Filter::Annotated { name: v }), k + 2));
        }
        // `con parametro idCliente`, `con un parametro di tipo Long`, `with a parameter of type String`
        if self.is(k, PARAMS) {
            let p = self.skip_articles(k + 1, false);
            if self.is(p, &["di", "del", "of"]) && self.is(p + 1, &["tipo", "type"]) {
                let v = self.value_at(p + 2, true)?;
                return Some((wrap(Filter::Param { name: None, of_type: Some(v) }), p + 3));
            }
            if self.is(p, &["tipo", "type", "typed"]) {
                let v = self.value_at(p + 1, true)?;
                return Some((wrap(Filter::Param { name: None, of_type: Some(v) }), p + 2));
            }
            if let Some(v) = self.value_at(p, false).filter(|_| matches!(self.shape(p), Some(Shape::Name | Shape::Word | Shape::Quoted)) && !self.knows_word(p)) {
                return Some((wrap(Filter::Param { name: Some(v), of_type: None }), p + 1));
            }
        }
        // `senza javadoc`, `con costanti`, `senza test`
        if let Some(facet) = self.sense(k, FACETS) {
            return Some((wrap(Filter::Has { facet }), k + 1));
        }
        // `con Transactional` (the `@` left out): a name of the code, typed as one
        if matches!(self.shape(k), Some(Shape::Name)) || self.free(k) && self.t[k].capital() && self.shape(k) == Some(Shape::Word) && !self.knows_word(k) {
            let v = self.t[k].value();
            return Some((wrap(Filter::Annotated { name: v }), k + 1));
        }
        None
    }

    /// A word the layer reads as one of its own.
    fn knows_word(&self, i: usize) -> bool {
        let k = self.key(i);
        vocab::lookup(ENTITIES, k).is_some() || vocab::lookup(MODIFIERS, k).is_some() || vocab::lookup(FACETS, k).is_some() || vocab::lookup(FACET_ADJECTIVES, k).is_some()
    }

    /// `annotati con X`, `annotated with @X`, `marcati come X`.
    pub(super) fn annotated(&mut self, i: usize) -> Option<usize> {
        const MARKED: &[&str] = &["annotati", "annotate", "annotato", "annotata", "annotated", "marcati", "marcate", "marked", "taggati", "tagged", "decorati", "decorated"];
        if !self.is(i, MARKED) {
            return None;
        }
        let mut j = i + 1;
        if self.is(j, &["con", "with", "by", "da", "come", "as", "using"]) {
            j += 1;
        }
        j = self.skip_articles(j, false);
        if self.is(j, ANNOTATION_WORDS) {
            j += 1;
        }
        let v = self.value_at(j, true)?;
        self.push(Filter::Annotated { name: v });
        self.take(i, j + 1);
        Some(j + 1)
    }

    /// `che iniziano con Abstract`, `il cui nome finisce in Impl`, `che contengono Order`, `con Order nel nome`, `named
    /// X`, `di nome X`.
    pub(super) fn name_match(&mut self, i: usize) -> Option<usize> {
        // `di nome X`, `col nome X`, `with the name X`
        if self.is(i, &["di", "col", "con", "with", "of"]) {
            let j = self.skip_articles(i + 1, false);
            if self.is(j, &["nome", "name"]) && !self.is(j + 1, &["che", "that", "which"]) {
                let v = self.value_at(j + 1, true)?;
                return Some(self.named(i, j + 2, NameMatch::Equals, v));
            }
        }
        // `con Order nel nome`, `with Order in the name`
        if self.is(i, &["con", "with", "col"]) {
            if let Some(v) = self.value_at(i + 1, true) {
                let j = self.skip_articles(i + 2, true);
                if j > i + 2 && self.is(j, &["nome", "name", "names", "nomi"]) {
                    return Some(self.named(i, j + 1, NameMatch::Contains, v));
                }
            }
        }
        let mut j = i;
        while self.is(j, NAME_PREAMBLE) {
            j += 1;
        }
        let how = NAME_VERBS.iter().find(|(w, _)| self.is(j, &[w])).map(|(_, h)| *h)?;
        // a preamble alone (`con`) is not this reader's unless a verb follows
        let mut k = j + 1;
        // `inizia con`, `comincia per`, `ending in`, `start with the letters`
        while self.is(k, NAME_LINKS) {
            k += 1;
        }
        if self.is(k, &["lettere", "letters", "parola", "word", "stringa", "string", "testo", "text"]) {
            k += 1;
        }
        let v = self.value_at(k, true)?;
        Some(self.named(i, k + 1, how, v.trim_matches('*').to_string()))
    }

    fn named(&mut self, from: usize, to: usize, how: NameMatch, text: String) -> usize {
        // a route: `endpoint che iniziano con /api`
        let f = if self.entity == Some(Entity::Endpoints) && text.starts_with('/') { Filter::Path { text } } else { Filter::Name { how, text } };
        self.push(f);
        self.take(from, to);
        to
    }

    /// `che estendono BaseService`, `che implementano Notifier`, `sottoclassi di X`, `extending X`, `che estendono o
    /// implementano X`, `che non estendono X`.
    pub(super) fn supertype(&mut self, i: usize) -> Option<usize> {
        let mut j = self.relative(i);
        let mut negated = false;
        if j > i && self.is(j, &["non", "not", "don't", "doesn't"]) {
            negated = true;
            j += 1;
        }
        let mut how = SUPER_VERBS.iter().find(|(w, _)| self.is(j, &[w])).map(|(_, s)| *s)?;
        j += 1;
        // `estendono o implementano`
        if self.is(j, &["o", "or", "oppure", "e", "and"]) {
            if let Some(other) = SUPER_VERBS.iter().find(|(w, _)| self.is(j + 1, &[w])).map(|(_, s)| *s) {
                if other != how {
                    how = Super::Either;
                }
                j += 2;
            }
        }
        // `ereditano da`, `figlie di`, `derived from`, `subclasses of`
        if self.is(j, &["da", "di", "dalla", "dal", "della", "del", "from", "of"]) {
            j += 1;
        }
        j = self.skip_articles(j, false);
        // `l'interfaccia Notifier`, `the class BaseService`
        if self.is(j, &["classe", "class", "interfaccia", "interface"]) {
            j += 1;
        }
        let v = self.value_at(j, true)?;
        // `le implementazioni di X` asks about the types themselves
        if self.entity.is_none() {
            self.entity = Some(Entity::Types);
            self.entity_at = Some(i);
        }
        let f = match how {
            Super::Extends => Filter::Extends { name: v },
            Super::Implements => Filter::Implements { name: v },
            Super::Either => Filter::Subtype { name: v },
        };
        self.push(if negated { f.not() } else { f });
        self.take(i, j + 1);
        Some(j + 1)
    }

    /// `di tipo X`, `che restituiscono X`, `che prendono X`.
    pub(super) fn typed(&mut self, i: usize) -> Option<usize> {
        // `di tipo X`, `of type X`
        let j = if self.is(i, &["di", "del", "of", "with"]) { i + 1 } else { i };
        if self.is(j, &["tipo", "type", "typed"]) && (j > i || self.key(j) == "typed") {
            let v = self.value_at(j + 1, true)?;
            let key = v.to_lowercase();
            let f = if let Some((Entity::Types, Some(kind))) = vocab::lookup(ENTITIES, &key).map(|(e, _)| e) {
                Filter::Kinds { kinds: vec![kind] }
            } else if self.entity == Some(Entity::Files) && (EXTENSIONS.contains(&key.trim_start_matches('.')) || v.starts_with('.')) {
                Filter::Extension { ext: key.trim_start_matches('.').to_string() }
            } else if self.entity == Some(Entity::Types) {
                Filter::Subtype { name: v }
            } else {
                Filter::OfType { name: v }
            };
            self.push(f);
            self.take(i, j + 2);
            return Some(j + 2);
        }
        let j = self.relative(i);
        if self.is(j, RETURNS) {
            let k = self.skip_articles(j + 1, false);
            // `che non restituiscono niente`: the negation and the `niente` are one, `void`
            if self.is(k, &["niente", "nulla", "nothing"]) {
                self.negated = false;
                self.push(Filter::OfType { name: "void".into() });
                self.take(i, k + 1);
                return Some(k + 1);
            }
            let v = self.value_at(k, true).filter(|v| looks_like_type(v))?;
            self.push(Filter::OfType { name: v });
            self.take(i, k + 1);
            return Some(k + 1);
        }
        if self.is(j, TAKES) {
            let k = self.skip_articles(j + 1, false);
            let v = self.value_at(k, true).filter(|v| looks_like_type(v))?;
            self.push(Filter::Param { name: None, of_type: Some(v) });
            self.take(i, k + 1);
            return Some(k + 1);
        }
        None
    }

    /// The words whose shape says what they are: `@X`, `.jsp`, `*Impl`, `/ordini`, `POST`; and an extension said as a word
    /// after `file` (`i file jsp`).
    pub(super) fn marks(&mut self, i: usize) -> Option<usize> {
        if !self.free(i) {
            return None;
        }
        let t = self.t[i].clone();
        let f = match t.shape {
            Shape::Annotation => Filter::Annotated { name: t.value() },
            Shape::Extension => {
                if self.entity.is_none() {
                    self.entity = Some(Entity::Files);
                    self.entity_at = Some(i);
                }
                Filter::Extension { ext: t.value() }
            }
            Shape::Pattern => {
                let core = t.raw.trim_matches('*').to_string();
                let how = match (t.raw.starts_with('*'), t.raw.ends_with('*')) {
                    (true, true) => NameMatch::Contains,
                    (true, false) => NameMatch::Ends,
                    (false, true) => NameMatch::Starts,
                    (false, false) => NameMatch::Contains,
                };
                Filter::Name { how, text: core }
            }
            Shape::Path if self.entity == Some(Entity::Endpoints) => Filter::Path { text: t.raw.clone() },
            Shape::Path => Filter::Folder { path: t.raw.trim_matches(['/', '\\']).to_string() },
            _ if HTTP.contains(&t.key.as_str()) && (t.raw.chars().all(|c| c.is_ascii_uppercase()) || self.entity == Some(Entity::Endpoints)) && self.entity.is_some() => {
                Filter::Http { method: t.raw.to_uppercase() }
            }
            Shape::Word if self.entity == Some(Entity::Files) && EXTENSIONS.contains(&t.key.as_str()) => Filter::Extension { ext: t.key.clone() },
            _ => return None,
        };
        self.push(f);
        self.take(i, i + 1);
        Some(i + 1)
    }

    /// `pubblici`, `non final`, `statiche`, `package private`.
    pub(super) fn modifier(&mut self, i: usize) -> Option<usize> {
        if self.is(i, &["package", "package-private", "packageprivate"]) && (self.key(i) != "package" || self.is(i + 1, &["private", "privato", "privati", "privata", "privates"])) {
            let end = if self.key(i) == "package" { i + 2 } else { i + 1 };
            self.push(Filter::Modifier { modifier: crate::project_query::model::Modifier::Package });
            self.take(i, end);
            return Some(end);
        }
        let modifier = self.sense(i, MODIFIERS)?;
        self.push(Filter::Modifier { modifier });
        self.take(i, i + 1);
        Some(i + 1)
    }

    /// `documentati`, `non testati`, `vuote`, `untested`.
    pub(super) fn facet_adjective(&mut self, i: usize) -> Option<usize> {
        let (facet, present) = self.sense(i, FACET_ADJECTIVES)?;
        let f = Filter::Has { facet };
        self.push(if present { f } else { f.not() });
        self.take(i, i + 1);
        Some(i + 1)
    }
}

/// The keys of the nouns a question can be about, for a check that wants no typo.
const ENTITY_KEYS: &[&str] = &["classi", "classe", "metodi", "metodo", "campi", "campo", "interfacce", "interfaccia", "file", "cartelle", "package"];

/// Whether a word can be a type a method returns or takes: a name of the code (`List`, `OrderDto`), a primitive, a
/// qualified or generic one — not a word of the domain (`che restituisce i messaggi` describes code to write).
fn looks_like_type(v: &str) -> bool {
    const PRIMITIVES: &[&str] = &["int", "long", "boolean", "double", "float", "short", "byte", "char", "void"];
    v.starts_with(|c: char| c.is_uppercase()) || PRIMITIVES.contains(&v) || v.contains(['.', '<', '['])
}
