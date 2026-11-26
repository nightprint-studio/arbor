//! `extract_interface` domain — the two calls behind the *Extract interface* dialog.
//!
//! The transform is the pure `bennu-refactor` crate (`extract_interface`); what it cannot do on its
//! own is here: know **where the project's source root is** (a package is a directory under it),
//! which packages exist, and which names the class reaches through its own package — the part of a
//! signature's imports a parse of one file cannot answer.
//!
//! Nothing is written here. The plan comes back in the shape every refactoring uses
//! (`RefactorPlanDto`: the edits for the buffer, and the new file), so the editor applies it through
//! the one path a *move class* already goes through.

use bennu_core::prelude::BennuState;
use bennu_refactor::prelude::{
    extract_interface, interface_model, InterfaceModel, InterfaceSpec, RefactorEdit,
};
use serde::{Deserialize, Serialize};

use crate::index_service::IndexService;
use crate::refactor::{NewFileDto, RefactorEditDto, RefactorPlanDto};

/// Args for [`bennu_extract_interface_model`].
#[derive(Deserialize)]
pub struct ModelArgs {
    /// Absolute path of the file the caret is in.
    pub file: String,
    /// The current buffer, unsaved changes included.
    pub source: String,
    /// Caret, as a UTF-8 byte offset.
    pub offset: usize,
}

/// What the dialog opens on: the pure model, plus the two things only the project knows.
#[derive(Serialize)]
pub struct ModelView {
    #[serde(flatten)]
    pub model: InterfaceModel,
    /// The folder a package is relative to — what a picked folder is checked against. Empty when the
    /// file's folder does not end in its package path, in which case the dialog cannot place a new
    /// package and says so.
    pub source_root: String,
    /// The packages the project declares, the type's own first.
    pub packages: Vec<String>,
}

/// The methods the type under the caret can give to an interface, or `None` when the caret is not in
/// a class or a record.
#[arbor_rpc::handler]
pub(crate) fn bennu_extract_interface_model(
    _ctx: &BennuState,
    args: ModelArgs,
) -> Result<Option<ModelView>, String> {
    let tree = bennu_java::prelude::parse_java(&args.source).ok_or("this file does not parse")?;
    let Some(model) = interface_model(tree.root_node(), &args.source, args.offset) else {
        return Ok(None);
    };
    let source_root = source_root_of(&args.file, &model.package).unwrap_or_default();
    let packages = packages_of(&args.file, &model.package);
    Ok(Some(ModelView { model, source_root, packages }))
}

/// Args for [`bennu_extract_interface_plan`].
#[derive(Deserialize)]
pub struct PlanArgs {
    pub file: String,
    pub source: String,
    pub offset: usize,
    /// The interface's simple name.
    pub name: String,
    /// The package it goes in, empty for the default package.
    pub package: String,
    /// The folder `package` is relative to, as the model reported it.
    pub source_root: String,
    /// The ids of the methods to extract.
    pub methods: Vec<String>,
}

/// The edits and the new file for the choices made — nothing is written.
#[arbor_rpc::handler]
pub(crate) fn bennu_extract_interface_plan(
    _ctx: &BennuState,
    args: PlanArgs,
) -> Result<RefactorPlanDto, String> {
    let tree = bennu_java::prelude::parse_java(&args.source).ok_or("this file does not parse")?;
    if args.source_root.is_empty() {
        return Err("the source folder of this file could not be worked out from its package".to_string());
    }
    let folder = package_folder(&args.source_root, &args.package);
    let target = std::path::Path::new(&folder).join(format!("{}.java", args.name));
    if target.exists() {
        return Err(format!("{}.java already exists in {}", args.name, display_package(&args.package)));
    }

    let own_package = package_in(&args.source);
    let siblings = types_in_package(&args.file, &own_package);
    let done = extract_interface(
        tree.root_node(),
        &args.source,
        args.offset,
        InterfaceSpec { name: &args.name, package: &args.package, methods: &args.methods },
        &|name| siblings.iter().any(|s| s == name),
    )?;

    let mut plan = done.plan;
    // The class names the interface by its simple name, which resolves only in its own package:
    // from any other it needs the import, and it goes in as one more edit so the whole thing is
    // one undo.
    if done.needs_import {
        let fqn = if args.package.is_empty() { args.name.clone() } else { format!("{}.{}", args.package, args.name) };
        if let Some(edit) = bennu_intentions::prelude::insert_import_edit(&args.source, &fqn) {
            plan.edits.push(RefactorEdit::new(edit.start, edit.end, edit.replacement, "import"));
        }
    }
    plan.reorder();

    let text = plan.new_source.as_ref().map(|n| n.text.clone()).unwrap_or_default();
    Ok(RefactorPlanDto {
        id: plan.id,
        label: plan.label,
        name: args.name,
        caret: None,
        unresolved_type: false,
        new_file: Some(NewFileDto { path: target.display().to_string(), text }),
        other_files: Vec::new(),
        edits: plan
            .edits
            .into_iter()
            .map(|e| RefactorEditDto { start: e.start, end: e.end, text: e.text, reason: e.reason, file: e.file })
            .collect(),
    })
}

/// Whether Alt+Enter should offer *Extract interface* at `offset`: the caret is among a class's or a
/// record's members — in its body or on its header, **not** inside a method, a constructor, an
/// initializer or a lambda — and the type has at least one method that could be extracted. An item
/// that opens a dialog saying "nothing here" teaches the user to stop reading the menu.
pub(crate) fn offered_at(source: &str, offset: usize) -> bool {
    let Some(tree) = bennu_java::prelude::parse_java(source) else { return false };
    let at = offset.min(source.len());
    let mut cur = tree.root_node().named_descendant_for_byte_range(at, (at + 1).min(source.len()));
    while let Some(node) = cur {
        match node.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration"
            | "static_initializer"
            | "block"
            | "lambda_expression"
            | "object_creation_expression"
            | "interface_declaration"
            | "annotation_type_declaration"
            | "enum_declaration" => return false,
            "class_declaration" | "record_declaration" => {
                return interface_model(tree.root_node(), source, node.start_byte())
                    .is_some_and(|m| m.methods.iter().any(|x| x.blocked.is_empty()));
            }
            _ => cur = node.parent(),
        }
    }
    false
}

// ── where things are ────────────────────────────────────────────────────────────────────

fn norm(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_string()
}

fn display_package(package: &str) -> String {
    if package.is_empty() { "the default package".to_string() } else { format!("`{package}`") }
}

/// The package a source declares, empty for the default package.
pub(crate) fn package_in(source: &str) -> String {
    source
        .lines()
        .find_map(|line| line.trim().strip_prefix("package ").map(|rest| rest.trim_end_matches(';').trim().to_string()))
        .unwrap_or_default()
}

/// The source root a file sits under: its folder minus its package path. Read from where the type
/// actually is rather than assumed to be `src/main/java`, which a multi-module tree does not use.
fn source_root_of(file: &str, package: &str) -> Option<String> {
    let file = norm(file);
    let dir = file.rsplit_once('/')?.0;
    let path = package.replace('.', "/");
    if path.is_empty() {
        return Some(dir.to_string());
    }
    let root = dir.strip_suffix(path.as_str())?.trim_end_matches('/');
    (!root.is_empty()).then(|| root.to_string())
}

/// `<root>/<package as a path>`.
fn package_folder(root: &str, package: &str) -> String {
    let root = norm(root);
    if package.is_empty() { root } else { format!("{root}/{}", package.replace('.', "/")) }
}

/// Every class of the project's index whose package is `package` — as simple names.
fn types_in_package(file: &str, package: &str) -> Vec<String> {
    let service = IndexService::global();
    let Some(entries) = service.root_for_file(file).and_then(|root| service.class_index(&root)) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter(|e| e.fqcn.rsplit_once('.').map(|(p, _)| p).unwrap_or("") == package)
        .map(|e| e.simple)
        .collect()
}

/// The packages the project declares, the type's own first, sorted after it.
fn packages_of(file: &str, own: &str) -> Vec<String> {
    let service = IndexService::global();
    let mut found: Vec<String> = service
        .root_for_file(file)
        .and_then(|root| service.class_index(&root))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| e.fqcn.rsplit_once('.').map(|(p, _)| p.to_string()))
        .collect();
    found.sort();
    found.dedup();
    found.retain(|p| p != own);
    if !own.is_empty() {
        found.insert(0, own.to_string());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_root_is_the_folder_minus_the_package() {
        assert_eq!(
            source_root_of("C:\\p\\src\\main\\java\\com\\acme\\Order.java", "com.acme").as_deref(),
            Some("C:/p/src/main/java")
        );
        assert_eq!(source_root_of("/p/src/Order.java", "").as_deref(), Some("/p/src"));
        // A folder that does not end in the package path has no root to speak of.
        assert_eq!(source_root_of("/p/other/Order.java", "com.acme"), None);
    }

    #[test]
    fn a_package_is_a_folder_under_the_root() {
        assert_eq!(package_folder("/p/src/", "a.b"), "/p/src/a/b");
        assert_eq!(package_folder("/p/src", ""), "/p/src");
    }

    #[test]
    fn the_declared_package_is_read_off_the_source() {
        assert_eq!(package_in("package a.b;\n\nclass X {}"), "a.b");
        assert_eq!(package_in("class X {}"), "");
    }
}
