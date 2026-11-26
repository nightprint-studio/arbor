//! `@With` and `@Builder` on a class that has no all-args constructor.
//!
//! Lombok writes `withX(v)` as `new Foo(this.a, v, this.c)` and `build()` as `new Foo(a, b, c)` — a
//! call to the constructor taking every instance field (an already-initialised `final` excepted).
//! Neither annotation generates that constructor *when the class says anything about its constructors*:
//!
//! - `@With` never generates it. A class with `@With` and only `@NoArgsConstructor`, `@Getter` and
//!   `@Setter` compiles in the editor and fails in javac: `constructor Foo in class Foo cannot be
//!   applied to given types`.
//! - `@Builder` generates a package-private one only when the class has no constructor annotation and
//!   no hand-written constructor. Add `@NoArgsConstructor` — the usual way to make a builder class
//!   deserialisable — and the generated one is gone, with the same javac error in `build()`.
//!
//! Reported only when the absence is certain: no hand-written constructor, none of the annotations that
//! may supply one (`@AllArgsConstructor`, `@Value`, `@Data`, `@SuperBuilder`), and no
//! `@RequiredArgsConstructor` that takes every field (all of them `final`). A class with no field to
//! copy is left alone: `new Foo()` is then the all-args constructor.

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::decls::lombok_ctor::{all_args_types, instance_fields, required_args_types};
use crate::engine::check_id::CheckId;
use crate::support::lombok::{annotations_of, file_uses_lombok, imports_from_nodes, AnnotationRef};
use crate::support::nodes::has_keyword;

/// Lombok annotations that may give the class the constructor on their own.
const MAY_SUPPLY_ALL_ARGS: &[&str] = &["AllArgsConstructor", "Value", "Data", "SuperBuilder"];

pub fn lombok_all_args_constructor_nodes(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let imports = imports_from_nodes(nodes, bytes);
    let lombok = file_uses_lombok(&imports);
    let mut out = Vec::new();
    for &n in nodes.iter().filter(|n| n.kind() == "class_declaration") {
        let resolves = |a: &AnnotationRef| lombok || a.written.starts_with("lombok.");
        let class_anns: Vec<AnnotationRef> = annotations_of(n, bytes).into_iter().filter(|a| resolves(a)).collect();
        let has = |name: &str| class_anns.iter().any(|a| a.simple == name);
        if MAY_SUPPLY_ALL_ARGS.iter().any(|name| has(name)) {
            continue;
        }
        let Some(body) = n.child_by_field_name("body") else { continue };
        let mut c = body.walk();
        let members: Vec<Node> = body.named_children(&mut c).collect();
        if members.iter().any(|m| m.kind() == "constructor_declaration") {
            continue;
        }
        let fields = instance_fields(body, bytes);
        let all = all_args_types(&fields);
        if all.is_empty() {
            continue;
        }
        // The constructor annotations that actually generate something — `access = NONE` does not.
        let ctor_anns: Vec<&str> = class_anns
            .iter()
            .filter(|a| !a.args.is_some_and(|args| args.contains("NONE")))
            .map(|a| a.simple)
            .filter(|s| matches!(*s, "NoArgsConstructor" | "RequiredArgsConstructor"))
            .collect();
        // A builder with no constructor to go by writes its own; the class then has what `@With` needs.
        if has("Builder") && ctor_anns.is_empty() {
            continue;
        }
        if ctor_anns.contains(&"RequiredArgsConstructor") && required_args_types(&fields) == all {
            continue;
        }
        let field_with: Vec<Node> = members
            .iter()
            .copied()
            .filter(|m| m.kind() == "field_declaration" && !has_keyword(*m, bytes, "static"))
            .filter(|m| annotations_of(*m, bytes).iter().any(|a| a.simple == "With" && resolves(a)))
            .collect();
        let mut users = Vec::new();
        if has("With") || !field_with.is_empty() {
            users.push("@With");
        }
        if has("Builder") {
            users.push("@Builder");
        }
        if users.is_empty() {
            continue;
        }
        let class_name = n.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()).unwrap_or("this");
        let message = format!(
            "`{}` calls a constructor taking every field — `{class_name}({})` — but this class declares none: add `@AllArgsConstructor`",
            users.join("` and `"),
            all.join(", "),
        );
        let at = if has("With") || has("Builder") { vec![n.child_by_field_name("name").unwrap_or(n)] } else { field_with };
        for node in at {
            out.push(CheckId::WrongArgumentCount.at(node, message.clone()));
        }
    }
    out.sort_by_key(|d| d.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(src: &str) -> Vec<String> {
        let tree = bennu_java::prelude::parse_java(src).unwrap();
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        lombok_all_args_constructor_nodes(&nodes, src).into_iter().map(|d| d.message).collect()
    }

    const HEAD: &str = "import lombok.*;\n";

    #[test]
    fn with_beside_only_a_no_args_constructor_is_flagged_with_the_missing_signature() {
        let src = format!("{HEAD}@With @Getter @Setter @NoArgsConstructor\nclass P {{\n  private String name;\n  private int age;\n}}");
        let f = found(&src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("P(String, int)") && f[0].contains("@With"), "{f:?}");
    }

    #[test]
    fn a_builder_beside_a_no_args_constructor_loses_its_generated_one() {
        let src = format!("{HEAD}@Builder @NoArgsConstructor\nclass P {{\n  private String name;\n}}");
        let f = found(&src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("@Builder"), "{f:?}");
    }

    #[test]
    fn a_builder_alone_writes_its_own_constructor() {
        assert!(found(&format!("{HEAD}@Builder\nclass P {{\n  private String name;\n}}")).is_empty());
        assert!(found(&format!("{HEAD}@With @Builder\nclass P {{\n  private String name;\n}}")).is_empty());
    }

    #[test]
    fn a_builder_with_both_constructor_annotations_is_complete() {
        let src = format!("{HEAD}@Builder @NoArgsConstructor @AllArgsConstructor\nclass P {{\n  private String name;\n}}");
        assert!(found(&src).is_empty());
    }

    #[test]
    fn required_args_is_all_args_when_every_field_is_final() {
        let src = format!("{HEAD}@Builder @RequiredArgsConstructor\nclass P {{\n  private final String name;\n}}");
        assert!(found(&src).is_empty());
        let partial = format!("{HEAD}@Builder @RequiredArgsConstructor\nclass P {{\n  private final String name;\n  private int age;\n}}");
        assert_eq!(found(&partial).len(), 1);
    }

    #[test]
    fn a_class_carrying_both_is_reported_once() {
        let src = format!("{HEAD}@With @Builder @NoArgsConstructor\nclass P {{\n  private String name;\n}}");
        let f = found(&src);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("@With` and `@Builder"), "{f:?}");
    }

    #[test]
    fn an_all_args_constructor_supplies_it() {
        for ann in ["@AllArgsConstructor", "@Value", "@Data"] {
            let src = format!("{HEAD}@With {ann}\nclass P {{\n  private String name;\n}}");
            assert!(found(&src).is_empty(), "{ann}");
        }
    }

    #[test]
    fn a_hand_written_constructor_is_trusted() {
        let src = format!("{HEAD}@With\nclass P {{\n  private String name;\n  P(String name) {{ this.name = name; }}\n}}");
        assert!(found(&src).is_empty());
    }

    #[test]
    fn with_on_a_field_is_flagged_on_that_field() {
        let src = format!("{HEAD}@NoArgsConstructor\nclass P {{\n  @With private String name;\n  private int age;\n}}");
        assert_eq!(found(&src).len(), 1);
    }

    #[test]
    fn a_class_with_no_field_to_copy_needs_nothing() {
        let src = format!("{HEAD}@With @NoArgsConstructor\nclass P {{\n  private static int count;\n  private final String k = \"x\";\n}}");
        assert!(found(&src).is_empty());
    }

    #[test]
    fn without_a_lombok_import_the_annotations_are_not_lombok() {
        assert!(found("@With\nclass P {\n  private String name;\n}").is_empty());
        assert!(found("@Builder @NoArgsConstructor\nclass P {\n  private String name;\n}").is_empty());
    }
}
