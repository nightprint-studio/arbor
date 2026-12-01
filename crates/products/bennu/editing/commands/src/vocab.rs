//! The words the readers of commands share, kept in one place: the shorthands of a quick note, the words that only glue
//! or soften a sentence, the ones that ask to see or to count, negations. A list two readers need lives here — a word
//! learned once is learned by every reader, and no two readers disagree on what `x` or `nn` stands for.
//!
//! What a word means for one reader only (the dictionary of code values in [`crate::words`], the structure of the
//! project in [`crate::project_query`]) stays with that reader.

/// Where a shorthand applies: everywhere, or only where a sentence is prose (a question, the intent of a command) —
/// `u` is `you` in a question and may be a variable in code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Everywhere,
    Prose,
    Code,
}

/// The shorthands a quick note is written with, and the word each stands for.
const SHORTHANDS: &[(&str, &str, Scope)] = &[
    ("x", "per", Scope::Everywhere), ("cn", "con", Scope::Everywhere), ("nn", "non", Scope::Everywhere), ("k", "che", Scope::Everywhere),
    ("ke", "che", Scope::Everywhere), ("ch", "che", Scope::Everywhere), ("tt", "tutti", Scope::Everywhere), ("qnd", "quando", Scope::Everywhere),
    ("qdo", "quando", Scope::Prose), ("cmq", "comunque", Scope::Everywhere), ("sl", "solo", Scope::Everywhere), ("qlc", "qualche", Scope::Everywhere),
    ("dx", "destra", Scope::Everywhere), ("sx", "sinistra", Scope::Everywhere), ("mtd", "metodo", Scope::Everywhere), ("fn", "funzione", Scope::Everywhere),
    ("w", "with", Scope::Everywhere), ("wo", "without", Scope::Everywhere),
    // a message, in code a value of one; in prose the messages talked about
    ("msg", "messaggio", Scope::Code), ("msgs", "messaggi", Scope::Everywhere), ("msg", "messaggi", Scope::Prose),
    ("ord", "ordina", Scope::Code), ("decr", "decrescente", Scope::Code), ("cresc", "crescente", Scope::Code),
    ("xké", "perché", Scope::Prose), ("xke", "perché", Scope::Prose), ("xk", "perché", Scope::Prose), ("xche", "perché", Scope::Prose),
    ("perche", "perché", Scope::Prose), ("cm", "come", Scope::Prose), ("qsto", "questo", Scope::Prose), ("qsta", "questa", Scope::Prose),
    ("qst", "questo", Scope::Prose), ("anke", "anche", Scope::Prose), ("pls", "please", Scope::Prose), ("plz", "please", Scope::Prose),
    ("u", "you", Scope::Prose), ("r", "are", Scope::Prose), ("cos", "cosa", Scope::Prose), ("cose", "cosa", Scope::Prose), ("cosè", "cosa", Scope::Prose),
    ("dv", "dove", Scope::Prose), ("sn", "sono", Scope::Prose), ("+", "più", Scope::Prose),
    // the words of a question about the project, as they are typed in a hurry
    ("qnt", "quanti", Scope::Prose), ("qnti", "quanti", Scope::Prose), ("qnte", "quante", Scope::Prose), ("qte", "quante", Scope::Prose),
    ("pkg", "package", Scope::Prose), ("pkgs", "package", Scope::Prose), ("cartel", "cartella", Scope::Prose), ("intf", "interfacce", Scope::Prose),
    ("itf", "interfacce", Scope::Prose), ("cls", "classi", Scope::Prose), ("ann", "annotazione", Scope::Prose), ("jdoc", "javadoc", Scope::Prose),
    ("nr", "numero", Scope::Prose), ("num", "numero", Scope::Prose), ("tot", "totale", Scope::Prose),
];

/// A word as written, or what its shorthand stands for where `scope` reads.
pub fn expand(w: &str, scope: Scope) -> &str {
    let fits = |s: Scope| s == Scope::Everywhere || s == scope;
    SHORTHANDS.iter().find(|(short, _, s)| *short == w && fits(*s)).map_or(w, |(_, long, _)| long)
}

/// Every shorthand that applies where `scope` reads, with the word it stands for (for the page that lists the words).
pub fn shorthands(scope: Scope) -> impl Iterator<Item = (&'static str, &'static str)> {
    SHORTHANDS.iter().filter(move |(_, _, s)| *s == Scope::Everywhere || *s == scope).map(|(a, b, _)| (*a, *b))
}

/// Articles, with the prepositions they fuse with (`degli`, `nella`, `all'`), Italian and English: a word that says only
/// which one, never what.
pub const ARTICLES: &[&str] = &[
    "il", "lo", "la", "i", "gli", "le", "l", "l'", "un", "una", "uno", "un'", "the", "a", "an",
];

/// Prepositions, plain and fused with an article.
pub const PREPOSITIONS: &[&str] = &[
    "di", "del", "dello", "della", "dei", "degli", "delle", "dell", "dell'", "d'", "a", "al", "allo", "alla", "ai", "agli", "alle", "all", "all'",
    "da", "dal", "dallo", "dalla", "dai", "dagli", "dalle", "dall", "dall'", "in", "nel", "nello", "nella", "nei", "negli", "nelle", "nell", "nell'",
    "su", "sul", "sullo", "sulla", "sui", "sugli", "sulle", "sull", "sull'", "con", "col", "coi", "per", "tra", "fra",
    "of", "in", "on", "at", "to", "for", "from", "with", "by", "into", "within",
];

/// Words that only make a request polite or personal: `per favore`, `puoi`, `mi`, `vorrei sapere`, `please`, `can you`.
pub const POLITE: &[&str] = &[
    "per", "favore", "piacere", "cortesia", "puoi", "potresti", "riesci", "mi", "ci", "vorrei", "voglio", "volevo", "sapere", "fammi", "fai", "please",
    "can", "could", "would", "you", "me", "let", "kindly", "pls",
];

/// Verbs and question words that ask to see what there is: `trova`, `elenca`, `mostrami`, `quali`, `find`, `show`, `which`.
pub const FIND: &[&str] = &[
    "trova", "trovami", "cerca", "cercami", "mostra", "mostrami", "elenca", "elencami", "lista", "listami", "dammi", "dimmi", "visualizza",
    "vedere", "vedi", "quali", "quale", "find", "show", "list", "which", "what", "search", "get", "give", "display", "tell",
];

/// Words that ask how many: `conta`, `contami`, `quanti`, `quante`, `count`.
pub const COUNT: &[&str] = &["conta", "contami", "conti", "contare", "conteggia", "quanti", "quante", "quanto", "count", "tally"];

/// Words that negate what follows.
pub const NEGATIONS: &[&str] = &["non", "not", "no", "senza", "without", "tranne", "except"];

/// Whether `w` is in `list` (a word already lower case).
pub fn is(w: &str, list: &[&str]) -> bool {
    list.contains(&w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shorthand_reads_where_it_applies() {
        assert_eq!(expand("x", Scope::Code), "per");
        assert_eq!(expand("x", Scope::Prose), "per");
        assert_eq!(expand("msg", Scope::Code), "messaggio");
        assert_eq!(expand("msg", Scope::Prose), "messaggi");
        assert_eq!(expand("u", Scope::Code), "u", "a one-letter name in code stays a name");
        assert_eq!(expand("u", Scope::Prose), "you");
        assert_eq!(expand("qnte", Scope::Prose), "quante");
        assert_eq!(expand("pkg", Scope::Prose), "package");
        assert_eq!(expand("parola", Scope::Prose), "parola");
    }

    #[test]
    fn the_lists_are_lower_case_and_unique_per_scope() {
        for (a, _, _) in SHORTHANDS {
            assert_eq!(*a, a.to_lowercase());
        }
        for scope in [Scope::Code, Scope::Prose] {
            let all: Vec<&str> = shorthands(scope).map(|(a, _)| a).collect();
            let mut unique = all.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(all.len(), unique.len(), "a shorthand stands for one word in {scope:?}");
        }
    }
}
