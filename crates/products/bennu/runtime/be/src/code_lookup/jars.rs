//! What the project's libraries hold, read off their jars: deprecated classes and methods, beans, configuration
//! keys. One scan per jar, kept until the jar changes on disk.
//!
//! "The project's own libraries" are the ones no framework or well-known vendor publishes ([`is_standard`]): a
//! question about beans or keys "of the libraries" means the company's jars, not Spring's thousand.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use bennu_classpath::prelude::{jar_entry_names, parse_class_annotations, parse_class_members, read_jar_entries_bytes};
use bennu_deps::prelude::{coord_of, Coord};

/// Group ids (and their prefixes) of what a project takes from the world, not from its own company.
const STANDARD: &[&str] = &[
    "org.springframework", "org.apache", "com.fasterxml", "org.hibernate", "jakarta.", "javax.", "org.slf4j", "ch.qos",
    "io.micrometer", "org.yaml", "com.google", "io.netty", "org.jboss", "org.glassfish", "org.eclipse", "org.junit",
    "junit", "org.mockito", "org.assertj", "com.zaxxer", "io.projectreactor", "org.aspectj", "net.bytebuddy", "org.thymeleaf",
    "org.postgresql", "com.oracle", "mysql", "org.mariadb", "com.h2database", "org.hsqldb", "org.liquibase", "org.flywaydb",
    "io.swagger", "org.springdoc", "com.sun", "commons-", "log4j", "org.projectlombok", "org.mapstruct", "org.ow2",
    "org.objenesis", "org.hamcrest", "org.checkerframework", "com.github.ben-manes", "io.github.classgraph", "org.jetbrains",
    "org.reactivestreams", "org.antlr", "net.minidev", "com.jayway", "org.xmlunit", "org.skyscreamer", "org.webjars",
    "io.jsonwebtoken", "org.bouncycastle", "com.nimbusds", "org.codehaus", "org.json", "xml-apis", "xerces", "dom4j",
    "aopalliance", "antlr", "cglib", "asm", "javassist", "org.javassist", "struts", "taglibs", "jstl", "io.springfox",
];

/// Whether a library is one the world publishes rather than the project's own company.
pub(super) fn is_standard(coord: &Coord) -> bool {
    STANDARD.iter().any(|s| coord.group_id.starts_with(s) || coord.group_id == s.trim_end_matches('.'))
}

/// A bean a library declares: a stereotyped class, or a `@Bean` method of a `@Configuration`.
#[derive(Debug, Clone)]
pub(super) struct JarBean {
    pub name: String,
    /// The class, or the `@Bean` method's return type (dotted).
    pub type_name: String,
    /// The class it is declared in.
    pub declared_in: String,
    /// `@Service`, `@Bean`, …
    pub how: String,
    /// Its superclass and interfaces (dotted), for "of type X".
    pub supertypes: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct JarScan {
    pub coord: Option<Coord>,
    pub jar: PathBuf,
    pub deprecated_classes: Vec<String>,
    /// `(class, method)`, dotted class.
    pub deprecated_methods: Vec<(String, String)>,
    pub beans: Vec<JarBean>,
    /// `(key, entry it is in)`.
    pub keys: Vec<(String, String)>,
}

impl JarScan {
    pub fn standard(&self) -> bool {
        self.coord.as_ref().is_some_and(is_standard)
    }

    /// `group:artifact:version`, or the file name when the jar says no coordinate.
    pub fn name(&self) -> String {
        match &self.coord {
            Some(c) => format!("{}:{}:{}", c.group_id, c.artifact_id, c.version),
            None => self.jar.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        }
    }
}

const DEPRECATED: &str = "java.lang.Deprecated";
const STEREOTYPES: &[(&str, &str)] = &[
    ("org.springframework.stereotype.Component", "@Component"),
    ("org.springframework.stereotype.Service", "@Service"),
    ("org.springframework.stereotype.Repository", "@Repository"),
    ("org.springframework.stereotype.Controller", "@Controller"),
    ("org.springframework.web.bind.annotation.RestController", "@RestController"),
    ("org.springframework.context.annotation.Configuration", "@Configuration"),
];
const BEAN: &str = "org.springframework.context.annotation.Bean";

/// The scans of the project's jars, from the classpath already resolved (never resolved here).
pub(super) fn scans(root: &str) -> Vec<Arc<JarScan>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (SystemTime, Arc<JarScan>)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    crate::dep_classpath::cached_dep_jars(Path::new(root))
        .into_iter()
        .filter(|j| j.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")))
        .filter_map(|jar| {
            let modified = std::fs::metadata(&jar).and_then(|m| m.modified()).ok()?;
            if let Some((when, scan)) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(&jar) {
                if *when == modified {
                    return Some(scan.clone());
                }
            }
            let scan = Arc::new(scan_jar(&jar));
            cache.lock().unwrap_or_else(|p| p.into_inner()).insert(jar, (modified, scan.clone()));
            Some(scan)
        })
        .collect()
}

fn dotted(binary: &str) -> String {
    binary.trim_end_matches(".class").replace(['/', '$'], ".")
}

/// The return type of a JVM method descriptor, dotted: `()Ljavax/sql/DataSource;` → `javax.sql.DataSource`.
pub(super) fn return_type(descriptor: &str) -> String {
    let ret = descriptor.rsplit(')').next().unwrap_or("");
    ret.strip_prefix('L').and_then(|r| r.strip_suffix(';')).map(dotted).unwrap_or_else(|| ret.to_string())
}

/// A bean's name by the convention: the simple name decapitalised.
fn bean_name(type_name: &str) -> String {
    let simple = type_name.rsplit('.').next().unwrap_or(type_name);
    let mut c = simple.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

fn scan_jar(jar: &Path) -> JarScan {
    let mut scan = JarScan { coord: coord_of(jar), jar: jar.to_path_buf(), ..Default::default() };
    let (classes, resources) = jar_entry_names(jar);
    let standard = scan.standard();
    let class_entries: Vec<String> = classes.iter().filter(|c| !c.contains("module-info") && !c.contains("package-info")).map(|c| format!("{}.class", c.trim_end_matches(".class"))).collect();
    for (entry, bytes) in class_entries.iter().zip(read_jar_entries_bytes(jar, &class_entries)) {
        let Some(bytes) = bytes else { continue };
        let Ok(annotations) = parse_class_annotations(&bytes) else { continue };
        let class = dotted(entry);
        if annotations.class.iter().any(|a| a.type_name == DEPRECATED) {
            scan.deprecated_classes.push(class.clone());
        }
        for m in annotations.methods.iter().filter(|m| m.annotations.iter().any(|a| a.type_name == DEPRECATED)) {
            scan.deprecated_methods.push((class.clone(), m.name.clone()));
        }
        // beans only of the project's own libraries: the frameworks' are not what a question about beans wants
        if standard {
            continue;
        }
        let stereotype = annotations.class.iter().find_map(|a| STEREOTYPES.iter().find(|(t, _)| *t == a.type_name).map(|(_, s)| *s));
        let supertypes = || parse_class_members(&bytes).map(|m| m.superclass.iter().chain(m.interfaces.iter()).map(|t| dotted(&t.binary_name)).collect()).unwrap_or_default();
        if let Some(how) = stereotype {
            scan.beans.push(JarBean { name: bean_name(&class), type_name: class.clone(), declared_in: class.clone(), how: how.into(), supertypes: supertypes() });
        }
        for m in annotations.methods.iter().filter(|m| m.annotations.iter().any(|a| a.type_name == BEAN)) {
            let ty = return_type(&m.descriptor);
            scan.beans.push(JarBean { name: m.name.clone(), type_name: ty, declared_in: class.clone(), how: "@Bean".into(), supertypes: Vec::new() });
        }
    }
    if !standard {
        scan.keys = keys_in(jar, &resources);
    }
    scan
}

/// The configuration keys a library ships: its `.properties` and `application*.yml`, and the keys its Spring
/// configuration metadata declares.
fn keys_in(jar: &Path, resources: &[String]) -> Vec<(String, String)> {
    let wanted: Vec<String> = resources
        .iter()
        .filter(|r| {
            let name = r.rsplit('/').next().unwrap_or(r);
            (name.ends_with(".properties") && !r.starts_with("META-INF/maven/"))
                || ((name.starts_with("application") || name.starts_with("bootstrap")) && (name.ends_with(".yml") || name.ends_with(".yaml")))
                || name.ends_with("configuration-metadata.json")
        })
        .cloned()
        .collect();
    let mut keys = Vec::new();
    for (entry, bytes) in wanted.iter().zip(read_jar_entries_bytes(jar, &wanted)) {
        let Some(bytes) = bytes else { continue };
        let text = crate::dep_classpath::jar_entry_text(&bytes);
        let found: Vec<String> = if entry.ends_with(".json") {
            metadata_keys(&text)
        } else if entry.ends_with(".properties") {
            property_keys(&text).into_iter().map(|(k, _)| k).collect()
        } else {
            yaml_keys(&text).into_iter().map(|(k, _)| k).collect()
        };
        keys.extend(found.into_iter().map(|k| (k, entry.clone())));
    }
    keys
}

/// The keys of a `.properties` text.
pub(super) fn property_keys(text: &str) -> Vec<(String, u32)> {
    text.lines()
        .enumerate()
        .map(|(i, l)| (i, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
        .filter_map(|(i, l)| l.split(['=', ':']).next().map(|k| (k.trim().to_string(), i as u32 + 1)))
        .filter(|(k, _)| !k.is_empty() && !k.contains(' '))
        .collect()
}

/// The keys of a YAML text, nested ones joined with dots (`spring: datasource: url:` → `spring.datasource.url`).
pub(super) fn yaml_keys(text: &str) -> Vec<(String, u32)> {
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut out = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('-') || trimmed.starts_with("---") {
            continue;
        }
        let indent = line.len() - trimmed.len();
        let Some((key, value)) = trimmed.split_once(':') else { continue };
        while path.last().is_some_and(|(i, _)| *i >= indent) {
            path.pop();
        }
        let key = key.trim().trim_matches(['"', '\'']).to_string();
        let full = path.iter().map(|(_, k)| k.as_str()).chain(std::iter::once(key.as_str())).collect::<Vec<_>>().join(".");
        if value.trim().is_empty() {
            path.push((indent, key));
        } else {
            out.push((full, number as u32 + 1));
        }
    }
    out
}

/// The keys of a Spring configuration metadata file: every `"name"` of its `properties`.
pub(super) fn metadata_keys(text: &str) -> Vec<String> {
    let Some(at) = text.find("\"properties\"") else { return Vec::new() };
    let rest = &text[at..];
    let end = rest.find("\"hints\"").or_else(|| rest.find("\"groups\"")).unwrap_or(rest.len());
    let re = regex::Regex::new(r#""name"\s*:\s*"([^"]+)""#).expect("a valid regex");
    re.captures_iter(&rest[..end]).map(|c| c[1].to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_libraries_are_told_from_the_projects_own() {
        let coord = |g: &str| Coord { group_id: g.into(), artifact_id: "a".into(), version: "1".into(), classifier: String::new(), packaging: String::new() };
        assert!(is_standard(&coord("org.springframework.boot")));
        assert!(is_standard(&coord("jakarta.persistence")));
        assert!(is_standard(&coord("commons-lang")));
        assert!(!is_standard(&coord("it.acme.common")));
    }

    #[test]
    fn keys_of_properties_yaml_and_metadata() {
        assert_eq!(property_keys("# c\nacme.mail.host=smtp\nacme.mail.port : 25\n\n"), [("acme.mail.host".to_string(), 2), ("acme.mail.port".to_string(), 3)]);
        let yaml = yaml_keys("acme:\n  mail:\n    host: smtp\n    port: 25\n  timeout: 30\nother: x\n");
        assert_eq!(yaml.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["acme.mail.host", "acme.mail.port", "acme.timeout", "other"]);
        assert_eq!(yaml[0].1, 3, "the line the key is set on");
        let json = r#"{"groups":[{"name":"acme.mail"}],"properties":[{"name":"acme.mail.host","type":"java.lang.String"},{"name":"acme.mail.port"}],"hints":[{"name":"acme.mail.mode"}]}"#;
        assert_eq!(metadata_keys(json), ["acme.mail.host", "acme.mail.port"]);
    }

    #[test]
    fn descriptors_and_names() {
        assert_eq!(return_type("()Ljavax/sql/DataSource;"), "javax.sql.DataSource");
        assert_eq!(return_type("(I)I"), "I");
        assert_eq!(bean_name("it.acme.MailSender"), "mailSender");
        assert_eq!(dotted("it/acme/Outer$Inner.class"), "it.acme.Outer.Inner");
    }
}
