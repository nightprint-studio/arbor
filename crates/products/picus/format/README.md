# picus-format

The SQL formatter of Picus.

A layout pass over the Tree-sitter tree of [`picus-parse`](../parse), configured by one
`SqlStyle`. It answers with byte-range **edits**, not a re-printed document — the same refusal
as [`picus-rewrite`](../rewrite): everything the formatter did not mean to change stays
byte-identical.

## What it changes

Whitespace between tokens and, when the style asks, the case of keywords, function names and type
names. It never reorders, adds or removes a token, and it never touches strings, quoted
identifiers, dollar-quoted bodies, comments or unquoted table and column names.

Laid out: `SELECT` (with `WITH`, joins, set operations, subqueries, `CASE`, windows), `INSERT`
(with `ON CONFLICT` and `RETURNING`), `UPDATE`, `DELETE`, `MERGE`. Everything else — DDL,
procedural blocks — is left as written.

## Guards

* A statement with an error node, or carrying a Picus abbreviation (`s#orders(id)[…]`), is not
  touched (`SkipReason::SyntaxError` / `Verbatim`).
* Every statement's new text is re-parsed and compared with the old one — same tokens (case-folded
  for words, exact for data), same named-node shape. A statement that fails is left as it was
  (`SkipReason::Unverified`).
* Formatting is idempotent; the tests run a corpus through several styles and check it.

## Modules

| Module | |
|---|---|
| `style` | `SqlStyle` — every option, serde-friendly, layered global ← project by key |
| `document` | `format` / `format_to_string` / `apply`: statements in, `Edit`s out |
| `layout` | the rules: clauses, lists, joins, conditions, `CASE`, subqueries, DML |
| `writer` | the output buffer: requested separators, default token spacing, comments |
| `verify` | the token-and-shape signature behind the guard |

The persistence of the style (global in the profile, a project's override in
`.arbor/picus/format.toml`) is `picus-core`'s `format_style`; the RPC seam is `picus-be`'s
`sql_format`.
