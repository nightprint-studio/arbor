//! Beans, configuration keys and deprecated APIs — the project's, and its libraries' ([`super::jars`]). The beans are
//! rows of the generic questions (`bean di tipo DataSource`, `bean delle librerie`, `conta i bean`).

use std::collections::{HashMap, HashSet};

use bennu_commands::prelude::{BeanFacts, FoundItem, Lookup, Outcome};

use super::jars::{property_keys, scans, yaml_keys, JarScan};
use super::model::{java_files, JavaFile};
use super::{contains, files_with, found, simple};

pub(super) fn answer(root: &str, lookup: &Lookup) -> Outcome {
    match lookup {
        Lookup::Properties { word, libraries_only } => {
            let title = format!("Property{}{}", word.as_deref().map(|w| format!(" con «{w}»")).unwrap_or_default(), if *libraries_only { " delle librerie" } else { "" });
            found(title, properties(root, word.as_deref(), *libraries_only), "property")
        }
        Lookup::Deprecated { library } => {
            let title = format!("API deprecate usate{}", library.as_deref().map(|l| format!(" ({l})")).unwrap_or_default());
            found(title, deprecated(root, library.as_deref()), "uso deprecato")
        }
        _ => unreachable!(),
    }
}

fn line_of_offset(file: &str, offset: usize) -> Option<u32> {
    let text = std::fs::read_to_string(file).ok()?;
    Some(text.as_bytes()[..offset.min(text.len())].iter().filter(|b| **b == b'\n').count() as u32 + 1)
}

/// The beans that exist: the project's (from the Spring model) and its own libraries' (from their jars) — the rows the
/// generic questions about beans count and filter.
pub(super) fn bean_facts(root: &str) -> Vec<BeanFacts> {
    let mut out = Vec::new();
    if let Some(model) = crate::frameworks::spring_model_of(root) {
        for b in &model.beans {
            let how = if b.stereotype.is_empty() { format!("{:?}", b.kind) } else { format!("@{}", b.stereotype.trim_start_matches('@')) };
            out.push(BeanFacts {
                name: b.name.clone(),
                type_name: b.fqcn.clone(),
                how,
                scope: b.scope.clone(),
                supertypes: b.supertypes.clone(),
                file: b.file.replace('\\', "/"),
                line: Some(b.line).filter(|l| *l > 0),
                library: None,
            });
        }
    }
    for scan in scans(root).iter().filter(|s| !s.standard()) {
        for b in &scan.beans {
            out.push(BeanFacts {
                name: b.name.clone(),
                type_name: b.type_name.clone(),
                how: b.how.clone(),
                scope: String::new(),
                supertypes: b.supertypes.clone(),
                file: String::new(),
                line: None,
                library: Some(format!("{} in {}", simple(&b.declared_in), scan.name())),
            });
        }
    }
    out
}

/// The keys set in the project's configuration files, read with `@Value` or bound by `@ConfigurationProperties`,
/// and shipped by its own libraries — with a word when asked.
fn properties(root: &str, word: Option<&str>, libraries_only: bool) -> Vec<FoundItem> {
    let keep = |key: &str| word.is_none_or(|w| contains(key, w));
    let mut out = Vec::new();
    if !libraries_only {
        for file in files_with(root, &["properties", "yml", "yaml"]) {
            let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let path = file.to_string_lossy().replace('\\', "/");
            // configuration, not message bundles or build files
            let config = name.starts_with("application") || name.starts_with("bootstrap") || (name.ends_with(".properties") && !name.starts_with("messages") && !name.contains('_') && path.contains("/resources/"));
            if !config {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let keys = if name.ends_with(".properties") { property_keys(&text) } else { yaml_keys(&text) };
            for (key, line) in keys.into_iter().filter(|(k, _)| keep(k)) {
                out.push(FoundItem { label: key, detail: format!("impostata in {name}"), file: path.clone(), line: Some(line) });
            }
        }
        if let Some(model) = crate::frameworks::spring_model_of(root) {
            for u in model.property_usages.iter().filter(|u| keep(&u.key)) {
                out.push(FoundItem { label: u.key.clone(), detail: format!("letta da {} ({})", u.label, u.kind), file: u.file.clone(), line: line_of_offset(&u.file, u.offset) });
            }
            for b in model.config_bindings.iter().filter(|b| keep(&b.path)) {
                out.push(FoundItem { label: b.path.clone(), detail: format!("@ConfigurationProperties {}.{}", simple(&b.owner_fqcn), b.field), file: b.file.clone(), line: line_of_offset(&b.file, b.offset) });
            }
        }
    }
    for scan in scans(root).iter().filter(|s| !s.standard()) {
        let mut seen = HashSet::new();
        for (key, entry) in scan.keys.iter().filter(|(k, _)| keep(k)) {
            if seen.insert(key.clone()) {
                out.push(FoundItem { label: key.clone(), detail: format!("{} · {}", scan.name(), entry), file: String::new(), line: None });
            }
        }
    }
    out
}

/// Where the project uses a deprecated class or method of its libraries: the class imported, the method called on a
/// receiver of an imported class (`.metodo(` in a file that imports it — the name, not the overload, is matched).
fn deprecated(root: &str, library: Option<&str>) -> Vec<FoundItem> {
    let all = scans(root);
    let chosen: Vec<&JarScan> = all.iter().map(|s| s.as_ref()).filter(|s| library.is_none_or(|l| contains(&s.name(), l))).collect();
    let files = java_files(root);
    let sources: Vec<&JavaFile> = files.iter().map(|f| f.as_ref()).filter(|f| !f.test).collect();
    usages(&chosen, &sources)
}

pub(super) fn usages(scans: &[&JarScan], files: &[&JavaFile]) -> Vec<FoundItem> {
    let mut classes: HashMap<&str, &JarScan> = HashMap::new();
    let mut methods: HashMap<&str, Vec<&str>> = HashMap::new();
    for s in scans {
        for c in &s.deprecated_classes {
            classes.insert(c, s);
        }
        for (c, m) in &s.deprecated_methods {
            methods.entry(c.as_str()).or_default().push(m.as_str());
        }
    }
    let library_of = |class: &str| scans.iter().find(|s| s.deprecated_classes.iter().any(|c| c == class) || s.deprecated_methods.iter().any(|(c, _)| c == class)).map(|s| s.name()).unwrap_or_default();
    let mut out = Vec::new();
    for f in files {
        // the classes this file can name: imported one by one, or by a whole package
        let imported: Vec<(String, u32)> = f
            .symbols
            .imports
            .iter()
            .filter(|i| !i.static_)
            .flat_map(|i| {
                let line = i.span.map(|s| f.line_at(s.start)).unwrap_or(1);
                if i.star {
                    let package = format!("{}.", i.path.trim_end_matches(".*"));
                    classes.keys().chain(methods.keys()).filter(|c| c.starts_with(&package) && !c[package.len()..].contains('.')).map(|c| (c.to_string(), line)).collect::<Vec<_>>()
                } else {
                    vec![(i.path.clone(), line)]
                }
            })
            .collect();
        for (class, line) in imported {
            if classes.contains_key(class.as_str()) {
                out.push(FoundItem { label: format!("{} (classe deprecata)", simple(&class)), detail: format!("{} · {}", f.path.rsplit('/').next().unwrap_or(""), library_of(&class)), file: f.path.clone(), line: Some(line) });
            }
            for m in methods.get(class.as_str()).into_iter().flatten() {
                let call = format!(".{m}(");
                if let Some(at) = f.source.find(&call) {
                    out.push(FoundItem {
                        label: format!("{}.{m}()", simple(&class)),
                        detail: format!("deprecato · {} · {}", f.path.rsplit('/').next().unwrap_or(""), library_of(&class)),
                        file: f.path.clone(),
                        line: Some(f.line_at(at)),
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deprecated_classes_imported_and_methods_called() {
        let scan = JarScan {
            deprecated_classes: vec!["it.acme.util.OldDates".into()],
            deprecated_methods: vec![("it.acme.util.Strings".into(), "pad".into()), ("it.acme.util.Strings".into(), "unused".into())],
            ..Default::default()
        };
        let file = JavaFile::parse(
            "C:/p/src/main/java/A.java".into(),
            "package x;\nimport it.acme.util.OldDates;\nimport it.acme.util.*;\npublic class A {\n  String f(String s) { return Strings.pad(s); }\n}\n".into(),
        );
        let found = usages(&[&scan], &[&file]);
        let labels: Vec<&str> = found.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"OldDates (classe deprecata)"), "{labels:?}");
        assert!(labels.contains(&"Strings.pad()"));
        assert!(!labels.iter().any(|l| l.contains("unused")), "a deprecated method never called is not a use");
        assert_eq!(found.iter().find(|i| i.label == "Strings.pad()").unwrap().line, Some(5));
    }
}
