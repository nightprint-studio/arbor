//! `packages` domain — the Java packages a project has, for every dialog that asks where a
//! generated type goes.
//!
//! A package is a folder under a source root, so the list is read off the folders rather than off
//! the classes: a package created a minute ago, still empty, is one the user expects to be offered.
//! The source roots themselves come from the class index — an entry's folder minus its package path
//! is the root it sits under — so every module of a reactor is found without knowing its layout,
//! and the standard `src/main/java` of the project fills in when nothing is indexed yet.

use std::collections::BTreeMap;
use std::path::Path;

use bennu_core::prelude::BennuState;
use serde::{Deserialize, Serialize};

use crate::index_service::IndexService;

/// Args for [`bennu_project_packages`].
#[derive(Deserialize, schemars::JsonSchema)]
pub struct PackagesArgs {
    /// Absolute path to the project root.
    pub root: String,
}

/// A folder packages are relative to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceRootView {
    /// Absolute, forward slashes.
    pub path: String,
    /// The module it belongs to, relative to the project root; empty for the root module.
    pub module: String,
    /// A test source root (`src/test/java`).
    pub test: bool,
}

/// One package of one source root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageView {
    /// Dotted; never empty — the default package is not listed.
    pub name: String,
    /// The source root it is under (a [`SourceRootView::path`]).
    pub root: String,
    /// The types the index knows in it — 0 for a folder still empty.
    pub classes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectPackages {
    /// Main roots first, then test roots; each group by module.
    pub roots: Vec<SourceRootView>,
    /// By root, then by name.
    pub packages: Vec<PackageView>,
}

/// The project's source roots and the packages under each — empty ones too.
#[arbor_rpc::handler(mcp(title = "List the project's Java packages", safety = read))]
fn bennu_project_packages(_ctx: &BennuState, args: PackagesArgs) -> Result<ProjectPackages, String> {
    let root = slashes(&args.root).trim_end_matches('/').to_string();
    let entries = IndexService::global().class_index(&args.root).unwrap_or_default();

    // Types per (source root, package), and the roots they reveal.
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for e in &entries {
        let package = e.fqcn.rsplit_once('.').map(|(p, _)| p).unwrap_or("");
        let Some(source_root) = source_root_of(&e.file, package) else { continue };
        *counts.entry((source_root, package.to_string())).or_default() += 1;
    }
    let mut roots: Vec<String> = counts.keys().map(|(r, _)| r.clone()).collect();
    for standard in ["src/main/java", "src/test/java"] {
        let p = format!("{root}/{standard}");
        if Path::new(&p).is_dir() {
            roots.push(p);
        }
    }
    roots.sort();
    roots.dedup();

    let mut packages = Vec::new();
    for source_root in &roots {
        let mut names = Vec::new();
        folders_under(Path::new(source_root), "", &mut names);
        // A package the index knows but whose folder could not be read still counts.
        for (r, p) in counts.keys() {
            if r == source_root && !p.is_empty() && !names.contains(p) {
                names.push(p.clone());
            }
        }
        names.sort();
        for name in names {
            let classes = counts.get(&(source_root.clone(), name.clone())).copied().unwrap_or(0);
            packages.push(PackageView { name, root: source_root.clone(), classes });
        }
    }

    let mut views: Vec<SourceRootView> = roots.iter().map(|p| root_view(&root, p)).collect();
    views.sort_by(|a, b| (a.test, &a.module, &a.path).cmp(&(b.test, &b.module, &b.path)));
    Ok(ProjectPackages { roots: views, packages })
}

fn slashes(path: &str) -> String {
    path.replace('\\', "/")
}

/// The folder `file` sits in, minus the folders `package` names: the source root. `None` when the
/// folder does not end in the package path — a file whose declaration does not match where it is.
pub(crate) fn source_root_of(file: &str, package: &str) -> Option<String> {
    let file = slashes(file);
    let dir = file.rsplit_once('/').map(|(d, _)| d)?;
    if package.is_empty() {
        return Some(dir.to_string());
    }
    let tail = format!("/{}", package.replace('.', "/"));
    dir.strip_suffix(&tail).map(str::to_string)
}

/// What the dialog says about a root: its module, and whether it holds tests.
fn root_view(project_root: &str, path: &str) -> SourceRootView {
    let test = path.contains("/src/test/");
    let module_path = ["/src/main/java", "/src/test/java"]
        .iter()
        .find_map(|marker| path.strip_suffix(marker))
        .unwrap_or(path);
    let module = module_path
        .strip_prefix(project_root)
        .map(|m| m.trim_start_matches('/').to_string())
        .unwrap_or_else(|| module_path.rsplit('/').next().unwrap_or_default().to_string());
    SourceRootView { path: path.to_string(), module, test }
}

/// Every folder below `dir` as a dotted package, skipping hidden folders and ones no Java
/// identifier could name (`META-INF`).
fn folders_under(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if !is_package_segment(name) {
            continue;
        }
        let package = if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") };
        out.push(package.clone());
        folders_under(&path, &package, out);
    }
}

/// Whether a folder name can be a segment of a package: a Java identifier.
fn is_package_segment(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_root_is_the_folder_without_the_package() {
        assert_eq!(source_root_of("C:\\p\\api\\src\\main\\java\\a\\b\\X.java", "a.b").as_deref(), Some("C:/p/api/src/main/java"));
        assert_eq!(source_root_of("/p/src/X.java", "").as_deref(), Some("/p/src"));
        assert_eq!(source_root_of("/p/other/X.java", "a.b"), None);
    }

    #[test]
    fn a_root_names_its_module_and_whether_it_holds_tests() {
        assert_eq!(
            root_view("/p", "/p/geneweb-repo/src/main/java"),
            SourceRootView { path: "/p/geneweb-repo/src/main/java".into(), module: "geneweb-repo".into(), test: false }
        );
        let root = root_view("/p", "/p/src/test/java");
        assert_eq!((root.module.as_str(), root.test), ("", true));
    }

    #[test]
    fn only_identifiers_are_package_segments() {
        assert!(is_package_segment("imprese"));
        assert!(is_package_segment("v2_api"));
        assert!(!is_package_segment("META-INF"));
        assert!(!is_package_segment(".git"));
        assert!(!is_package_segment("2fa"));
    }
}
