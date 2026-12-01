//! Bennu's own templates: every piece of code a command writes that the project does not already write its own way, kept as
//! Java text in `catalog/bennu.java` instead of in the code that fills it. The code here only reads that file and fills the
//! `⦃name⦄` placeholders: which shapes exist, and what they look like, is the file's business.
//!
//! Entries whose ids share a prefix are alternatives found by the words that ask for them (`sort.helper.merge` for «merge»,
//! `jpa.op.containing` for «contiene»): a new algorithm or operator is a new entry, not new code.

use std::collections::HashMap;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

const BENNU: &str = include_str!("../catalog/bennu.java");

/// One template.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    /// The words that ask for this entry among its alternatives.
    pub words: Vec<String>,
    /// What the entry says about itself (`name=mergeSort`, `keyword=Containing`).
    pub keys: HashMap<String, String>,
    pub text: String,
}

impl Entry {
    pub fn key(&self, k: &str) -> &str {
        self.keys.get(k).map_or("", String::as_str)
    }

    /// The text with its placeholders filled.
    pub fn render(&self, fills: &[(&str, &str)]) -> String {
        fill(&self.text, fills)
    }
}

#[derive(Debug, Default)]
pub struct Catalog {
    entries: Vec<Entry>,
}

/// `⦃name⦄` → its value, for every pair; a placeholder with no value stays as it is.
pub fn fill(text: &str, fills: &[(&str, &str)]) -> String {
    let mut out = text.to_string();
    for (k, v) in fills {
        out = out.replace(&format!("⦃{k}⦄"), v);
    }
    out
}

impl Catalog {
    /// The catalog in use: the user's own templates over Bennu's (an entry of the same id replaces Bennu's; a new one in a
    /// family is one more alternative).
    pub fn bennu() -> &'static Catalog {
        let p = current().load(Ordering::Acquire);
        // SAFETY: the pointer is always a leaked `Box<Catalog>`, set once at start and replaced only by `use_user`; a catalog
        // is never freed, so every reference handed out stays valid.
        unsafe { &*p }
    }

    /// Bennu's own catalog, without the user's.
    pub fn builtin() -> &'static Catalog {
        static BUILTIN: OnceLock<Catalog> = OnceLock::new();
        BUILTIN.get_or_init(|| Catalog::parse(BENNU))
    }

    /// The user's templates (`.arbor/bennu/templates.java` in a project, the profile's): their entries first, then Bennu's
    /// not replaced. The same sources as last time change nothing; new ones leave the old catalog behind (a few kilobytes,
    /// only when the user edits a template file).
    pub fn use_user(sources: &[String]) {
        static LAST: Mutex<Option<Vec<String>>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
        if last.as_deref() == Some(sources) || (last.is_none() && sources.is_empty()) {
            return;
        }
        current().store(Box::into_raw(Box::new(Catalog::layered(sources))), Ordering::Release);
        *last = Some(sources.to_vec());
    }

    /// The user's sources over Bennu's catalog: the first source wins over the next, every one over Bennu.
    pub fn layered(sources: &[String]) -> Catalog {
        let mut entries: Vec<Entry> = Vec::new();
        for src in sources {
            for e in Catalog::parse(src).entries.into_iter().filter(|e| !e.id.is_empty() && !e.text.is_empty()) {
                if !entries.iter().any(|x| x.id == e.id) {
                    entries.push(e);
                }
            }
        }
        entries.extend(Catalog::builtin().entries.iter().filter(|b| !entries.iter().any(|e| e.id == b.id)).cloned().collect::<Vec<_>>());
        Catalog { entries }
    }

    pub fn parse(src: &str) -> Catalog {
        let mut entries: Vec<Entry> = Vec::new();
        let mut lines: Vec<&str> = Vec::new();
        let close = |entries: &mut Vec<Entry>, lines: &mut Vec<&str>| {
            if let Some(e) = entries.last_mut() {
                // the text: without the comment and blank lines around it
                let keep = |l: &&str| !l.trim().is_empty() && !l.trim_start().starts_with("//");
                let start = lines.iter().position(keep).unwrap_or(lines.len());
                let end = lines.iter().rposition(keep).map_or(start, |i| i + 1);
                e.text = lines[start..end.max(start)].join("\n");
            }
            lines.clear();
        };
        for line in src.lines() {
            let Some(header) = line.strip_prefix("//@") else {
                lines.push(line);
                continue;
            };
            close(&mut entries, &mut lines);
            let mut parts = header.split_whitespace();
            let id = parts.next().unwrap_or_default().to_string();
            let (mut words, mut keys, mut in_words) = (Vec::new(), HashMap::new(), false);
            for p in parts {
                if p == "words:" {
                    in_words = true;
                } else if let Some((k, v)) = p.split_once('=') {
                    in_words = false;
                    keys.insert(k.to_string(), v.to_string());
                } else if in_words {
                    words.push(p.to_string());
                }
            }
            entries.push(Entry { id, words, keys, text: String::new() });
        }
        close(&mut entries, &mut lines);
        Catalog { entries }
    }

    /// The entry of that id. Every id the code asks for is in Bennu's catalog (a test reads them all).
    pub fn get(&self, id: &str) -> &Entry {
        self.entries.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no template «{id}» in the catalog"))
    }

    pub fn render(&self, id: &str, fills: &[(&str, &str)]) -> String {
        self.get(id).render(fills)
    }

    /// Every entry, in order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether some entry is asked for by this word.
    pub fn knows(&self, word: &str) -> bool {
        self.entries.iter().any(|e| e.words.iter().any(|w| w == word))
    }

    /// The alternatives under a prefix (`sort.helper` → `sort.helper.merge`, `sort.helper.quick`, …).
    pub fn family<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries.iter().filter(move |e| e.id.strip_prefix(prefix).is_some_and(|r| r.starts_with('.')))
    }

    /// The alternative a word asks for.
    pub fn for_word<'a>(&'a self, prefix: &'a str, word: &str) -> Option<&'a Entry> {
        self.family(prefix).find(|e| e.words.iter().any(|w| w == word))
    }

    /// The first alternative one of the words asks for.
    pub fn said<'a>(&'a self, prefix: &'a str, tokens: &[String]) -> Option<&'a Entry> {
        tokens.iter().find_map(|t| self.for_word(prefix, t))
    }
}

fn current() -> &'static AtomicPtr<Catalog> {
    static CURRENT: OnceLock<AtomicPtr<Catalog>> = OnceLock::new();
    CURRENT.get_or_init(|| AtomicPtr::new(Box::into_raw(Box::new(Catalog { entries: Catalog::builtin().entries.clone() }))))
}

impl Entry {
    /// The entry written back in the catalog's own format.
    pub fn to_source(&self) -> String {
        let mut header = format!("//@ {}", self.id);
        if !self.words.is_empty() {
            header.push_str(&format!(" words: {}", self.words.join(" ")));
        }
        let mut keys: Vec<(&String, &String)> = self.keys.iter().collect();
        keys.sort();
        for (k, v) in keys {
            header.push_str(&format!(" {k}={v}"));
        }
        format!("{header}\n{}\n", self.text)
    }
}

/// `source` (a user's templates file) with `entry` in it: replacing the one of the same id, or added at the end. `None`
/// for `entry` removes that id.
pub fn with_entry(source: &str, id: &str, entry: Option<&Entry>) -> String {
    let parsed = Catalog::parse(source);
    let mut out: Vec<String> = Vec::new();
    // what comes before the first entry (a comment about the file) stays
    if let Some(first) = source.find("//@") {
        let head = source[..first].trim_end();
        if !head.is_empty() {
            out.push(format!("{head}\n"));
        }
    }
    let mut placed = false;
    for e in parsed.entries.iter().filter(|e| !e.id.is_empty()) {
        if e.id == id {
            if let Some(n) = entry {
                out.push(n.to_source());
                placed = true;
            }
        } else {
            out.push(e.to_source());
        }
    }
    if let (Some(n), false) = (entry, placed) {
        out.push(n.to_source());
    }
    out.join("\n")
}

/// Renders from Bennu's catalog.
pub fn render(id: &str, fills: &[(&str, &str)]) -> String {
    Catalog::bennu().render(id, fills)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_have_their_text_without_the_comments_around_it() {
        let c = Catalog::parse("// intro\n\n//@ a words: x y name=A\n// about a\nfoo(⦃v⦄)\n\n// next\n//@ b\nline 1\n\nline 2\n");
        let a = c.get("a");
        assert_eq!(a.text, "foo(⦃v⦄)");
        assert_eq!(a.words, ["x", "y"]);
        assert_eq!(a.key("name"), "A");
        assert_eq!(c.get("b").text, "line 1\n\nline 2");
        assert_eq!(a.render(&[("v", "1")]), "foo(1)");
    }

    #[test]
    fn alternatives_are_found_by_their_words() {
        let c = Catalog::bennu();
        assert_eq!(c.for_word("sort.helper", "fusione").map(|e| e.key("name")), Some("mergeSort"));
        assert_eq!(c.for_word("jpa.op", "contiene").map(|e| e.key("keyword")), Some("Containing"));
        assert!(c.for_word("sort.helper", "astronave").is_none());
        assert_eq!(c.family("sort.helper").count(), 4);
    }

    #[test]
    fn every_entry_the_code_asks_for_is_in_the_catalog() {
        let sources: [&str; 10] = [include_str!("compose.rs"), include_str!("expr/mod.rs"), include_str!("expr/binder/fill.rs"), include_str!("expr/builder.rs"), include_str!("expr/values.rs"), include_str!("sort.rs"), include_str!("jpa/method.rs"), include_str!("templates/read/answer.rs"), include_str!("templates/mod.rs"), include_str!("habits.rs")];
        let mut asked = 0;
        for src in sources {
            for (i, _) in src.match_indices("render(\"").chain(src.match_indices(".get(\"")) {
                let rest = &src[i..];
                let start = rest.find('"').unwrap() + 1;
                let id = &rest[start..start + rest[start..].find('"').unwrap()];
                if id.contains('.') || ["call"].contains(&id) {
                    asked += 1;
                    Catalog::bennu().get(id);
                }
            }
        }
        assert!(asked > 20, "{asked}");
    }

    #[test]
    fn the_users_templates_replace_or_add_to_bennus() {
        let user = "//@ stream.close.list\n.collect(Collectors.toUnmodifiableList())\n\n//@ sort.helper.heap words: heap heapsort name=heapSort\nprivate static <T> List<T> heapSort(List<T> items, Comparator<? super T> order) {\n    return items;\n}\n".to_string();
        // the layering alone: the catalog in use is shared by every test running at once
        let c = Catalog::layered(&[user]);
        assert_eq!(c.get("stream.close.list").text, ".collect(Collectors.toUnmodifiableList())");
        assert_eq!(c.for_word("sort.helper", "heap").map(|e| e.key("name")), Some("heapSort"));
        assert_eq!(c.family("sort.helper").count(), 5);
        assert_eq!(Catalog::layered(&[]).get("stream.close.list").text, ".toList()");
    }

    #[test]
    fn an_entry_is_written_back_replaced_and_removed() {
        let src = "// my templates\n\n//@ a words: x\nfoo()\n\n//@ b\nbar()\n";
        let new = Entry { id: "a".into(), words: vec!["y".into()], keys: HashMap::new(), text: "baz()".into() };
        let out = with_entry(src, "a", Some(&new));
        assert!(out.starts_with("// my templates\n"));
        assert_eq!(Catalog::parse(&out).get("a").text, "baz()");
        assert_eq!(Catalog::parse(&out).get("a").words, ["y"]);
        assert_eq!(Catalog::parse(&out).get("b").text, "bar()");
        let gone = with_entry(&out, "b", None);
        assert!(Catalog::parse(&gone).entries().iter().all(|e| e.id != "b"));
        let added = with_entry(&gone, "c", Some(&Entry { id: "c".into(), words: vec![], keys: HashMap::new(), text: "c()".into() }));
        assert_eq!(Catalog::parse(&added).get("c").text, "c()");
    }

    #[test]
    fn the_members_keep_their_lines() {
        let merge = Catalog::bennu().get("sort.helper.merge");
        assert!(merge.text.starts_with("private static <T> List<T> mergeSort("));
        assert!(merge.text.ends_with("    return merged;\n}"));
        assert_eq!(render("call.setter", &[("name", "status"), ("value", "MessageStatus.DRAFT")]), ".status(MessageStatus.DRAFT)");
    }
}
