//! **M19 — the commands fixture, opened as the app opens it.** A small neutral Maven project
//! (`examples/commands-fixture`) with predictable answers, and `cases.txt` beside it: `phrase => expected`, one per line.
//!
//! Unit tests feed hand-written declarations; this goes through the real pipeline instead — sources read from disk,
//! Lombok, the dependency jar in the index, the factories its packages hold, the habits counted over the other files, the
//! labels. Each phrase is answered at the `// CARET` line of `Screen.java` and checked against its expected terms (see
//! the header of `cases.txt`).
//!
//! Build the fixture first (`mvn -o -q install` in `examples/commands-fixture`: the app finds the library jar in the
//! local repository, as a project that consumes a company jar does), then
//!
//! `cargo test --release -p bennu-be m19_fixture -- --ignored --nocapture`
//!
//! `BENNU_FIXTURE` overrides the `app` root; `BENNU_FIXTURE_CASES` the cases file (default: `../cases.txt` from the root).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bennu_commands::prelude::{answer_in, fill, Outcome, Reply, Site};

use super::common::{env, open_and_wait};

const MARKER: &str = "// CARET";

/// One thing the answer must satisfy.
#[derive(Debug, Clone, PartialEq)]
enum Term {
    /// The code contains it (whitespace ignored).
    Has(String),
    /// The code does not contain it; silence passes.
    Lacks(String),
    /// Code that asks a question.
    Ask,
    /// No answer, or a silent one.
    Silent,
    /// An IDE action, the first hit with this id.
    Action(String),
}

#[derive(Debug, Clone)]
struct Case {
    category: String,
    phrase: String,
    terms: Vec<Term>,
    line: usize,
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `cases.txt` read: `## name` opens a category, `#` comments, `phrase => term && term`.
fn parse_cases(text: &str) -> Result<Vec<Case>, String> {
    let mut category = "uncategorised".to_string();
    let mut out = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix("##") {
            category = name.trim().to_string();
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (phrase, expected) = line.split_once("=>").ok_or_else(|| format!("line {}: no `=>`", n + 1))?;
        let phrase = phrase.trim();
        if phrase.is_empty() {
            return Err(format!("line {}: empty phrase", n + 1));
        }
        let mut terms = Vec::new();
        for t in expected.split("&&").map(str::trim) {
            terms.push(match t {
                "" => return Err(format!("line {}: empty term", n + 1)),
                "ASK" => Term::Ask,
                "SILENT" => Term::Silent,
                _ if t.starts_with("action:") => {
                    let id = t["action:".len()..].trim();
                    if id.is_empty() {
                        return Err(format!("line {}: `action:` without an id", n + 1));
                    }
                    Term::Action(id.to_string())
                }
                _ if t.starts_with('!') => {
                    let s = squash(&t[1..]);
                    if s.is_empty() {
                        return Err(format!("line {}: `!` without text", n + 1));
                    }
                    Term::Lacks(s)
                }
                _ => Term::Has(squash(t)),
            });
        }
        out.push(Case { category: category.clone(), phrase: phrase.to_string(), terms, line: n + 1 });
    }
    Ok(out)
}

/// What came back, reduced to what the terms look at.
enum Got {
    Code { text: String, asks: bool },
    Silent(String),
    Action(String, Option<String>),
    Answer(String),
    Nothing,
}

impl Got {
    fn of(reply: Option<Reply>) -> Got {
        match reply.map(|r| r.outcome) {
            None => Got::Nothing,
            Some(Outcome::Code(c)) => Got::Code { text: fill(&c.template, &c.asks, &[]), asks: !c.asks.is_empty() },
            Some(Outcome::Silent(s)) => Got::Silent(s.why),
            Some(Outcome::Actions { hits, .. }) => match hits.first() {
                Some(h) => Got::Action(h.id.clone(), h.arg.clone()),
                None => Got::Nothing,
            },
            Some(Outcome::Answer { title, .. }) => Got::Answer(title),
            // a section of the manual: `action:docs:<page>` in the cases, as the editor opens it
            Some(Outcome::Docs { hits, .. }) => match hits.first() {
                Some(h) => Got::Action(format!("docs:{}", h.page_id), None),
                None => Got::Nothing,
            },
            // the first step of a sequence, as the cases name an action
            Some(Outcome::Steps { steps, .. }) => match steps.first().map(|s| &s.action) {
                Some(bennu_commands::prelude::WatchAction::Ide { id, arg, .. }) => Got::Action(id.clone(), arg.clone()),
                _ => Got::Nothing,
            },
            Some(Outcome::Repeat { .. }) => Got::Action("repeat".into(), None),
            Some(Outcome::Found { title, .. }) => Got::Answer(title),
            Some(Outcome::Lookup { .. }) => Got::Action("lookup".into(), None),
            Some(Outcome::Watch { plan, .. }) => Got::Action("watch".into(), Some(plan.summary)),
        }
    }

    fn holds(&self, term: &Term) -> bool {
        match (term, self) {
            (Term::Has(s), Got::Code { text, .. }) => squash(text).contains(s.as_str()),
            (Term::Has(_), _) => false,
            (Term::Lacks(s), Got::Code { text, .. }) => !squash(text).contains(s.as_str()),
            (Term::Lacks(_), _) => true,
            (Term::Ask, Got::Code { asks, .. }) => *asks,
            (Term::Ask, _) => false,
            (Term::Silent, Got::Silent(_) | Got::Nothing) => true,
            (Term::Silent, _) => false,
            (Term::Action(id), Got::Action(got, _)) => got == id,
            (Term::Action(_), _) => false,
        }
    }

    fn describe(&self) -> String {
        match self {
            Got::Code { text, asks } => format!("{}{}", text.split_whitespace().collect::<Vec<_>>().join(" "), if *asks { "   [asks]" } else { "" }),
            Got::Silent(why) => format!("silent: {why}"),
            Got::Action(id, arg) => format!("action:{id}{}", arg.as_ref().map(|a| format!(" «{a}»")).unwrap_or_default()),
            Got::Answer(title) => format!("answer: {title}"),
            Got::Nothing => "nothing".into(),
        }
    }
}

fn default_root() -> PathBuf {
    // crates/products/bennu/runtime/be → the repository root is five levels up
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(5).expect("repo root").join("examples/commands-fixture/app")
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            if let Some(f) = find_file(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

#[test]
#[ignore = "needs the fixture built: see the module docs"]
fn m19_fixture() {
    let root = env("BENNU_FIXTURE").map(PathBuf::from).unwrap_or_else(default_root);
    let root = root.canonicalize().unwrap_or_else(|e| panic!("fixture root {}: {e}", root.display()));
    let cases_path = env("BENNU_FIXTURE_CASES").map(PathBuf::from).unwrap_or_else(|| root.join("../cases.txt"));
    let cases = parse_cases(&std::fs::read_to_string(&cases_path).unwrap_or_else(|e| panic!("{}: {e}", cases_path.display()))).unwrap();
    let root_s = root.to_string_lossy().into_owned();

    // the project as the app opens it: the index (with the dependency jar), then the commands' store
    let t = Instant::now();
    open_and_wait(&root);
    let started = Instant::now();
    while crate::index_service::IndexService::global().ready_provider(&root_s).is_none() {
        assert!(started.elapsed() < Duration::from_secs(300), "the index provider did not come up");
        std::thread::sleep(Duration::from_millis(100));
    }
    crate::commands::ensure_scanned(&root_s);
    crate::commands::use_user_layers(&root_s);
    let decls = crate::commands::decls_for(&root_s);
    let templates = crate::commands::templates_for(&root_s, &decls);
    eprintln!("opened {} in {:.1}s", root.display(), t.elapsed().as_secs_f32());
    let mut library: Vec<&str> = decls.all().filter(|c| c.library).map(|c| c.fqcn.as_str()).collect();
    library.sort();
    eprintln!("library types: {library:?}");
    let builders: Vec<&str> = decls.all().filter(|c| c.lombok_builder()).map(|c| c.name.as_str()).collect();
    eprintln!("builders: {builders:?}");
    eprintln!("templates: {} shapes from sources", templates.shapes.iter().filter(|s| !s.synthetic).count());

    let file_path = find_file(&root.join("src"), "Screen.java").expect("Screen.java in the fixture");
    let file = file_path.to_string_lossy().into_owned();
    let marked = std::fs::read_to_string(&file_path).unwrap();
    let offset = marked.find(MARKER).expect("the `// CARET` marker in Screen.java");
    let src = format!("{}{}", &marked[..offset], &marked[offset + MARKER.len()..]);
    let habits = crate::commands::BeHabits::new(&root_s, &file, &src, offset);

    let mut categories: Vec<(String, usize, usize)> = Vec::new();
    let mut misses = Vec::new();
    for case in &cases {
        let got = Got::of(answer_in(&decls, &templates, &src, offset, &case.phrase, &[], &habits, Site::at(&file)));
        let ok = case.terms.iter().all(|t| got.holds(t));
        eprintln!("{} «{}»\n     → {}", if ok { "ok  " } else { "MISS" }, case.phrase, got.describe());
        if !ok {
            misses.push(format!("line {}: «{}» → {}", case.line, case.phrase, got.describe()));
        }
        match categories.iter_mut().find(|c| c.0 == case.category) {
            Some(c) => {
                c.1 += ok as usize;
                c.2 += 1;
            }
            None => categories.push((case.category.clone(), ok as usize, 1)),
        }
    }
    eprintln!("\n== by category");
    for (name, ok, n) in &categories {
        eprintln!("  {name:<24} {ok:>3} of {n}");
    }
    let ok: usize = categories.iter().map(|c| c.1).sum();
    eprintln!("\nfixture: {ok} of {}", cases.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixture_cases_parse() {
        let path = default_root().join("../cases.txt");
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        let cases = parse_cases(&text).unwrap();
        assert!(cases.len() >= 30, "only {} cases", cases.len());
        assert!(cases.iter().all(|c| c.category != "uncategorised"));
    }

    #[test]
    fn terms_are_read() {
        let c = parse_cases("## a\nx y => foo( bar ) && !Baz && ASK\ncerca => action:find\nz => SILENT\n").unwrap();
        assert_eq!(c[0].terms, vec![Term::Has("foo(bar)".into()), Term::Lacks("Baz".into()), Term::Ask]);
        assert_eq!(c[1].terms, vec![Term::Action("find".into())]);
        assert_eq!(c[2].terms, vec![Term::Silent]);
        assert!(parse_cases("no arrow").is_err());
        assert!(parse_cases("x => a && ").is_err());
    }

    #[test]
    fn a_lack_passes_on_silence_and_a_presence_does_not() {
        let silent = Got::Silent("x".into());
        assert!(silent.holds(&Term::Lacks("A".into())));
        assert!(!silent.holds(&Term::Has("A".into())));
        let code = Got::Code { text: "f( a )".into(), asks: false };
        assert!(code.holds(&Term::Has("f(a)".into())) && !code.holds(&Term::Lacks("a)".into())));
    }
}
