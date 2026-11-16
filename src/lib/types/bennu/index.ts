/**
 * Bennu (Java & Rust editor) FE types — mirror the BE↔FE contract (`bennu-proto`)
 * field-for-field in **snake_case**. The Rust wire shape is authoritative; see
 * `crates/products/bennu/runtime/proto/src/contract.rs`. Types only, no UI/state. The
 * commands live in `$lib/ipc/bennu`.
 */

// The unit-test domains keep their own files: their shapes come from `bennu-test` rather than
// `bennu-proto`, and they carry enough of their own reasoning to be worth reading together. Two
// files because the two build systems genuinely model a test differently — see either header.
export type * from './tests';
export type * from './cargo-tests';

/** The JDK Bennu resolves classpath sources against (`ProjectInfo.jdk`). */
export interface JdkInfo {
  /** Java language level as declared, e.g. `1.8` / `8` / `17`. */
  version: string;
  /** Where it came from: `maven.compiler.source` | `…target` | `compiler-plugin` |
   *  `toolchains` | `override` | `default`. */
  source: string;
}

/** One piece of evidence that activated (or provisionally activated) a capability. */
export interface CapabilityHit {
  /** The capability field name it supports (e.g. `struts_xml_config`). */
  capability: string;
  /** Tier: `A` dependency coord (strongest) · `B` config file · `C` source pattern
   *  (corroborating; C-only = provisional). */
  tier: string;
  /** Human-readable evidence, e.g. `dependency org.apache.struts:struts2-core`. */
  detail: string;
}

/** The domain capabilities detected for a project (Spike-D ruleset): a flat bitset
 *  of booleans plus the raw evidence. The FE gates panels/resolvers on these; the BE
 *  gates which index sources it builds. */
export interface CapabilitySet {
  struts_xml_config: boolean;
  struts_convention: boolean;
  jsp_taglib_tld: boolean;
  /** The project has JSP views at all (`*.jsp` / `*.jspf` / `*.tag`) — what the JSP-only
   *  tooling (Forms, Tomcat deploy) is gated on. Weaker than {@link jsp_taglib_tld}. */
  jsp_views: boolean;
  ognl_value_stack: boolean;
  tiles_views: boolean;
  spring_xml_di: boolean;
  spring_annotation_di: boolean;
  spring_data_repo: boolean;
  jpa_hibernate: boolean;
  mybatis_mapper: boolean;
  jdbc_dao: boolean;
  lombok: boolean;
  entando_japs: boolean;
  /** Bean Validation — the API, an engine or Spring's starter, a validation bundle, or constraints in the sources. */
  bean_validation: boolean;
  /** Scheduled work — Quartz, `@Scheduled`, `@EnableScheduling`. */
  scheduling: boolean;
  /** Jackson — `jackson-databind` or a starter that brings it, or Jackson annotations in the sources. */
  jackson: boolean;
  /** MapStruct — `org.mapstruct` on the classpath or imported in the sources. */
  mapstruct: boolean;
  /** Mockito — a `mockito-*` artifact, Spring Boot's test starter, or `org.mockito` in the sources. */
  mockito: boolean;
  /** AssertJ — `assertj-core`, Spring Boot's test starter, or `org.assertj` in the sources. */
  assertj: boolean;
  /** Jakarta EE / Java EE — the platform API, CDI, EJB or a CDI container; `jakarta.enterprise`, `javax.ejb` or `@WebServlet` in the sources. */
  jakarta_ee: boolean;
  /** JAX-RS — `jakarta.ws.rs` / `javax.ws.rs`, Jersey, RESTEasy or CXF. */
  jaxrs: boolean;
  /** The fulcrum engine's i18n convention — an `i18n/languages.toml` with `<lang>/<category>.toml`
   *  bundles beside it. Detected from the layout, so a project that only authors content has it. */
  fulcrum_i18n: boolean;
  /** Bevy ECS — a `bevy` / `bevy_*` dependency in a Cargo manifest, corroborated by the sources. */
  bevy: boolean;
  hits: CapabilityHit[];
}

/**
 * Which manifest governs a project root — the one fact that decides how much of Bennu
 * applies to it. `maven` gets the whole Java stack (symbol index, capability detection,
 * JDK, validation, Generate…); `cargo` gets the editor (tree, go-to-file,
 * find-in-files, highlighting, `cargo check`) and nothing that would need a Java index
 * to be true. Gate Java-only UI on this rather than on `jdk === null`.
 */
export type ProjectKind = 'maven' | 'gradle' | 'cargo' | 'plain';

/** An opened project (`bennu_open_project`) — Maven or Cargo, see {@link ProjectKind}. */
export interface ProjectInfo {
  /** Absolute project root folder (holds the root `pom.xml` / `build.gradle` / `Cargo.toml`). */
  root: string;
  /** Display name (pom `<name>` / Cargo `package.name`, else the folder name). */
  name: string;
  /** Sub-projects: Maven `<modules>` or Cargo workspace members (globs expanded).
   *  Empty for a single-module / single-crate project. */
  modules: string[];
  /** Which manifest governs the root. Absent in an older payload → treat as `maven`. */
  kind: ProjectKind;
  /** Resolved JDK, or `null` when it can't be inferred and no override is set — always
   *  `null` for a Cargo project. */
  jdk: JdkInfo | null;
  /** The detected domain capabilities. All-false for a Cargo project. */
  capabilities: CapabilitySet;
  /** The project's declared source encoding — the pom `sourceEncoding`, else the config
   *  default (e.g. `UTF-8`, `Cp1252`). Shown in the app status bar; an individual file's
   *  decoded encoding (which can differ) rides on the read result / editor footer.
   *  Always `UTF-8` for a Cargo project (Rust source is UTF-8 by definition). */
  source_encoding: string;
}

/** One node of the project file tree (`bennu_project_tree`). Directories carry
 *  `children`; files carry an empty array. `is_dir` distinguishes a not-yet-expanded
 *  directory (empty `children`) from a file. */
/** Name of the node the backend appends to the root when the tree hit its size cap. It is a
 *  stand-in for the entries that were not listed, not a file — mirrors `TRUNCATED_MARKER` in
 *  `build/project/src/tree.rs`. */
export const TREE_TRUNCATED_MARKER = '… tree truncated (too many entries)';

export function isTruncationMarker(node: { name: string; is_dir: boolean }): boolean {
  return !node.is_dir && node.name === TREE_TRUNCATED_MARKER;
}

export interface TreeNode {
  /** Display name (final path segment). */
  name: string;
  /** Absolute path. */
  path: string;
  /** `true` for a directory, `false` for a file. */
  is_dir: boolean;
  /** Children for a directory (empty for a file or a not-yet-expanded dir). */
  children: TreeNode[];
  /** Hidden by the platform's convention (a leading `.`, or the Windows attribute).
   *  Omitted on the wire when false — the overwhelmingly common case. */
  hidden?: boolean;
  /** Ignored by git. The tree **marks** these rather than hiding them: a stale ignored
   *  artifact you cannot see is one you cannot explain. Omitted on the wire when false. */
  ignored?: boolean;
  /** For an XML file, its **root element** — `Context`, `struts`, `beans`. Absent for everything
   *  else, and for an XML that could not be read.
   *
   *  It is on the wire because a name is not evidence: Tomcat's per-application context is
   *  `context.xml` in a `.war` and `<appname>.xml` under `conf/Catalina/localhost`. The root
   *  element is what the file says it is, and it is what the icon is chosen by. */
  root_tag?: string;
  /** A directory with entries the walk did not list (it stopped at the depth asked for), so an empty
   *  `children` means "not fetched yet" rather than "nothing here". Opened, it is fetched with
   *  `projectTree(path, 1)`. Absent (false) for a file, an empty directory, and one that was listed. */
  unloaded?: boolean;
}

/** Result of `bennu_read_file`: the decoded text and the encoding it was decoded
 *  from (Cp1252 is common in the legacy target stack, so the FE is told which won). */
export interface ReadFileResult {
  text: string;
  /** Encoding label, e.g. `UTF-8`, `Cp1252`. */
  encoding: string;
  /** The on-disk state this text came from — see {@link FileStamp}. Hand it back to
   *  {@link import('$lib/ipc/bennu').writeFile} so a save refuses instead of overwriting a
   *  file something else changed meanwhile. */
  stamp: string;
}

/** Result of `bennu_write_file`: the encoding the text was actually encoded with
 *  (the project encoding, or `UTF-8` if that couldn't represent a character). */
export interface WriteResult {
  encoding: string;
  /** The on-disk state just written — the new baseline for the next save's check. */
  stamp: string;
}

/**
 * One file's on-disk fingerprint (`bennu_file_stamps`) — **opaque**: compare stamps for
 * equality, never parse one.
 *
 * A stat, not a content hash, so polling every open tab costs nothing. `stamp` is `''` and
 * `exists` is `false` for a file that is gone — which the caller must treat as "changed"
 * for the purpose of warning, but *not* as a reason to block the save that recreates it.
 */
export interface FileStamp {
  /** Absolute path, echoed back so a batch reply needs no ordering contract. */
  file: string;
  /** The stamp, or `''` when the file is gone / unreadable. */
  stamp: string;
  /** Whether the file exists on disk at all. */
  exists: boolean;
}

/** One completion candidate (`bennu_completion`). Phase 0 returns `[]`. */
export interface CompletionItem {
  /** What the list shows. Also what is inserted when `insert_text` is absent. */
  label: string;
  /** Kind tag for the icon/grouping (`method`, `field`, `class`, `keyword`, …). */
  kind: string;
  /** Optional signature / type detail shown right of the label. */
  detail?: string;
  /** For a type-name completion whose simple name resolves to a SINGLE class: the fully-qualified
   *  name to auto-import on accept (when the auto-import setting is on). Absent for member
   *  completions and ambiguous names. */
  auto_import?: string;

  // ── Fields a language server fills in (absent on the native Java path) ──
  //
  // The distinction between `label` and `insert_text` is load-bearing: `label` is a display
  // string — a server may send `push(…)` or `HashMap (std::collections)` — and inserting it
  // verbatim is how accepting a completion produces code that does not compile.

  /** The text to insert, when it differs from `label`. */
  insert_text?: string;
  /** The byte range this item replaces on accept. Absent → replace the identifier at the caret. */
  replace_start?: number;
  replace_end?: number;
  /** `true` when the provider sent this as a snippet.
   *
   *  Note what it does NOT mean: `insert_text` is plain text either way — the placeholder syntax is
   *  parsed away in the backend, and what is left of it is {@link snippet_stops}. */
  snippet?: boolean;
  /** The snippet's tab stops, as byte ranges into `insert_text`, **in visiting order**.
   *
   *  Visiting order, not source order: the provider's `$0` — where the caret ends up — is already
   *  moved to the end, so a consumer walks the list front to back and needs to know nothing about
   *  the syntax it came from. Empty for a plain completion. */
  snippet_stops?: { start: number; end: number; group?: number }[];
  /** The provider's own relevance ordering — honoured rather than re-sorted alphabetically. */
  sort_text?: string;
  /** What to match the typed prefix against, when it differs from `label`. */
  filter_text?: string;
  /** Documentation for the info panel (markdown). */
  doc?: string;
  /** Edits elsewhere in the buffer that must land with the insertion — for Rust, the `use` line
   *  an auto-imported item needs. Dropping them produces code that does not compile. */
  edits?: SourceEdit[];
  deprecated?: boolean;
  /** The provider marked this as the one to pre-select. */
  preselect?: boolean;
  /** A handle for fetching this item's documentation lazily (`bennu_lsp_resolve_completion`). */
  resolve_id?: number;
  /** The binary name of the type this item COMES FROM — the declaring type for a member, the type
   *  itself for a type name. Absent for a keyword, a local variable or a snippet.
   *
   *  Two jobs, one field. The popup draws it as the item's origin — what tells `List.of` from
   *  `Set.of`, and an inherited method from your own — and it is the handle both the
   *  documentation panel (`bennu_completion_doc`) and the acceptance memory
   *  (`bennu_completion_accepted`) are keyed by. */
  owner?: string;
  /** The parameter list a method row shows beside its name — `(Object obj)`, or `(long, int)` where
   *  the member carries no names. When present, `detail` is the return type alone. */
  signature?: string;
  /** Where a member stands relative to the receiver: declared by it, inherited (a record's implicit
   *  `equals` included), or `java.lang.Object`'s. Absent for anything that is not a member. */
  member_origin?: MemberOrigin;
  /** Modifiers the popup marks on the icon. */
  modifiers?: CompletionModifier[];
}

/** See {@link CompletionItem.member_origin}. */
export type MemberOrigin = 'own' | 'inherited' | 'object';

/** The fixed modifier vocabulary of {@link CompletionItem.modifiers}. */
export type CompletionModifier = 'static' | 'abstract' | 'final';

/** A plain text edit: replace `[start, end)` of `file` with `new_text`. Byte offsets, applied
 *  through CodeMirror so undo works. */
export interface SourceEdit {
  file: string;
  start: number;
  end: number;
  new_text: string;
}

/**
 * Severity of a {@link Diagnostic}.
 *
 * `weak` sits between "this is wrong" and "this is a note": a **style** finding — true, but not a
 * defect — which is what a naming-convention violation is. It is its own level because a project
 * that adopts a convention gets one finding per offending declaration, and mixing thousands of
 * those in with genuine compile errors would devalue both. CodeMirror has no such level, so the
 * editor maps it onto the softest one it has (see `cmSeverity` in `BennuEditor`); the Problems
 * panel groups it on its own.
 */
export type DiagnosticSeverity = 'error' | 'warning' | 'weak' | 'info' | 'hint';

/** One diagnostic (`bennu_diagnostics`). `start`/`end` are **UTF-8 byte offsets**
 *  into the file source (the editor maps them to CM lint spans). Phase 0 returns []. */
export interface Diagnostic {
  message: string;
  severity: DiagnosticSeverity;
  /** Stable kind slug from the emitting check's `CheckId` (e.g. `"unknown-member"`), for grouping,
   *  suppression or quick-fixes keyed by kind. Empty for diagnostics not yet on the typed catalog. */
  code?: string;
  start: number;
  end: number;
}

// ── build / run (docs §4 "il fondo") ──────────────────────────────────────────

/** A structured build diagnostic parsed from `javac`/`mvn` output (`bennu_build`).
 *  Unlike the editor {@link Diagnostic} (byte offsets over a buffer), a compiler
 *  reports `file:line:col` with no buffer context, so this carries the file + 1-based
 *  line/col. The FE opens `file` and highlights `line:col`. */
export interface BuildDiagnostic {
  /** Offending file (as the compiler emitted it), or `null` when the line had none. */
  file: string | null;
  /** 1-based line, or `null`. */
  line: number | null;
  /** 1-based column, or `null`. */
  col: number | null;
  /** `error` | `warning` | `note`. */
  severity: string;
  message: string;
}

/** Result of `bennu_build`: the parsed diagnostics + which tool ran and whether it
 *  succeeded. The raw log arrives as `arbor://bennu/build-output` events (not inline). */
export interface BuildResult {
  /** The tool that ran: `mvn` or the `javac` fallback. */
  tool: string;
  /** Whether the compile process exited 0. */
  ok: boolean;
  diagnostics: BuildDiagnostic[];
}

/** One thing a Patina build reports (`bennu_patina_build`). Like {@link BuildDiagnostic} it has a 1-based line/col so the
 *  Build panel and the editor can open the file; it also says where the problem came from. */
export interface PatinaBuildDiagnostic {
  /** `error` | `warning` | `note`. */
  severity: string;
  /** Who found it: `checker`, `compiler`, `dependency` or `build`. */
  origin: string;
  /** A stable code: `check.not_mut`, `compile.unsupported`, `build.dependency_not_found`… */
  code: string;
  file: string | null;
  /** 1-based, when the file could be read and the report had a span. */
  line: number | null;
  col: number | null;
  /** Byte span in the file, when the report had one. */
  start: number | null;
  end: number | null;
  message: string;
}

/** A type that crosses the host boundary and is saved or carried by field name. */
export interface PatinaBuildSchema {
  /** The path of the type: `mymod::main::Charge`. */
  name: string;
  /** `state`, `state(per_player)`, `event`, `intent`… */
  kind: string;
}

/** What a Patina build found (`bennu_patina_build`): the real compiler's report on the whole mod. Nothing is produced —
 *  a mod is compiled from sources at every load. The readable form of the same report streams as `build-output`. */
export interface PatinaBuildReport {
  ok: boolean;
  /** The mod's id from its `manifest.ron`. */
  mod_id: string;
  /** The mod folder that was built (the one with the manifest). */
  mod_root: string;
  diagnostics: PatinaBuildDiagnostic[];
  files: number;
  functions: number;
  entries: number;
  /** One per entry: `hook voriz::events::StepOn`, `command heal`… */
  entry_list: string[];
  schemas: number;
  schema_list: PatinaBuildSchema[];
  /** The capabilities the compiled functions use (what the manifest has to declare). */
  capabilities: string[];
  /** The host functions the module imports, by path. */
  imports: string[];
  /** The mods this one depends on that were found, each `id @ folder`. */
  dependencies: string[];
  warnings: string[];
  elapsed_ms: number;
  /** `3 file(s), 12 function(s), 1 entry, 2 schema(s) in 38 ms`. */
  summary: string;
}

/** Per-file timing + counts from a project-wide validation (`bennu_validate_project`). */
export interface FileValidationStat {
  /** Absolute path (forward slashes) of the validated file. */
  file: string;
  /** Milliseconds spent validating it. */
  ms: number;
  /** Number of `error`-severity diagnostics. */
  errors: number;
  /** Number of `warning`-severity diagnostics. */
  warnings: number;
}

/** The diagnostics of one file (byte offsets over its on-disk content). */
export interface FileDiagnostics {
  file: string;
  diagnostics: Diagnostic[];
}

/** Result of `bennu_validate_project` — the whole-project "validation without compiling" with
 *  timing statistics (the compile-time proxy) + diagnostics grouped by file. Aggregates cover every
 *  file; `files` is the slowest-first, capped detail table. */
export interface ProjectValidationResult {
  total_files: number;
  total_ms: number;
  avg_ms: number;
  max_ms: number;
  max_file: string | null;
  total_diagnostics: number;
  error_count: number;
  warning_count: number;
  files: FileValidationStat[];
  diagnostics: FileDiagnostics[];
}

/** Result of `bennu_run`: the id correlating the `arbor://bennu/run-output` /
 *  `arbor://bennu/run-exit` event stream, plus what was actually launched. */
export interface RunHandle {
  run_id: string;
  main_class: string;
  /** The spawned command line, quoted for pasting, with the classpath summarised. Comes
   *  from the backend because only it knows which `java` and which resolved classpath. */
  command: string;
  /** The directory the child was started in. */
  working_dir: string;
}

/** One class declaring `public static void main(String[])`, from `bennu_main_classes` —
 *  what the run-config editor offers instead of asking you to type an FQCN. */
export interface MainClassEntry {
  fqcn: string;
  source_file: string | null;
  /** The Maven module it lives in, relative to the root; null on a single-module project. */
  module: string | null;
  /** The declaring type carries `@SpringBootApplication` — this is a Boot entry point. */
  spring_boot: boolean;
}

/** One `key=value` environment row of a persisted run configuration. */
export interface RunConfigEnvVar {
  key: string;
  value: string;
}

/** A persisted run configuration — the wire shape of a `[[bennu.run.configs]]` entry.
 *  snake_case because it crosses the seam; the store's {@link RunConfig} is its camelCase
 *  twin, and `run-config.svelte.ts` owns the one conversion between them. */
export interface RunConfigDto {
  id: string;
  name: string;
  /** `"application"` | `"springboot"` | `"junit"` | `"cargo"` — the category. A string, not a
   *  union, because the wire may carry a kind this build has never heard of (see the Rust
   *  contract). */
  kind: string;
  /** Which part of the project this is for. Maven: the module directory relative to the root.
   *  Cargo: the crate NAME, because that is what `-p` takes. Empty = the root / the workspace. */
  module: string;
  main_class: string;
  program_args: string;
  vm_args: string;
  working_dir: string;
  env: RunConfigEnvVar[];
  /** junit only — `"all"` | `"module"` | `"class"`. */
  test_scope: string;
  /** junit only — the module directory or class selector `test_scope` names. */
  test_target: string;
  /** Hold the VM before `main` when launched under the debugger. */
  debug_suspend?: boolean;
  /** Maven scopes on the run classpath: `"runtime"` (default), `"compile"`, `"test"`, or `""`
   *  for every scope. */
  classpath_scope?: string;
  /** springboot only — the active profiles, comma-separated as Spring spells them. */
  profiles?: string;

  // ── cargo only — the fields of the backend's `Invocation`. Optional: a file written before
  // the Cargo kind existed has none of them, and a hand-edited one may have some.
  cargo_command?: string;
  cargo_target_kind?: string;
  cargo_target?: string;
  cargo_features?: string;
  cargo_all_features?: boolean;
  cargo_no_default_features?: boolean;
  cargo_release?: boolean;
  cargo_profile?: string;
  cargo_workspace?: boolean;
  /** Extra cargo flags, BEFORE the `--`. `program_args` goes after it. */
  cargo_args?: string;
  /** `script` only — absolute path of the `.sh` / `.bat` / `.cmd` / `.ps1` to run. */
  script_file?: string;
  /** `script` only — `"bash"` | `"zsh"` | `"sh"` | `"pwsh"` | `"powershell"` | `"cmd"`; empty =
   *  from the file's extension. */
  script_shell?: string;
  /** A `.env` file read at launch and merged under `env`. */
  env_file?: string;
  /** `attach` only — the JDWP port of the JVM to attach to, on loopback. Empty = 5005. */
  attach_port?: string;
  /** `tomcat` only — the server, its deployment and the resources of its context. */
  tomcat?: TomcatRunConfigDto;
}

/** One JNDI resource of a generated Tomcat `context.xml`. A `secret` password is never in here:
 *  it lives outside the repository and the form only knows whether one is stored. */
export interface TomcatResourceDto {
  id: string;
  /** `"datasource"` | `"env"` | `"param"`. */
  kind: string;
  name: string;
  driver: string;
  url: string;
  user: string;
  /** `"secret"` | `"clear"`. */
  password_mode: string;
  /** Only meaningful when `password_mode` is `"clear"`. */
  password: string;
  max_total: number;
  max_idle: number;
  max_wait_ms: number;
  validation_query: string;
  test_on_borrow: boolean;
  /** The Picus connection this data source came from or is tested with (`''` = none). */
  picus_connection: string;
  value_type: string;
  value: string;
  allow_override: boolean;
}

/** The Tomcat half of a `tomcat` run configuration — wire shape of `TomcatRunConfig`. */
export interface TomcatRunConfigDto {
  home: string;
  http_port: number;
  shutdown_port: number;
  context_path: string;
  /** `"live"` | `"external"`. */
  deploy: string;
  doc_base: string;
  reloadable: boolean;
  jvm_args: string;
  open_browser: boolean;
  base_dir: string;
  install_dir: string;
  /** `"guided"` | `"raw"`. */
  context_mode: string;
  context_raw: string;
  resources: TomcatResourceDto[];
  /** Jars and folders of jars copied into the server's `lib/` at launch. */
  lib_paths: string[];
}

/** The per-repo run-config bundle stored in `<root>/.arbor/config.toml`. */
export interface RunConfigSetDto {
  configs: RunConfigDto[];
  active_id: string | null;
}

// ── navigation / tools ─────────────────────────────────────────────────────────

/** One project class (`bennu_class_index`) — powers Go to Class (Ctrl+N). */
export interface ClassEntry {
  /** Dotted fully-qualified class name (`com.acme.Order`). */
  fqcn: string;
  /** Simple name (`Order`). */
  simple: string;
  /** Absolute path (forward slashes) of the declaring file. */
  file: string;
  /** 1-based line of the type declaration. */
  line: number;
  /** Type-kind slug: `class` | `interface` | `enum` | `record` | `annotation` (`''` if unknown) —
   *  drives the file-tree + navigator kind icon. */
  kind: string;
}

/** Index statistics (`bennu_index_stats`) — powers the index inspector. */
export interface IndexStats {
  /** Project types indexed (0 until the first build lands). */
  types: number;
  /** Project members (methods + fields) indexed. */
  members: number;
  /** Resolved JDK language level. */
  jdk_version: string;
  /** Dependency jars on the classpath (not tracked yet → 0). */
  jar_count: number;
  /** Struts actions in the config graph (0 with no web config). */
  actions: number;
  /** Spring beans in the config graph. */
  beans: number;
  /** Config-graph relations (edges). */
  relations: number;
  /** Distinct type names completion can offer — the JDK's, every resolved dependency jar's and the
   *  project's own. Tells "completion isn't offering my library classes" apart from "the library
   *  classes were never loaded", which look identical from the popup. */
  type_names: number;
  /** Whether **the engine that serves this project** can answer. On a Cargo root that is the
   *  language server, not the Java index — which has nothing to build there and so said `false`
   *  for ever. */
  ready: boolean;
  /** What answers questions here: `bennu-index`, or a language server's name and state. Empty on
   *  the editor's own poll, which already knows what it opened; filled for the agent surface,
   *  where the zero counters above would otherwise read as "not built yet". */
  engine?: string;
  /** Which resolver the Java index has installed. `failed` means the build ended without one and
   *  only syntax checks run — distinct from `building`, which it used to be indistinguishable from.
   *  Empty when no project is open at the root. */
  provider_stage?: '' | 'building' | 'failed' | 'project' | 'dependencies';
}

/** One match of `bennu_find_in_files` — a single line hit in a project file,
 *  rendered as a row in the Find-in-project modal. */
export interface FindHit {
  /** Absolute path (forward slashes) of the file the match is in. */
  file: string;
  /** 1-based line of the match. */
  line: number;
  /** 1-based column where the match starts (used for the goto + highlight). */
  col: number;
  /** The full source line (trimmed/capped by the BE), for the preview row. */
  preview: string;
  /** The dependency jar a **library class** hit came from — `file` is then that class's view (its
   *  sources or decompiled stub) in the read-only cache. Absent for a project file, and for a jar
   *  resource, whose `file` is `<jar>!/<entry>`. */
  artifact?: string;
}

/** One TODO/FIXME marker (`bennu_todos`) — powers the TODO tool window. */
export interface TodoItem {
  /** Absolute path (forward slashes). */
  file: string;
  /** 1-based line. */
  line: number;
  /** Marker kind: `TODO` | `FIXME` | `XXX` | `HACK`. */
  kind: string;
  /** The comment text after the marker (trimmed, capped). */
  text: string;
}
