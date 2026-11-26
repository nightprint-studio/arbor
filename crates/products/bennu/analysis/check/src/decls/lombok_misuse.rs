//! Lombok annotations used where Lombok itself refuses them.
//!
//! Lombok reports these as compile errors from inside javac, so the editor — which knows what the
//! annotation generates but not that it was refused — stays silent while the build fails:
//!
//! - a class-level annotation (`@Data`, `@Getter`, `@Builder`, `@Slf4j`, …) on an **interface** or an
//!   `@interface`: Lombok generates members into classes and enums only;
//! - `@Getter(lazy = true)` on a field that is not `private final`, or has no initialiser: the lazy
//!   getter is built around computing the initialiser once.
//!
//! Only the shapes Lombok rejects without exception are reported, and only when the annotation
//! resolves to Lombok (the file imports it or it is written fully-qualified).

use bennu_lombok::prelude::flag_is_true;
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::support::lombok::{annotations_of, file_uses_lombok, imports_from_nodes};
use crate::support::nodes::has_keyword;

/// Annotations that write members into a type, which an interface cannot receive.
const CLASS_ONLY: &[&str] = &[
    "Data", "Value", "Getter", "Setter", "ToString", "EqualsAndHashCode", "With", "Builder", "SuperBuilder",
    "AllArgsConstructor", "NoArgsConstructor", "RequiredArgsConstructor",
    "Slf4j", "Log", "Log4j", "Log4j2", "CommonsLog", "XSlf4j", "JBossLog", "Flogger", "CustomLog",
];

pub fn lombok_misuse_nodes(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let imports = imports_from_nodes(nodes, bytes);
    let lombok = file_uses_lombok(&imports);
    let mut out = Vec::new();
    for &n in nodes {
        match n.kind() {
            "interface_declaration" | "annotation_type_declaration" => {
                let Some(name) = n.child_by_field_name("name") else { continue };
                for a in annotations_of(n, bytes) {
                    if (lombok || a.written.starts_with("lombok.")) && CLASS_ONLY.contains(&a.simple) {
                        out.push(CheckId::AnnotationNotApplicable.at(
                            name,
                            format!("`@{}` can only be used on a class or enum, not on an interface", a.simple),
                        ));
                    }
                }
            }
            "field_declaration" => out.extend(lazy_getter(n, bytes, lombok)),
            "class_declaration" => out.extend(no_args_over_finals(n, bytes, lombok)),
            _ => {}
        }
    }
    out.sort_by_key(|d| d.start);
    out
}

/// `@Getter(lazy = true)` needs `private final` and an initialiser.
fn lazy_getter(field: Node, bytes: &[u8], lombok: bool) -> Vec<Diagnostic> {
    let lazy = annotations_of(field, bytes).into_iter().any(|a| {
        a.simple == "Getter"
            && (lombok || a.written.starts_with("lombok."))
            && a.args.is_some_and(|args| flag_is_true(args, "lazy"))
    });
    if !lazy {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut c = field.walk();
    for d in field.named_children(&mut c).filter(|d| d.kind() == "variable_declarator") {
        let Some(name) = d.child_by_field_name("name") else { continue };
        if !(has_keyword(field, bytes, "private") && has_keyword(field, bytes, "final")) {
            out.push(CheckId::IllegalDeclaration.at(name, "`@Getter(lazy = true)` requires the field to be `private final`"));
        } else if d.child_by_field_name("value").is_none() {
            out.push(CheckId::IllegalDeclaration.at(name, "`@Getter(lazy = true)` requires the field to have an initialiser"));
        }
    }
    out
}

/// `@NoArgsConstructor` over a `final` field that has no value.
///
/// The constructor Lombok writes assigns nothing, so a `final` field that is not initialised where it is
/// declared is left unset and javac refuses the class: `variable x not initialized in the default
/// constructor`. The two ways out are to give the field a value, or to ask Lombok to fill it with its
/// default (`null`, `0`, `false`): `@NoArgsConstructor(force = true)`. `@Value` makes every field
/// `final`, so it brings the same error unless a field is `@NonFinal`.
///
/// Not reported with `force = true`, and not with `access = AccessLevel.NONE` (nothing is generated).
fn no_args_over_finals(class: Node, bytes: &[u8], lombok: bool) -> Vec<Diagnostic> {
    let annotations = annotations_of(class, bytes);
    let lombok_here = |a: &&crate::support::lombok::AnnotationRef| lombok || a.written.starts_with("lombok.");
    let Some(no_args) = annotations.iter().filter(lombok_here).find(|a| a.simple == "NoArgsConstructor") else {
        return Vec::new();
    };
    if no_args.args.is_some_and(|args| flag_is_true(args, "force") || args.contains("NONE")) {
        return Vec::new();
    }
    let value = annotations.iter().filter(lombok_here).any(|a| a.simple == "Value");
    let Some(body) = class.child_by_field_name("body") else { return Vec::new() };
    let mut out = Vec::new();
    let mut c = body.walk();
    for field in body.named_children(&mut c).filter(|m| m.kind() == "field_declaration") {
        if has_keyword(field, bytes, "static") {
            continue;
        }
        let non_final_marker = annotations_of(field, bytes).iter().any(|a| a.simple == "NonFinal");
        if !(has_keyword(field, bytes, "final") || (value && !non_final_marker)) {
            continue;
        }
        let mut dc = field.walk();
        for d in field.named_children(&mut dc).filter(|d| d.kind() == "variable_declarator" && d.child_by_field_name("value").is_none()) {
            let Some(name) = d.child_by_field_name("name") else { continue };
            let text = name.utf8_text(bytes).unwrap_or("");
            out.push(CheckId::IllegalDeclaration.at(
                name,
                format!(
                    "`@NoArgsConstructor` leaves the final field `{text}` unset (variable {text} not initialized in the default constructor) — give it a value, or use `@NoArgsConstructor(force = true)`"
                ),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(src: &str) -> Vec<String> {
        let tree = bennu_java::prelude::parse_java(src).unwrap();
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        lombok_misuse_nodes(&nodes, src).into_iter().map(|d| d.message).collect()
    }

    const HEAD: &str = "import lombok.*;\nimport lombok.extern.slf4j.Slf4j;\n";

    #[test]
    fn a_class_level_annotation_on_an_interface_is_refused() {
        let f = found(&format!("{HEAD}@Data\n@Slf4j\ninterface I {{ }}"));
        assert_eq!(f.len(), 2, "{f:?}");
        assert!(f.iter().any(|m| m.contains("@Slf4j")), "{f:?}");
    }

    #[test]
    fn the_same_annotations_on_a_class_are_fine() {
        assert!(found(&format!("{HEAD}@Data @Slf4j\nclass C {{ }}")).is_empty());
    }

    #[test]
    fn an_annotation_that_is_not_lombok_is_left_alone() {
        assert!(found("@Data\ninterface I { }").is_empty());
        assert!(found(&format!("{HEAD}@SuppressWarnings(\"x\")\ninterface I {{ }}")).is_empty());
    }

    #[test]
    fn a_lazy_getter_needs_private_final_and_an_initialiser() {
        let ok = format!("{HEAD}class C {{\n  @Getter(lazy = true) private final String s = compute();\n}}");
        assert!(found(&ok).is_empty());
        let not_final = format!("{HEAD}class C {{\n  @Getter(lazy = true) private String s = compute();\n}}");
        assert_eq!(found(&not_final).len(), 1);
        let not_private = format!("{HEAD}class C {{\n  @Getter(lazy = true) final String s = compute();\n}}");
        assert_eq!(found(&not_private).len(), 1);
        let no_init = format!("{HEAD}class C {{\n  @Getter(lazy = true) private final String s;\n}}");
        let f = found(&no_init);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("initialiser"), "{f:?}");
    }

    #[test]
    fn a_no_args_constructor_over_a_final_field_with_no_value_is_refused() {
        let src = format!("{HEAD}@NoArgsConstructor\nclass C {{\n  private final String name;\n  private final int n = 3;\n  private String free;\n  private static final String K;\n}}");
        let f = found(&src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("`name`") && f[0].contains("force = true"), "{f:?}");
        // Several fields in one declaration are each judged.
        assert_eq!(found(&format!("{HEAD}@NoArgsConstructor\nclass C {{\n  final int a, b = 1, c;\n}}")).len(), 2);
    }

    #[test]
    fn force_a_value_or_no_access_makes_it_legal() {
        assert!(found(&format!("{HEAD}@NoArgsConstructor(force = true)\nclass C {{\n  private final String name;\n}}")).is_empty());
        assert!(found(&format!("{HEAD}@NoArgsConstructor(access = AccessLevel.NONE)\nclass C {{\n  private final String name;\n}}")).is_empty());
        assert!(found(&format!("{HEAD}@NoArgsConstructor\nclass C {{\n  private final String name = \"x\";\n}}")).is_empty());
        // Not Lombok's annotation without the import.
        assert!(found("@NoArgsConstructor\nclass C {\n  private final String name;\n}").is_empty());
    }

    #[test]
    fn value_makes_every_field_final_unless_it_says_otherwise() {
        let src = format!("{HEAD}@Value @NoArgsConstructor\nclass C {{\n  String a;\n  @NonFinal String b;\n}}");
        let f = found(&src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("`a`"), "{f:?}");
        assert!(found(&format!("{HEAD}@Value @NoArgsConstructor(force = true)\nclass C {{\n  String a;\n}}")).is_empty());
    }

    #[test]
    fn a_plain_getter_has_no_such_requirement() {
        assert!(found(&format!("{HEAD}class C {{\n  @Getter String s;\n  @Getter(lazy = false) String t;\n}}")).is_empty());
    }
}
