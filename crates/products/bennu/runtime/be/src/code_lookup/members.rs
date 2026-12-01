//! Where a type is injected; beans by scope; files with the most TODOs. All read off the project's parsed Java files
//! ([`super::model`]). Members by what they carry, untested classes and the like are the generic layer's
//! ([`super::query`]).

use bennu_commands::prelude::{FoundItem, Lookup, Outcome};
use bennu_java::prelude::Annotation;

use super::model::{carries, java_files, JavaFile};
use super::{found, same_type, simple};

pub(super) fn answer(root: &str, lookup: &Lookup) -> Outcome {
    let files = java_files(root);
    let sources: Vec<&JavaFile> = files.iter().map(|f| f.as_ref()).filter(|f| !f.test).collect();
    match lookup {
        Lookup::Injected { of_type } => found(format!("Dove viene iniettato {of_type}"), injected(&sources, of_type), "punto di iniezione"),
        Lookup::Scoped { scope } => found(format!("Bean con scope {scope}"), scoped(&sources, scope), "bean"),
        Lookup::Todos => found("File con più TODO".into(), todos(&files), "file"),
        _ => unreachable!(),
    }
}

/// Fields of the type, and constructor parameters of it — the two ways a bean is given another.
fn injected(files: &[&JavaFile], of_type: &str) -> Vec<FoundItem> {
    let mut out = Vec::new();
    for f in files {
        for t in f.types() {
            for field in t.fields.iter().filter(|x| !x.is_static && same_type(&x.type_text, of_type)) {
                let how = if carries(&field.annotations, "Autowired") || carries(&field.annotations, "Inject") { "campo @Autowired" } else { "campo" };
                out.push(FoundItem { label: format!("{}.{}", t.name, field.name), detail: how.into(), file: f.path.clone(), line: field.span.map(|s| f.line_at(s.start)) });
            }
            for m in t.methods.iter().filter(|m| m.name == t.name || m.name == "<init>" || m.return_type_text.is_empty()) {
                for p in m.params.iter().filter(|p| same_type(&p.type_text, of_type)) {
                    out.push(FoundItem { label: format!("{}({} {})", t.name, simple(&p.type_text), p.name), detail: "costruttore".into(), file: f.path.clone(), line: m.span.map(|s| f.line_at(s.start)) });
                }
            }
        }
    }
    out
}

/// `@Scope("prototype")` on a class, or on a `@Bean` method — the value as written or as a constant
/// (`ConfigurableBeanFactory.SCOPE_PROTOTYPE`).
fn scoped(files: &[&JavaFile], scope: &str) -> Vec<FoundItem> {
    let says = |f: &JavaFile, annotations: &[Annotation]| {
        annotations.iter().filter(|a| a.name == "Scope" || a.name.ends_with("Scope")).any(|a| {
            let text = f.text(a.start, a.end).to_lowercase();
            text.contains(&format!("\"{scope}\"")) || text.contains(&format!("scope_{scope}")) || a.name.to_lowercase() == format!("{scope}scope")
        })
    };
    let mut out = Vec::new();
    for f in files {
        for t in f.types() {
            if says(f, &t.annotations) {
                out.push(FoundItem { label: t.name.clone(), detail: format!("classe @Scope {scope}"), file: f.path.clone(), line: t.span.map(|s| f.line_at(s.start)) });
            }
            for m in t.methods.iter().filter(|m| carries(&m.annotations, "Bean") && says(f, &m.annotations)) {
                out.push(FoundItem { label: format!("{}.{}()", t.name, m.name), detail: format!("@Bean {} @Scope {scope}", simple(&m.return_type_text)), file: f.path.clone(), line: m.span.map(|s| f.line_at(s.start)) });
            }
        }
    }
    out
}

/// Files by how many `TODO` / `FIXME` they hold, most first.
fn todos(files: &[std::sync::Arc<JavaFile>]) -> Vec<FoundItem> {
    let mut counted: Vec<(usize, &JavaFile, u32)> = files
        .iter()
        .filter_map(|f| {
            let first = f.source.lines().position(|l| l.contains("TODO") || l.contains("FIXME"))?;
            let n = f.source.matches("TODO").count() + f.source.matches("FIXME").count();
            Some((n, f.as_ref(), first as u32 + 1))
        })
        .collect();
    counted.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    counted
        .into_iter()
        .map(|(n, f, line)| FoundItem { label: f.path.rsplit('/').next().unwrap_or(&f.path).to_string(), detail: format!("{n} TODO/FIXME"), file: f.path.clone(), line: Some(line) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, source: &str) -> JavaFile {
        JavaFile::parse(path.into(), source.into())
    }

    const SERVICE: &str = "package it.app;\n\n@Service\n@Scope(\"prototype\")\npublic class OrdineService {\n    @Autowired\n    private OrdineRepository repo;\n\n    @Transactional\n    private void salva(Ordine o) {\n        // TODO controllare\n        repo.save(o);\n    }\n\n    public int conta() { return 0; }\n}\n";
    const CONTROLLER: &str = "@RestController\npublic class OrdineController {\n    private final OrdineService service;\n\n    public OrdineController(OrdineService service) {\n        this.service = service;\n    }\n}\n";

    #[test]
    fn injections_scopes_and_todos() {
        let s = file("C:/p/src/main/java/OrdineService.java", SERVICE);
        let c = file("C:/p/src/main/java/OrdineController.java", CONTROLLER);
        let injected = injected(&[&s, &c], "OrdineService");
        assert!(injected.iter().any(|i| i.detail == "costruttore"), "{:?}", injected);
        assert!(injected.iter().any(|i| i.label == "OrdineController.service"));
        assert_eq!(scoped(&[&s, &c], "prototype")[0].label, "OrdineService");
        let todos = todos(&[std::sync::Arc::new(s)]);
        assert_eq!((todos[0].detail.as_str(), todos[0].line), ("1 TODO/FIXME", Some(11)));
    }
}
