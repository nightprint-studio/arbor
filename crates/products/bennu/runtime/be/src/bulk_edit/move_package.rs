//! A class to another package: `sposta OrderMapper nel package mapper`.
//!
//! The class's `package` line changes and its file moves to the package's folder under the same source root; every
//! other file that names it by its whole name (an import, a qualified use) names the new one. Where the class was used
//! without an import — from its old package — an import comes in, and the class itself imports what it used from there.
//! Those two are read from the code (a name written in it), so they are marked for review.
//!
//! A package said by its last part (`mapper`) is the project's package that ends so, the one beside the class's own
//! first; a new one is made beside it.

use std::collections::BTreeSet;
use std::sync::Arc;

use bennu_proto::prelude::RenameFileMove;

use super::{find_word, import_insertion, import_insertion_into, Plan};
use crate::code_lookup::model::JavaFile;

pub(super) fn plan(files: &[Arc<JavaFile>], here: &str, class: Option<&str>, package: &str) -> Result<Plan, String> {
    let moved = match class {
        Some(name) => files.iter().find(|f| f.symbols.types.first().is_some_and(|t| t.name == name)).ok_or_else(|| format!("nessuna classe {name} nel progetto"))?,
        None => files.iter().find(|f| f.path == here).ok_or("apri la classe da spostare")?,
    };
    let ty = moved.symbols.types.first().ok_or("il file non dichiara una classe")?;
    let old_package = moved.symbols.package.clone().unwrap_or_default();
    let packages: BTreeSet<String> = files.iter().filter_map(|f| f.symbols.package.clone()).collect();
    let new_package = resolve(&packages, &old_package, package.trim_matches('.'));
    if new_package == old_package {
        return Err(format!("{} è già nel package {new_package}", ty.name));
    }
    let old_fqn = qualified(&old_package, &ty.name);
    let new_fqn = qualified(&new_package, &ty.name);
    let mut plan = Plan::default();

    // the class itself: its package line, and an import for what it used from the package it leaves
    match moved.symbols.package_span {
        Some(span) => plan.edit(&moved.path, &moved.source, span.start, span.end, format!("package {new_package};"), "declaration", false),
        None => plan.edit(&moved.path, &moved.source, 0, 0, format!("package {new_package};\n\n"), "declaration", false),
    }
    let body_from = moved.symbols.imports.iter().filter_map(|i| i.span).map(|s| s.end).max().or(moved.symbols.package_span.map(|s| s.end)).unwrap_or(0);
    for neighbour in files.iter().filter(|f| f.path != moved.path && f.symbols.package.as_deref() == Some(old_package.as_str())) {
        for t in neighbour.symbols.types.iter().take(1) {
            if find_word(&moved.source, &t.name, body_from).is_some() {
                if let Some((at, text)) = import_insertion_into(moved, &qualified(&old_package, &t.name), Some(&new_package)) {
                    plan.edit(&moved.path, &moved.source, at, at, text, "import", true);
                }
            }
        }
    }

    // everyone else: its whole name, and an import where the old package used it bare
    let mut users = 0usize;
    for file in files.iter().filter(|f| f.path != moved.path) {
        let mut touched = false;
        let mut at = 0;
        while let Some(i) = find_word(&file.source, &old_fqn, at) {
            plan.edit(&file.path, &file.source, i, i + old_fqn.len(), new_fqn.clone(), "reference", false);
            touched = true;
            at = i + old_fqn.len();
        }
        let bare_user = file.symbols.package.as_deref() == Some(old_package.as_str()) || file.symbols.imports.iter().any(|i| i.star && i.path == old_package);
        let from = file.symbols.imports.iter().filter_map(|i| i.span).map(|s| s.end).max().unwrap_or(0);
        if bare_user && !touched && find_word(&file.source, &ty.name, from).is_some() {
            if let Some((at, text)) = import_insertion(file, &new_fqn) {
                plan.edit(&file.path, &file.source, at, at, text, "import", true);
                touched = true;
            }
        }
        users += usize::from(touched);
    }

    let to = destination(&moved.path, &old_package, &new_package).ok_or("non trovo la cartella sorgente della classe")?;
    if files.iter().any(|f| f.path == to) || std::path::Path::new(&to).exists() {
        plan.blocked = Some(format!("esiste già {to}"));
    }
    plan.file_rename = Some(RenameFileMove { from: moved.path.clone(), to });
    plan.label = format!("{old_fqn} → {new_fqn}, {users} file che la usano");
    Ok(plan)
}

fn qualified(package: &str, name: &str) -> String {
    if package.is_empty() { name.to_string() } else { format!("{package}.{name}") }
}

/// The package said, among the project's: whole when it has dots; else the one beside the class's that ends so, else any
/// that ends so, else a new one beside it.
fn resolve(packages: &BTreeSet<String>, from: &str, said: &str) -> String {
    if said.contains('.') {
        return said.to_string();
    }
    let parent = from.rsplit_once('.').map_or("", |(p, _)| p);
    let sibling = qualified(parent, said);
    if packages.contains(&sibling) {
        return sibling;
    }
    let child = qualified(from, said);
    if packages.contains(&child) {
        return child;
    }
    packages.iter().find(|p| p.rsplit('.').next() == Some(said)).cloned().unwrap_or(sibling)
}

/// The file's path in the new package, under the same source root.
fn destination(path: &str, from: &str, to: &str) -> Option<String> {
    let (dir, name) = path.rsplit_once('/')?;
    let old_dir = from.replace('.', "/");
    let root = if old_dir.is_empty() { dir } else { dir.strip_suffix(&old_dir)?.trim_end_matches('/') };
    let new_dir = to.replace('.', "/");
    Some(if new_dir.is_empty() { format!("{root}/{name}") } else { format!("{root}/{new_dir}/{name}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bulk_edit::{applied, parsed};

    const MAPPER: &str = "package it.app.service;\n\npublic class OrderMapper {\n    Order map(OrderDto d) { return null; }\n}\n";
    const DTO: &str = "package it.app.service;\n\npublic class OrderDto {}\n";
    const SERVICE: &str = "package it.app.service;\n\nimport java.util.List;\n\npublic class OrderService {\n    private OrderMapper mapper;\n}\n";
    const WEB: &str = "package it.app.web;\n\nimport it.app.service.OrderMapper;\n\npublic class OrderController {\n    OrderMapper m;\n}\n";
    const OTHER: &str = "package it.app.mapper;\n\npublic class CustomerMapper {}\n";
    const R: &str = "C:/p/src/main/java/it/app/";

    fn files() -> Vec<Arc<JavaFile>> {
        parsed(&[
            (&format!("{R}service/OrderMapper.java"), MAPPER),
            (&format!("{R}service/OrderDto.java"), DTO),
            (&format!("{R}service/OrderService.java"), SERVICE),
            (&format!("{R}web/OrderController.java"), WEB),
            (&format!("{R}mapper/CustomerMapper.java"), OTHER),
        ])
    }

    #[test]
    fn the_class_its_users_and_its_file_move() {
        let files = files();
        let p = plan(&files, "", Some("OrderMapper"), "mapper").unwrap();
        let moved = applied(&p, &format!("{R}service/OrderMapper.java"), MAPPER);
        assert!(moved.starts_with("package it.app.mapper;"), "{moved}");
        assert!(moved.contains("import it.app.service.OrderDto;"), "what it used from its old package: {moved}");
        assert!(applied(&p, &format!("{R}web/OrderController.java"), WEB).contains("import it.app.mapper.OrderMapper;"));
        assert!(applied(&p, &format!("{R}service/OrderService.java"), SERVICE).contains("import java.util.List;\nimport it.app.mapper.OrderMapper;"));
        assert_eq!(p.file_rename.as_ref().map(|m| m.to.as_str()), Some("C:/p/src/main/java/it/app/mapper/OrderMapper.java"));
        assert!(p.blocked.is_none());
    }

    #[test]
    fn a_package_by_its_last_part() {
        let set: BTreeSet<String> = ["it.app.service", "it.app.mapper", "it.other.mapper"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve(&set, "it.app.service", "mapper"), "it.app.mapper");
        assert_eq!(resolve(&set, "it.app.service", "dto"), "it.app.dto", "a new one beside it");
        assert_eq!(resolve(&set, "it.app.service", "x.y"), "x.y");
        assert_eq!(destination("C:/p/src/main/java/a/b/C.java", "a.b", "a.c").as_deref(), Some("C:/p/src/main/java/a/c/C.java"));
    }
}
