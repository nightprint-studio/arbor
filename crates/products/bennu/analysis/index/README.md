# bennu-index

★ **The product** (docs §1). A multi-source symbol / relation index over a lean,
low-RAM **mmap'd store**.

**Leaf crate**: no Bennu dependencies.

## Store

- **`fst::Map`** — name → `u64` offset (mmap'd). `levenshtein` feature gives fuzzy
  and prefix queries for free. Several maps per lookup axis (per-simple-name,
  per-fqn, per-file — docs §3) over one blob.
- **Framed `rkyv` blob** (mmap'd) — records accessed **zero-copy** on demand, with
  `bytecheck` validation on access (a corrupt mmap = a loud error, never UB).

Ported from the proven `bennu-spike-index` (2M symbols = 251 MiB on disk, queried at
~15 MiB working set — docs §10), with the two production hardenings it surfaced:

1. **16-byte-aligned records** — the writer pads every record to a 16-byte boundary
   (`store.rs`); a misaligned rkyv slice fails `bytecheck`.
2. **Format-version header** (`b"BNNUIDX0"` + `u64`) — `BlobReader::open` rejects a
   mismatch with `StoreError::VersionMismatch`, so the caller rebuilds from sources
   (rkyv 0.8.x has no migration — docs §4).

## Schema (docs §3)

Every `Symbol` / `Relation` carries a `source` tag (`ProjectSource`, `JdkBytecode`,
`TargetClasses`, `DepBytecode`, `StrutsAction`, `TldTag`, `SpringBean`, …): adding a
fonte is a new variant feeding the same table, not a rewrite.

Each `Symbol` also carries an opaque `members_json` string: for a type symbol it's the
analyzer-owned serialized member surface (supertypes + methods + fields), so a consumer
resolves a project type's members straight from the index without re-parsing its source.
The index stays a leaf crate — it treats the blob as an opaque string; only `bennu-intel`
knows the shape (a serialized `bennu_java::ClassMembers`). Adding it bumped the on-disk
`FORMAT_VERSION` to 2 (an old index is rebuilt on open, not misread).

## Relation store (config-graph edges)

Relations live in their **own** framed blob + fst, keyed by `from_id`, so an edge query
slices only one node's out-edges rather than scanning the symbol table:

- `RelationWriter::add(rel)` — accumulate edges grouped by `from_id`; `finish(blob, fst)`
  writes each node's edges as one 16-byte-aligned `[u32 count][ (u32 len)(bytes) ]*` run.
- `RelationReader::open(blob, fst)` → `out_edges(from_id)` / `out_edges_of_kind(...)` /
  `first_out_edge(...)`.

Each `Relation` carries `inferred`: a **candidate** edge (a Struts wildcard action, a
`{1}` backref, Tiles indirection) — navigation goes to candidates and a diagnostic must
never treat one as an exact "missing" (docs §7/§8). This edge store + `Relation::inferred`
bumped `FORMAT_VERSION` to 3. It's the seam the config-graph (`bennu-web`) ingests onto
and `bennu-intel` walks for `action → class` and `result → view`.

## Query

`SymbolIndex` binds one fst map + one blob → typed `Symbol` reads:

- `get_exact(name)` — zero-copy access + `bytecheck` + deserialize.
- `prefix(prefix)` — every key with that prefix.
- `fuzzy(term, distance)` — Levenshtein-tolerant.

## Builder + incremental patch

`IndexBuilder` ingests `IndexRecord`s (a `Symbol` + the fst keys it's reachable under —
e.g. a class under both its simple and binary name) **grouped by source file**, then
flattens them to the mmap'd store:

- `set_file(path, records)` — set/replace one file's contribution.
- `patch_file(path, Some(records))` / `patch_file(path, None)` — replace or drop one
  file's rows and re-persist (incremental edit / delete) — no whole-project re-parse.
- `persist()` — write the fst + blob.

`PersistedIndex` is the read view the completion query serves from: `get(key)` (exact) +
`prefix(prefix)`, returning full `Symbol` records off the mmap. Leaf-clean: the builder
knows only records + keys; the analyzer above turns Java sources into them.

**Modules.** The store is one index per reactor, keyed by binary name, so a type two modules both
declare would collapse to the first record. `persist()` therefore also files a type declared in
**more than one module** under `module_alias_key(module, binary)` (`ALIAS_MARK` leads the key, so
package prefix scans never see it); `module_of(file)` / `ModuleCache` name the module as the nearest
ancestor directory with a build file — `pom.xml`, `build.gradle` or `build.gradle.kts` (`is_module_dir`; `module_id(dir)` keys a module's directory the same way). The plain keys are unchanged and a project without duplicates
has no alias. `PersistedIndex::contains` / `has_module_aliases` are the read side.

## Usage

```rust
use bennu_index::prelude::*;
```
