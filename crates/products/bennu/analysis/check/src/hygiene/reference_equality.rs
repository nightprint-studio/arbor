//! Two values compared by **reference**:
//!
//! - `a == b` / `a != b` where both sides are objects of a type compared by value — `String`, the boxed numbers,
//!   `BigDecimal`, `java.time`, `UUID`, `Date`. It compiles and often works (small `Integer`s and literal strings are
//!   shared), which is why it survives review: `Integer` `127 == 127` holds, `128 == 128` does not.
//! - `x.equals(y)` on a `BigDecimal`: it compares the scale too — `1.0` is not `1.00` — when `compareTo` is what was meant.
//!
//! A primitive on either side is a numeric comparison (the other is unboxed) and is fine; `null` on either side is a
//! null check; a `String` literal is [`crate::flow::expr_lint`]'s own warning. A type the inference cannot settle is
//! never judged.

use bennu_java::prelude::{infer_node_type_cached, FileSymbols, InferCache, TypeRef, TypeResolver};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::support::nodes::{is_primitive, simple_name};

/// The types whose instances are compared by value, through `equals`.
const BY_VALUE: &[&str] = &[
    "java/lang/String", "java/lang/Integer", "java/lang/Long", "java/lang/Short", "java/lang/Byte", "java/lang/Character",
    "java/lang/Boolean", "java/lang/Double", "java/lang/Float", "java/math/BigDecimal", "java/math/BigInteger",
    "java/time/LocalDate", "java/time/LocalDateTime", "java/time/LocalTime", "java/time/Instant", "java/time/ZonedDateTime",
    "java/time/OffsetDateTime", "java/time/Duration", "java/time/Period", "java/time/YearMonth", "java/util/Date",
    "java/util/UUID",
];

pub fn reference_equality_warnings_in(
    root: Node,
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let type_of = |n: &Node| infer_node_type_cached(&root, source, symbols, n, resolver, cache).filter(|t| t.dims == 0 && !t.binary_name.is_empty());
    let mut out = Vec::new();
    for n in nodes {
        match n.kind() {
            "binary_expression" => {
                let Some(op) = n.child_by_field_name("operator").and_then(|o| o.utf8_text(bytes).ok()) else { continue };
                if op != "==" && op != "!=" {
                    continue;
                }
                let (Some(l), Some(r)) = (n.child_by_field_name("left"), n.child_by_field_name("right")) else { continue };
                if [l, r].iter().any(|s| matches!(s.kind(), "null_literal" | "string_literal" | "this")) {
                    continue;
                }
                let (Some(lt), Some(rt)) = (type_of(&l), type_of(&r)) else { continue };
                if is_primitive(&lt.binary_name) || is_primitive(&rt.binary_name) {
                    continue;
                }
                let Some(valued) = [&lt, &rt].into_iter().find(|t| BY_VALUE.contains(&t.binary_name.as_str())) else { continue };
                let name = simple_name(&valued.binary_name);
                let fix = if op == "==" { "`.equals()` (or `Objects.equals`)" } else { "`!….equals()`" };
                out.push(CheckId::ObjectReferenceEquality.at(*n, format!("`{op}` compares two `{name}` references, not their values — use {fix}")));
            }
            "method_invocation" => {
                if let Some(d) = big_decimal_equals(*n, bytes, &type_of) {
                    out.push(d);
                }
            }
            _ => {}
        }
    }
    out
}

fn big_decimal_equals(call: Node, bytes: &[u8], type_of: &dyn Fn(&Node) -> Option<TypeRef>) -> Option<Diagnostic> {
    if call.child_by_field_name("name")?.utf8_text(bytes).ok()? != "equals" {
        return None;
    }
    let receiver = call.child_by_field_name("object")?;
    (type_of(&receiver)?.binary_name == "java/math/BigDecimal")
        .then(|| CheckId::BigDecimalEquals.at(call, "`BigDecimal.equals` also compares the scale (`1.0` is not `1.00`) — `compareTo(…) == 0` compares the value"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hygiene::test_resolver::jdk;

    fn warnings(body: &str) -> Vec<String> {
        let src = format!("class C {{\n  void m(String s, String t, Integer i, Integer j, int p, Long l, BigDecimal a, BigDecimal b, Order o, Order q, Status x, Status y, UUID u, UUID v) {{\n    {body}\n  }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        let symbols = bennu_java::prelude::extract_symbols(&src);
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        reference_equality_warnings_in(tree.root_node(), &nodes, &src, &symbols, &jdk(), &InferCache::new()).into_iter().map(|d| format!("{}: {}", d.code, d.message)).collect()
    }

    #[test]
    fn values_compared_by_reference() {
        assert_eq!(warnings("boolean z = s == t;"), ["object-reference-equality: `==` compares two `String` references, not their values — use `.equals()` (or `Objects.equals`)"]);
        assert_eq!(warnings("boolean z = i != j;").len(), 1);
        assert_eq!(warnings("boolean z = u == v;").len(), 1);
    }

    #[test]
    fn what_is_fine() {
        assert!(warnings("boolean z = i == p;").is_empty(), "a primitive: the other side is unboxed");
        assert!(warnings("boolean z = s == null;").is_empty(), "a null check");
        assert!(warnings("boolean z = s == \"x\";").is_empty(), "the literal case has its own warning");
        assert!(warnings("boolean z = o == q;").is_empty(), "identity of an entity may be what is meant");
        assert!(warnings("boolean z = x == y;").is_empty(), "enums are compared by reference on purpose");
        assert!(warnings("boolean z = unknown == other;").is_empty(), "types the inference cannot settle");
    }

    #[test]
    fn big_decimal_equals_compares_the_scale() {
        assert_eq!(warnings("boolean z = a.equals(b);").len(), 1);
        assert!(warnings("boolean z = a.compareTo(b) == 0;").is_empty());
        assert!(warnings("boolean z = s.equals(t);").is_empty());
    }
}
