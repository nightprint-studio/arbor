# bennu-intentions

Pure Java **source transforms** behind the Bennu editor's Alt+Enter *intentions* (context
quick-fixes). No tree-sitter, no filesystem, no Tauri — each transform is a byte scanner that takes
`(source, caret_byte_offset)` and returns an edit (`{ start, end, replacement }`), so it is
exhaustively unit-tested here (the frontend has no test runner).

## Intentions

| Function | Does |
|---|---|
| `parameterize_log_call` | `logger.info("user " + id)` → `logger.info("user {}", id)` (SLF4J/Log4j parameterized message; keeps a trailing `Throwable`). |
| `np_safe_equals` | `x.equals("A")` → `"A".equals(x)` (NPE-safe; also `equalsIgnoreCase`). |
| `simplify_size_check` | `x.size()/length() == 0` → `x.isEmpty()` (`!= 0` / `> 0` → `!x.isEmpty()`). |
| `simplify_boolean_compare` | `flag == true` → `flag`, `flag == false` → `!flag` (+ `!=` mirrors). |
| `simplify_negated_comparison` | `!(a == b)` → `a != b`, `!(a != b)` → `a == b`. |
| `fields_to_getters` | The fields of the interface around the caret → its getters (`String nome;` → `String getNome();`), annotations kept, methods and nested types untouched; with `with_default`, `default` getters returning the field's value (or its type's zero). Offered as `interface-fields-to-getters` / `interface-fields-to-default-getters`. |
| `insert_import_edit` | Given a source + a fully-qualified name, compute the edit that adds `import <fqn>;` (after the package, sorted among existing imports, CRLF-aware; `None` if already imported). The **detection** of which simple name to import and the **candidate FQNs** are resolver-backed (they need the classpath), so they live in `bennu-java` (`simple_type_needing_import`) and the be handler — this crate stays pure. |
| `insert_static_import_edit` | Given a source, an owner class and a member, compute the edit that adds `import static <owner>.<member>;` — after the other static imports, or as its own block after the plain ones; `None` when the member is already imported by name or through `<owner>.*`. Used by the framework extensions whose fixes write a Mockito matcher or an AssertJ `assertThat`. |

## The aggregation seam

`intentions_at(source, caret) -> Vec<Offer>` runs every transform and returns the applicable ones
(`Offer { id, label, start, end, replacement }`). The editor calls this **once** per Alt+Enter and
renders one item per offer — adding a new intention is a single registration line in `intentions.rs`
(no new IPC/FE wiring).

```rust
use bennu_intentions::prelude::*;

for offer in intentions_at(source, caret) {
    // replace source[offer.start..offer.end] with offer.replacement
}
```

All API is re-exported from `bennu_intentions::prelude`. Shared byte-scanning helpers (paren
matching, string skipping, the postfix-chain backward walk) live in the private `scan` module.
