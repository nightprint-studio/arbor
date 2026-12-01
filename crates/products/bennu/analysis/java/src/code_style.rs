//! How generated Java is written — Settings › Java › Code Style, as every generator reads it.
//!
//! One type and one set of rules for the templates, the quick fixes, the refactorings, the postfix
//! templates and the generators alike: a parameter is `final` or not, a local is `val`, `var` or its
//! type, a one-line body has a space inside its braces or not. Written once here, so a generator
//! cannot spell a declaration its own way and drift from the setting the user chose.
//!
//! The facts are **gated where they are read**: `lombok_val` is true only in a project that has
//! Lombok, `local_var` only on Java 10 or later. A generator therefore never writes what would not
//! compile, and needs no second check.

use serde::{Deserialize, Serialize};

/// The Java half of the code style, as a generator applies it. `Default` is Java written plainly:
/// no `final`, typed locals, a space-less one-line body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaCodeStyle {
    /// Generated parameters and locals are `final`.
    pub final_params: bool,
    /// Locals are Lombok's `val` (only where the project has Lombok).
    pub lombok_val: bool,
    /// Locals are `var` (only on Java 10 or later); `val` wins where both are true.
    pub local_var: bool,
    /// A switch that yields a value is an arrow-style switch expression.
    pub switch_with_return: bool,
    /// A one-line body has a space inside its braces: `{ return x; }`.
    pub space_in_braces: bool,
    /// Generated members are separated by a blank line.
    pub blank_line_between_members: bool,
}

/// The class a `val` local needs imported.
pub const LOMBOK_VAL: &str = "lombok.val";

impl JavaCodeStyle {
    /// `final ` when parameters and locals are final, else nothing — with its trailing space.
    pub fn final_keyword(&self) -> &'static str {
        if self.final_params { "final " } else { "" }
    }

    /// A parameter as declared: `final Order order` or `Order order`.
    pub fn param(&self, type_name: &str, name: &str) -> String {
        format!("{}{} {}", self.final_keyword(), type_name.trim(), name.trim())
    }

    /// What goes before an initialized local's name: `val`, `var`, `final Order` or `Order`.
    ///
    /// `val` first, being final already; then `var`; then the type — `final` in front of the last
    /// two when locals are final. Only for a local WITH an initializer, which `val` and `var` need.
    pub fn local(&self, type_name: &str) -> String {
        match (self.lombok_val, self.local_var) {
            (true, _) => "val".to_string(),
            (false, true) => format!("{}var", self.final_keyword()),
            (false, false) => format!("{}{}", self.final_keyword(), type_name.trim()),
        }
    }

    /// What a local whose type must stay written (no initializer, or one `var` cannot infer — a
    /// lambda, `null`) is declared with: `final Order` or `Order`.
    pub fn typed_local(&self, type_name: &str) -> String {
        format!("{}{}", self.final_keyword(), type_name.trim())
    }

    /// The import [`Self::local`] needs: Lombok's `val` is a type like any other.
    pub fn local_import(&self) -> Option<&'static str> {
        self.lombok_val.then_some(LOMBOK_VAL)
    }

    /// A one-line body in its braces — `{ return x; }` or `{return x;}` — and `{}` for none.
    pub fn braces(&self, body: &str) -> String {
        match (body.trim(), self.space_in_braces) {
            ("", _) => "{}".to_string(),
            (body, true) => format!("{{ {body} }}"),
            (body, false) => format!("{{{body}}}"),
        }
    }

    /// What goes between two generated members: a blank line, or just the line break.
    pub fn member_separator(&self) -> &'static str {
        if self.blank_line_between_members { "\n\n" } else { "\n" }
    }

    /// Whether an existing declaration should be written `final`: never for an abstract or interface
    /// method's parameter, where the modifier says nothing.
    pub fn final_for_body(&self, has_body: bool) -> &'static str {
        if has_body { self.final_keyword() } else { "" }
    }
}

/// `source` with `final` on every parameter of a method or constructor that has a body — what a
/// generator's whole output becomes when generated parameters are final.
///
/// A pass over finished text rather than a rule every generator has to follow: there are dozens of
/// signatures across the generators, and one that forgot would be the one that drifts. Abstract and
/// interface methods are left alone (the modifier says nothing there), as are lambdas, `catch`
/// parameters and record components — none of them are a method's parameter list. A parameter that
/// is already `final` is untouched, and a source that does not parse comes back as it went in.
pub fn with_final_parameters(source: &str) -> String {
    let Some(tree) = crate::grammar::parse_java(source) else { return source.to_string() };
    let mut inserts: Vec<usize> = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
        if !matches!(node.kind(), "method_declaration" | "constructor_declaration") || node.child_by_field_name("body").is_none() {
            continue;
        }
        let Some(params) = node.child_by_field_name("parameters") else { continue };
        let mut cursor = params.walk();
        for param in params.named_children(&mut cursor) {
            if !matches!(param.kind(), "formal_parameter" | "spread_parameter") {
                continue;
            }
            let already = param.named_children(&mut param.walk()).any(|child| {
                child.kind() == "modifiers" && child.utf8_text(source.as_bytes()).is_ok_and(|m| m.split_whitespace().any(|w| w == "final"))
            });
            if !already {
                inserts.push(param.start_byte());
            }
        }
    }
    inserts.sort_unstable();
    inserts.dedup();
    let mut out = source.to_string();
    for at in inserts.into_iter().rev() {
        out.insert_str(at, "final ");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generated_source_gets_final_parameters_where_they_mean_something() {
        let source = "interface I { void run(String a); }\n\
                      class A {\n    A(int n, final long m) {}\n    void f(@Deprecated String s, int... xs) {\n        call(x -> x);\n        try {} catch (Exception e) {}\n    }\n}\n";
        let out = with_final_parameters(source);
        assert!(out.contains("void run(String a);"), "{out}");
        assert!(out.contains("A(final int n, final long m)"), "{out}");
        assert!(out.contains("void f(final @Deprecated String s, final int... xs)"), "{out}");
        assert!(out.contains("call(x -> x);") && out.contains("catch (Exception e)"), "{out}");
    }

    fn style(final_params: bool, lombok_val: bool, local_var: bool) -> JavaCodeStyle {
        JavaCodeStyle { final_params, lombok_val, local_var, ..JavaCodeStyle::default() }
    }

    #[test]
    fn a_parameter_is_final_when_the_style_says_so() {
        assert_eq!(style(true, false, false).param("Order ", "order"), "final Order order");
        assert_eq!(style(false, false, false).param("Order", "order"), "Order order");
    }

    #[test]
    fn a_local_is_val_then_var_then_its_type() {
        assert_eq!(style(true, true, true).local("Order"), "val");
        assert_eq!(style(true, false, true).local("Order"), "final var");
        assert_eq!(style(false, false, true).local("Order"), "var");
        assert_eq!(style(true, false, false).local("Order"), "final Order");
        assert_eq!(style(false, false, false).local("Order"), "Order");
        assert_eq!(style(true, true, true).typed_local("Order"), "final Order");
    }

    #[test]
    fn only_val_needs_an_import() {
        assert_eq!(style(false, true, false).local_import(), Some(LOMBOK_VAL));
        assert_eq!(style(true, false, true).local_import(), None);
    }

    #[test]
    fn braces_and_separators_follow_the_spacing() {
        let spaced = JavaCodeStyle { space_in_braces: true, blank_line_between_members: true, ..Default::default() };
        assert_eq!(spaced.braces(" return x; "), "{ return x; }");
        assert_eq!(JavaCodeStyle::default().braces("return x;"), "{return x;}");
        assert_eq!(spaced.braces("  "), "{}");
        assert_eq!(spaced.member_separator(), "\n\n");
        assert_eq!(JavaCodeStyle::default().member_separator(), "\n");
    }

    #[test]
    fn an_abstract_declaration_takes_no_final() {
        assert_eq!(style(true, false, false).final_for_body(false), "");
        assert_eq!(style(true, false, false).final_for_body(true), "final ");
    }
}
