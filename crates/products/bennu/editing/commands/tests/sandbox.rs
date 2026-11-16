//! The engine on a sandbox project with its own prompts: `BENNU_COMMANDS_SANDBOX=<folder> cargo test -p bennu-commands --test
//! sandbox -- --ignored --nocapture`. The folder holds `src/main/java/**` and `prompts.tsv` — `context <tab> prompt <tab>
//! expected <tab> category`, where the context is a class of the sandbox and optionally the variables in scope
//! (`InboxScreen|a:MessageStatus,b:MessageStatus`), and the expected is the code, `AMBIGUOUS` (a question) or `SILENT`.

use std::collections::BTreeMap;
use std::path::Path;

use bennu_commands::prelude::{answer, fill, Decls, NoHabits, Outcome};

fn java_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            java_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "java") {
            out.push(p);
        }
    }
}

fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").replace("( ", "(").replace(" )", ")")
}

#[test]
#[ignore = "needs a sandbox folder: see the module docs"]
fn sandbox_prompts() {
    let Ok(root) = std::env::var("BENNU_COMMANDS_SANDBOX") else { return };
    let mut files = Vec::new();
    java_files(Path::new(&root), &mut files);
    let sources: Vec<(String, String)> = files.iter().map(|f| (f.to_string_lossy().into_owned(), std::fs::read_to_string(f).unwrap_or_default())).collect();
    let decls = Decls::from_sources(sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    let prompts = std::fs::read_to_string(Path::new(&root).join("prompts.tsv")).expect("prompts.tsv");
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut total, mut ok) = (0, 0);
    for line in prompts.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        let (context, prompt, expected) = (cols[0], cols[1], cols[2]);
        let (class, vars) = context.split_once('|').unwrap_or((context, ""));
        let Some((_, src)) = sources.iter().find(|(f, _)| f.ends_with(&format!("/{class}.java"))) else { continue };
        // the class with its `show` method rewritten: the context's variables as parameters, the caret after `var x = `
        let params: Vec<String> = vars.split(',').filter(|v| !v.is_empty()).filter_map(|v| v.split_once(':').map(|(n, t)| format!("{t} {n}"))).collect();
        let start = src.find("void show(").expect("a show method");
        let end = start + src[start..].find('}').expect("its body") + 1;
        let method = format!("void show({}) {{\n        var x = CARET;\n    }}", params.join(", "));
        let full = format!("{}{}{}", &src[..start], method, &src[end..]);
        let offset = full.find("CARET").unwrap();
        let full = full.replace("CARET", "");
        let got = answer(&decls, &full, offset, prompt, &[], &NoHabits).map(|r| r.outcome);
        let want_inject = expected.ends_with("[inject]");
        let expected_code = expected.trim_end_matches("[inject]").trim();
        let (right, kind) = match (&got, expected_code) {
            (Some(Outcome::Code(c)), "AMBIGUOUS") if !c.asks.is_empty() => (true, "asked, as it should"),
            (Some(Outcome::Silent(_)), "SILENT") => (true, "silent, as it should"),
            (Some(Outcome::Code(c)), x) if x != "AMBIGUOUS" && x != "SILENT" => {
                let written = fill(&c.template, &c.asks, &[]);
                let same = flat(&written) == flat(x) && (!want_inject || c.inject.is_some());
                (same && c.asks.is_empty(), if same && c.asks.is_empty() { "right" } else if same { "asked, needlessly" } else { "WROTE something else" })
            }
            (Some(Outcome::Code(_)), _) => (false, "WROTE where it should not"),
            (Some(Outcome::Silent(_)), _) => (false, "silent, missed it"),
            _ => (false, "other"),
        };
        total += 1;
        ok += usize::from(right);
        *by_kind.entry(kind).or_default() += 1;
        if !right {
            let shown = match &got {
                Some(Outcome::Code(c)) => format!("{} (asks {})", flat(&fill(&c.template, &c.asks, &[])), c.asks.len()),
                Some(Outcome::Silent(s)) => format!("SILENT — {}", s.why),
                other => format!("{other:?}"),
            };
            eprintln!("MISS «{prompt}» [{context}]\n   want {expected}\n   got  {shown}");
        }
    }
    eprintln!("\n{ok}/{total} as expected");
    for (k, n) in &by_kind {
        eprintln!("  {k:<28} {n}");
    }
}

/// How long the first command in a project waits for its declarations: `BENNU_COMMANDS_TIMING=<project folder>`.
#[test]
#[ignore = "needs a project folder"]
fn declarations_timing() {
    let Ok(root) = std::env::var("BENNU_COMMANDS_TIMING") else { return };
    let mut files = Vec::new();
    java_files(Path::new(&root), &mut files);
    let t = std::time::Instant::now();
    let sources: Vec<(String, String)> = files.iter().map(|f| (f.to_string_lossy().into_owned(), std::fs::read_to_string(f).unwrap_or_default())).collect();
    let read = t.elapsed();
    let decls = Decls::from_sources(sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    let parsed = t.elapsed();
    let src = &sources.iter().max_by_key(|(_, s)| s.len()).unwrap().1;
    let t2 = std::time::Instant::now();
    for _ in 0..20 {
        let _ = answer(&decls, src, src.len() / 2, "lista utenti attivi", &[], &NoHabits);
    }
    eprintln!("{} files, {} types · read {read:?} · parsed {parsed:?} · one command {:?}", files.len(), decls.all().count(), t2.elapsed() / 20);
}

/// What the templates make of one method's calls in a project: `BENNU_COMMANDS_PROBE=<root>|<method>`.
#[test]
#[ignore = "a probe: prints"]
fn template_probe() {
    let Ok(spec) = std::env::var("BENNU_COMMANDS_PROBE") else { return };
    let (root, method) = spec.split_once('|').unwrap();
    let mut files = Vec::new();
    java_files(Path::new(root), &mut files);
    let sources: Vec<(String, String)> = files.iter().map(|f| (f.to_string_lossy().into_owned(), std::fs::read_to_string(f).unwrap_or_default())).collect();
    let decls = Decls::from_sources(sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    let t = bennu_commands::prelude::Templates::from_sources(&decls, sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    for s in t.shapes.iter().filter(|s| s.method == method) {
        eprintln!("{} · {} · {:?} · {} files", s.receiver_type, s.text, s.slots, s.files.len());
    }
    for s in t.shapes.iter().filter(|s| s.files.keys().any(|f| f.ends_with("/AbstractResponseBuilder.java"))).take(8) {
        eprintln!("in file: {} · {} · {:?}", s.receiver_type, s.text, s.slots);
    }
    let c = decls.classes.get("AbstractResponseBuilder").map(|v| v.iter().map(|c| (c.file.clone(), c.fields.len())).collect::<Vec<_>>());
    eprintln!("AbstractResponseBuilder: {c:?}");
}
