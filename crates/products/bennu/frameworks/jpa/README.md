# bennu-jpa

JPA and Spring Data support for Bennu, as a **framework extension** — the second implementation of
the [`bennu-ext`](../ext) seam, and the one that paid for extracting [`bennu-facts`](../facts).

```rust
use bennu_jpa::prelude::*;
use bennu_ext::prelude::*;

let ext = JpaExtension::new();               // applies only where persistence is on the classpath
ext.reindex(&ProjectScan { root, java, xml, resources, descriptors });

ext.diagnostics(&ctx);       // derived-name typos, unbound :params, argument counts
ext.gutter(&ctx);            // entity ⇄ repository
ext.catalog("entities");     // the Entities panel
```

## What it knows

| Piece | Source |
|---|---|
| **Entities** | `@Entity` / `@Embeddable` / `@MappedSuperclass`, with `@Table`, `@Id`, `@Column`, `@Transient` and the four relations. Both `javax.persistence` and `jakarta.persistence` |
| **Inheritance** | a `@MappedSuperclass`'s fields folded into every child — the `id` most derived queries address |
| **Repositories** | recognised by **what they extend**, because a Spring Data interface usually carries no annotation at all |
| **Declared queries** | the JPQL or SQL inside `@Query`, tokenized, with its `:named` and `?1` placeholders |
| **Derived queries** | the method *name*, parsed into subject, predicate, keywords and ordering, and resolved against the entity |

## Why the derived names are the point

`findByCustomerNameAndTotalGreaterThan` is compiled by Spring Data at **application start**. A typo
in one is invisible to the compiler, invisible to every test that does not touch that repository,
and then it takes the whole context down on deploy with `No property 'custmer' found for type
Order`. Resolving every segment against the entity model is the single most valuable thing here.

Resolution is **greedy, like Spring's own**: the whole segment is tried as one property before any
split, so a literal `customerName` field wins over a `customer.name` traversal when both exist —
exactly as at runtime.

## Never a false positive

Every check is gated so that silence is the default:

- an entity whose `@MappedSuperclass` chain leaves the project → the property check is **off** for
  it entirely (a jar's `AbstractPersistable` would otherwise flag forty entities at once);
- a relation whose target was never scanned → the path stops, unverified rather than wrong;
- a repository over a type we do not have → nothing is checked;
- the argument-count check only runs when the name resolved cleanly, so one mistake yields one
  complaint.

**Nothing about the database is checked.** Whether the column exists, whether the type matches,
whether the native SQL parses — that needs a connection, which is Picus's business. Claiming
otherwise on a legacy schema nobody has migrated is how a tool starts lying.

## Generation

[`generate`](src/generate.rs) produces **text**; nothing writes to disk, which is also what makes
all of it testable. Each generator returns whichever destinations it can honestly offer — a
projection is genuinely both a file of its own and an interface nested in its repository, and which
is right is a house-style question.

The query builder's guarantee is tested directly: a generated name is fed back through
[`derived::parse`](src/derived.rs) and resolved, so **the generator cannot emit a name its own
checker would reject**.

What a finder returns is one field (`ReturnShape`), not a set of flags. It was `many` + `paged`,
and two booleans could not say `Slice`, could not say `Stream`, and could not say "one result, not
wrapped in `Optional`" — which is what most of a legacy codebase's finders look like. Three
unreachable answers is what a flag pair costs when the thing it encodes is a choice among six.

Two things are refused rather than generated: a `Sort` parameter next to a `Pageable` (which
already carries one, so the method would not compile) and `orphanRemoval` on a `@ManyToOne` (where
it means "delete the parent", which is never what was meant).

### The Projection modal

Three modules answer what the modal asks, and it holds no JPA rule of its own.
[`projection_sources`](src/projection_sources.rs) reads a query's columns (also from the `@Query(…)`
it was pasted in), lists the queries **nearest first** — the opened repository's, then the entity's,
then the project's — and the projection interfaces another can extend.
[`projection_plan`](src/projection_plan.rs) turns the choices (interface / record / class, parents,
properties, DTO, nesting) into files, an insertion, the edits that re-spell a query's aliases, the three
preview tabs and the **checks**. [`projection_query`](src/projection_query.rs) is the reader of the
select list both rest on; where it cannot name every column it says so instead of guessing.

Two rules are worth knowing: Spring Data cannot build a class from a native result, so a record or class
over a native query is written with a `<Name>Projection` interface and a `from(…)`; and a renamed column
the query is not re-spelled for makes the interface **open** (`@Value`), which the checks say out loud.

`attribute_ddl` is the one generator with a second view of its result — the `alter table` a field
implies. A starting point, not a migration: no dialect is chosen and no back-fill is written for a
`not null` added to a populated table. It exists because the field and the column are one decision
made in two places, and the second place is usually a file somebody writes later from memory.

A repository is planned rather than written ([`repository_gen`](src/repository_gen.rs)): its package,
base, id type, derived methods (each name parsed and resolved against the entity, so a method that
would fail at start-up is refused) and imports, for the backend to lay out with the project's
`repository` template. Where it goes is *read off the repositories that exist* rather than assumed —
as a relation to the entity's package (beside it, a sibling, one central package), because "where do
repositories live" is a convention every codebase settles differently, and guessing wrong puts the
file in the wrong package every single time.

## Public API

Through the [`prelude`](src/prelude.rs). The host registers `JpaExtension`; the backend's
`frameworks` domain calls the generators directly, because generating Java source is not a question
about a caret and the seam has no verb for it.
