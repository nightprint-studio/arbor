//! The commits that changed a file, a class or a method — or that added a name — handed to the window's git
//! history: a method's on its own lines, one author's or the last days' when the question says so.
//!
//! The window is told with a JSON argument (`{"file", "start", "end", "author", "days", "text"}`), the one shape the
//! three history actions share.

use std::path::Path;

use bennu_commands::prelude::{ActionHit, Decls, Outcome, Silent};
use serde_json::json;

use super::{absolute, declares, files_with, why};

/// Which commits of what was found the window keeps.
#[derive(Debug, Default, Clone)]
pub(super) struct Filter {
    pub author: Option<String>,
    pub days: Option<u32>,
}

fn hit(id: &str, title: String, target: &str, arg: serde_json::Value) -> Outcome {
    Outcome::Actions { hits: vec![ActionHit { id: id.into(), title, score: 1.0, arg: Some(arg.to_string()) }], why: why(format!("la storia git di «{target}»")), confidence: 0.95 }
}

/// Where a name lives: a file (by name or path), a class (its file), a method (its file and lines), a field (its
/// class's file).
enum Place {
    File(String),
    Lines(String, u32, u32),
}

fn place(root: &str, decls: &Decls, current_file: &str, target: &str) -> Result<Place, String> {
    // a file by name or path
    if target.contains('.') && !target.contains('(') && Path::new(target).extension().is_some_and(|e| e.len() <= 5 && !e.to_string_lossy().chars().any(char::is_uppercase)) {
        let wanted = target.replace('\\', "/").to_lowercase();
        let ext = Path::new(target).extension().and_then(|e| e.to_str()).unwrap_or("");
        return files_with(root, &[ext])
            .into_iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .find(|p| p.to_lowercase().ends_with(&format!("/{wanted}")))
            .map(Place::File)
            .ok_or_else(|| format!("nessun file «{target}» nel progetto"));
    }
    let (class_name, member) = match target.split_once('.') {
        Some((c, m)) => (Some(c), Some(m)),
        None => (None, None),
    };
    let classes: Vec<_> = decls.classes.values().flatten().filter(|c| !c.library).collect();
    if member.is_none() {
        if let Some(class) = classes.iter().find(|c| c.name == target) {
            return Ok(Place::File(absolute(root, &class.file)));
        }
    }
    let member = member.unwrap_or(target);
    // a field: its class's file
    if class_name.is_none() {
        let owners: Vec<_> = classes.iter().filter(|k| k.fields.iter().any(|(_, n)| n == member)).collect();
        if let [one] = owners.as_slice() {
            return Ok(Place::File(absolute(root, &one.file)));
        }
    }
    // a method: of the class named, else of the open file, else the only class that has it
    let owner = match class_name {
        Some(c) => classes.iter().find(|k| k.name == c).map(|k| absolute(root, &k.file)),
        None => {
            let in_current = !current_file.is_empty() && std::fs::read_to_string(current_file).is_ok_and(|t| t.lines().any(|l| declares(l, member)));
            if in_current {
                Some(current_file.to_string())
            } else {
                let owners: Vec<_> = classes.iter().filter(|k| k.methods.iter().any(|m| m.name == member)).collect();
                match owners.as_slice() {
                    [one] => Some(absolute(root, &one.file)),
                    [] => None,
                    many => {
                        return Err(format!(
                            "«{member}» è in {} classi ({}): scrivi Classe.{member}",
                            many.len(),
                            many.iter().take(4).map(|k| k.name.as_str()).collect::<Vec<_>>().join(", ")
                        ))
                    }
                }
            }
        }
    };
    let file = owner.ok_or_else(|| format!("non trovo «{target}» nel progetto"))?;
    Ok(match method_lines(&file, member) {
        Some((start, end)) => Place::Lines(file, start, end),
        None => Place::File(file),
    })
}

/// The commits of what `target` names, through `filter`.
pub(super) fn answer(root: &str, decls: &Decls, current_file: &str, target: &str, filter: &Filter) -> Outcome {
    let place = match place(root, decls, current_file, target) {
        Ok(p) => p,
        Err(why) => return Outcome::Silent(Silent::plain(why)),
    };
    let narrowed = format!(
        "{}{}",
        filter.author.as_deref().map(|a| format!(" di {a}")).unwrap_or_default(),
        filter.days.map(|d| format!(", ultimi {d} giorni")).unwrap_or_default()
    );
    match place {
        Place::Lines(file, start, end) => hit(
            "git-history-lines",
            format!("Git: storia di {target}{narrowed}"),
            target,
            json!({ "file": file, "start": start, "end": end, "author": filter.author, "days": filter.days }),
        ),
        Place::File(file) => hit("git-history-file", format!("Git: storia di {target}{narrowed}"), target, json!({ "file": file, "author": filter.author, "days": filter.days })),
    }
}

/// The commits that added or removed `target` in the file that declares it — the oldest listed is where it came in.
pub(super) fn introduced(root: &str, decls: &Decls, current_file: &str, target: &str) -> Outcome {
    let file = match place(root, decls, current_file, target) {
        Ok(Place::File(f)) | Ok(Place::Lines(f, ..)) => f,
        Err(why) => return Outcome::Silent(Silent::plain(why)),
    };
    let text = target.rsplit('.').next().unwrap_or(target);
    hit("git-pickaxe", format!("Git: dove è comparso {text}"), target, json!({ "file": file, "text": text }))
}

/// The lines (1-based, inclusive) of the method `name` in `file`: its declaration to its closing brace.
fn method_lines(file: &str, name: &str) -> Option<(u32, u32)> {
    let text = std::fs::read_to_string(file).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|l| declares(l, name) && l.contains('('))?;
    let mut depth = 0i32;
    let mut opened = false;
    for (i, l) in lines.iter().enumerate().skip(start) {
        for c in l.chars() {
            match c {
                '{' => { depth += 1; opened = true; }
                '}' => depth -= 1,
                _ => {}
            }
        }
        if opened && depth <= 0 {
            return Some((start as u32 + 1, i as u32 + 1));
        }
        // an abstract or interface method ends at its `;`
        if !opened && l.trim_end().ends_with(';') {
            return Some((start as u32 + 1, i as u32 + 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::method_lines;

    #[test]
    fn a_method_from_its_declaration_to_its_brace() {
        let dir = std::env::temp_dir().join(format!("bennu-history-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("A.java");
        std::fs::write(&file, "class A {\n  int a() {\n    if (x) {\n      return 1;\n    }\n    return 2;\n  }\n  abstract void b();\n}\n").unwrap();
        let path = file.to_string_lossy().to_string();
        assert_eq!(method_lines(&path, "a"), Some((2, 7)));
        assert_eq!(method_lines(&path, "b"), Some((8, 8)), "an abstract method ends at its `;`");
        assert_eq!(method_lines(&path, "c"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
