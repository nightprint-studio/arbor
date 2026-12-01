//! A call whose only effect is its result, made as a statement — the result thrown away:
//!
//! - an immutable value "changed" in place: `name.trim();`, `total.add(tax);`, `date.plusDays(1);` — the call returns a
//!   new value and leaves the old one as it was;
//! - an `Optional` or a stream transformed and dropped: `opt.map(…);`, `orders.stream().filter(…);` — nothing runs until
//!   something reads the result.
//!
//! Only on a receiver whose type the inference settles, and only for the methods that have no other effect.

use bennu_java::prelude::{infer_node_type_cached, FileSymbols, InferCache, TypeResolver};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::support::nodes::simple_name;

/// Per type, the methods whose result is all they do; a name ending in `*` is a prefix.
const PURE: &[(&[&str], &[&str])] = &[
    (
        &["java/lang/String"],
        &["trim", "strip", "stripLeading", "stripTrailing", "toUpperCase", "toLowerCase", "replace", "replaceAll", "replaceFirst", "substring", "concat", "repeat", "intern", "formatted", "indent", "translateEscapes"],
    ),
    (
        &["java/math/BigDecimal", "java/math/BigInteger"],
        &["add", "subtract", "multiply", "divide", "remainder", "pow", "negate", "abs", "setScale", "round", "max", "min", "stripTrailingZeros", "movePointLeft", "movePointRight", "scaleByPowerOfTen", "plus", "mod", "shiftLeft", "shiftRight"],
    ),
    (
        &["java/time/LocalDate", "java/time/LocalDateTime", "java/time/LocalTime", "java/time/Instant", "java/time/ZonedDateTime", "java/time/OffsetDateTime", "java/time/Duration", "java/time/Period", "java/time/YearMonth"],
        &["plus*", "minus*", "with*", "truncatedTo", "atStartOfDay", "negated", "abs", "multipliedBy", "dividedBy"],
    ),
    (&["java/util/Optional"], &["map", "flatMap", "filter", "or", "orElse"]),
    (
        &["java/util/stream/Stream", "java/util/stream/IntStream", "java/util/stream/LongStream", "java/util/stream/DoubleStream"],
        &["map", "filter", "flatMap", "sorted", "distinct", "limit", "skip", "peek", "mapToInt", "mapToLong", "mapToDouble", "mapToObj", "boxed", "takeWhile", "dropWhile"],
    ),
];

pub fn ignored_result_warnings_in(
    root: Node,
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for n in nodes.iter().filter(|n| n.kind() == "expression_statement" && !is_switch_arm_value(n)) {
        let Some(call) = n.named_child(0).filter(|c| c.kind() == "method_invocation") else { continue };
        let (Some(name), Some(receiver)) = (call.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()), call.child_by_field_name("object")) else { continue };
        let Some(t) = infer_node_type_cached(&root, source, symbols, &receiver, resolver, cache).filter(|t| t.dims == 0) else { continue };
        let Some((_, methods)) = PURE.iter().find(|(types, _)| types.contains(&t.binary_name.as_str())) else { continue };
        let pure = methods.iter().any(|m| m.strip_suffix('*').map_or(*m == name, |prefix| name.starts_with(prefix)));
        if !pure {
            continue;
        }
        let ty = simple_name(&t.binary_name);
        let why = if ty.ends_with("Stream") || ty == "Optional" {
            format!("the result of `{name}(…)` is discarded: a `{ty}` does nothing until something reads it")
        } else {
            format!("the result of `{name}(…)` is discarded: `{ty}` is immutable, so this changes nothing — keep the value it returns")
        };
        out.push(CheckId::IgnoredResult.at(call, why));
    }
    out
}

/// `case X -> expr;` of a switch whose value is used (`return switch …`, `var s = switch …`): the arm is parsed as an
/// expression statement, but its value is the switch's, not thrown away. A switch written as a statement still discards it.
fn is_switch_arm_value(statement: &Node) -> bool {
    let Some(rule) = statement.parent().filter(|p| p.kind() == "switch_rule") else { return false };
    let Some(switch) = rule.parent().and_then(|block| block.parent()).filter(|s| s.kind() == "switch_expression") else { return false };
    !matches!(
        switch.parent().map(|p| p.kind()),
        None | Some(
            "expression_statement"
                | "block"
                | "constructor_body"
                | "switch_block_statement_group"
                | "switch_rule"
                | "labeled_statement"
                | "if_statement"
                | "while_statement"
                | "for_statement"
                | "enhanced_for_statement"
                | "do_statement"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hygiene::test_resolver::jdk;

    fn warnings(body: &str) -> Vec<String> {
        let src = format!("class C {{\n  void m(String s, BigDecimal a, LocalDate d, Optional<String> o, Stream<String> st, Order order, List<String> l) {{\n    {body}\n  }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        let symbols = bennu_java::prelude::extract_symbols(&src);
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        ignored_result_warnings_in(tree.root_node(), &nodes, &src, &symbols, &jdk(), &InferCache::new()).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn an_immutable_value_changed_in_place() {
        assert_eq!(warnings("s.trim();"), ["the result of `trim(…)` is discarded: `String` is immutable, so this changes nothing — keep the value it returns"]);
        assert_eq!(warnings("a.add(a);").len(), 1);
        assert_eq!(warnings("d.plusDays(1);").len(), 1, "a prefix family");
    }

    #[test]
    fn a_lazy_value_dropped() {
        assert_eq!(warnings("o.map(x -> x);").len(), 1);
        assert_eq!(warnings("st.filter(x -> true);").len(), 1);
    }

    #[test]
    fn what_is_fine() {
        assert!(warnings("s = s.trim();").is_empty(), "kept");
        assert!(warnings("o.ifPresent(x -> {});").is_empty(), "an action, not a transformation");
        assert!(warnings("st.forEach(x -> {});").is_empty(), "a terminal operation");
        assert!(warnings("l.add(\"x\");").is_empty(), "a mutable collection changes");
        assert!(warnings("order.trim();").is_empty(), "a type of the project: its methods may do anything");
        assert!(warnings("unknown.trim();").is_empty(), "a receiver the inference cannot settle");
    }

    #[test]
    fn a_switch_arm_is_the_switch_value() {
        assert!(warnings("String r = switch (s) { case \"a\" -> \"%s %s\".formatted(s, s); default -> s.trim(); };").is_empty(), "assigned");
        assert!(warnings("use(switch (s) { case \"a\" -> s.trim(); default -> s; });").is_empty(), "an argument");
        assert!(warnings("var r = switch (s) { case \"a\" -> { yield s.trim(); } default -> a.add(a).toString(); };").is_empty(), "yield and a chain");
    }

    #[test]
    fn a_switch_used_as_a_statement_still_discards() {
        assert_eq!(warnings("switch (s) { case \"a\" -> s.trim(); default -> {} }").len(), 1);
        assert_eq!(warnings("switch (s) { case \"a\" -> { s.trim(); } default -> {} }").len(), 1, "inside an arm's block");
    }
}
