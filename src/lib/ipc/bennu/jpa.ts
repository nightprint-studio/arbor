/**
 * Bennu JPA generation IPC.
 *
 * The read-only side of the JPA extension (highlights, gutter, hover, catalogs) goes through the
 * generic `ext.ts` surface like every framework does — a second framework costs no second IPC
 * file. What lives here is the half the generic seam has no verb for and should not grow one:
 * **generating Java source**, which is not a question about a caret.
 *
 * Two calls. One describes what can be generated, so the form renders itself from the project
 * rather than from a hard-coded list; the other produces the text. Neither writes to disk — the
 * frontend applies the result through the ordinary edit path, so a generation is undoable like
 * any other edit instead of being a special case.
 */

import { bennu } from '../rpc';

/** A property path a query can address, with the type it resolves to. */
export interface JpaProperty {
  /** `total`, `customer.name`. */
  path: string;
  type_text: string;
}

export interface JpaEntityView {
  fqcn: string;
  simple: string;
  file: string;
  /** `entity` | `embeddable` | `mapped-superclass`. Sent rather than filtered on: an attribute
   *  can be added to any of the three, a repository only to the first. */
  kind: string;
  /** `@Table(name = …)`, empty when defaulted. */
  table: string;
  properties: JpaProperty[];
  has_repository: boolean;
}

export interface JpaRepoView {
  fqcn: string;
  simple: string;
  entity: string;
  file: string;
}

/** Everything the generation form renders itself from. */
export interface JpaFormModel {
  entities: JpaEntityView[];
  repositories: JpaRepoView[];
  /** `[verb, what it does]`. */
  subjects: [string, string][];
  /** The comparison vocabulary, each with how many arguments it binds. */
  keywords: JpaKeyword[];
  /** `[event, when it fires]` — the seven JPA lifecycle callbacks. */
  lifecycle: [string, string][];
  /** The relation annotations an attribute may carry. */
  relations: string[];
  /** The queries the project already has, so a projection can be made from one of them. */
  queries: JpaExistingQuery[];
}

/** A query the project already holds: a repository's `@Query`, or a named query whose text could be read. */
export interface JpaExistingQuery {
  /** `OrderRepository.findOpen`, or the named query's own name. */
  label: string;
  /** `@Query`, `@NamedQuery`, `@NamedNativeQuery`, … */
  kind: string;
  text: string;
  native: boolean;
  /** The entity of the repository it is written in; empty for a named query. */
  entity: string;
  file: string;
}

/** One comparison the query builder offers.
 *
 *  `args` is what lets the form say *what* a condition compares against — `Between` binds two
 *  parameters, `IsNull` binds none, everything else binds one. Without it the row read
 *  "not equal to" and left the rest of the sentence to the imagination. */
export interface JpaKeyword {
  /** `''` is plain equality. */
  keyword: string;
  label: string;
  args: number;
  /** The single argument is a collection (`In` / `NotIn`) — the generated parameter is plural. */
  collection: boolean;
}

/** One condition of a query being built. */
export interface JpaCondition {
  path: string;
  keyword: string;
  ignore_case: boolean;
  /** Joined to the previous condition with `Or` rather than `And`. */
  or: boolean;
  /** A value fixed in the query (`status = 'ACTIVE'`) instead of a parameter the caller passes.
   *  `null`/absent = a parameter. A constant cannot live in a derived name, so the backend writes
   *  the `@Query`. Comma-separated for `In` and `Between`. */
  value?: string | null;
}

export interface JpaQuerySpec {
  /** A hand-written name instead of the derived one. Empty = derived. An overridden name is no
   *  longer resolvable from the name, so the backend emits the `@Query` alongside it. */
  name: string;
  /** Write the `@Query` out even though the derived name would resolve on its own — for the
   *  joins and fetches a name cannot express. Forced on by `name`. */
  with_query: boolean;
  subject: string;
  distinct: boolean;
  limit: number | null;
  conditions: JpaCondition[];
  /** `[path, 'asc' | 'desc']`. */
  order_by: [string, string][];
  /** What the finder hands back. One choice, not two flags — `slice` and `stream` had nowhere to
   *  live in the `many`/`paged` pair this replaces, and neither did "a single result that isn't
   *  wrapped in Optional", which is what half of a legacy codebase's finders look like. */
  returns: JpaReturnShape;
  /** Take a `Sort` parameter, so the caller decides the ordering. Dropped on a paged method — its
   *  `Pageable` already carries a `Sort`, and a method taking both does not compile. */
  sorted: boolean;
  projection: string;
}

/** The shapes a finder can return. */
export type JpaReturnShape = 'optional' | 'single' | 'list' | 'page' | 'slice' | 'stream';

/** `[value, label, what it means]` — the return-type row, in the order it reads. */
export const JPA_RETURN_SHAPES: [JpaReturnShape, string, string][] = [
  ['optional', 'Optional', 'Optional<E> — one row or none'],
  ['single', 'Single', 'E — one row, or null'],
  ['list', 'List', 'List<E> — every match, held in memory'],
  ['page', 'Page', 'Page<E> + Pageable — the rows and the total count'],
  ['slice', 'Slice', 'Slice<E> + Pageable — the rows and whether more follow, with no count(*)'],
  ['stream', 'Stream', 'Stream<E> — too many rows to hold; the caller closes it'],
];

export interface JpaInsertion {
  file: string;
  /** Byte offset in that file's current text. */
  offset: number;
  text: string;
  /** More insertions the text needs in the same file (its `import` lines), at offsets in the same
   *  current text — applied together with this one. */
  imports: { offset: number; text: string }[];
}

/** What a generation produced. Both halves when both are honest — a projection is genuinely
 *  either a file of its own or an interface nested in the repository. */
export interface JpaGenerated {
  /** `[path, content]` for a file to create. */
  file: [string, string] | null;
  insertion: JpaInsertion | null;
  preview: string;
  /** The `alter table` the change implies, for the preview's second tab. Empty when there is none
   *  to write honestly. A starting point, not a migration: no dialect, and no back-fill for a
   *  `not null` added to a table that already has rows. */
  ddl: string;
}

/** A field being added to an entity. */
export interface JpaAttributeSpec {
  name: string;
  /** The field's type, or — for a relation — the entity on the other end. */
  type_text: string;
  /** How the value is mapped. A different axis from `relation`: a relation points at another
   *  entity, these four are ways of storing a value. */
  kind: JpaAttributeKind;
  column: string;
  /** `nullable = false` is written when this is off. */
  optional: boolean;
  unique: boolean;
  length: number | null;
  /** A field initializer, written as given (`0`, `new BigDecimal("0")`). */
  default_value: string;
  /** Bean Validation constraints, unqualified (`NotNull`, `Size`, `Email`). */
  validation: string[];
  /** `''` for a plain column, else `ManyToOne` / `OneToMany` / `ManyToMany` / `OneToOne`. */
  relation: string;
  /** How a to-many relation is held: `Set` (default), `List` or `Map`. */
  collection: string;
  /** The owning side's field name, for an inverse relation. */
  mapped_by: string;
  lazy: boolean;
  /** `cascade = {…}` members, unqualified. */
  cascade: string[];
  /** `orphanRemoval = true` — a child removed from the collection is deleted. Only meaningful on
   *  the side that owns the children. */
  orphan_removal: boolean;
  accessors: boolean;
}

/** How a non-relation attribute is mapped. */
export type JpaAttributeKind = 'base' | 'enum' | 'embedded' | 'lob';

/** The cascade types a relation form offers, in the order they are worth reading. */
export const JPA_CASCADE_TYPES = ['ALL', 'PERSIST', 'MERGE', 'REMOVE', 'REFRESH', 'DETACH'];

/** `[constraint, what it does]` — the Bean Validation constraints the attribute form offers. */
export const JPA_VALIDATIONS: [string, string][] = [
  ['NotNull', 'rejected before it reaches the database'],
  ['NotBlank', 'not null, and not only whitespace'],
  ['Size', 'kept in step with the column length'],
  ['Email', 'address format'],
  ['Positive', 'greater than zero'],
  ['PastOrPresent', 'not in the future'],
];

/** A `@Modifying` bulk write being added to a repository. */
export interface JpaModifySpec {
  /** A hand-written name instead of the derived one. */
  name: string;
  /** `true` for a delete, `false` for an update. */
  delete: boolean;
  /** Property paths the update assigns. Ignored for a delete. */
  assignments: string[];
  conditions: JpaCondition[];
  /** Return the number of rows affected rather than `void`. */
  returns_count: boolean;
}

export interface JpaGenerateRequest {
  root: string;
  kind:
    | 'repository'
    | 'projection'
    | 'projection-query'
    | 'query-method'
    | 'attribute'
    | 'named-query'
    | 'lifecycle'
    | 'modify-method';
  /** Fully-qualified or simple entity name. For `projection-query` it is only the fallback: the
   *  entity the query reads decides the package and the types. */
  entity: string;
  /** For `repository`: what it extends; the project's commonest when omitted. */
  base?: string;
  /** For `repository`: its package; the project's convention when omitted. */
  package?: string;
  /** For `repository`: extend `JpaSpecificationExecutor` too. */
  specification?: boolean;
  /** For `repository`: annotate it `@Repository`. */
  annotate?: boolean;
  /** For `repository`: derived query methods, by name. */
  methods?: string[];
  /** The name being given: the projection interface, the named query, the callback method — or the
   *  repository, `<Entity>Repository` when omitted. */
  name?: string;
  fields?: string[];
  /** The repository to write into — required for a query or modify method, optional for a
   *  nested projection. */
  repository?: string;
  query?: JpaQuerySpec;
  attribute?: JpaAttributeSpec;
  modify?: JpaModifySpec;
  /** For `lifecycle`: which callback. */
  event?: string;
  /** For `named-query`: the JPQL. Empty gets a skeleton. For `projection-query`: the query (JPQL or
   *  native SQL) whose select list becomes the properties. */
  text?: string;
  source_root?: string;
  /** The buffer a file is open in, as `[path, live text]`. Used instead of what is on disk when
   *  the insertion targets that path — an offset from a stale disk copy lands somewhere else
   *  entirely in a buffer with unsaved edits. */
  open?: [string, string];
}

/** One repository method compared with the projection it returns. */
export interface JpaAuditView {
  method: string;
  projection: string;
  native: boolean;
  rows: JpaAuditRow[];
}

export interface JpaAuditRow {
  /** `getCreatedAt`; empty for a column no getter reads. */
  getter: string;
  property: string;
  getter_type: string;
  /** As the query writes it; empty when there is none. */
  column: string;
  column_type: string;
  level: 'ok' | 'info' | 'warning';
  code: string;
  message: string;
  fix: { label: string; edits: { start: number; end: number; new_text: string }[] } | null;
}

/** Every `@Query` method of a repository file against the projection it returns — the table form of
 *  the editor's diagnostics. Reads `source` (the editor's live text), not the disk; the edits of a fix
 *  are offsets into exactly that text. Wire: `bennu_jpa_projection_audit`. */
export function jpaProjectionAudit(root: string, file: string, source: string): Promise<JpaAuditView[]> {
  return bennu('bennu_jpa_projection_audit', { args: { root, file, source } });
}

// ── The Projection modal ────────────────────────────────────────────────────────────────

/** How near a query is to where the modal was opened. */
export type JpaQueryScope = 'repository' | 'entity' | 'project';

/** A query the project already has, offered as the source of a projection. */
export interface JpaQuerySource {
  /** `OrderRepository.findOpen`, or the named query's own name. */
  label: string;
  /** The method of a repository query; empty for a named one. */
  method: string;
  /** The repository it is written in (fully qualified); empty for a named query. */
  repository: string;
  kind: string;
  text: string;
  native: boolean;
  scope: JpaQueryScope;
  entity: string;
  file: string;
}

/** A projection interface another one can extend, with everything it exposes. */
export interface JpaProjectionSource {
  simple: string;
  fqcn: string;
  package: string;
  members: { name: string; type_text: string }[];
}

/** What surrounds the place the modal was opened from. */
export interface JpaProjectionSources {
  /** The repository the file is (fully qualified); empty when it is not one. */
  repository: string;
  /** The entity to start from (fully qualified); empty when nothing resolved. */
  entity: string;
  /** Nearest first: the repository's own, then the entity's, then the project's. */
  queries: JpaQuerySource[];
  projections: JpaProjectionSource[];
  /** Packages a projection could live in, the entity's own first. */
  packages: string[];
  /** The source folder the entity's package sits under — what a package is relative to; empty when unknown. */
  source_root: string;
}

/** Wire: `bennu_jpa_projection_sources`. */
export function jpaProjectionSources(root: string, file?: string | null, entity?: string): Promise<JpaProjectionSources> {
  return bennu('bennu_jpa_projection_sources', { args: { root, file: file ?? undefined, entity } });
}

export interface JpaQueryColumn {
  /** The select item as written, without its alias. */
  source: string;
  name: string;
  type_text: string;
  /** Why the type is `Object`, when it is. */
  note: string | null;
}

export interface JpaQueryAnalysis {
  columns: JpaQueryColumn[];
  /** The entity the query reads (simple name); empty when none the model knows. */
  entity: string;
  native: boolean;
  /** The query as read — the Java it was pasted in is gone. */
  text: string;
}

/** The columns of a query, bare or pasted with its `@Query(…)`. A rejection is a sentence about the
 *  query, not a failure. Wire: `bennu_jpa_projection_analyse`. */
export function jpaProjectionAnalyse(root: string, text: string, native?: boolean): Promise<JpaQueryAnalysis> {
  return bennu('bennu_jpa_projection_analyse', { args: { root, text, native } });
}

export type JpaProjectionShape = 'interface' | 'record' | 'class';
export type JpaLombok = 'none' | 'value' | 'getset';

/** One property of the projection, as the modal's table holds it. */
export interface JpaPlanProperty {
  /** Where it comes from, as written: a select item, or an entity path. */
  source: string;
  name: string;
  type_text: string;
  /** The name the query gives the column; empty for a property read from the entity. */
  column: string;
  /** What the query says the column's type is. */
  column_type: string;
  /** The entity path of a property read from the entity (`customer.name`); empty for a column. */
  path: string;
  note: string;
  include: boolean;
}

export interface JpaPlanQuery {
  text: string;
  native: boolean;
  repository: string;
  method: string;
}

export interface JpaPlanSpec {
  name: string;
  package: string;
  shape: JpaProjectionShape;
  lombok: JpaLombok;
  /** Simple names of existing projection interfaces. */
  extends: string[];
  properties: JpaPlanProperty[];
  /** Written inside the repository instead of in a file of its own. */
  nested: boolean;
  /** Interface only: also a record `<Name>Dto` with `static from(<Name> p)`. */
  dto: boolean;
  /** Re-spell the query's aliases as the properties are named. */
  rewrite_aliases: boolean;
  query: JpaPlanQuery | null;
  /** Interface only: write `from(<this interface>)` into this existing DTO (fully qualified) instead of a new one. */
  link_dto?: string;
}

export interface JpaPlanArgs {
  root: string;
  entity: string;
  repository?: string;
  /** The buffer a file is open in, as `[path, live text]`. */
  open?: [string, string];
  spec: JpaPlanSpec;
}

export interface JpaPlanCheck {
  level: 'error' | 'warning' | 'info' | 'ok';
  message: string;
}

/** What the modal would write for the choices made so far. */
export interface JpaProjectionPlan {
  /** Files to create. */
  files: { path: string; content: string }[];
  /** Text to add to the repository, when the projection is nested in it. */
  insertion: JpaInsertion | null;
  /** Edits to existing files — the re-spelled aliases. Offsets are in the text sent as `open`/read from disk. */
  edits: { file: string; start: number; end: number; new_text: string }[];
  java: string;
  repository: string;
  query: string;
  checks: JpaPlanCheck[];
  summary: string;
  /** Something is wrong enough that writing it would be a mistake. */
  blocked: boolean;
}

/** Wire: `bennu_jpa_projection_plan`. */
export function jpaProjectionPlan(args: JpaPlanArgs): Promise<JpaProjectionPlan> {
  return bennu('bennu_jpa_projection_plan', { args });
}

/** The entities, their addressable properties, the existing repositories, and the vocabulary the
 *  builder offers. Wire: `bennu_jpa_form_model`. */
export function jpaFormModel(root: string): Promise<JpaFormModel> {
  return bennu('bennu_jpa_form_model', { args: { root } });
}

/** Generate a repository, a projection or a query method. Returns text; writes nothing.
 *  Wire: `bennu_jpa_generate`. */
export function jpaGenerate(req: JpaGenerateRequest): Promise<JpaGenerated> {
  return bennu('bennu_jpa_generate', { args: req });
}

/** What Generate repository opens on for an entity: the project's answers before anything is chosen. */
export interface JpaRepositoryDefaults {
  package: string;
  /** Why that package — `beside the entity, like 12 repositories`. */
  package_why: string;
  /** The folder a package is relative to. */
  source_root: string;
  base: string;
  /** Every base offered, with how many of the project's repositories extend it. */
  bases: { name: string; uses: number }[];
  /** As the repository writes it: `Long`, `WConfig.Key`. */
  id_type: string;
  /** The field it was read from; empty when the entity has no `@Id` the model could read. */
  id_field: string;
  suggestions: { name: string; why: string }[];
  /** The entity's properties, for completing a derived method's name. */
  properties: string[];
}

/** Wire: `bennu_jpa_repository_defaults`. */
export function jpaRepositoryDefaults(root: string, entity: string): Promise<JpaRepositoryDefaults> {
  return bennu('bennu_jpa_repository_defaults', { args: { root, entity } });
}

/** The declaration a derived method name implies on `entity` — rejected with the reason when it is
 *  not one. Wire: `bennu_jpa_derived_method`. */
export function jpaDerivedMethod(root: string, entity: string, name: string): Promise<string> {
  return bennu('bennu_jpa_derived_method', { args: { root, entity, name } });
}

/** A class or record of the project a projection could be linked to. */
export interface JpaDtoCandidate {
  fqcn: string;
  simple: string;
  kind: 'class' | 'record';
  package: string;
}

/** The project's classes and records that are not entities or repositories — the DTOs a projection can
 *  be linked to, the ones named like a DTO first. Wire: `bennu_jpa_projection_dtos`. */
export function jpaProjectionDtos(root: string): Promise<JpaDtoCandidate[]> {
  return bennu('bennu_jpa_projection_dtos', { args: { root } });
}

/** A name worth offering inside a query abbreviation. */
export interface JpaAbbrevOption {
  label: string;
  /** A field's type, an entity's table, a relation's target. */
  detail: string;
  kind: 'verb' | 'entity' | 'field' | 'relation' | 'operator';
}

/** What the abbreviation at the caret of a Java file expands to, and what to offer inside it — one
 *  parse behind both. Offsets are UTF-8 bytes. */
export interface JpaAbbrev {
  /** Is there an abbreviation under the caret? Everything else is empty when not. */
  isAbbreviation: boolean;
  /** The byte range the expansion replaces. */
  start: number;
  end: number;
  /** The query (escaped for its string) or the whole repository method. */
  text?: string;
  /** Why it does not expand. */
  error?: string;
  /** What a pick replaces of the word under the caret. */
  prefix: string;
  options: JpaAbbrevOption[];
}

/** Emmet for queries at `offset` (bytes) of a Java `source`: inside a query string, or on a line of
 *  its own in a repository. Wire: `bennu_jpa_abbrev`. */
export function jpaAbbrev(file: string, source: string, offset: number): Promise<JpaAbbrev> {
  return bennu('bennu_jpa_abbrev', { args: { file, source, offset } });
}
