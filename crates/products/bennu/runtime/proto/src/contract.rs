//! The Phase-0 wire types.
//!
//! One module for the whole contract — small enough that splitting per-method
//! would just scatter it. Each type is `Serialize + Deserialize` so it round-trips
//! across the framed-stdio boundary and (symmetrically) can be decoded by the FE.
//!
//! Naming note: the *method* names are snake_case (`bennu_open_project`, …) and
//! live on the `bennu-be` handlers; the *types* here are the payloads those methods
//! carry.

use serde::{Deserialize, Serialize};

// ── capabilities ─────────────────────────────────────────────────────────────

/// The domain capabilities Bennu detected for a project (Spike D ruleset). The FE
/// reads this to decide which panels / resolvers to surface; the backend reads the
/// same bitset to gate which index sources it even builds.
///
/// Wire shape: a flat object of booleans (one per capability) plus the raw
/// [`CapabilityHit`] evidence, so the FE can show *why* a capability is on. The
/// canonical bitset + detector live in `bennu-project`; this is only the
/// serialized view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilitySet {
    /// Struts2 / XWork XML action config (`struts.xml`, `*-struts-plugin.xml`).
    pub struts_xml_config: bool,
    /// Struts2 convention plugin (annotation-driven routing).
    pub struts_convention: bool,
    /// JSP taglib / TLD usage (`*.tld` under `WEB-INF`, `web.xml` `<taglib>`).
    pub jsp_taglib_tld: bool,
    /// The project has JSP views at all (`*.jsp` / `*.jspf` / `*.tag`). Weaker than
    /// [`Self::jsp_taglib_tld`] — a page with no taglib still counts — and what the JSP-only
    /// tooling (the Forms inspector, the Tomcat deploy) is gated on: a service module with no
    /// pages should not be offered a tool that can only ever be empty there.
    pub jsp_views: bool,
    /// OGNL value-stack expressions (`%{…}`), follows `struts_xml_config`.
    pub ognl_value_stack: bool,
    /// Apache Tiles view composition (`tiles.xml`, `struts2-tiles-plugin`).
    pub tiles_views: bool,
    /// Spring DI wired by XML (`spring-beans`, root `<beans>`).
    pub spring_xml_di: bool,
    /// Spring DI wired by annotations (`<context:component-scan>`, `@Service`).
    pub spring_annotation_di: bool,
    /// Spring Data repositories (`spring-data-*`, `JpaRepository`).
    pub spring_data_repo: bool,
    /// JPA / Hibernate ORM (`hibernate-core`, `persistence.xml`, `@Entity`).
    pub jpa_hibernate: bool,
    /// MyBatis mappers (`mybatis`, `*Mapper.xml`).
    pub mybatis_mapper: bool,
    /// Plain JDBC-DAO persistence (`spring-jdbc` / JDBC driver + source hit).
    pub jdbc_dao: bool,
    /// Project Lombok (`org.projectlombok:lombok`, `@Data`).
    pub lombok: bool,
    /// **Jakarta / Java Bean Validation** — `jakarta.validation` or `javax.validation` on the
    /// classpath, a `META-INF/validation.xml`, a `ValidationMessages.properties`, or constraint
    /// annotations in the sources.
    ///
    /// Its own capability rather than a corner of Spring or JPA because the thing that goes wrong
    /// is its own: a constraint's `message` is resolved against a bundle **the validator chooses**,
    /// which is not the bundle the rest of the application reads, and a key it cannot find is
    /// rendered to the user verbatim. Neither Spring nor JPA has an opinion about that file.
    #[serde(default)]
    pub bean_validation: bool,
    /// **Scheduled work** — `@Scheduled` / `@EnableScheduling` in the sources, a Quartz dependency,
    /// or `<task:annotation-driven>`.
    ///
    /// Its own capability because its failure mode is its own: a job that never runs raises
    /// nothing, logs nothing and looks exactly like a job that ran and had nothing to do.
    #[serde(default)]
    pub scheduling: bool,
    /// **Jackson** — `com.fasterxml.jackson` on the classpath, or `@Json*` in the sources.
    ///
    /// What goes wrong here is absence: a field with no accessor is simply missing from the
    /// payload, and the first person to notice is on the other side of an HTTP call.
    #[serde(default)]
    pub jackson: bool,
    /// **MapStruct** — `org.mapstruct` on the classpath, or imported in the sources.
    ///
    /// A mapper's whole contract is written in annotation strings (`@Mapping(target = "zip",
    /// source = "address.zipCode")`) that the compiler checks only when the annotation processor
    /// runs, and a property nobody maps is a warning at the bottom of a build log.
    #[serde(default)]
    pub mapstruct: bool,
    /// **Mockito** — a `mockito-*` artifact, Spring Boot's test starter, or `org.mockito` in the
    /// sources.
    ///
    /// Its failures are thrown by the test that misuses it, at run time, with a message about the
    /// test *after* the one that is wrong: an unfinished stubbing, matchers mixed with raw values,
    /// `@Mock` fields nothing initialises.
    #[serde(default)]
    pub mockito: bool,
    /// **AssertJ** — `assertj-core`, Spring Boot's test starter, or `org.assertj` in the sources.
    ///
    /// The assertion that asserts nothing compiles and passes: `assertThat(x);` is a statement.
    #[serde(default)]
    pub assertj: bool,
    /// **Jakarta EE / Java EE** — the platform API, CDI, EJB or a CDI container on the classpath;
    /// `jakarta.enterprise` / `javax.ejb` / `@WebServlet` in the sources.
    ///
    /// Not [`Self::bean_validation`], which is one specification of the platform with its own
    /// failure mode: this is the container that wires beans, and an injection point it cannot
    /// satisfy is a deployment that does not start.
    #[serde(default)]
    pub jakarta_ee: bool,
    /// **JAX-RS** — `jakarta.ws.rs` / `javax.ws.rs`, Jersey, RESTEasy or CXF.
    ///
    /// Routes written as `@Path` on a class joined with `@Path` on a method — the same split as
    /// Spring's mappings, and the same reason a URL appears nowhere in the source as one string.
    #[serde(default)]
    pub jaxrs: bool,
    /// Entando / jAPS platform (`org.entando.*` / `com.agiletec.*`, `<wp:*>`).
    pub entando_japs: bool,
    /// The **fulcrum engine's i18n convention**: an `i18n/` directory holding a `languages.toml`,
    /// with the translations in `<lang>/<category>.toml` beside it.
    ///
    /// Detected from the layout rather than from a dependency, and deliberately: the tooling is
    /// useful on a project that only *authors* content — a `.ron` tree plus its bundles, with the
    /// engine nowhere in its own manifest — and the layout is what the engine itself keys on.
    pub fulcrum_i18n: bool,
    /// **Bevy ECS.** Detected from the Cargo manifest — a `bevy` (or `bevy_*`) dependency anywhere
    /// in the workspace — and corroborated by the source shape (`#[derive(Component)]`,
    /// `add_systems`).
    ///
    /// A dependency rather than a layout, unlike [`Self::fulcrum_i18n`]: a project cannot declare a
    /// component without the crate that defines the trait, so the manifest is the strong signal and
    /// the sources are the confirming one.
    pub bevy: bool,
    /// The evidence behind each active capability — the signals that tripped it,
    /// so the FE can explain the classification (and mark provisional / C-only ones).
    pub hits: Vec<CapabilityHit>,
}

/// One piece of evidence that activated (or provisionally activated) a capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityHit {
    /// The capability this evidence supports, as the snake_case field name above
    /// (e.g. `"struts_xml_config"`).
    pub capability: String,
    /// Signal tier: `"A"` = dependency coordinate (strongest), `"B"` = config-file
    /// presence, `"C"` = source pattern (corroborating; C-only = provisional).
    pub tier: String,
    /// Human-readable evidence, e.g. `"dependency org.apache.struts:struts2-core"`
    /// or `"file WEB-INF/struts.xml"`.
    pub detail: String,
}

// ── open_project ─────────────────────────────────────────────────────────────

/// Which build system a project root is governed by — the one fact that decides
/// how much of Bennu applies to it.
///
/// Not an "ecosystem" flag with a dozen future members: it is the **manifest** that
/// was found, and every consumer branches on it for one reason only. A Maven root
/// gets the whole Java stack (symbol index, capability detection, JDK resolution,
/// validation); a Cargo root gets the editor — tree, find-in-files, go-to-file,
/// highlighting — and nothing that would need a Java index to be true. Keeping the
/// distinction in the contract (rather than "is `jdk` null?") means the FE hides
/// Java-only affordances instead of showing them empty.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectKind {
    /// A Maven project — the root holds `pom.xml`. The full Java model applies.
    #[default]
    Maven,
    /// A Gradle build — the root holds `settings.gradle[.kts]` or `build.gradle[.kts]`. The same Java
    /// model as Maven: the build scripts are read where a pom would be.
    Gradle,
    /// A Cargo project — the root holds `Cargo.toml`. Editor-only: no symbol index,
    /// no capability detection, no JDK.
    Cargo,
    /// A folder with no manifest Bennu models — a set of SQL scripts, a Node/Angular tree,
    /// anything else. Editor-only, like Cargo, and with the default encoding.
    Plain,
}

impl ProjectKind {
    /// `true` for the kind that carries the Java analysis (index, capabilities, JDK).
    pub fn is_java(self) -> bool {
        matches!(self, ProjectKind::Maven | ProjectKind::Gradle)
    }
}

/// Result of `bennu_open_project` — the resolved project model the FE needs to
/// render the workspace header + gate its panels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// Absolute path to the project root (the directory holding the root manifest —
    /// `pom.xml` or `Cargo.toml`, see [`kind`](Self::kind)).
    pub root: String,
    /// Display name (the pom `<name>` / Cargo `package.name`, else the dir name).
    pub name: String,
    /// The sub-projects: Maven `<modules>`, or the Cargo workspace members (globs
    /// expanded). Empty for a single-module / single-crate project.
    pub modules: Vec<String>,
    /// Which manifest governs the root — decides how much of the Java model applies.
    /// `#[serde(default)]` → an older payload without the field reads as `Maven`,
    /// which is what every project was before Cargo roots existed.
    #[serde(default)]
    pub kind: ProjectKind,
    /// The resolved JDK for the project (from the pom, overridable). `None` when it
    /// can't be inferred and no override is set — and always `None` for a Cargo root.
    pub jdk: Option<JdkInfo>,
    /// The detected domain capabilities (Spike D ruleset). Empty for a Cargo root:
    /// every rule is a statement about a Java stack.
    pub capabilities: CapabilitySet,
    /// The project's declared source encoding — the pom `project.build.sourceEncoding`,
    /// else the config default (e.g. `UTF-8`, `Cp1252`). This is the *project* label the
    /// status bar shows; an individual file's decoded encoding (which can differ via a
    /// per-file override or a recovered mislabel) rides on the per-file read result.
    /// Always `UTF-8` for a Cargo root — Rust source is UTF-8 by language definition.
    pub source_encoding: String,
}

/// The JDK Bennu will resolve classpath sources against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JdkInfo {
    /// The Java language level as declared, e.g. `"1.8"` / `"8"` / `"17"`.
    pub version: String,
    /// Where the version came from: `"maven.compiler.source"`,
    /// `"maven.compiler.target"`, `"compiler-plugin"`, `"toolchains"`,
    /// `"override"`, or `"default"`.
    pub source: String,
}

// ── project_tree ─────────────────────────────────────────────────────────────

/// A node in the project file tree returned by `bennu_project_tree`. Directories
/// carry `children`; files carry none. Lazy-friendly: a directory may be returned
/// with an empty `children` and `unloaded = true` so the FE fetches it on demand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeNode {
    /// The node's own name (the final path segment).
    pub name: String,
    /// Absolute path to the node.
    pub path: String,
    /// `true` for a directory, `false` for a file.
    pub is_dir: bool,
    /// Children for a directory (empty for a file, or for a not-yet-expanded dir).
    pub children: Vec<TreeNode>,
    /// Whether the entry is **hidden** by its platform's convention (a leading `.`).
    ///
    /// Answered here rather than left to the FE's `name.startsWith('.')` because
    /// "hidden" is a property of the filesystem, not of the string: on Windows it is a
    /// file attribute and nothing about the name says so. One node, one place that
    /// decides what its status is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Whether **git ignores** the entry (see `crate::ignored`). Marked, never hidden:
    /// a tree that omits ignored files omits the answer to "why is this stale artifact
    /// still being picked up".
    #[serde(default, skip_serializing_if = "is_false")]
    pub ignored: bool,
    /// A directory that has entries the tree did **not** list, because the walk stopped at the depth the caller
    /// asked for. Without it an unlisted directory and an empty one both answer `children: []`; with it the
    /// frontend draws the first as openable and fetches its children when it is opened.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unloaded: bool,
    /// For an XML file, the name of its **root element** — `Context`, `struts`, `beans`. Empty
    /// for everything else, and for an XML that could not be read.
    ///
    /// It is here because a name is not evidence. Tomcat's per-application context file is
    /// `context.xml` in a `.war` and `<appname>.xml` under `conf/Catalina/localhost`; a Struts
    /// module configuration is called whatever the `struts.configuration.files` constant says. The
    /// root element is what the file says it is, and it is the only thing that is true of both
    /// spellings.
    ///
    /// Skipped when empty like the two flags above: a tree is thousands of nodes and almost none
    /// of them are XML.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root_tag: String,
}

/// `skip_serializing_if` for the two status flags: a tree is thousands of nodes and
/// the overwhelming majority are neither hidden nor ignored, so the common node stays
/// exactly the three fields it has always been on the wire.
fn is_false(b: &bool) -> bool {
    !*b
}

// ── read_file ────────────────────────────────────────────────────────────────

/// Result of `bennu_read_file` — the decoded text plus the encoding it was decoded
/// from. Bennu decodes in the project's declared encoding (Cp1252 is common in the
/// legacy target stack), not blindly UTF-8, so the FE must be told which one won.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileContents {
    /// The decoded file text (always valid UTF-8 on the wire).
    pub text: String,
    /// The encoding the bytes were decoded from, e.g. `"UTF-8"`, `"Cp1252"`.
    pub encoding: String,
    /// The on-disk [stamp](FileStamp) this text was read from. Hand it back to
    /// `bennu_write_file` as `expect_stamp` and the save refuses rather than
    /// overwriting a file something else changed meanwhile.
    ///
    /// `#[serde(default)]` so an older payload without it still deserializes — an empty
    /// stamp means "unknown", which disables the check rather than failing the save.
    #[serde(default)]
    pub stamp: String,
    /// How many lines the **whole file** has, whatever slice of it `text` is.
    ///
    /// Always present, so a partial read is never mistaken for a complete one — which is the
    /// failure mode a range invites, and the one that would make a caller conclude something is
    /// absent from a file it only read a fifth of.
    #[serde(default)]
    pub total_lines: u32,
    /// The 1-based line `text` starts at. `0` or `1` mean the start of the file.
    #[serde(default)]
    pub from_line: u32,
}

/// A cheap fingerprint of a file's on-disk state: `"<mtime_nanos>:<len>"`, or `""` when
/// the file is absent or its metadata is unreadable.
///
/// Deliberately **not** a content hash. It exists to be taken often — every open tab,
/// every time the window regains focus — and stat'ing a handful of paths costs nothing
/// while reading and decoding them would be real I/O on a legacy tree of large JSPs. The
/// residual blind spot (a rewrite that preserves both the nanosecond mtime and the byte
/// length) is not a case worth paying for, and it is the same trade every editor makes.
///
/// An opaque token to its consumers: the FE compares stamps for equality and never parses
/// one, so the format can change without touching the other side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    /// Absolute path the stamp is for (echoed back so a batch reply needs no ordering
    /// contract with its request).
    pub file: String,
    /// The stamp, or `""` when the file is gone / unreadable.
    pub stamp: String,
    /// Whether the file exists at all. Distinguishes "deleted under us" from "changed",
    /// which the FE resolves differently: a vanished file must not block the save that
    /// would recreate it.
    pub exists: bool,
}

/// The **machine-readable** prefix of the error `bennu_write_file` returns when the file
/// changed on disk since the caller read it.
///
/// Error strings are the contract across the RPC seam (they cross it as `Display`), so the
/// one error a caller has to *branch* on carries a stable prefix instead of prose the FE
/// would have to pattern-match. Everything after it is human-readable detail.
pub const ERR_EXTERNALLY_MODIFIED: &str = "bennu:externally-modified";

// ── completion / diagnostics (Phase-0 stubs) ─────────────────────────────────

/// A single completion candidate returned by `bennu_completion`.
///
/// One shape for every language, which is the whole point of the provider seam: the native
/// Java engine fills in the first four fields and the auto-import hint, a language server
/// fills in the rest. Everything past `auto_import` is `#[serde(default)]`, so the Java path
/// is unchanged and the frontend has one code path that honours whatever is present.
///
/// The distinction between `label` and `insert_text` is load-bearing. `label` is a **display**
/// string — a server may send `push(…)` or `HashMap (std::collections)` — and inserting it
/// verbatim is how accepting a completion produces text that does not compile. When
/// `insert_text` is present it is what goes in the buffer; `label` is only what the list shows.
///
/// `Default` is derived so a producer that only has something to say about `label` / `kind` /
/// `detail` can write `..Default::default()` instead of eleven `None`s — and so that growing the
/// struct again does not touch every construction site in the workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionItem {
    /// What the list shows. Also what is inserted when `insert_text` is absent.
    pub label: String,
    /// Kind tag, e.g. `"method"` / `"field"` / `"class"` / `"keyword"`.
    pub kind: String,
    /// Optional right-aligned detail (a signature, a type).
    pub detail: Option<String>,
    /// When set, the fully-qualified name to **auto-import** on accept (a type-name completion whose
    /// simple name resolves to a SINGLE importable class). The FE, when auto-import is enabled, adds
    /// the `import` line alongside inserting the label. `None` for member completions and ambiguous
    /// names. `#[serde(default)]` so an older payload without the field still deserializes.
    #[serde(default)]
    pub auto_import: Option<String>,
    /// The text to insert, when it differs from `label`.
    #[serde(default)]
    pub insert_text: Option<String>,
    /// The byte range in the requested buffer that accepting this item replaces, when the
    /// provider specified one. Absent → the FE replaces the identifier under the caret.
    #[serde(default)]
    pub replace_start: Option<usize>,
    #[serde(default)]
    pub replace_end: Option<usize>,
    /// `true` when the provider sent this as a snippet.
    ///
    /// Note what it does **not** mean: `insert_text` is plain text either way — the placeholder
    /// syntax is parsed away in the backend, and what is left of it is
    /// [`CompletionItem::snippet_stops`]. A consumer that ignores both still inserts something
    /// sensible rather than `${1:value}`.
    #[serde(default)]
    pub snippet: bool,
    /// The tab stops of a snippet, as byte ranges into `insert_text`, **in visiting order**.
    ///
    /// Visiting order and not source order: the provider's `$0` — where the caret ends up — sorts
    /// last however it was numbered, so a consumer walks this list front to back and needs to know
    /// nothing about the syntax it came from.
    ///
    /// Empty for a plain completion, and empty for a snippet whose body had no placeholders.
    #[serde(default)]
    pub snippet_stops: Vec<SnippetStop>,
    /// The provider's own relevance ordering, when it has one. Honoured rather than
    /// re-sorted: it is how a language server puts the field you want above the forty trait
    /// methods that also match.
    #[serde(default)]
    pub sort_text: Option<String>,
    /// What to match the typed prefix against, when it differs from `label`.
    #[serde(default)]
    pub filter_text: Option<String>,
    /// Documentation for the info panel, as markdown.
    #[serde(default)]
    pub doc: Option<String>,
    /// Edits elsewhere in the buffer that must be applied together with the insertion — for
    /// Rust, the `use` line an auto-imported item needs. Dropping them produces code that
    /// does not compile.
    #[serde(default)]
    pub edits: Vec<crate::lsp::SourceEdit>,
    #[serde(default)]
    pub deprecated: bool,
    /// The provider marked this as the one to pre-select.
    #[serde(default)]
    pub preselect: bool,
    /// A handle for asking the provider to fill in this item's documentation
    /// (`bennu_lsp_resolve_completion`). Language servers answer a completion list without
    /// docs and fill them in for one item at a time; `None` means there is nothing more to
    /// fetch.
    #[serde(default)]
    pub resolve_id: Option<usize>,
    /// The binary name of the type this item **comes from** — the declaring type for a member,
    /// the type itself for a type name. `None` when the item has no owner to speak of (a
    /// keyword, a local variable, a snippet).
    ///
    /// It answers two questions with one field, which is why it is worth the wire. The popup
    /// draws it as the item's origin — the thing that tells `List.of` from `Set.of`, and an
    /// inherited method from your own. And it is the handle the documentation is fetched by
    /// (`bennu_completion_doc`): resolving the Javadoc of four hundred candidates eagerly is
    /// four hundred archive reads for the one row that gets highlighted.
    #[serde(default)]
    pub owner: Option<String>,
    /// The parameter list a method row shows beside its name — `(Object obj)`, or `(long, int)`
    /// where the member carries no names (a class file compiled without `-parameters`).
    ///
    /// When it is present, [`CompletionItem::detail`] is the **return type** alone: the row reads
    /// `equals(Object obj)` on the left and `boolean` on the right, the way IntelliJ draws it. The
    /// two halves travel apart so the popup can lay them out rather than split a string. `None` for
    /// anything that is not a method, and for every provider that does not send it — whose `detail`
    /// keeps meaning whatever it meant.
    #[serde(default)]
    pub signature: Option<String>,
    /// Where a member stands relative to the receiver it was offered on — see [`MemberOrigin`].
    /// `None` for an item that is not a member of anything (a keyword, a local, a type name).
    #[serde(default)]
    pub member_origin: Option<MemberOrigin>,
    /// The modifiers the popup marks on the icon, from the fixed vocabulary `"static"`,
    /// `"abstract"`, `"final"`. Empty when there is nothing to mark, or nothing is known.
    #[serde(default)]
    pub modifiers: Vec<String>,
}

/// How near a completed member is to the receiver it was offered on — the question both the order
/// and the look of a member list turn on.
///
/// Ordered worst to best, so `max` is the nearer of two. It is its own key and not one more term in
/// a score: after `route.` the members `ServiceRoute` declares are what is reached for nine times in
/// ten, and a weighted term let a habit or a use count lift `hashCode` above them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberOrigin {
    /// Declared by `java.lang.Object` — offered on every receiver, wanted almost never.
    Object,
    /// Declared by a supertype, or implicit on the receiver itself: a record's `equals`, `hashCode`
    /// and `toString` are written by the compiler, not by the author, and read as inherited.
    Inherited,
    /// Declared by the receiver's own type.
    Own,
}

/// The severities a [`Diagnostic`] may carry, as the strings that ride on the wire.
///
/// [`WEAK`] is the level between "this is wrong" and "this is a note": a **style** finding, true
/// but not a defect. It exists because a project that adopts a naming convention gets one finding
/// per offending declaration — thousands, on a legacy tree — and mixing those in with genuine
/// compile errors would devalue both. The editor draws it faintly and the Problems panel groups it
/// on its own; CodeMirror has no such level, so the editor maps it onto the softest one it has.
///
/// [`HINT`] stays what it has always been: spell-check and other suggestions that are not about
/// the code being right or wrong at all.
pub mod severity {
    /// A defect — it will not compile, or it will not work.
    pub const ERROR: &str = "error";
    /// A defect in waiting: legal, and very probably not what was meant.
    pub const WARNING: &str = "warning";
    /// A style finding — true, but not a defect. See the module doc.
    pub const WEAK: &str = "weak";
    /// Informational.
    pub const INFO: &str = "info";
    /// A suggestion about the prose, not the code (spell-check).
    pub const HINT: &str = "hint";
}

/// A single diagnostic returned by `bennu_diagnostics`. Phase 0 returns an empty
/// list; the shape is frozen now so the FE binds against it. Byte offsets, not
/// line/col — the FE maps them against the buffer it already has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// The message shown to the user.
    pub message: String,
    /// Severity — one of the [`severity`] constants.
    pub severity: String,
    /// Stable machine identifier for the KIND of diagnostic (a kebab-case slug like
    /// `"unknown-member"` / `"wrong-type-argument-count"`), from the emitting check's `CheckId`. Lets
    /// the FE/settings group, suppress or re-severity a rule and lets quick-fixes key off the kind.
    /// Empty for diagnostics not yet migrated to the typed catalog. `#[serde(default)]` so an old wire
    /// payload (no `code`) still deserializes.
    #[serde(default)]
    pub code: String,
    /// Start byte offset in the file.
    pub start: usize,
    /// End byte offset (exclusive) in the file.
    pub end: usize,
}

// ── rename (docs §5 #10-12) ──────────────────────────────────────────────────

/// One concrete rename edit: replace `[start, end)` in `file` with `new_text`. Byte
/// offsets (like [`Diagnostic`]) — the FE maps them against the buffer it holds, applies
/// the edit through CodeMirror (so undo works), and can guard on `old` still matching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameEdit {
    /// Absolute path (forward slashes) of the file to edit.
    pub file: String,
    /// Start byte offset.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// The replacement text.
    pub new_text: String,
    /// The exact text currently at `[start, end)` — a stale-buffer guard for the FE.
    pub old: String,
    /// Why this edit exists: `"declaration"` | `"reference"` | `"import"` |
    /// `"spring-bean"` | `"local"`. Drives the preview grouping.
    pub reason: String,
    /// True when the edit is inferred/heuristic (a method use-site where an overload could
    /// collapse). The FE surfaces these for review, never auto-applies as if exact.
    pub inferred: bool,
}

/// The edits for one file (the preview list the FE renders per file, in offset order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameFileEdits {
    /// Absolute path (forward slashes) of the file.
    pub file: String,
    /// The edits in this file, sorted by start offset.
    pub edits: Vec<RenameEdit>,
}

/// Result of `bennu_rename_plan` — the PREVIEW the FE renders before the user confirms.
/// `bennu_rename_apply` returns the same edits flattened (the FE applies them). `None` on
/// the wire (a bare object absent) when the caret isn't renameable or the engine is still
/// building.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenamePreview {
    /// The old identifier under the caret.
    pub old_name: String,
    /// The requested new name.
    pub new_name: String,
    /// A short human label of the target (`"method com.x.Foo.bar()"`, `"local `x`"`, …).
    pub target_label: String,
    /// The edits, grouped by file.
    pub files: Vec<RenameFileEdits>,
    /// Total number of edit sites (across all files).
    pub total_edits: usize,
    /// Whether any edit is `inferred` (the FE nudges review before applying).
    pub has_inferred: bool,
    /// Why this rename must NOT be applied, when it must not be. The edits are still listed —
    /// seeing what it would do is how the reason makes sense — but the FE has to refuse to apply
    /// them, not merely warn. Today: a method overriding a member of a library type.
    #[serde(default)]
    pub blocked: Option<String>,
    /// The file this rename also has to move, if any — see [`RenameFileMove`]. Applied by the FE
    /// AFTER the edits, since the edits are addressed to the old path.
    #[serde(default)]
    pub file_rename: Option<RenameFileMove>,
}

/// Result of `bennu_rename_apply` — the flattened edits, **plus the file move they imply**.
///
/// A struct rather than the bare `Vec<RenameEdit>` this used to be, and the reason is the whole
/// point of the type: the file move was only ever reachable through the *preview*, so the inline
/// rename — the one Shift+F6 actually opens — renamed `Order` to `Invoice` across the project and
/// left the class sitting in `Order.java`. The move is not extra information about the rename; for
/// a public top-level type it is **part of** it, and a caller that applies one half writes code
/// that does not compile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RenameApplyResult {
    /// Every edit, across every file, in no particular order (each carries its own `file`).
    pub edits: Vec<RenameEdit>,
    /// The file this rename also has to move, if any. Applied **after** the edits, since the edits
    /// are addressed to the old path.
    #[serde(default)]
    pub file_rename: Option<RenameFileMove>,
}

/// Result of `bennu_add_parameter_plan` — the same preview a rename shows (every edit grouped by
/// file, with `blocked` and `inferred`), plus what the dialog needs to offer a position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddParameterPreview {
    /// The edits. `old_name` / `new_name` are both the method's name.
    pub preview: RenamePreview,
    /// The parameters the method takes today, each written `Type name` — the positions the new one
    /// can go before.
    pub parameters: Vec<String>,
    /// The method's name.
    #[serde(default)]
    pub method: String,
    /// When the caret is on a call and several signatures take that many arguments: each, written
    /// `name(Type a)`. The dialog asks which; the answer comes back as `overload`.
    #[serde(default)]
    pub overloads: Vec<String>,
    /// The parameter the caret is inside, when it is in a declaration's parameter list.
    #[serde(default)]
    pub caret_parameter: Option<usize>,
}

/// A source file that has to be renamed along with the type it declares.
///
/// Java ties a public top-level type to its filename, so renaming the type without the file leaves
/// code that does not compile. Only ever set when the file is named after the type being renamed —
/// which excludes a nested type, whose file is named after its outer type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameFileMove {
    /// The file's current path.
    pub from: String,
    /// The path it must take — same directory, new basename.
    pub to: String,
}

// ── write_file ───────────────────────────────────────────────────────────────

/// Result of `bennu_write_file` — the encoding the buffer was actually encoded in on
/// save. Bennu writes in the project's resolved encoding (the round-trip inverse of
/// [`FileContents::encoding`]); a char the declared encoding can't represent falls back
/// to UTF-8, so the FE is told which encoding truly landed on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteResult {
    /// The encoding the bytes were written in, e.g. `"UTF-8"`, `"Cp1252"`.
    pub encoding: String,
    /// The on-disk [stamp](FileStamp) of what was just written — the caller stores it as
    /// the new "this is what is on disk" baseline, so its own save never trips the
    /// external-change check on the next one.
    #[serde(default)]
    pub stamp: String,
}

// ── references / find-usages (docs §5 #7) ────────────────────────────────────

/// One resolved use site returned by `bennu_references`. Byte offsets (like
/// [`Diagnostic`] / [`RenameEdit`]) plus 1-based line/col + a trimmed source-line
/// preview, so the FE can both navigate to the span and render a results list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageHit {
    /// Absolute path (forward slashes) of the file the use is in.
    pub file: String,
    /// Start byte offset of the referencing identifier.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// 1-based line of the reference.
    pub line: usize,
    /// 1-based column of the reference.
    pub col: usize,
    /// The trimmed source line text, for the results-list preview.
    pub preview: String,
    /// The member this use was found **through**, when it is not the one asked about.
    ///
    /// A field whose accessors Lombok generates is used as `order.getName()`, never as `name` — so
    /// its uses are real uses of the field, spelled as something else. Saying which member they
    /// came through is the difference between a result list that looks right and one that looks
    /// like a bug. `None` for an ordinary hit.
    #[serde(default)]
    pub via: Option<String>,
}

/// Result of `bennu_references` — the declaration the caret resolved to (as a human
/// label) plus its use sites across the project. `None` on the wire when no project owns
/// the file, its index is still building, or the caret isn't on a referenceable symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsagesResult {
    /// A short human label of the target (`"method com.x.Foo.bar()"`, `"type com.x.Foo"`).
    pub target_label: String,
    /// The resolved use sites across the project.
    pub usages: Vec<UsageHit>,
}

// ── go-to-declaration (Ctrl+Click / Ctrl+B) ──────────────────────────────────

/// Result of `bennu_declaration` — the declaration site the symbol under the caret resolves
/// to (methods / fields / locals / classes), for the FE's go-to-declaration. `None` on the
/// wire (a bare object absent) when no project owns the file, the index is still building,
/// the caret isn't on a resolvable symbol, or the declaration lives in a JDK / dep-jar (no
/// project source to open).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarationTarget {
    /// Absolute path (forward slashes) of the file declaring the symbol — reported the same
    /// way [`UsageHit::file`] is (the FE keys files by forward-slash paths).
    pub file: String,
    /// Start byte offset of the declaration NAME token in `file`.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// 1-based line of the declaration name in `file`.
    pub line: u32,
    /// 1-based column of the declaration name in `file`.
    pub col: u32,
    /// A short human label of the target (`"method com.x.Foo.bar()"`, `"field count"`,
    /// `"class com.x.Order"`, `"local `x`"`).
    pub label: String,
}

// ── JSP page-scoped variable navigation ──────────────────────────────────────

/// Result of `bennu_jsp_nav` — go-to-declaration + find-usages for a JSP **page-scoped
/// variable** (`<c:set var>` / `<s:set var>` / `<c:forEach var>` / `<s:iterator var>` …) and
/// its EL/OGNL references (`${var}` / `%{var}` / `%{#var}`). Everything is single-file (JSP
/// variables are page-scoped), so it needs no project index and always answers. A default
/// (empty label, no declaration, no usages) when the caret isn't on a JSP variable token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JspNav {
    /// A short human label of the variable (`"JSP variable `total`"`).
    pub label: String,
    /// The declaring site in this file (`None` when the name is referenced but not declared
    /// in the page — e.g. a request-scoped attribute set in the action).
    pub declaration: Option<DeclarationTarget>,
    /// Every EL/OGNL reference to the variable in this file, in document order.
    pub usages: Vec<UsageHit>,
}

// ── hover (editor hover card) ────────────────────────────────────────────────

/// Result of `bennu_hover` — the hover card for the symbol under the caret. `None` on the
/// wire (a bare object absent) when no project owns the file, its index is still building,
/// or the caret isn't on a symbol we can classify.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoverInfo {
    /// The signature line: a member's raw signature (or a synthesized `name(…)` fallback),
    /// or a type's dotted FQCN.
    pub signature: String,
    /// `"method"` | `"field"` | `"class"` | `"interface"` | `"enum"` (best-effort — types
    /// are currently reported as `"class"`).
    pub kind: String,
    /// The owning type's dotted FQCN for a member; `None` for a type.
    pub container: Option<String>,
    /// A best-effort leading Javadoc for a project declaration (the `/** … */` block above
    /// it, markers stripped, capped ~600 chars). `None` for a JDK / dep-jar symbol or a
    /// declaration with no Javadoc.
    pub doc: Option<String>,
    /// The dependency this came out of, as `groupId:artifactId:version` — `None` for the
    /// project's own code and for the JDK, neither of which is an artifact.
    ///
    /// Worth carrying because a legacy classpath is the place the question is actually asked: two
    /// jars declare the same simple name, or a class turns out to come from a starter nobody
    /// remembers adding, and the package alone does not say which.
    ///
    /// `#[serde(default)]` so a payload from before this existed still deserializes.
    #[serde(default)]
    pub artifact: Option<String>,
    /// The language [`Self::doc`] is written in, so the card renders it instead of showing its
    /// marks. Javadoc is HTML; a language server and the Patina package answer in markdown.
    #[serde(default)]
    pub doc_format: DocFormat,
}

/// How a hover card's documentation is written.
///
/// Said by the engine that produced it rather than guessed by the card: a doc string can hold
/// `<T>` and `**` alike, and only the producer knows which of the two is markup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocFormat {
    /// Javadoc — HTML with `{@code}` / `@param`. Plain prose reads correctly as this too.
    #[default]
    Javadoc,
    /// CommonMark, as rustdoc, a language server and Patina's `///` write it.
    Markdown,
}

// ── inherited members (Structure panel's "Inherited" bucket) ─────────────────

/// One inherited ("super") member returned by `bennu_inherited_members` — a method or field
/// declared on a SUPERCLASS / INTERFACE of the queried type (not the type's own members).
/// Feeds the Structure panel's lazy "Inherited" bucket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InheritedMember {
    /// `"method"` | `"field"`.
    pub kind: String,
    /// The member's simple name.
    pub name: String,
    /// A readable detail: the return type (methods) / the field type. `None` when unrecorded.
    pub detail: Option<String>,
    /// `"public"` | `"protected"` | `"private"` | `"package"`.
    pub visibility: String,
    /// The dotted FQCN of the class / interface that declares the member.
    pub declaring_type: String,
    /// The project-source declaration site (file + 1-based line), or `None` when the
    /// declaring type is a JDK / jar type (no project source to open) — like
    /// go-to-declaration for a JDK symbol.
    pub source: Option<InheritedSource>,
}

/// Where an inherited member's declaring type lives, when it resolves to PROJECT source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InheritedSource {
    /// Absolute path (forward slashes) of the project file declaring the member's type.
    pub file_path: String,
    /// 1-based line of that type's declaration.
    pub line: i64,
}

// ── validation context (the "New validator" modal) ──────────────────────────

/// Result of `bennu_validation_context` — everything the "New validator" modal needs for a
/// `<Action>-validation.xml`: the action class it binds to (by the file-name convention),
/// that class's bean properties (the `<field name>` candidates), and the fields already
/// validated in the file (to suggest / avoid duplicates). Never errors: an unresolvable
/// action (class not indexed yet) just yields empty lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationContext {
    /// The action class simple-name derived from the file name (`FooAction`).
    pub action_simple: String,
    /// The resolved action class FQCN, when the project index knows it.
    pub action_fqcn: Option<String>,
    /// The action's bean properties (from its `get`/`is`/`set` accessors) — the field-name
    /// candidates the modal offers. Best-effort; empty when the class isn't resolved.
    pub properties: Vec<String>,
    /// Field names already carrying a validator in this file (dedupe / reuse hints).
    pub existing_fields: Vec<String>,
}

/// One candidate Struts action a JSP view could be bound to (the action picker dropdown), from the
/// reverse view→action lookup. `simple` is the class simple-name for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JspActionOption {
    /// The action qualified-name (`/do/Cat/viewTree`) — the stored binding value.
    pub qname: String,
    /// The resolved implementation class FQCN, when known.
    pub class_fqcn: Option<String>,
    /// The class simple-name (or the qname's tail) for the dropdown label.
    pub simple: String,
}

/// Result of `bennu_jsp_actions` — the action-binding state for a JSP view: the reverse-lookup
/// `candidates`, the user's pinned `bound` action (if any), and the `effective` action actually used
/// for OGNL go-to / linting (the pin, else the sole candidate, else none → OGNL is not checked).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JspActionBinding {
    pub candidates: Vec<JspActionOption>,
    pub bound: Option<String>,
    pub effective: Option<String>,
}

/// One "unknown property on action" lint hit — a JSP form field / OGNL root, or a
/// `*-validation.xml` `<field name>`, whose name matches NO bean property of the resolved action
/// class. Rendered as a **warning** squiggle over `[start, end)`. Only produced when the action AND
/// its property set are fully resolved (never a false positive on an unresolved class).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyLintHit {
    /// Byte offset of the field/property NAME in the edited buffer (start of the squiggle).
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// The offending property name (for the message).
    pub name: String,
    /// The resolved action class simple-name the property was checked against (for the message).
    pub action: String,
    /// What `action` is: empty for an action, `variable` for the class a page variable stands for — the
    /// message names the one it is.
    #[serde(default)]
    pub kind: String,
}

// ── index stats (index inspector) ─────────────────────────────────────────────

/// Result of `bennu_index_stats` — a cheap snapshot of the per-project index for the
/// index-inspector panel. Never errors just because the index isn't built yet: an
/// unbuilt project reports zeros + `ready = false`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexStats {
    /// Declared project types in the symbol index (0 until the build lands).
    pub types: usize,
    /// Declared project members (methods + fields) in the symbol index (0 until built).
    pub members: usize,
    /// The resolved JDK language level the project was opened at (e.g. `"1.8"`, `"17"`).
    pub jdk_version: String,
    /// Number of classpath jars resolved for the project. Currently always 0 (not yet
    /// tracked in the slot).
    pub jar_count: usize,
    /// Struts/XWork actions in the config graph (0 when no config / not built).
    pub actions: usize,
    /// Spring beans in the config graph (0 when no config / not built).
    pub beans: usize,
    /// Config-graph relations / edges (0 when no config / not built).
    pub relations: usize,
    /// Distinct type **names** completion can offer — the JDK's, every resolved dependency jar's,
    /// and the project's own.
    ///
    /// Reported because it is the one number that tells "completion is not offering my library
    /// classes" apart from "the library classes were never loaded". From the popup the two look
    /// identical, and only one of them is a completion problem: a few thousand is a JDK alone, a
    /// jarful project is tens of thousands.
    #[serde(default)]
    pub type_names: usize,
    /// Whether **the engine that serves this project** can answer.
    ///
    /// Not "the Java index build has finished", which is what it used to mean and what made it
    /// useless on a Cargo root: there is no Java index there, so it said `false` for ever. A
    /// readiness signal that always says no is worse than none — it teaches a reader to ignore it,
    /// and the reader in question went and used `grep` on a project whose references worked
    /// perfectly from the first call.
    ///
    /// So on a Cargo project this is the **language server's** readiness. The counters above stay
    /// zero there because they count Java things; [`engine`](Self::engine) says why.
    pub ready: bool,
    /// What answers questions about this project: `bennu-index`, or a language server's name and
    /// state. The field that stops the zeros above from reading as "not built yet".
    #[serde(default)]
    pub engine: String,
    /// Which resolver the Java index has installed: `building` (none yet), `failed` (the build
    /// ended without one — only syntax checks run), `project` (JDK + project types) or
    /// `dependencies` (the dependency tier too). Empty when no project is open at the root.
    ///
    /// `ready` cannot carry this: a build that fails before its first resolver never becomes ready,
    /// and without this field it looked like a build that was still running.
    #[serde(default)]
    pub provider_stage: String,
}

// ── encoding report (non-compliant source files) ─────────────────────────────

/// One source file whose bytes were NOT valid in the project's declared (Maven
/// `sourceEncoding`) encoding, produced by `bennu_encoding_report`. Bennu recovered + indexed
/// it anyway (so its classes aren't lost), but records it here so a future UI can list the
/// files that need their real encoding sorted out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodingIssue {
    /// Absolute path (forward slashes) of the non-compliant source.
    pub file: String,
    /// The encoding the project declared (and that didn't fit the bytes), e.g. `"Cp1252"`.
    pub declared_encoding: String,
    /// The encoding actually used to recover the text (`"UTF-8"` / `"windows-1252"`).
    pub decoded_as: String,
}

// ── JDK status (titlebar / Problems diagnostics) ─────────────────────────────

/// How the project's JDK resolved, produced by `bennu_jdk_status`. Drives the FE's JDK
/// diagnostics: a titlebar warning when no JDK is installed at all, and a Problems entry
/// when a fallback JDK was used (the exact language level the project targets isn't
/// installed, so the standard library is resolved against a different JDK).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JdkStatus {
    /// The Java language level the project targets (`None` if the version was unparseable).
    pub requested_major: Option<u32>,
    /// Absolute path of the JDK home that would be used (exact match or fallback), or `None`
    /// when no JDK is installed.
    pub resolved_home: Option<String>,
    /// The language level of the resolved JDK, if any.
    pub resolved_major: Option<u32>,
    /// True when a JDK of the exact requested level was found (no fallback).
    pub exact: bool,
    /// True when at least one JDK is installed (an exact match or a fallback candidate).
    pub any_installed: bool,
}

// ── index entries (index inspector per-kind lists) ───────────────────────────

/// One row in the index inspector's per-kind entry list, produced by
/// `bennu_index_entries` for every non-`types` kind (`members` / `jars` / `jdk` /
/// `beans` / `actions` / `relations`; `types` is served by `bennu_class_index`). A
/// deliberately generic shape so a single virtualized+filterable FE list renders every
/// kind: a `primary` label + `secondary` detail (both searched), plus an OPTIONAL
/// openable source site (`file` + 1-based `line`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    /// Primary label — the entry's name (member simple name / jar filename / bean id /
    /// action qualified name / edge label / JDK label). Searched.
    pub primary: String,
    /// Secondary detail — owning FQCN + signature / abs path / bean class / resolved
    /// class / relation kind / JDK version. Also searched. May be empty.
    pub secondary: String,
    /// Absolute path (forward slashes) of an openable source site, or `None` when the
    /// entry has no navigable location (a jar, a JDK module, a member with no source).
    pub file: Option<String>,
    /// 1-based line to jump to when `file` is `Some`; `None` otherwise.
    pub line: Option<i64>,
    /// What the entry **is**, for the row's icon: a type kind (`class` / `interface` / `enum` /
    /// `record` / `annotation`), a member kind (`method` / `field`), or one of the inspector's own
    /// (`jar` / `module` / `bean` / `action` / `relation`).
    ///
    /// A list whose rows are of different kinds and all draw the same cube is a list you have to
    /// read the text of to navigate, which is the job the icon was there to do. `#[serde(default)]`
    /// so a payload from before this existed still deserializes — as the empty string, which the
    /// caller draws as the neutral glyph.
    #[serde(default)]
    pub kind: String,
}

// ── class index (Go to Class) ────────────────────────────────────────────────

/// One declared Java type in the "Go to Class" navigator, produced by
/// `bennu_class_index`. A fresh source scan (no persisted index required): each
/// declared type (class / interface / enum, incl. nested) becomes one entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassEntry {
    /// Fully-qualified, dotted class name (`com.acme.Order`).
    pub fqcn: String,
    /// The simple (unqualified) type name (`Order`).
    pub simple: String,
    /// Absolute path (forward slashes) of the source file declaring the type.
    pub file: String,
    /// 1-based line of the type declaration.
    pub line: usize,
    /// The type-kind slug (`"class"` / `"interface"` / `"enum"` / `"record"` / `"annotation"`) — for
    /// the file-tree + navigator kind icons. `#[serde(default)]` (→ `""`) so a pre-existing cached
    /// entry without the field still deserializes.
    #[serde(default)]
    pub kind: String,
}

// ── form analysis (form → action → fields inspector) ─────────────────────────

/// One input field of a JSP `<form>`, correlated against its action class — the wire view
/// of a [`bennu_web`](https://docs.rs/bennu-web) `JspFormField` after the be-layer join.
/// Returned inside `bennu_form_analysis`. The FE shows the field name, its control kind, the
/// value it posts, and two badges: whether the name **binds** (a writable property of the
/// action class) and whether it is **validated** (has a rule in the action's ruleset).
///
/// A field can come from an included fragment, not the form's own page: [`Self::source_file`]
/// tags which JSP the field's tag actually lives in, so the inspector can show where each
/// parameter comes from (and highlight the ones the file you're viewing contributes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormFieldInfo {
    /// The raw form-field name (the `name=` / legacy `property=` attribute value).
    pub name: String,
    /// The control kind label (`text` / `password` / `hidden` / … — `FormControl::as_str`).
    pub control: String,
    /// The field's submitted `value=` as written (a fixed value or an `${…}`/`%{…}`
    /// expression) — the "hypothetical value" the form posts. `None` when no `value=`.
    pub value: Option<String>,
    /// True when the field is submitted only under a condition (it sits inside a `<c:if>` /
    /// `<s:if>` / `<c:when>` / `<c:otherwise>`), so the inspector can flag it as not always sent.
    pub conditional: bool,
    /// The nearest enclosing condition (`<c:if test>` value, or `"else"`), when `conditional`.
    pub condition: Option<String>,
    /// True when `name` is a writable property (a `setXxx`) of the resolved action class —
    /// i.e. the field actually binds onto the action. False when unresolved / not a setter.
    pub bound: bool,
    /// True when `name` carries a validation rule for the resolved action class.
    pub validated: bool,
    /// The forward-slashed path of the JSP this field's tag lives in — the form's host page for
    /// its own fields, or the included fragment for a spliced-in one. Equals the owning
    /// [`FormInfo::host_file`] for a field declared directly in the form.
    pub source_file: String,
    /// Start byte offset of the field name value inside the quotes, **in `source_file`**.
    pub start: usize,
    /// End byte offset (exclusive), in `source_file`.
    pub end: usize,
}

/// One JSP `<form>` correlated with its action — returned inside `bennu_form_analysis`. Carries
/// the resolved action target (class FQCN + declaring config fragment, both openable go-to
/// sites) and the **complete, include-expanded** field set: the form's own fields plus every
/// parameter contributed by a `<jsp:include>`d fragment inside it (each tagged by
/// [`FormFieldInfo::source_file`]). A form whose action doesn't resolve is still listed (all
/// fields `bound = false` / `validated = false`, `action_class = None`) so the FE always shows
/// every form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormInfo {
    /// The normalized action reference of the form (`None` when the form has no `action=`
    /// or it is a computed OGNL expression). For an Entando `action="<wp:action path=…/>"` this
    /// is the nested tag's resolved path, not the literal attribute text.
    pub action: Option<String>,
    /// The resolved implementation class FQCN (the C1 chain), if resolvable.
    pub action_class: Option<String>,
    /// The struts config fragment the `<action>` is declared in (an openable go-to site),
    /// if the action resolved.
    pub config_file: Option<String>,
    /// The form's `method=` (raw-lowercased: `get`/`post`), if present.
    pub method: Option<String>,
    /// The forward-slashed path of the JSP that declares the `<form>` — may differ from the
    /// analysed file (a form on a page that includes the fragment you're viewing).
    pub host_file: String,
    /// Start byte offset of the `<form>` open tag, in `host_file`.
    pub start: usize,
    /// End byte offset (exclusive), in `host_file`.
    pub end: usize,
    /// The form's input fields — its own plus every included-fragment parameter, source-tagged.
    pub fields: Vec<FormFieldInfo>,
}

/// The result of `bennu_form_analysis` for one JSP: every `<form>` relevant to the file — the
/// file's own forms, the forms of fragments it includes, and (the key case) the forms of pages
/// that include it, each with its complete include-expanded parameter set. Empty
/// (`forms = []`) for a non-JSP file, a file with no project, or one that participates in no
/// form — never an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormAnalysis {
    /// Every relevant `<form>`, each with its aggregated fields.
    pub forms: Vec<FormInfo>,
    /// True when the include walk hit its node cap and left related files unvisited — the FE
    /// shows a hint so a huge include graph never silently drops coverage.
    pub truncated: bool,
}

// ── TODO scan (TODO tool window) ─────────────────────────────────────────────

/// One TODO-style marker hit found by `bennu_todos`. A line-oriented scan of the
/// project sources — one entry per matched marker line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    /// Absolute path (forward slashes) of the file the marker is in.
    pub file: String,
    /// 1-based line of the marker.
    pub line: usize,
    /// The marker word: `"TODO"` | `"FIXME"` | `"XXX"` | `"HACK"`.
    pub kind: String,
    /// The trimmed remainder of the line after the marker (capped ~200 chars).
    pub text: String,
}

// ── find in files (project-wide text search) ─────────────────────────────────

/// One matching line found by `bennu_find_in_files`. A line-oriented, project-wide text
/// scan — one entry per matched line (the first match on the line drives `col`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindHit {
    /// Absolute path (forward slashes) of the file the match is in.
    pub file: String,
    /// 1-based line of the match.
    pub line: usize,
    /// 1-based column (char count) of the first match on the line.
    pub col: usize,
    /// The trimmed matching line, for the results-list preview (capped ~300 chars).
    pub preview: String,
    /// The dependency jar the match came from, when `file` is a library class's view (its sources
    /// or decompiled stub, written to the view cache) rather than a project file. A hit inside a jar
    /// RESOURCE needs none: its `file` is `<jar>!/<entry>` and says so itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
}

// ── spell-check (editor niceties) ────────────────────────────────────────────

/// One misspelled sub-word occurrence returned by `bennu_spellcheck`. Byte offsets (like
/// [`Diagnostic`]) into the checked `source` — the FE underlines `[start, end)` and offers
/// `suggestions`. Only the words the user *authored* (declaration-name identifiers, split
/// by case, + comment words) are checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellHit {
    /// Start byte offset of the misspelled sub-word within the source.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// The offending sub-word (as it appears in the source).
    pub word: String,
    /// Up to ~5 suggested corrections (empty when none available).
    pub suggestions: Vec<String>,
}

/// The spell-check dictionary status returned by `bennu_spell_status` /
/// `bennu_download_dictionaries` — whether any Hunspell dictionary is installed and which
/// of `en_US` / `it_IT` are on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellStatus {
    /// True when at least one dictionary (`en_US` or `it_IT`) is present on disk.
    pub installed: bool,
    /// The installed languages (subset of `["en_US", "it_IT"]`).
    pub languages: Vec<String>,
}

// ── build / run (docs §4 "il fondo") ─────────────────────────────────────────

/// A structured build diagnostic parsed out of `javac` / `mvn` compiler output by
/// `bennu_build`. Unlike the editor [`Diagnostic`] (byte offsets over a buffer the FE
/// already holds), a build diagnostic comes from a compiler that reports `file:line:col`
/// with no buffer context — so it carries the file path + 1-based line/col instead. The
/// FE navigates to `file` and highlights `line:col`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildDiagnostic {
    /// Path to the offending file (as the compiler emitted it), when the line had one.
    pub file: Option<String>,
    /// 1-based line number, when present.
    pub line: Option<u32>,
    /// 1-based column, when present.
    pub col: Option<u32>,
    /// `"error"` | `"warning"` | `"note"`.
    pub severity: String,
    /// The human-readable message.
    pub message: String,
}

/// Result of `bennu_build` — the parsed diagnostics plus enough context for the FE to
/// render the Build panel (which tool ran, whether it succeeded). The raw log is
/// streamed as `arbor://bennu/build-output` events, not returned inline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildResult {
    /// The tool that ran: `"mvn"` or `"javac"` (the fallback).
    pub tool: String,
    /// Whether the underlying process exited 0.
    pub ok: bool,
    /// Structured diagnostics parsed from the compiler output.
    pub diagnostics: Vec<BuildDiagnostic>,
}

/// One thing a Patina build reports (`bennu_patina_build`). Like [`BuildDiagnostic`] it carries a 1-based line/col so the
/// Build panel and the Problems list can open the file, plus the byte span the plugin gave and where the problem came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatinaBuildDiagnostic {
    /// `error` | `warning` | `note`.
    pub severity: String,
    /// Who found it: `checker`, `compiler`, `dependency` or `build`.
    pub origin: String,
    /// A stable code: `check.not_mut`, `compile.unsupported`, `build.dependency_not_found`…
    pub code: String,
    /// The file it is about (forward slashes), when the report has one.
    pub file: Option<String>,
    /// 1-based line, when the file could be read and the report had a span.
    pub line: Option<u32>,
    /// 1-based column (in characters).
    pub col: Option<u32>,
    /// Byte span in the file, when the report had one.
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub message: String,
}

/// A type that crosses the host boundary and is saved or carried by field name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatinaBuildSchema {
    /// The path of the type: `mymod::main::Charge`.
    pub name: String,
    /// `state`, `state(per_player)`, `event`, `intent`…
    pub kind: String,
}

/// What a Patina build found: the real compiler's report on the whole mod. Nothing is produced — a mod is compiled from
/// sources at every load — so this is the whole result. The raw, readable form of the same thing streams as
/// `arbor://bennu/build-output`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatinaBuildReport {
    /// No error among the diagnostics, and the compiler produced a module.
    pub ok: bool,
    /// The mod's id from its `manifest.ron`.
    pub mod_id: String,
    /// The mod folder that was built (the one with the manifest).
    pub mod_root: String,
    pub diagnostics: Vec<PatinaBuildDiagnostic>,
    /// `.ptn` files compiled.
    pub files: u32,
    /// Functions in the compiled module (copies per type and wrappers included).
    pub functions: u32,
    pub entries: u32,
    /// One per entry: `hook voriz::events::StepOn`, `command heal`…
    pub entry_list: Vec<String>,
    pub schemas: u32,
    pub schema_list: Vec<PatinaBuildSchema>,
    /// The capabilities the compiled functions use (what the manifest has to declare).
    pub capabilities: Vec<String>,
    /// The host functions the module imports, by path.
    pub imports: Vec<String>,
    /// The mods this one depends on that were found, each `id @ folder`.
    pub dependencies: Vec<String>,
    /// Things worth knowing that are not diagnostics (data that could not be read, a step that was skipped).
    pub warnings: Vec<String>,
    pub elapsed_ms: u32,
    /// The one-line summary the Build panel prints: `3 file(s), 12 function(s), 1 entry, 2 schema(s) in 38 ms`.
    pub summary: String,
}

/// Per-file timing + diagnostic counts from a project-wide validation
/// (`bennu_validate_project`). One entry per `.java` file validated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileValidationStat {
    /// Absolute path (forward slashes) of the validated file.
    pub file: String,
    /// Milliseconds spent validating this file.
    pub ms: u64,
    /// Number of `error`-severity diagnostics found.
    pub errors: usize,
    /// Number of `warning`-severity diagnostics found.
    pub warnings: usize,
}

/// The diagnostics of one file, so the Problems panel can show a project-wide list after a
/// validation run (byte offsets over that file's on-disk content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiagnostics {
    /// Absolute path (forward slashes) of the file.
    pub file: String,
    /// The diagnostics found in it (non-empty — clean files are omitted).
    pub diagnostics: Vec<Diagnostic>,
}

/// Result of `bennu_validate_project` — the "validation without compiling" over the whole project,
/// with timing statistics (the compile-time proxy the user asked to see). The aggregate counts cover
/// **every** file; `files` is capped to the slowest few (for a stats table) while `diagnostics`
/// carries every file that has at least one diagnostic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectValidationResult {
    /// Total `.java` files validated.
    pub total_files: usize,
    /// Total wall-clock milliseconds across all files.
    pub total_ms: u64,
    /// Mean milliseconds per file.
    pub avg_ms: f64,
    /// Slowest single-file time.
    pub max_ms: u64,
    /// The file that took [`max_ms`](Self::max_ms), if any.
    pub max_file: Option<String>,
    /// Total diagnostics across the project.
    pub total_diagnostics: usize,
    /// Total `error`-severity diagnostics.
    pub error_count: usize,
    /// Total `warning`-severity diagnostics.
    pub warning_count: usize,
    /// Per-file stats for the slowest files (sorted slowest first, capped), for a stats table.
    pub files: Vec<FileValidationStat>,
    /// Every file that has diagnostics, with its diagnostics (for the Problems panel).
    pub diagnostics: Vec<FileDiagnostics>,
}

/// Result of `bennu_run` — the id of the launched run, used to correlate the
/// `arbor://bennu/run-output` / `arbor://bennu/run-exit` event stream and to
/// `bennu_cancel_run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunHandle {
    /// The run id (unique per launch this session).
    pub run_id: String,
    /// The resolved main class the run launched.
    pub main_class: String,
    /// The command line actually spawned, as a single display string (the resolved `java`,
    /// the VM args, `-cp`, the main class, the program args) — what the console prints as
    /// its first line.
    ///
    /// It comes from the backend rather than being reassembled by the console because only
    /// the backend knows what was really run: which JDK's `java`, and a classpath resolved
    /// out of `~/.m2`. A console showing a plausible reconstruction of the command is worse
    /// than one showing none — it is the line you copy into a terminal when the run
    /// misbehaves.
    pub command: String,
    /// The working directory the child was started in.
    pub working_dir: String,
}

// ── run configurations (per-repo `[bennu.run]`, IntelliJ-style run targets) ───

/// One tab stop of a snippet completion, as a byte range into the text being inserted.
///
/// `start == end` is a caret position rather than a selection — a stop the user types into, as
/// opposed to one whose default content they type over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnippetStop {
    /// Byte offset in the inserted text where the stop begins.
    pub start: usize,
    /// Byte offset where it ends.
    pub end: usize,
    /// The placeholder number this stop was written as — `${1:name}` twice is two stops of group 1,
    /// and an editor types into both at once. `0` is a stop that stands alone.
    #[serde(default)]
    pub group: u32,
}

/// One `key=value` environment-variable entry of a [`RunConfig`]. Serialized as a
/// TOML array-of-tables row (`[[bennu.run.configs.env]]`) so the whole set round-trips
/// through `<repo>/.arbor/config.toml` losslessly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvVar {
    /// The variable name.
    pub key: String,
    /// The variable value (verbatim).
    pub value: String,
}

/// A single NAMED run configuration — the IntelliJ-style run target the FE's
/// run-configuration editor edits and the `▶ Run` / `Shift+F10` path launches. Maps
/// 1:1 to a `[[bennu.run.configs]]` TOML entry (`env` as an array-of-tables, args as
/// raw single-line strings the FE splits into an argv at launch).
///
/// `id` is STABLE across restarts — the FE generates it and it is persisted verbatim;
/// the backend never re-assigns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunConfig {
    /// Stable id (FE-generated, persisted verbatim — the map/selection key).
    pub id: String,
    /// Display name of the configuration.
    pub name: String,
    /// What KIND of thing this launches — `"application"` (a `main` class), `"springboot"`
    /// (a Boot application: the same launch plus its active profiles), `"junit"` (a test scope),
    /// `"cargo"` (a cargo subcommand) or `"attach"` (a debugger attached to a JVM that is already
    /// running — launches nothing). It is what the editor and the title-bar selector
    /// group by.
    ///
    /// A plain string and not an enum: the set grows (a Tomcat deployment, a Maven goal), and
    /// a `.arbor/config.toml` written by a newer Bennu must not make an older one refuse to
    /// read the whole file. An unknown kind degrades to a row the reader cannot launch, which
    /// is recoverable; a failed parse loses every configuration in the project.
    ///
    /// `#[serde(default)]` on the struct is load-bearing: configurations written before kinds
    /// existed have no such key, and they are all applications.
    pub kind: String,
    /// The Maven module this configuration belongs to, relative to the project root
    /// (`services/core`). Empty = the root module.
    ///
    /// It decides the run classpath, so on a multi-module project it is the field that makes
    /// the difference between a run and a `ClassNotFoundException`. A `junit` configuration
    /// uses its own scope for this and leaves it empty.
    pub module: String,
    /// The fully-qualified main class to launch. `application`/`springboot` only — a Spring
    /// Boot configuration may leave it empty, and the module's `@SpringBootApplication` class
    /// is resolved at launch.
    pub main_class: String,
    /// Program arguments (passed after the main class), a raw single-line string.
    pub program_args: String,
    /// JVM arguments (`-Xmx…`, `-D…`), a raw single-line string.
    pub vm_args: String,
    /// Working directory; empty = the project root.
    pub working_dir: String,
    /// Environment-variable entries applied to the launched process.
    pub env: Vec<EnvVar>,
    /// `springboot` only — the active profiles, comma-separated as Spring itself spells them
    /// (`dev,local`). Turned into `-Dspring.profiles.active=…` at launch.
    pub profiles: String,
    /// `junit` only — how much to run: `"all"`, `"module"` or `"class"`. Empty means all.
    pub test_scope: String,
    /// `junit` only — the module directory or the class selector [`test_scope`] names.
    /// Unused for `"all"`.
    pub test_target: String,
    /// Hold the VM before `main` when this configuration is launched under the debugger.
    ///
    /// Off by default, and per-configuration rather than global: it is the only way to stop in
    /// start-up code — a static initializer, a Spring context being built — and it means every
    /// debug launch of this configuration begins frozen until you press Resume. The launch you
    /// press fifty times a day should not.
    pub debug_suspend: bool,
    /// Which Maven scopes reach the **run** classpath: `"runtime"` (the default), `"compile"`,
    /// `"test"`, or `""` for every scope.
    ///
    /// It exists because Bennu's other classpath — the one the index, completion and navigation
    /// use — is deliberately *every* scope: you edit tests, so completion has to see their
    /// dependencies. Launching with that same classpath hands the JVM libraries Maven would
    /// never put there, and the difference is not academic: a `@ConditionalOnClass` guarding a
    /// bean on a library that is only test-scoped then fires here and nowhere else, and the
    /// application fails to start in the IDE while `mvn spring-boot:run` is perfectly happy.
    ///
    /// `runtime` is what `spring-boot:run` and a packaged application see, so it is the default
    /// and the honest one. It is per-configuration because the exceptions are real — a launcher
    /// that deliberately wants a test-scoped H2 or a provided servlet API is a legitimate thing
    /// to want, and it should be a choice rather than a reason to stop using the run panel.
    ///
    /// `#[serde(default)]` on the struct fills a missing key from `Default` (→ `"runtime"`), so
    /// configurations written before this existed change behaviour on the next launch — which
    /// is the point: they were getting the wrong classpath.
    pub classpath_scope: String,

    // ── `cargo` only ─────────────────────────────────────────────────────────
    //
    // A Cargo configuration reuses what generalises and adds what does not. It shares `name`,
    // `module` (the crate — see below), `program_args`, `working_dir` and `env` with a JVM one;
    // `main_class`, `vm_args`, `profiles`, `test_scope` and `classpath_scope` mean nothing to it
    // and stay empty. The fields below are the cargo command line, and they map 1:1 onto
    // `bennu_cargo::commands::Invocation` — which is the one place a command line is assembled,
    // so a configuration cannot produce flags the panel would not.
    //
    // NOTE on `module`: for Maven it is a directory relative to the root; for Cargo it is the
    // **crate name**, because that is what `-p` takes. Reusing the field rather than adding a
    // `cargo_package` keeps "which part of the project is this for" in one place for both
    // ecosystems, and the run-config editor shows it as a picker either way.

    /// The cargo subcommand: `run` · `test` · `check` · `build` · `clippy` · `fmt` · `doc` · …
    /// Empty reads as `check`, which is the harmless one.
    pub cargo_command: String,
    /// The target selector's kind — `bin` · `example` · `test` · `bench` · `lib` · `all-targets`,
    /// or empty for whatever the command defaults to.
    pub cargo_target_kind: String,
    /// The target's name, for the selector kinds that take one.
    pub cargo_target: String,
    /// Features to enable, comma-separated as cargo spells them (`std,derive`).
    pub cargo_features: String,
    /// `--all-features`.
    pub cargo_all_features: bool,
    /// `--no-default-features`.
    pub cargo_no_default_features: bool,
    /// `--release`.
    pub cargo_release: bool,
    /// A named `--profile`. Wins over [`RunConfig::cargo_release`], which is the short spelling of
    /// the same thing.
    pub cargo_profile: String,
    /// `--workspace`. Ignored when a crate is named, since asking for both is contradictory.
    pub cargo_workspace: bool,
    /// Extra cargo flags placed BEFORE the `--` (`--locked`, `--offline`), as a raw single-line
    /// string the launcher splits.
    ///
    /// Distinct from [`RunConfig::program_args`], which goes AFTER the `--` and reaches the program
    /// (or the test harness). Conflating the two is how `--nocapture` ends up being handed to cargo.
    pub cargo_args: String,
    /// `script` only — the absolute path of the `.sh` / `.bat` / `.cmd` / `.ps1` to run.
    ///
    /// A path and not a name: a project's scripts do not live in one place (`scripts/`, `bin/`,
    /// beside the module they build), and the interpreter is chosen from the extension by
    /// `bennu_run_script`. Whether it can run on *this* machine is answered when it is launched,
    /// not when it is configured — a configuration written on Windows is still the right
    /// configuration when the repository is opened on a Mac.
    pub script_file: String,
    /// `script` only — which shell interprets [`RunConfig::script_file`]: `bash`, `zsh`, `sh`,
    /// `pwsh`, `powershell` or `cmd`. Empty = decided by the file's extension, which is what every
    /// script did before there was a choice.
    pub script_shell: String,
    /// Path of a `.env` file whose variables are added to the environment **when the
    /// configuration is launched**. Not an import: the file is read at every run, so editing it
    /// takes effect without touching the configuration. Rows in [`RunConfig::env`] win over it.
    pub env_file: String,
    /// `attach` only — the port a JVM already running with
    /// `-agentlib:jdwp=transport=dt_socket,server=y,…,address=*:PORT` listens on, always on this
    /// machine's loopback. A string like every other field here, so a hand-edited file with a
    /// port that is not a number costs one configuration its port and not the project all of
    /// them; it is checked (1–65535) when the configuration is launched. Empty = 5005.
    pub attach_port: String,
    /// `tomcat` only — the server, its deployment and the JNDI resources of its context. Everything
    /// else a Tomcat launch needs is shared: `env` and `vm_args` reach the Tomcat JVM, `module`
    /// names the web module, `debug_suspend` and `classpath_scope` mean what they mean for any JVM.
    pub tomcat: TomcatRunConfig,
}

/// The Tomcat-specific half of a `tomcat` [`RunConfig`] — one `[bennu.run.configs.tomcat]` table.
///
/// Nothing secret lives here: a datasource password in `"secret"` mode is kept outside the
/// repository (see `tomcat_run::secrets`) and this struct carries only the fact that it is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TomcatRunConfig {
    /// Absolute path of the Tomcat installation (`CATALINA_HOME`). Empty = none chosen yet.
    pub home: String,
    /// The HTTP connector's port.
    pub http_port: u16,
    /// The port Tomcat listens on for its shutdown command. Distinct from the HTTP one.
    pub shutdown_port: u16,
    /// The context path the application is served under (`/gestionale`, or `/` for the root).
    pub context_path: String,
    /// `"live"` — Tomcat serves the module's `src/main/webapp` with the compiled classes and the
    /// runtime dependencies mounted under it, so nothing is packaged — or `"external"` — Tomcat
    /// serves [`doc_base`](Self::doc_base), an exploded directory or a `.war` built elsewhere.
    pub deploy: String,
    /// `external` only — the directory or `.war` to serve.
    pub doc_base: String,
    /// Reload the context when `WEB-INF/classes` changes (Tomcat's `reloadable`).
    pub reloadable: bool,
    /// Extra JVM options for the Tomcat process, a raw single-line string.
    pub jvm_args: String,
    /// Open the application in the browser once Tomcat reports it has started.
    pub open_browser: bool,
    /// Where the generated `CATALINA_BASE` directories live. Empty = `<root>/.arbor/bennu/tomcat`.
    pub base_dir: String,
    /// Where downloaded Tomcat installations are unpacked. Empty = one folder in the Bennu profile,
    /// shared by every project (an installation is the same program for all of them).
    pub install_dir: String,
    /// `"guided"` — the context is generated from [`resources`](Self::resources) — or `"raw"` —
    /// [`context_raw`](Self::context_raw) is written as it is.
    pub context_mode: String,
    /// The hand-written `context.xml`, used when [`context_mode`](Self::context_mode) is `"raw"`.
    pub context_raw: String,
    /// The JNDI resources of the generated context.
    pub resources: Vec<TomcatResource>,
    /// Jars, and folders of jars, copied into the server's `lib/` at launch — JDBC drivers the
    /// project does not depend on, and anything else the server itself must load. A folder
    /// contributes the `.jar` files directly in it. Absolute, or relative to the project root.
    pub lib_paths: Vec<String>,
}

impl Default for TomcatRunConfig {
    fn default() -> Self {
        Self {
            home: String::new(),
            http_port: 8080,
            shutdown_port: 8005,
            context_path: "/".to_string(),
            deploy: "live".to_string(),
            doc_base: String::new(),
            reloadable: false,
            jvm_args: String::new(),
            open_browser: true,
            base_dir: String::new(),
            install_dir: String::new(),
            context_mode: "guided".to_string(),
            context_raw: String::new(),
            resources: Vec::new(),
            lib_paths: Vec::new(),
        }
    }
}

/// One entry of a generated Tomcat `context.xml`: a JDBC data source, an environment entry or a
/// context parameter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TomcatResource {
    /// Stable id (FE-generated) — what a stored secret is filed under.
    pub id: String,
    /// `"datasource"`, `"env"` or `"param"`.
    pub kind: String,
    /// The JNDI name (`jdbc/Gestionale`, relative to `java:comp/env/`), or the parameter name.
    pub name: String,
    /// `datasource` — the JDBC driver class.
    pub driver: String,
    /// `datasource` — the JDBC URL.
    pub url: String,
    /// `datasource` — the database user.
    pub user: String,
    /// `datasource` — `"secret"` (kept outside the repository, handed to Tomcat as a system
    /// property) or `"clear"` (written into the generated context).
    pub password_mode: String,
    /// `datasource` in `"clear"` mode — the password. Always empty in `"secret"` mode.
    pub password: String,
    /// `datasource` — `maxTotal`. Negative (`-1`) means no limit.
    pub max_total: i32,
    /// `datasource` — `maxIdle`. Negative (`-1`) means no limit.
    pub max_idle: i32,
    /// `datasource` — `maxWaitMillis`. `-1` waits indefinitely for a connection.
    pub max_wait_ms: i32,
    /// `datasource` — `validationQuery`; empty omits it.
    pub validation_query: String,
    /// `datasource` — `testOnBorrow`.
    pub test_on_borrow: bool,
    /// `datasource` — the id of the Picus connection this one was taken from, or is checked with.
    /// Only the front end uses it (to ask Picus whether that database answers); the generated
    /// context does not mention it.
    pub picus_connection: String,
    /// `env` — the Java type of the value (`java.lang.String`).
    pub value_type: String,
    /// `env` / `param` — the value.
    pub value: String,
    /// `env` — whether the application's `web.xml` may override the value.
    pub allow_override: bool,
}

impl Default for TomcatResource {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: "datasource".to_string(),
            name: String::new(),
            driver: String::new(),
            url: String::new(),
            user: String::new(),
            password_mode: "secret".to_string(),
            password: String::new(),
            max_total: 20,
            max_idle: 5,
            max_wait_ms: 10_000,
            validation_query: String::new(),
            test_on_borrow: true,
            picus_connection: String::new(),
            value_type: "java.lang.String".to_string(),
            value: String::new(),
            allow_override: false,
        }
    }
}

impl Default for RunConfig {
    /// An empty **application** — the kind everything was before kinds existed, so a config
    /// deserialized from a file that predates them lands here.
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: "application".to_string(),
            module: String::new(),
            main_class: String::new(),
            program_args: String::new(),
            vm_args: String::new(),
            working_dir: String::new(),
            env: Vec::new(),
            profiles: String::new(),
            test_scope: String::new(),
            test_target: String::new(),
            debug_suspend: false,
            // What `mvn spring-boot:run` and a packaged application see. See the field's doc for
            // why the every-scope classpath the index uses is the wrong one to launch with.
            classpath_scope: "runtime".to_string(),
            cargo_command: String::new(),
            cargo_target_kind: String::new(),
            cargo_target: String::new(),
            cargo_features: String::new(),
            cargo_all_features: false,
            cargo_no_default_features: false,
            cargo_release: false,
            cargo_profile: String::new(),
            cargo_workspace: false,
            cargo_args: String::new(),
            script_file: String::new(),
            script_shell: String::new(),
            env_file: String::new(),
            attach_port: String::new(),
            tomcat: TomcatRunConfig::default(),
        }
    }
}

/// Result of `bennu_get_run_config` — the per-repo run-config bundle (the ordered list
/// plus which one is active). A fresh repo (no `[bennu.run]` section) yields
/// `{ configs: [], active_id: null }`. The payload `bennu_set_run_config` persists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RunConfigSet {
    /// The ordered run configurations for the repo.
    pub configs: Vec<RunConfig>,
    /// Id of the active config (what `▶ Run` launches), or `None` when none/empty.
    pub active_id: Option<String>,
}

// ── main-class discovery (`bennu_main_classes`) ──────────────────────────────

/// One class declaring a `public static void main(String[])` entry point, found by
/// `bennu_main_classes` scanning the project sources. Feeds the run-config editor's
/// main-class picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MainClassEntry {
    /// Fully-qualified, dotted class name of the enclosing type (`com.acme.App`).
    pub fqcn: String,
    /// Absolute path (forward slashes) of the source file declaring it, when known.
    pub source_file: Option<String>,
    /// The Maven module the source lives in (relative to the project root), when the
    /// project is multi-module; `None` for a single-module project.
    pub module: Option<String>,
    /// Whether the declaring type carries `@SpringBootApplication` — i.e. this is a Spring
    /// Boot application's entry point.
    ///
    /// Sent so a Spring Boot run configuration can fill its own main class in. A Boot app has
    /// exactly one of these per module by construction, so asking which class to start is
    /// asking a question with one possible answer.
    #[serde(default)]
    pub spring_boot: bool,
}

// ── the debugger (JDWP session: breakpoints, frames, variables) ───────────────

/// A line breakpoint, as the editor's gutter holds it.
///
/// Identified by **file and line**, not by a class and a bytecode index: that is what the user
/// set, it survives a rebuild, and it is what has to be persisted. Turning it into a location
/// the VM understands is the debugger's job and is redone on every launch, because the same
/// line compiles to a different index every time the file changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Breakpoint {
    /// Absolute path of the source file, forward slashes.
    pub file: String,
    /// 1-based line.
    pub line: u32,
    /// A disabled breakpoint is remembered but not installed — the alternative to deleting one
    /// you will want back in ten minutes.
    pub enabled: bool,
    /// Stop here only when this holds. Empty = stop every time.
    ///
    /// The VM stops either way — a condition is checked *after* the hit, in the frame it
    /// produced, and the program is let go again when it does not hold. That is how every
    /// debugger does it, and it is why a condition on a hot line is slow rather than free.
    ///
    /// The language differs by engine, deliberately: a Java condition is Bennu's own (the small
    /// `bennu-debug-expr` language — see `debug_cond`), a native one is the adapter's, because
    /// the adapter can already evaluate it and reimplementing that would be strictly worse.
    #[serde(default)]
    pub condition: String,
    /// Stop on every **N**th hit. `0` and `1` both mean every one.
    ///
    /// Counted **after** the condition, so `3` with a condition of `i > 5` means the third time
    /// `i > 5` — which is the only reading that composes. The count is per session: it starts at
    /// zero on each launch, and editing the breakpoint set restarts it.
    #[serde(default)]
    pub hit_count: u32,
    /// For a breakpoint in a **library** source view — a class read out of a `-sources.jar` or the
    /// JDK's `src.zip` — the fully-qualified **top-level** class that view declares
    /// (`org.springframework.web.client.RestClient`). Empty for the project's own files.
    ///
    /// The identity of a library breakpoint, where [`Self::file`] is only where its view happens to
    /// be cached: the class is what the VM is asked about, it is the same on every machine and
    /// after the cache is cleared, and it is what reopens the view from the Breakpoints list.
    /// Skipped when empty, so a project breakpoint persists exactly as it always has.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub class: String,
    /// Set by the AI assistant rather than by the user. Only changes how the breakpoint is drawn
    /// (a distinct gutter marker) and what the assistant may remove: it never touches a breakpoint the
    /// user set, and the user can delete or disable this one like any other.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_assistant: bool,
    /// A **logpoint**: when set, a hit does not stop the program — it prints this message to the run
    /// console and goes on. `{path}` placeholders (`{order.id}`, `{items[0]}`) are read from the frame
    /// the way a watch is; anything else is printed as written. Empty = an ordinary breakpoint.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub log_message: String,
    /// Paths (`order.id`, `items[0].price`) the AI assistant asked to have read **at hit time**: the values are
    /// captured with the stop, so the assistant gets them even when it is not awake to ask. Read-only paths, like
    /// a watch. Empty = nothing extra.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capture: Vec<String>,
    /// Suspend only the thread that hit it, not the whole program. The default (every thread) is what a
    /// breakpoint usually wants; this one is for a request handler that must not freeze the others, and lets
    /// several threads be stopped at once, each its own stop to look at.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suspend_thread_only: bool,
}

impl Default for Breakpoint {
    fn default() -> Self {
        Breakpoint {
            file: String::new(),
            line: 0,
            enabled: true,
            condition: String::new(),
            hit_count: 0,
            class: String::new(),
            by_assistant: false,
            log_message: String::new(),
            capture: Vec::new(),
            suspend_thread_only: false,
        }
    }
}

/// A breakpoint on a **throw** rather than on a line.
///
/// `caught` and `uncaught` are separate questions and not a nicety: an uncaught throw is a
/// crash and is worth stopping on always, while a caught one is ordinary control flow in any
/// framework that uses exceptions for flow. Asking for caught throws of `Throwable` under
/// Spring stops thousands of times before `main` reaches your code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExceptionBreakpoint {
    /// The fully-qualified throwable to stop on. Empty = any.
    pub class: String,
    /// Stop on throws that some frame will catch.
    pub caught: bool,
    /// Stop on throws that nothing catches.
    pub uncaught: bool,
    pub enabled: bool,
    /// Set by the AI assistant (`debug_break_on_exception`); it takes only these down, and they end with its session.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub by_assistant: bool,
}

impl Default for ExceptionBreakpoint {
    fn default() -> Self {
        // The default that is useful the first time and never noisy: a throw nobody catches.
        ExceptionBreakpoint {
            class: String::new(),
            caught: false,
            uncaught: true,
            enabled: true,
            by_assistant: false,
        }
    }
}

/// The per-repo `[bennu.debug]` section: what the gutter and the exception list hold, kept
/// across restarts the way run configurations are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DebugConfig {
    pub breakpoints: Vec<Breakpoint>,
    pub exceptions: Vec<ExceptionBreakpoint>,
    /// Watch expressions, in the order they were added. Persisted for the same reason a
    /// breakpoint is: a watch is something you set up once and want back on the next launch.
    /// Evaluated per frame, so nothing about the value is stored — only the question.
    pub watches: Vec<String>,
}

/// What became of a breakpoint once a VM was asked about it — what the gutter draws solid,
/// hollow, or crossed out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreakpointStatus {
    pub file: String,
    pub line: u32,
    /// The VM accepted it at a real location.
    pub verified: bool,
    /// Why not, when it isn't — "the class isn't loaded yet" (which resolves itself) reads very
    /// differently from "that line has no code" (which never will).
    pub message: String,
    /// What went wrong with the condition, if anything: it did not parse, or it could not be
    /// answered at a hit. Separate from [`Self::message`] because the two are different problems
    /// with different fixes — one is about where the breakpoint bound, the other about what you
    /// typed — and a panel that ran them together would read as one confused sentence.
    #[serde(default)]
    pub condition_error: String,
    /// How many times it has stopped the program **this session** — the number a pass count is
    /// counting, and the answer to "is this line even running", which is otherwise only knowable
    /// by adding a log line and rebuilding.
    ///
    /// Counted where the stop is decided, so a hit the condition rejected is not one. Updated when
    /// the program actually stops, not on every rejected hit: a condition on a hot line is asked
    /// thousands of times a second and an event apiece would be the slowest thing in the debugger.
    #[serde(default)]
    pub hits: u32,
}

/// One frame of a suspended thread's stack.
///
/// The same shape a stack-trace frame in the console has, deliberately: clicking either one
/// means the same thing, and a frame in a library resolves through the same path
/// (`bennu_frame_source`) rather than through a second one that drifts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackFrame {
    /// 0 = the innermost frame, where execution is.
    pub index: u32,
    /// Fully-qualified declaring class, `$` and all. **Empty on a native frame** — see `name`.
    pub class: String,
    pub method: String,
    /// The frame's whole name, when the debugger gives one string rather than a class and a method.
    ///
    /// The one place the two debuggers genuinely differ. JDWP reports a declaring class and a method
    /// separately; DAP reports `geode::mine::dig`, or `core::ops::function::FnOnce::call_once{{vtable.shim}}`
    /// for a synthetic frame — and splitting that at the last `::` to invent a class produces nonsense
    /// on exactly the frames worth reading. So a native frame carries it whole here and leaves `class`
    /// empty, and the panel prefers this when it is set.
    ///
    /// `#[serde(default)]` because a Java session does not send it and the frontend must not require it.
    #[serde(default)]
    pub name: String,
    /// The source line, when the class carries a line table.
    pub line: Option<u32>,
    /// Absolute path, when this project declares the class. Absent for a library or JDK frame,
    /// which is resolved on click.
    pub file: Option<String>,
    /// Whether it is this project's own code — what the panel renders in full rather than
    /// muted, and what "step into" is trying to reach.
    pub project: bool,
}

/// A whole value, rendered as RON-shaped text — what the inspect modal shows.
///
/// Text rather than a tree, because the tree already exists and is the thing being escaped from: a
/// struct whose fields are structs is nineteen disclosure triangles before it can be read. One block
/// of text can be read top to bottom, searched, and pasted into a bug report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugDump {
    /// The rendering. RON-*shaped*: a debugger reports a name, a rendered value and children, not a
    /// type system, so the shape is inferred. Reading it is the promise; round-tripping it is not.
    pub text: String,
    /// How many values were visited. What makes the difference between a small struct and a walk that
    /// stopped somewhere visible.
    pub nodes: u32,
    /// Whether a cap was hit — depth, node count, one container's width, or the time budget. Said,
    /// because a dump silently cut reads as a complete answer and would be quoted as one.
    pub truncated: bool,
}

/// A variable, a field, or an array element — one row of the variables tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugValue {
    pub name: String,
    /// `argument` · `local` · `this` · `field` · `static` · `element`.
    pub kind: String,
    /// The declared type, simple-named (`String`, `List`, `int[]`).
    pub type_name: String,
    /// Already rendered — `42`, `"hello"`, `null`, `Order@1f3c`, `int[12]`.
    pub value: String,
    /// The object handle, when there is more inside it. Absent = a leaf. A string, because a
    /// JDWP identifier is 64 bits and JSON numbers are not.
    pub object: Option<String>,
}

/// One class whose compiled file is not the one the running program has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotswapChange {
    /// `com.acme.Order`.
    pub class: String,
    /// The class file, for opening the source from the panel.
    pub file: String,
    /// `ready` (the VM will take it) · `blocked` (it will not — see `reasons`) · `on-load` (the VM has not
    /// loaded it yet, or it is new: it starts from the new file with nothing to swap).
    pub state: String,
    /// Why a `blocked` class cannot be swapped, one sentence each. Empty otherwise.
    #[serde(default)]
    pub reasons: Vec<String>,
}

/// What a hot swap would do right now, for the debug console.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotswapStatus {
    /// `jdwp` (swap through the debugger) · `tomcat-reload` (Tomcat started from Bennu with `reloadable` reloads
    /// the context by itself) · `unavailable` (this session cannot swap — a native one, or a VM that cannot redefine).
    pub mode: String,
    /// Why `mode` is `unavailable`, or a note the panel shows beside the button. Empty when there is none.
    #[serde(default)]
    pub note: String,
    /// Whether the VM can add a method to a loaded class (a new lambda is one).
    #[serde(default)]
    pub can_add_method: bool,
    /// The classes whose file differs from the running program's.
    #[serde(default)]
    pub changes: Vec<HotswapChange>,
}

/// One class a swap was refused for, with the VM's own sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotswapFailure {
    pub class: String,
    pub reason: String,
}

/// What a swap did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotswapResult {
    /// The classes the VM now runs the new code of.
    #[serde(default)]
    pub swapped: Vec<String>,
    #[serde(default)]
    pub failed: Vec<HotswapFailure>,
    /// The status after the swap: what is still different.
    pub status: HotswapStatus,
}

/// Where a debug session is, as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugStatus {
    /// The run id the session belongs to — the same id the Run console tab carries.
    pub session_id: String,
    /// `starting` · `running` · `paused` · `terminated`.
    pub status: String,
    /// The VM's own description, for the status line.
    pub vm: String,
    /// Why it ended, or what went wrong. Empty when nothing did.
    pub message: String,
    /// `jvm` · `native`. Which debugger is underneath, and therefore which language's rules the
    /// panel should describe: a Java watch is a path with `.field` and `[0]`, a Rust one also has
    /// `*` and the adapter's own expression dialects behind a prefix. The panel has one set of
    /// affordances to explain and cannot guess which from the rest of this payload.
    #[serde(default)]
    pub engine: String,
    /// A standing caveat about what this session can show — empty when there is none.
    ///
    /// Exists for one situation and it is a common one: an LLDB with no Rust formatters renders a
    /// `Vec` as a pointer and a length. Without being told, that reads as a broken debugger rather
    /// than as an unconfigured one, so the sentence travels with the status and says what to install.
    #[serde(default)]
    pub note: String,
}

/// The program stopped: which thread, why, and where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugPause {
    pub session_id: String,
    /// The suspended thread's identifier, as a string (see [`DebugValue::object`]).
    pub thread: String,
    pub thread_name: String,
    /// `breakpoint` · `step` · `exception`.
    pub reason: String,
    /// The throwable's type, when `reason` is `exception`.
    pub exception: Option<String>,
    pub frames: Vec<StackFrame>,
    /// Why this stop and not another: new or leftover, the condition that let it through, what the last method
    /// returned. Empty for an engine that does not say (`#[serde(default)]`: a DAP stop never sets it).
    #[serde(default)]
    pub detail: StopDetail,
}

/// What is known about a stop besides where it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StopDetail {
    /// `fresh` (a breakpoint or throw reached now) · `step` (a step finished) · `residual` (hit while another
    /// stop was still being looked at, so it waited its turn). Empty = unknown.
    pub origin: String,
    /// `all` (every thread is suspended) · `thread` (only this one is). Empty = unknown.
    pub suspends: String,
    /// The condition that let a breakpoint stop, as written, and what it read when it did (`total = 250`).
    /// Both empty for a breakpoint without a condition.
    pub condition: String,
    pub condition_values: String,
    /// What the method the step just left returned, when the step was asked to read it.
    pub returned: Option<ReturnedValue>,
    /// The other threads that are stopped too and can be switched to.
    pub also_stopped: Vec<StoppedThread>,
}

/// The value a method returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnedValue {
    /// `com.acme.OrderService.total`
    pub method: String,
    pub type_name: String,
    pub value: String,
}

/// A thread that is stopped but is not the one being looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoppedThread {
    pub thread: String,
    pub thread_name: String,
    pub reason: String,
    /// `OrderService.java:42`, or the method when there is no line.
    pub location: String,
}
