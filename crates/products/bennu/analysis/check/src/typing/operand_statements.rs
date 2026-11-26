//! Operand-type errors of the operators and statements that have exactly one thing to say about their operand:
//!
//! * a unary `-` / `+` / `~` or an increment on a `String` or a `boolean`, and a compound assignment that
//!   arithmetic cannot do (`flag += 1`, `text -= "x"`) — `operator.cant.be.applied`;
//! * `throw` of something that is not a `Throwable` — a `String`, a primitive — and `assert` of a condition
//!   that is no `boolean` — `prob.found.req`;
//! * `synchronized` over a primitive — `type.found.req`;
//! * a method called on the `null` literal — `cant.deref`.
//!
//! Judged on the inferred type of the operand and only for the exact answers `String` and the primitives:
//! anything inference is unsure of stays silent.

use bennu_java::prelude::{infer_node_type_cached, FileSymbols, InferCache, TypeResolver, TypeRef};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::support::nodes::is_primitive;

/// What the operand of a node is, as far as these checks care.
struct Operand<'a> {
    root: &'a Node<'a>,
    source: &'a str,
    symbols: &'a FileSymbols,
    resolver: &'a dyn TypeResolver,
    cache: &'a InferCache,
}

impl Operand<'_> {
    fn type_of(&self, n: Node) -> Option<TypeRef> {
        infer_node_type_cached(self.root, self.source, self.symbols, &n, self.resolver, self.cache)
    }
    /// `String`, or `boolean`, or another primitive (never `void`) — the answers that are definite.
    fn kind_of(&self, n: Node) -> Option<Kind> {
        let t = self.type_of(n)?;
        if t.dims != 0 {
            return None;
        }
        match t.binary_name.as_str() {
            "java/lang/String" => Some(Kind::Text),
            "boolean" => Some(Kind::Boolean),
            "void" => None,
            p if is_primitive(p) => Some(Kind::Number),
            _ => None,
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Text,
    Boolean,
    Number,
}

/// Run the checks that apply to `n`, if any.
pub fn operand_statement_errors(
    n: Node,
    root: &Node,
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
    out: &mut Vec<Diagnostic>,
) {
    let ctx = Operand { root, source, symbols, resolver, cache };
    let bytes = source.as_bytes();
    match n.kind() {
        "unary_expression" => {
            let op = n.child_by_field_name("operator").and_then(|o| o.utf8_text(bytes).ok()).unwrap_or("");
            if matches!(op, "-" | "+" | "~") {
                if let Some(operand) = n.child_by_field_name("operand") {
                    if matches!(ctx.kind_of(operand), Some(Kind::Text | Kind::Boolean)) {
                        out.push(CheckId::BadOperand.at(n, format!("Bad operand type for unary operator `{op}`")));
                    }
                }
            }
        }
        "update_expression" => {
            if let Some(operand) = n.named_child(0) {
                if matches!(ctx.kind_of(operand), Some(Kind::Text | Kind::Boolean)) {
                    out.push(CheckId::BadOperand.at(n, "Bad operand type for `++` / `--`"));
                }
            }
        }
        "assignment_expression" => {
            let op = n.child_by_field_name("operator").and_then(|o| o.utf8_text(bytes).ok()).unwrap_or("");
            let Some(left) = n.child_by_field_name("left") else { return };
            let bad = match op {
                "+=" => ctx.kind_of(left) == Some(Kind::Boolean),
                "-=" | "*=" | "/=" | "%=" => matches!(ctx.kind_of(left), Some(Kind::Text | Kind::Boolean)),
                _ => false,
            };
            if bad {
                out.push(CheckId::BadOperand.at(n, format!("Bad operand types for binary operator `{}`", op.trim_end_matches('='))));
            }
        }
        "throw_statement" => {
            if let Some(thrown) = n.named_child(0) {
                if ctx.kind_of(thrown).is_some() {
                    out.push(CheckId::IncompatibleType.at(thrown, "Incompatible types: only a `Throwable` can be thrown"));
                }
            }
        }
        "assert_statement" => {
            if let Some(condition) = n.named_child(0) {
                if matches!(ctx.kind_of(condition), Some(Kind::Text | Kind::Number)) {
                    out.push(CheckId::IncompatibleType.at(condition, "Incompatible types: an assertion needs a `boolean`"));
                }
            }
        }
        "synchronized_statement" => {
            let lock = n.child_by_field_name("lock").or_else(|| n.named_child(0));
            let lock = lock.map(|l| if l.kind() == "parenthesized_expression" { l.named_child(0).unwrap_or(l) } else { l });
            if let Some(lock) = lock {
                if matches!(ctx.kind_of(lock), Some(Kind::Boolean | Kind::Number)) {
                    out.push(CheckId::IncompatibleType.at(lock, "Unexpected type: a reference is required to synchronize on"));
                }
            }
        }
        "method_invocation" => {
            if let Some(obj) = n.child_by_field_name("object").filter(|o| o.kind() == "null_literal") {
                out.push(CheckId::UnknownMember.at(obj, "`null` cannot be dereferenced"));
            }
        }
        _ => {}
    }
}
