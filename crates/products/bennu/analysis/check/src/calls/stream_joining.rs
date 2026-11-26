//! **`Collectors.joining` over a stream that does not hold strings** —
//! `Stream.of(opt).filter(Optional::isPresent).collect(Collectors.joining("|"))`: `joining` is a
//! `Collector<CharSequence, ?, String>`, so the stream it collects must hold `CharSequence`s, and a stream of
//! `Optional<String>` (the `get()` / `map(Optional::get)` forgotten) does not. javac refuses it with an inference
//! message that names type variables, not the missing step.
//!
//! Judged only where nothing is left to guess:
//!   * the receiver is read as a `java.util.stream.Stream<T>` with a known `T` (never assumed from the name);
//!   * the call is `.collect(Collectors.joining(…))` with `Collectors` resolving to `java.util.stream.Collectors`
//!     (a class of the project that happens to be called `Collectors` is not it);
//!   * `T` is provably not a `CharSequence` ([`definite_mismatch`] — the verdict the assignment and return checks
//!     use, so an erased type variable, an `Object` nobody wrote and an uninferred value all stay silent).

use bennu_java::prelude::{infer_node_type_cached, FileSymbols, InferCache, TypeRef, TypeResolver};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::support::assignable::definite_mismatch;
use crate::support::nodes::simple_name;
use crate::support::resolve::type_binary_in_file_scope;

/// Parse `source` and flag `collect(Collectors.joining(…))` over a stream of something that is not text.
pub fn stream_joining_errors(source: &str, resolver: &dyn TypeResolver) -> Vec<Diagnostic> {
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return Vec::new();
    };
    let symbols = bennu_java::prelude::extract_symbols(source);
    let root = tree.root_node();
    let nodes = crate::engine::check::collect_nodes(root);
    stream_joining_errors_in(root, &nodes, source, &symbols, resolver, &InferCache::new())
}

/// Tree-driven core: iterates the shared `nodes` and reuses the inference cache.
pub fn stream_joining_errors_in(
    root: Node,
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for &n in nodes {
        if n.kind() == "method_invocation" {
            check_call(n, &root, source, symbols, resolver, cache, &mut out);
        }
    }
    out
}

fn check_call(
    call: Node,
    root: &Node,
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    cache: &InferCache,
    out: &mut Vec<Diagnostic>,
) {
    let bytes = source.as_bytes();
    let (Some(receiver), Some(name), Some(args)) =
        (call.child_by_field_name("object"), call.child_by_field_name("name"), call.child_by_field_name("arguments"))
    else {
        return;
    };
    if name.utf8_text(bytes) != Ok("collect") {
        return;
    }
    let mut cursor = args.walk();
    let arguments: Vec<Node> = args.named_children(&mut cursor).collect();
    let [collector] = arguments.as_slice() else { return };
    if !is_collectors_joining(*collector, bytes, symbols, resolver) {
        return;
    }
    let Some(stream) = infer_node_type_cached(root, source, symbols, &receiver, resolver, cache) else { return };
    if stream.dims > 0 || stream.binary_name != "java/util/stream/Stream" {
        return;
    }
    let [element] = stream.type_args.as_slice() else { return };
    let text = TypeRef::simple("java/lang/CharSequence");
    if let Some(mismatch) = definite_mismatch(element, &text, false, resolver) {
        out.push(CheckId::ArgumentType.at(
            *collector,
            format!(
                "`Collectors.joining` joins text, but this stream holds `{}` — map it to a string first (`map(String::valueOf)`, or `flatMap(Optional::stream)` for an `Optional`)",
                simple_name(&mismatch.found),
            ),
        ));
    }
}

/// Whether `node` is `Collectors.joining(…)` with `Collectors` the JDK's.
fn is_collectors_joining(node: Node, bytes: &[u8], symbols: &FileSymbols, resolver: &dyn TypeResolver) -> bool {
    if node.kind() != "method_invocation" || node.child_by_field_name("name").and_then(|n| n.utf8_text(bytes).ok()) != Some("joining") {
        return false;
    }
    let Some(object) = node.child_by_field_name("object") else { return false };
    if object.kind() != "identifier" || object.utf8_text(bytes) != Ok("Collectors") {
        return false;
    }
    type_binary_in_file_scope("Collectors", symbols, resolver).as_deref() == Some("java/util/stream/Collectors")
}
