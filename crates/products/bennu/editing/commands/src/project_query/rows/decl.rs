//! A Java declaration's pieces as a row says them: its kind, its modifiers, its annotations, whether it is a constant.

use bennu_java::prelude::{MethodDecl, TypeDecl, TypeKind, Visibility};

use super::simple;
use crate::project_query::model::{Kind, Modifier};

pub(super) fn kind_of(k: TypeKind) -> Kind {
    match k {
        TypeKind::Class => Kind::Class,
        TypeKind::Interface => Kind::Interface,
        TypeKind::Enum => Kind::Enum,
        TypeKind::Record => Kind::Record,
        TypeKind::Annotation => Kind::Annotation,
    }
}

pub(super) fn visibility(v: Visibility) -> Modifier {
    match v {
        Visibility::Public => Modifier::Public,
        Visibility::Protected => Modifier::Protected,
        Visibility::Private => Modifier::Private,
        Visibility::Package => Modifier::Package,
    }
}

pub(super) fn method_modifiers(m: &MethodDecl) -> Vec<Modifier> {
    let mut out = vec![visibility(m.visibility)];
    if m.is_static {
        out.push(Modifier::Static);
    }
    if m.is_abstract {
        out.push(Modifier::Abstract);
    }
    if m.is_final {
        out.push(Modifier::Final);
    }
    if m.is_default {
        out.push(Modifier::Default);
    }
    out
}

pub(super) fn names(annotations: &[bennu_java::prelude::Annotation]) -> Vec<String> {
    annotations.iter().map(|a| a.name.clone()).collect()
}

pub(super) fn with_annotations(detail: String, annotations: &[String]) -> String {
    if annotations.is_empty() { detail } else { format!("{detail} · {}", annotations.iter().map(|a| format!("@{a}")).collect::<Vec<_>>().join(" ")) }
}

pub(super) fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Class => "classe",
        Kind::Interface => "interfaccia",
        Kind::Enum => "enum",
        Kind::Record => "record",
        Kind::Annotation => "annotazione",
    }
}

pub(super) fn modifier_word(m: Modifier) -> &'static str {
    match m {
        Modifier::Public => "public",
        Modifier::Protected => "protected",
        Modifier::Private => "private",
        Modifier::Package => "package",
        Modifier::Static => "static",
        Modifier::Abstract => "abstract",
        Modifier::Final => "final",
        Modifier::Default => "default",
    }
}

/// An enum's constant (the symbols keep it as a static field of the enum's own type): declared before the `;` that ends
/// the constants.
pub(super) fn is_enum_constant(t: &TypeDecl, f: &bennu_java::prelude::FieldDecl, constants_end: usize) -> bool {
    t.kind == TypeKind::Enum && f.is_static && simple(&f.type_text) == t.name && f.span.is_some_and(|s| s.start < constants_end)
}

/// A `static final` field named as a constant (`MAX_SIZE`).
pub(super) fn is_named_constant(f: &bennu_java::prelude::FieldDecl) -> bool {
    f.is_static && f.is_final && f.name.chars().any(|c| c.is_ascii_uppercase()) && f.name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}
