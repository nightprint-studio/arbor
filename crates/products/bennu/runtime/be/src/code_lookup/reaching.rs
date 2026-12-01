//! The endpoints whose handler reaches a class or a method (`OrderRepository.delete`) through the classes it uses.
//!
//! "Uses" is what a bean is given: a field, or a constructor parameter, of the type — or of an interface the type
//! implements. Followed backwards from the target, at most [`DEPTH`] classes deep; for a method, the first step also
//! needs the call written (`.delete(`) in the class that holds the target. Class-grained past that first step: a
//! controller that holds a service that calls the method is counted even through a method of the service that
//! does not — the list says what to look at, not what certainly runs.

use std::collections::{HashMap, HashSet};

use bennu_commands::prelude::{FoundItem, Outcome};

use super::model::{java_files, JavaFile};
use super::{absolute, found, simple};
use crate::model_tools::endpoints::{collect, EndpointFilter};

const DEPTH: usize = 5;

pub(super) fn answer(root: &str, target: &str) -> Outcome {
    let files = java_files(root);
    let sources: Vec<&JavaFile> = files.iter().map(|f| f.as_ref()).filter(|f| !f.test).collect();
    let reached = reachers(&sources, target);
    let items: Vec<FoundItem> = collect(root, &EndpointFilter::default())
        .into_iter()
        .filter_map(|e| {
            let class = simple(&e.class).to_string();
            let via = reached.get(&class)?;
            let methods = if e.methods.is_empty() { "ANY".to_string() } else { e.methods.join("|") };
            Some(FoundItem {
                label: format!("{methods} {}", e.path),
                detail: format!("{class}.{} → {}", e.handler, via.join(" → ")),
                file: e.file.as_deref().map(|f| absolute(root, f)).unwrap_or_default(),
                line: e.line,
            })
        })
        .collect();
    found(format!("Endpoint che arrivano a {target}"), items, "endpoint")
}

/// Every class that reaches `target`, with the path from it to the target (`OrdineService → OrdineRepository`).
pub(super) fn reachers(files: &[&JavaFile], target: &str) -> HashMap<String, Vec<String>> {
    let (class, method) = match target.split_once('.') {
        Some((c, m)) => (c.to_string(), Some(m.to_string())),
        None => (target.to_string(), None),
    };
    // what each class holds (field and constructor parameter types), what it implements, and its text
    let mut holds: HashMap<String, HashSet<String>> = HashMap::new();
    let mut implements: HashMap<String, HashSet<String>> = HashMap::new();
    let mut texts: HashMap<String, &str> = HashMap::new();
    for f in files {
        for t in f.types() {
            let held = holds.entry(t.name.clone()).or_default();
            held.extend(t.fields.iter().filter(|x| !x.is_static).map(|x| simple(&x.type_text).split('<').next().unwrap_or("").to_string()));
            for m in t.methods.iter().filter(|m| m.name == t.name || m.return_type_text.is_empty()) {
                held.extend(m.params.iter().map(|p| simple(&p.type_text).split('<').next().unwrap_or("").to_string()));
            }
            let parents = implements.entry(t.name.clone()).or_default();
            parents.extend(t.implements.iter().chain(t.extends.iter()).map(|s| simple(s).split('<').next().unwrap_or("").to_string()));
            texts.insert(t.name.clone(), &f.source);
        }
    }
    // the names the target is held by: itself and what it implements
    let names_of = |c: &str| -> HashSet<String> {
        let mut n: HashSet<String> = implements.get(c).cloned().unwrap_or_default();
        n.insert(c.to_string());
        n
    };
    let mut reached: HashMap<String, Vec<String>> = HashMap::new();
    let mut frontier: Vec<(String, Vec<String>)> = vec![(class.clone(), vec![target.to_string()])];
    for depth in 0..DEPTH {
        let mut next = Vec::new();
        for (held_class, path) in &frontier {
            let names = names_of(held_class);
            for (holder, held) in &holds {
                if holder == held_class || reached.contains_key(holder) || held.is_disjoint(&names) {
                    continue;
                }
                // the first step of a method target: the holder writes the call
                if depth == 0 {
                    if let Some(m) = &method {
                        if !texts.get(holder.as_str()).is_some_and(|t| t.contains(&format!(".{m}("))) {
                            continue;
                        }
                    }
                }
                // from the holder: what it holds, then on to the target
                let via: Vec<String> = if depth == 0 { path.clone() } else { std::iter::once(held_class.clone()).chain(path.iter().cloned()).collect() };
                reached.insert(holder.clone(), via.clone());
                next.push((holder.clone(), via));
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    reached
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, source: &str) -> JavaFile {
        JavaFile::parse(format!("C:/p/src/main/java/{name}.java"), source.into())
    }

    #[test]
    fn a_controller_reaches_a_repository_method_through_its_service() {
        let repo = file("OrdineRepository", "public interface OrdineRepository { void delete(Long id); }");
        let service = file("OrdineService", "public class OrdineService {\n  private final OrdineRepository repo;\n  public OrdineService(OrdineRepository repo) { this.repo = repo; }\n  public void cancella(Long id) { repo.delete(id); }\n}");
        let other = file("ReportService", "public class ReportService {\n  private OrdineRepository repo;\n  public long conta() { return repo.count(); }\n}");
        let controller = file("OrdineController", "public class OrdineController {\n  private final OrdineService service;\n  public OrdineController(OrdineService service) { this.service = service; }\n}");
        let files = [&repo, &service, &other, &controller];
        let reached = reachers(&files, "OrdineRepository.delete");
        assert_eq!(reached.get("OrdineService"), Some(&vec!["OrdineRepository.delete".to_string()]));
        assert_eq!(reached.get("OrdineController"), Some(&vec!["OrdineService".to_string(), "OrdineRepository.delete".to_string()]));
        assert!(!reached.contains_key("ReportService"), "it holds the repository but never deletes");
        assert!(reachers(&files, "OrdineRepository").contains_key("ReportService"), "the class alone: any holder");
    }
}
