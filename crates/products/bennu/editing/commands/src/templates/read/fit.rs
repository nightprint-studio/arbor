//! How a shape fits a command, measure by measure: the type the caret's place wants, the verb, the number, the method's
//! words said, the fields named, a page asked for — what the ranking reads.

use crate::decl::{subject_of, Decls};
use crate::expr::Binding;
use crate::grammar::{action_of, Action};
use crate::templates::synth::PAGE;
use crate::templates::Shape;
use crate::words::{self, names, subwords, PAGED};

/// How a call's result fits the type the caret's place wants: 1 it is that type, ½ it is of the same family (another
/// number, another collection, the same container of something else), -1 it cannot be (a list where a number is wanted,
/// an `Optional` where a list is), 0 when either says nothing.
pub(crate) fn type_fit(ret: &str, expected: Option<&str>) -> f32 {
    let Some(want) = expected.filter(|w| !w.is_empty()) else { return 0.0 };
    if ret.is_empty() {
        return 0.0;
    }
    let squeezed = |t: &str| t.replace(' ', "");
    if squeezed(ret) == squeezed(want) {
        return 1.0;
    }
    let base = |t: &str| t.split('<').next().unwrap_or(t).trim().to_string();
    let family = |t: &str| match t {
        "long" | "int" | "short" | "Long" | "Integer" | "Short" | "double" | "Double" | "float" | "Float" | "BigDecimal" | "BigInteger" => 1,
        "List" | "Set" | "Collection" | "Iterable" | "Page" | "Slice" | "Stream" => 2,
        "boolean" | "Boolean" => 3,
        "Optional" => 4,
        "void" => 5,
        "String" => 6,
        _ => 0,
    };
    let (r, w) = (base(ret), base(want));
    let (fr, fw) = (family(&r), family(&w));
    if r == w || (fr != 0 && fr == fw) {
        return 0.5;
    }
    if fr != 0 && fw != 0 {
        return -1.0;
    }
    0.0
}

/// A method whose name or slots speak of a page without taking one: `getPage`, `int page`.
pub(super) fn names_page(shape: &Shape) -> bool {
    let paging = |name: &str| subwords(name).iter().any(|w| PAGED.contains(&w.as_str()));
    paging(&shape.method) || shape.slots.iter().any(|s| s.1 != PAGE && paging(&s.0))
}

/// A call that gives a page: its name or slots speak of one ([`names_page`]), or its result is a page (`Page<…>`,
/// `PagedResult<…>`).
pub(super) fn says_page(shape: &Shape) -> bool {
    let head = shape.ret.split('<').next().unwrap_or(&shape.ret);
    names_page(shape) || subwords(head).iter().any(|w| PAGED.contains(&w.as_str()) || w == "paged")
}

/// The command's words that are a method's own: not a verb (`lista` does not say `list` over `search`), not the receiver's
/// subject (`messaggi` names the service, not `findMessages` over `list`).
/// And the words the project says the method with (its javadoc, the tests that call it) count the same.
pub(super) fn method_words_said(shape: &Shape, decls: &Decls, tokens: &[String]) -> usize {
    let subject = subject_of(&shape.receiver_type);
    let own = subwords(&shape.method)
        .iter()
        .filter(|m| !subject.iter().any(|s| words::same(s, m)))
        .filter(|m| tokens.iter().any(|t| words::verb(t).is_none() && names(t, m)))
        .count();
    let aliases = decls
        .aliases_of(&shape.receiver_type, &shape.method)
        .iter()
        .chain(&shape.aliases)
        .filter(|a| !subject.iter().any(|s| words::same(s, a)))
        .filter(|a| tokens.iter().any(|t| words::verb(t).is_none() && names(t, a)))
        .count();
    own + aliases.min(3)
}

/// The method's words the command says only in another form — another inflection (`inviate` for `invia`), or the verb of a
/// noun (`spedite` for `spedizione`) — the ones [`method_words_said`] does not already count.
pub(super) fn lemma_words_said(shape: &Shape, tokens: &[String]) -> usize {
    let lx = arbor_phrase::prelude::lexicon();
    subwords(&shape.method)
        .iter()
        .filter(|m| m.chars().count() > 3 && !tokens.iter().any(|t| names(t, m)))
        .filter(|m| tokens.iter().any(|t| t.chars().count() > 3 && (lx.same(t, m) || arbor_phrase::prelude::names_by_verb(t, m))))
        .count()
}

/// What the command's verb asks (`elenca`, `elencami`, `conta`, `elimina`), through its lemma when its form is not listed.
fn command_action(tokens: &[String]) -> Option<Action> {
    tokens.iter().find_map(|t| words::verb(t).or_else(|| arbor_phrase::prelude::lexicon().lemmas(t).iter().find_map(|l| words::verb(l))))
}

/// 1 when the command's verb is what the method does, 0 otherwise or when either says nothing.
pub(super) fn verb_fit(shape: &Shape, tokens: &[String]) -> f32 {
    match (command_action(tokens), action_of(&shape.method)) {
        (Some(said), Some(does)) if said == does => 1.0,
        _ => 0.0,
    }
}

/// 1 when a plural subject meets a method giving several (or a singular one giving one), -1 when they disagree, 0 when
/// either cannot be told.
pub(super) fn number_fit(shape: &Shape, tokens: &[String]) -> f32 {
    match (subject_number(shape, tokens), returns_many(&shape.ret)) {
        (Some(plural), Some(many)) if plural == many => 1.0,
        (Some(_), Some(_)) => -1.0,
        _ => 0.0,
    }
}

/// How many of the fields a binding fills the command names (`stato bozza` names `stato`).
pub(super) fn fields_said(b: &Binding, tokens: &[String]) -> usize {
    b.told
        .iter()
        .filter_map(|t| t.split([' ', '=', '≠']).next())
        .map(|f| f.rsplit('.').next().unwrap_or(f))
        .filter(|f| {
            let parts = subwords(f);
            !parts.is_empty() && parts.iter().all(|p| tokens.iter().any(|t| names(t, p)))
        })
        .count()
}

/// The command's word that names what the shape gives back (`messaggi` for a `List<Message>`): the number is the thing's,
/// not the service's — a service is often named in the plural whatever its methods return.
pub(super) fn subject_word(shape: &Shape, tokens: &[String]) -> Option<String> {
    let subject = subject_of(returned_element(&shape.ret)?);
    tokens.iter().find(|t| subject.iter().any(|s| names(t, s))).cloned()
}

/// The type a call gives back, inside its wrapper (`Comunicazione` of `Optional<Comunicazione>`, `PagedResult<Pratica>`, an
/// array): `None` for a primitive or a lower-case name.
pub(super) fn returned_element(ret: &str) -> Option<&str> {
    let element = ret.rsplit('<').next().unwrap_or(ret).trim_end_matches(['>', ']', '[']).trim();
    element.starts_with(|c: char| c.is_ascii_uppercase()).then_some(element)
}

/// Whether the receiver is said in the plural.
pub(super) fn subject_number(shape: &Shape, tokens: &[String]) -> Option<bool> {
    subject_word(shape, tokens).and_then(|w| words::number(&w))
}

/// Whether a return type is several things (`List<…>`, a page, an array), one (`Optional<…>`, an entity), or neither
/// (a count, a flag, nothing).
pub fn returns_many(ret: &str) -> Option<bool> {
    let head = ret.split('<').next().unwrap_or(ret).trim();
    const MANY: &[&str] = &["List", "Set", "Collection", "Page", "Slice", "Stream", "Iterable", "Flux", "Iterator", "SortedSet", "Queue", "Deque"];
    if ret.ends_with("[]") || MANY.contains(&head) {
        return Some(true);
    }
    // a project's own wrapper of several (`PagedResult<T>`, `PageDto<T>`, `ResultList<T>`, `ListaRisultati<T>`): generic, and
    // its name says a page or a list
    const MANY_WORDS: &[&str] = &["page", "paged", "pages", "pagina", "paginata", "paginato", "paginati", "list", "lista", "elenco", "slice", "collection", "results", "risultati", "items", "rows"];
    if ret.contains('<') && subwords(head).iter().any(|w| MANY_WORDS.contains(&w.as_str())) {
        return Some(true);
    }
    if head == "Optional" || head == "Mono" {
        return Some(false);
    }
    let scalar = matches!(head, "" | "void" | "Void" | "boolean" | "Boolean" | "int" | "Integer" | "long" | "Long" | "String" | "double" | "Double" | "BigDecimal" | "Map");
    (!scalar && head.starts_with(|c: char| c.is_ascii_uppercase())).then_some(false)
}

/// Whether the command says a method's whole name: typed as it is (`isTenderExpired`, `is_tender_expired`), or every word
/// of it (`is tender expired`) — a name of two words at least, or of one long word typed exactly.
pub(super) fn method_named(method: &str, tokens: &[String]) -> bool {
    let mut parts = subwords(method);
    // `is_ordine_scaduto` is said `ordine scaduto` too: the question word is the call's form, not its content
    if parts.len() > 2 && matches!(parts[0].as_str(), "is" | "has" | "can") && !tokens.iter().any(|t| *t == parts[0]) {
        parts.remove(0);
    }
    match parts.as_slice() {
        [one] => one.chars().count() >= 5 && tokens.iter().any(|t| t == one),
        _ => parts.iter().all(|p| tokens.iter().any(|t| names(t, p))),
    }
}

/// Whether a shape writes one of its values through a call that says «not» (`not_value(⦃0⦄)`, `Filters.ne(⦃1⦄)`).
pub(super) fn wraps_with_not(text: &str) -> bool {
    text.match_indices("(⦃").any(|(at, _)| {
        let name: String = text[..at].chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().chars().rev().collect();
        subwords(&name).iter().any(|w| matches!(w.as_str(), "not" | "ne" | "neq" | "exclude" | "excluding"))
    })
}

/// Whether a method's name says something beyond a verb and its service's subject (`is_ordine_scaduto` says «scaduto»;
/// `lista_comunicazioni` on a `ComunicazioniService` says nothing more): only then does naming it in full single it out.
pub(super) fn says_more_than_its_service(shape: &Shape) -> bool {
    let subject = subject_of(&shape.receiver_type);
    subwords(&shape.method)
        .iter()
        .any(|w| w.chars().count() > 2 && !matches!(w.as_str(), "is" | "has" | "can" | "by" | "for" | "all") && words::verb(w).is_none() && action_of(w).is_none() && !subject.iter().any(|s| names(w, s)))
}
