//! The library types a project's code names, for the short commands: a filter whose class sits in a jar still has a
//! builder with setters, an enum in a jar still has constants, and a command that says them has to know them.
//!
//! Read from the project's index (JDK + dependency jars) the first time a name is met, and kept until the index's provider
//! changes — a reload of the libraries, a new index. Two levels: the types the project's methods take and its fields hold,
//! then the types those take in turn (a builder's setter takes the enum).

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use bennu_commands::prelude::{Class, Decls, Kind, Method};
use bennu_java::prelude::{ClassMembers, TypeRef, Visibility};
use bennu_intel::prelude::NativeJavaProvider;

use crate::index_service::IndexService;

/// Names never looked up: the everyday JDK types.
const PLAIN: &[&str] = &[
    "String", "Integer", "Long", "Short", "Byte", "Double", "Float", "Boolean", "Character", "Object", "Number", "BigDecimal", "BigInteger",
    "List", "Set", "Map", "Collection", "Optional", "Iterable", "Stream", "LocalDate", "LocalDateTime", "LocalTime", "Instant", "Date", "UUID",
    "Void", "Class",
];
/// Packages whose types are no project's filter or enum.
const SKIPPED: &[&str] = &["java/", "javax/", "jakarta/", "sun/", "jdk/", "kotlin/", "scala/"];
/// At most this many names are looked up for one project.
const MAX_NAMES: usize = 4000;

#[derive(Default)]
struct Known {
    /// The provider these were read with, as an address: another one means the classpath was read again.
    provider: usize,
    /// A simple name as the project writes it → the classes it resolved to (none: not a library type, or not found).
    by_name: HashMap<String, Vec<Class>>,
    /// A binary name → its classes (the type and its builder): a class read once, whoever asks.
    by_binary: HashMap<String, Vec<Class>>,
}

fn known() -> &'static Mutex<HashMap<String, Known>> {
    static K: OnceLock<Mutex<HashMap<String, Known>>> = OnceLock::new();
    K.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The key of the library types `root` would get now: changes when the index's provider does. `None` without an index.
pub(crate) fn version(root: &str) -> Option<usize> {
    IndexService::global().ready_provider(root).map(|p| Arc::as_ptr(&p) as usize)
}

/// The library classes the project's declarations name, not declared by the project itself, and the classes its
/// `import static` lines name (`statics`, qualified): the factories it calls bare (`exact_value(…)`).
pub(crate) fn library_classes(root: &str, decls: &Decls, statics: &[String]) -> Vec<Class> {
    let Some(provider) = IndexService::global().ready_provider(root) else { return Vec::new() };
    let wanted = wanted(decls);
    let mut all = known().lock().unwrap_or_else(|p| p.into_inner());
    let k = all.entry(root.to_string()).or_default();
    let key = Arc::as_ptr(&provider) as usize;
    if k.provider != key {
        *k = Known { provider: key, ..Default::default() };
    }
    let mut imports: HashMap<String, String> = HashMap::new();
    let mut out = Vec::new();
    let mut added: HashSet<String> = HashSet::new();
    for dotted in statics {
        if decls.class(dotted.rsplit('.').next().unwrap_or(dotted)).is_some() {
            continue;
        }
        let Some(b) = provider.type_named("", dotted).filter(|b| !SKIPPED.iter().any(|p| b.starts_with(p))) else { continue };
        for c in load(&provider, &b, 0, &mut k.by_binary) {
            if added.insert(c.fqcn.clone()) {
                out.push(c);
            }
        }
    }
    for (name, files, qualified) in wanted {
        if !k.by_name.contains_key(&name) {
            // a name written in full resolves on its own; else through the imports of a file that names it — every one of
            // them tried, since the first one met may spell it in full or not import it at all
            let binary = qualified.as_deref().and_then(|q| provider.type_named("", q)).or_else(|| {
                files.iter().find_map(|f| {
                    let src = imports.entry(f.clone()).or_insert_with(|| import_lines(f));
                    provider.type_named(src, &name)
                })
            });
            let classes = match binary {
                Some(b) if !SKIPPED.iter().any(|p| b.starts_with(p)) => load(&provider, &b, 1, &mut k.by_binary),
                _ => Vec::new(),
            };
            k.by_name.insert(name.clone(), classes);
        }
        for c in &k.by_name[&name] {
            if decls.class(&c.name).is_none() && added.insert(c.fqcn.clone()) {
                out.push(c.clone());
            }
        }
    }
    factories_beside_wrappers(root, &provider, decls, k, &mut out, &mut added);
    out
}

/// At most this many classes of one package are read looking for factories.
const MAX_PACKAGE: usize = 80;

/// A builder's setter that takes a wrapper (`state(PredicateFilter<OrderState>)`) needs the factory that makes one from a
/// value (`exactValue(T)`). When none of the classes read so far has a static method giving that wrapper, the classes of
/// the wrapper's own package in the jar are read too, and the ones that have such a method join the declarations.
fn factories_beside_wrappers(root: &str, provider: &NativeJavaProvider, decls: &Decls, k: &mut Known, out: &mut Vec<Class>, added: &mut HashSet<String>) {
    // a static of one argument giving the wrapper, or a type of it (`ExactFilter.exact_value(T)` → `ExactFilter<T>`, which
    // implements `PredicateFilter<T>`): the class itself, or one the declarations or this read know
    let gives = |c: &Class, w: &str, out: &[Class]| {
        let is_one = c.supertypes.iter().any(|t| bennu_commands::decl::simple_type(t) == w);
        c.methods.iter().any(|m| {
            (is_one && m.name == "<init>" && m.params.len() == 1) ||
            m.is_static
                && m.params.len() == 1
                && (m.ret == w
                    || (m.ret == c.name && c.supertypes.iter().any(|t| bennu_commands::decl::simple_type(t) == w))
                    || bennu_commands::prelude::gives_wrapper(decls, &m.ret, w)
                    || out.iter().any(|o| o.name == m.ret && o.supertypes.iter().any(|t| bennu_commands::decl::simple_type(t) == w)))
        })
    };
    // the wrappers the builders' setters take, by simple name, with their qualified name when it is known
    let mut wrappers: Vec<String> = Vec::new();
    let mut add = |ty: &str| {
        if let Some((w, _)) = ty.split_once('<') {
            if !wrappers.iter().any(|x| x == w) {
                wrappers.push(w.to_string());
            }
        }
    };
    for c in decls.all().chain(out.iter()) {
        // a builder class's setters (a jar's), or the fields of a class Lombok gives a builder (the project's)
        if c.outer.is_some() {
            c.methods.iter().filter(|m| !m.is_static && m.params.len() == 1).for_each(|m| add(&m.params[0].0));
        }
        if c.lombok_builder() {
            c.fields.iter().for_each(|f| add(&f.0));
        }
    }
    for w in wrappers {
        // read even when one is known: the others mean other things (`like_value`, `not_value`), and the cache keeps it cheap
        let Some(fqcn) = decls.class(&w).map(|c| c.fqcn.clone()).or_else(|| out.iter().find(|c| c.name == w).map(|c| c.fqcn.clone())) else { continue };
        let Some((package, _)) = fqcn.replace('.', "/").rsplit_once('/').map(|(p, n)| (p.to_string(), n.to_string())) else { continue };
        for b in crate::library_search::classes_in_package(root, &package).into_iter().take(MAX_PACKAGE) {
            for c in load(provider, &b, 0, &mut k.by_binary) {
                if gives(&c, &w, out) && decls.class(&c.name).is_none() && added.insert(c.fqcn.clone()) {
                    out.push(c);
                }
            }
        }
    }
}

/// The names the project's own types hold in their fields and take in their methods, each with a file whose imports read it.
fn wanted(decls: &Decls) -> Vec<(String, Vec<String>, Option<String>)> {
    let mut out: Vec<(String, Vec<String>, Option<String>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for c in decls.all().filter(|c| !c.library && !c.file.is_empty()) {
        let types = c
            .fields
            .iter()
            .map(|f| f.0.as_str())
            .chain(c.methods.iter().filter(|m| !m.is_static).flat_map(|m| m.params.iter().map(|p| p.0.as_str())))
            // what a service returns (`List<WOrdEntity>`): the element a list in hand holds
            .chain(c.methods.iter().map(|m| m.full_ret.as_str()));
        for ty in types {
            for (n, q) in names_in(ty) {
                if decls.class(&n).is_some() || PLAIN.contains(&n.as_str()) {
                    continue;
                }
                let i = *at.entry(n.clone()).or_insert_with(|| {
                    out.push((n.clone(), Vec::new(), None));
                    out.len() - 1
                });
                let entry = &mut out[i];
                if entry.1.len() < 8 && !entry.1.contains(&c.file) {
                    entry.1.push(c.file.clone());
                }
                if entry.2.is_none() {
                    entry.2 = q;
                }
            }
        }
        if out.len() >= MAX_NAMES {
            break;
        }
    }
    out
}

/// The type names in a type as written: `Map<String, List<OrderLine>>` → `Map`, `String`, `List`, `OrderLine`.
fn names_in(ty: &str) -> Vec<(String, Option<String>)> {
    ty.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .filter_map(|w| {
            let simple = w.rsplit('.').next().unwrap_or(w);
            simple.chars().next().is_some_and(char::is_uppercase).then(|| (simple.to_string(), w.contains('.').then(|| w.to_string())))
        })
        .collect()
}

/// A file's `package` and `import` lines, the only part a name is resolved against.
fn import_lines(file: &str) -> String {
    let Ok(bytes) = std::fs::read(file) else { return String::new() };
    String::from_utf8_lossy(&bytes).lines().map(str::trim).filter(|l| l.starts_with("import ") || l.starts_with("package ")).collect::<Vec<_>>().join("\n")
}

/// `binary` and its builder as classes; with `depth` left, the types their methods take too (a setter's enum).
fn load(provider: &NativeJavaProvider, binary: &str, depth: u8, cache: &mut HashMap<String, Vec<Class>>) -> Vec<Class> {
    if let Some(c) = cache.get(binary) {
        return c.clone();
    }
    // taken before the read: a type that takes itself (`Builder.parent(Builder)`) stops here
    cache.insert(binary.to_string(), Vec::new());
    let Some(cm) = provider.members_of(binary) else { return Vec::new() };
    let mut tables = vec![(binary.to_string(), cm.clone())];
    // a builder: `static Filter.FilterBuilder builder()`, the nested class that has the setters
    let builder = cm.methods.iter().find(|m| m.is_static && m.name == "builder" && m.params.is_empty()).map(|m| m.return_type.binary_name.clone());
    if let Some(b) = builder.filter(|b| b.contains('$')) {
        if let Some(bm) = provider.members_of(&b) {
            tables.push((b, bm));
        }
    }
    let mut out: Vec<Class> = tables.iter().map(|(b, t)| class_of(b, t)).collect();
    // an enum of a jar: the codes its constants carry (`AMMINISTRATIVA("FS11")`), read off its bytecode — `lista
    // comunicazioni FS11` finds the constant by them, as it does a project enum's
    for (c, (b, _)) in out.iter_mut().zip(&tables) {
        if c.kind == Kind::Enum {
            for (constant, strings) in provider.enum_values(b) {
                if !strings.is_empty() {
                    c.values.insert(constant, strings);
                }
            }
        }
    }
    if depth > 0 {
        let mut taken: Vec<String> = Vec::new();
        for (_, t) in &tables {
            for m in t.methods.iter().filter(|m| !m.is_static && m.visibility == Visibility::Public) {
                for p in &m.params {
                    binaries_of(p, &mut taken);
                }
                // what a getter gives (an embedded id): its fields are keys a command names
                if m.params.is_empty() && m.name.starts_with("get") {
                    binaries_of(&m.return_type, &mut taken);
                }
            }
        }
        taken.sort();
        taken.dedup();
        for b in taken {
            if b != binary && b.contains('/') && !SKIPPED.iter().any(|p| b.starts_with(p)) {
                out.extend(load(provider, &b, depth - 1, cache));
            }
        }
    }
    cache.insert(binary.to_string(), out.clone());
    out
}

/// Every class a type names, its arguments included (`Criteria<OrderState>` → both).
fn binaries_of(t: &TypeRef, out: &mut Vec<String>) {
    out.push(t.binary_name.clone());
    for a in &t.type_args {
        binaries_of(a, out);
    }
}

/// A type's simple name as code writes it: `com/acme/Filter$FilterBuilder` → `FilterBuilder`.
fn simple(binary: &str) -> &str {
    binary.rsplit(['/', '$']).next().unwrap_or(binary)
}

/// A type as code writes it, simple names and arguments: `List<OrderLine>`, `String[]`.
fn written(t: &TypeRef) -> String {
    let mut s = simple(&t.binary_name).to_string();
    if !t.type_args.is_empty() {
        s.push('<');
        s.push_str(&t.type_args.iter().map(written).collect::<Vec<_>>().join(", "));
        s.push('>');
    }
    for _ in 0..t.dims {
        s.push_str("[]");
    }
    s
}

/// A class read from bytecode, as the commands see a declared one: its public methods (parameters without names), its
/// fields, an enum's constants, a builder nested in its owner.
fn class_of(binary: &str, cm: &ClassMembers) -> Class {
    let tail = binary.rsplit('/').next().unwrap_or(binary);
    let parts: Vec<&str> = tail.split('$').collect();
    let f = &cm.flags;
    let kind = if f.is_enum {
        Kind::Enum
    } else if f.is_interface {
        Kind::Interface
    } else if f.is_record {
        Kind::Record
    } else {
        Kind::Class
    };
    let is_constant = |m: &&bennu_java::prelude::Member| m.is_static && m.return_type.binary_name == binary;
    Class {
        name: parts.last().unwrap_or(&tail).to_string(),
        fqcn: binary.replace(['/', '$'], "."),
        outer: (parts.len() > 1).then(|| parts[parts.len() - 2].to_string()),
        kind: kind.clone(),
        constants: if kind == Kind::Enum { cm.fields.iter().filter(is_constant).map(|m| m.name.clone()).collect() } else { Vec::new() },
        statics: cm
            .fields
            .iter()
            .filter(|m| m.is_static && m.is_final && m.visibility == Visibility::Public && !(kind == Kind::Enum && is_constant(m)))
            .map(|m| (written(&m.return_type), m.name.clone()))
            .collect(),
        methods: cm
            .methods
            .iter()
            .filter(|m| m.visibility == Visibility::Public && (m.name == "<init>" || !m.name.contains(['$', '<'])))
            .map(|m| {
                // a constructor is a static `<init>` giving the class, as the declarations read from source have it
                let ctor = m.name == "<init>";
                Method {
                    name: m.name.clone(),
                    params: m.params.iter().enumerate().map(|(i, p)| (written(p), format!("arg{i}"))).collect(),
                    ret: if ctor { parts.last().unwrap_or(&tail).to_string() } else { simple(&m.return_type.binary_name).to_string() },
                    full_ret: if ctor { parts.last().unwrap_or(&tail).to_string() } else { written(&m.return_type) },
                    is_static: m.is_static || ctor,
                }
            })
            .collect(),
        fields: fields_of(cm),
        supertypes: cm.superclass.iter().chain(cm.interfaces.iter()).map(written).filter(|s| s != "Object").collect(),
        library: true,
        ..Default::default()
    }
}

/// A library class's fields as the commands use them: every instance field the bytecode keeps (an entity's are private),
/// and the properties its getters expose (`getId()` → `id`) when the field itself was not kept.
fn fields_of(cm: &ClassMembers) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = cm.fields.iter().filter(|m| !m.is_static).map(|m| (written(&m.return_type), m.name.clone())).collect();
    for m in cm.methods.iter().filter(|m| !m.is_static && m.params.is_empty() && m.visibility == Visibility::Public) {
        let prop = m.name.strip_prefix("get").or_else(|| m.name.strip_prefix("is").filter(|_| m.return_type.binary_name == "boolean"));
        let Some(p) = prop.filter(|p| p.starts_with(|c: char| c.is_ascii_uppercase())) else { continue };
        let mut chars = p.chars();
        let name: String = chars.next().map(|c| c.to_ascii_lowercase()).into_iter().chain(chars).collect();
        if !out.iter().any(|(_, n)| *n == name) && m.return_type.binary_name != "void" {
            out.push((written(&m.return_type), name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_a_type_as_written() {
        let names: Vec<String> = names_in("Map<String, List<com.acme.OrderLine>>").into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Map", "String", "List", "OrderLine"]);
        assert_eq!(names_in("com.acme.OrderLine")[0].1.as_deref(), Some("com.acme.OrderLine"));
        assert!(names_in("int").is_empty());
    }

    #[test]
    fn a_nested_builder_keeps_its_owner() {
        assert_eq!(simple("com/acme/OrderFilter$OrderFilterBuilder"), "OrderFilterBuilder");
        let c = class_of("com/acme/OrderFilter$OrderFilterBuilder", &ClassMembers { superclass: None, interfaces: Vec::new(), methods: Vec::new(), fields: Vec::new(), flags: Default::default(), type_params: Vec::new() });
        assert_eq!((c.name.as_str(), c.outer.as_deref(), c.fqcn.as_str()), ("OrderFilterBuilder", Some("OrderFilter"), "com.acme.OrderFilter.OrderFilterBuilder"));
        assert!(c.library);
    }

    /// End to end on a project whose filter, builder and enum come from a jar (`BENNU_LIB_STUB` = its root, a Maven project
    /// with the jar as a dependency and `ArchiveService.search(ArchiveFilter)` in its sources).
    #[test]
    #[ignore]
    fn a_filter_in_a_jar_answers_a_command() {
        use arbor_ipc::prelude::EventSink;
        use std::time::{Duration, Instant};
        struct Quiet;
        impl EventSink for Quiet {
            fn emit(&self, _topic: &str, _payload: serde_json::Value) {}
        }
        let Ok(root) = std::env::var("BENNU_LIB_STUB") else { return };
        let svc = IndexService::global();
        svc.open(&root, "21", "UTF-8", Arc::new(Quiet));
        let started = Instant::now();
        while svc.ready_provider(&root).is_none() {
            assert!(started.elapsed() < Duration::from_secs(180), "the index did not come up");
            std::thread::sleep(Duration::from_millis(200));
        }
        crate::commands::ensure_scanned(&root);
        let decls = crate::commands::decls_for(&root);
        let names: Vec<&str> = decls.all().filter(|c| c.library).map(|c| c.name.as_str()).collect();
        eprintln!("library types: {names:?}");
        assert!(decls.class("ArchiveFilter.ArchiveFilterBuilder").is_some(), "the builder from the jar");
        assert!(decls.class("ArchiveState").is_some_and(|c| c.constants.contains(&"BOZZA".to_string())));
        let templates = crate::commands::templates_for(&root, &decls);
        // the Screen of the stub (demo) or of the fixture (shop/web), at its marker or the start of `show`
        let file = ["src/main/java/demo/Screen.java", "src/main/java/shop/web/Screen.java"].iter().map(|f| format!("{root}/{f}")).find(|f| Path::new(f).exists()).unwrap();
        let src = std::fs::read_to_string(&file).unwrap();
        let (src, offset) = match src.find("// CARET") {
            Some(at) => (src.replacen("// CARET", "", 1), at),
            None => {
                let at = src.find("void show() {").unwrap() + "void show() {\n".len();
                (src, at)
            }
        };
        let habits = crate::commands::BeHabits::new(&root, &file, &src, offset);
        let e = bennu_commands::prelude::explain_in(&decls, &templates, &src, offset, "cerca archive in stato bozza", &habits, bennu_commands::prelude::Site::at(&file));
        for c in &e.candidates {
            eprintln!("{} → {}", c.label, c.code);
        }
        for r in &e.rejected {
            eprintln!("rejected {}: {}", r.label, r.why);
        }
        assert!(e.candidates.iter().any(|c| c.code.contains("ArchiveFilter.builder().stato(ArchiveState.BOZZA).build()")));
    }

    /// What a project answers to commands (`BENNU_LIB_STUB` = its root, `BENNU_LIB_CMDS` = commands split by `|`), printed:
    /// candidates with their confidence, and what was set aside.
    #[test]
    #[ignore]
    fn probe_commands() {
        use arbor_ipc::prelude::EventSink;
        use std::time::{Duration, Instant};
        struct Quiet;
        impl EventSink for Quiet {
            fn emit(&self, _topic: &str, _payload: serde_json::Value) {}
        }
        let (Ok(root), Ok(cmds)) = (std::env::var("BENNU_LIB_STUB"), std::env::var("BENNU_LIB_CMDS")) else { return };
        let svc = IndexService::global();
        svc.open(&root, "21", "UTF-8", Arc::new(Quiet));
        let started = Instant::now();
        while svc.ready_provider(&root).is_none() {
            assert!(started.elapsed() < Duration::from_secs(180), "the index did not come up");
            std::thread::sleep(Duration::from_millis(200));
        }
        crate::commands::ensure_scanned(&root);
        let decls = crate::commands::decls_for(&root);
        let templates = crate::commands::templates_for(&root, &decls);
        eprintln!("library: {:?}", decls.all().filter(|c| c.library).map(|c| c.name.as_str()).collect::<Vec<_>>());
        for c in decls.all().filter(|c| c.lombok_builder()) {
            eprintln!("builder {}: {:?}", c.name, c.fields);
        }
        for s in templates.shapes.iter().filter(|s| !s.synthetic) {
            eprintln!("shape {} {:?}", s.text, s.slots);
        }
        // the Screen of the stub (demo) or of the fixture (shop/web), at its marker or the start of `show`
        let file = ["src/main/java/demo/Screen.java", "src/main/java/shop/web/Screen.java"].iter().map(|f| format!("{root}/{f}")).find(|f| Path::new(f).exists()).unwrap();
        let src = std::fs::read_to_string(&file).unwrap();
        let (src, offset) = match src.find("// CARET") {
            Some(at) => (src.replacen("// CARET", "", 1), at),
            None => {
                let at = src.find("void show() {").unwrap() + "void show() {\n".len();
                (src, at)
            }
        };
        if std::env::var("BENNU_LIB_SCOPE").is_ok() {
            let mut sc = bennu_commands::prelude::scope(&src, offset);
            eprintln!("scope vars {:?} calls {:?}", sc.vars, sc.var_calls);
            sc.infer_locals(&decls);
            eprintln!("inferred {:?}", sc.vars);
        }
        let habits = crate::commands::BeHabits::new(&root, &file, &src, offset);
        for cmd in cmds.split('|') {
            eprintln!("== {cmd}");
            let e = bennu_commands::prelude::explain_in(&decls, &templates, &src, offset, cmd, &habits, bennu_commands::prelude::Site::at(&file));
            for c in &e.candidates {
                eprintln!("  {:.2} {} → {}", c.confidence, c.label, c.code);
            }
            for r in &e.rejected {
                eprintln!("  rejected {}: {}", r.label, r.why);
            }
            let o = bennu_commands::prelude::answer_in(&decls, &templates, &src, offset, cmd, &[], &habits, bennu_commands::prelude::Site::at(&file));
            eprintln!("  answer: {o:?}");
        }
    }
}
