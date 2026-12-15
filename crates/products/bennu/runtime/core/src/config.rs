//! `config` — the typed **product** bennu configuration
//! (`arbor/profiles/<active>/bennu/config.toml`, per-profile) owned
//! **out-of-process** by `bennu-be`.
//!
//! Holds the Java-editor's persisted defaults + the IntelliJ-style *overrides* the
//! project model consults: a per-project JDK override (when the pom can't be trusted
//! / a different JDK is wanted) and a per-project / per-file encoding override (the
//! footer-style "reload in encoding X"). The auto-detected values live in the
//! project model; these are only the user's explicit overrides + editor defaults.
//!
//! Like `tyto-core`'s config, the path is **not** pushed by the shell: bennu-be
//! resolves [`bennu_config_path`](arbor_core::prelude::bennu_config_path) itself,
//! since `init_active_profile()` ran in `main` before any handler is served.
//!
//! [`load`] is infallible-by-design: a missing / unparseable file yields
//! [`BennuConfig::default`] so operational reads never break. The
//! `get/set_bennu_config` handlers stay in bennu-be and call back into [`load`] /
//! [`save`] here.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Persisted bennu settings (product, per-profile `…/bennu/config.toml`).
///
/// Field order matters for TOML serialization: every scalar field is declared
/// before the map/table fields (`jdk_overrides` / `encoding_overrides`), or `toml`
/// fails with "values must be emitted before tables".
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BennuConfig {
    /// Default text encoding to *fall back to* when a project declares none and no
    /// override applies. `"UTF-8"` by default (the declared pom encoding always wins
    /// over this — see `bennu-project`'s encoding detection).
    pub default_encoding: String,
    /// Editor indentation width in spaces (the whitespace normalizer / display), and the width
    /// the Java formatter indents by.
    pub indent_width: u32,
    /// Indent with hard tab characters rather than spaces. `false` by default.
    ///
    /// Paired with `indent_width`, which stays the *display* width of one level either way — a
    /// tab is still shown four columns wide when that is what the file is written in.
    pub indent_with_tabs: bool,
    /// Editor font size, in pixels. `13` by default; the editor clamps what it reads to 8..=32
    /// (the range the settings stepper offers), so a hand-edited `font_size = 2` cannot leave a
    /// buffer nobody can read behind.
    pub font_size: u32,
    /// Wrap long lines to the viewport instead of scrolling sideways. `false` by default: a
    /// source file has a column budget, and the horizontal scrollbar is how you notice you blew it.
    pub word_wrap: bool,
    /// Render spaces and tabs as visible glyphs. `false` by default — a mode you turn on to answer
    /// a question about indentation, not a way to read code.
    pub show_whitespace: bool,
    /// Show the line-number gutter. `true` by default (a buffer is navigated by line).
    pub show_line_numbers: bool,
    /// Draw a marker in the gutter beside every line that has a problem. `false` by default: the squiggle and the
    /// hover say the same, and a gutter that grows a column with the first error moves the text with every keystroke.
    pub show_problem_markers: bool,
    /// Tint the line the caret sits on, and its gutter number. `true` by default.
    pub highlight_current_line: bool,
    /// The caret's shape: `"line"` (default), `"block"` or `"underline"`. Anything else is read as `"line"`.
    pub caret_style: String,
    /// The line caret's thickness: `"thin"` (1px), `"normal"` (2px, default) or `"thick"` (3px).
    pub caret_width: String,
    /// `"standard"` (default), `"smooth"` (fades) or `"solid"` (never blinks).
    pub caret_blink: String,
    /// `"auto"` (default, the theme's caret colour), `"accent"`, or `"#rrggbb"`.
    pub caret_color: String,
    /// Install code folding at all — the gutter arrows and the fold commands. `true` by default.
    pub folding_enabled: bool,
    /// What a new assistant conversation starts with, and how far it may reach.
    pub assistant: AssistantConfig,
    /// Collapse a file's block comments when it opens. `false` by default. Needs `folding_enabled`;
    /// an opening state rather than a rule, so nothing re-folds what the reader unfolds.
    pub fold_block_comments: bool,
    /// Collapse a file's import block when it opens (`import …`). `true` by default. Needs `folding_enabled`; an
    /// opening state, and a tab keeps whatever was done to the fold until it is closed.
    pub fold_imports: bool,
    /// Also fold multi-line subqueries and CTE bodies in `.sql` files. `false` by default; object definitions and
    /// blocks (`CREATE FUNCTION`, `BEGIN … END`, `DO $ … $`) always fold. Needs `folding_enabled`.
    pub fold_sql_nested_queries: bool,
    /// Open the completion popup on its own while an identifier is being typed. `true` by default;
    /// off leaves completion to the explicit chord (`Ctrl+Space`, `Cmd+Shift+Space` on a Mac).
    pub completion_auto_popup: bool,
    /// How long typing must pause before that popup opens, in milliseconds.
    pub completion_delay_ms: u32,
    /// Require a candidate to start with the typed prefix, matching case. `false` by default,
    /// which is the fuzzy, case-insensitive matching CodeMirror does on its own.
    pub completion_case_sensitive: bool,
    /// Let the project's own `import` statements order type-name completion — the count of how
    /// many files import each candidate, as a ranking term. `true` by default.
    ///
    /// Read on **every completion**, not at index-build time, so turning it off stops the counts
    /// being used at once rather than at the next rebuild. That is the whole meaning of the switch:
    /// it says whether to consult the census, not whether to have one. A switch that also decided
    /// what gets built would take effect immediately in one direction and silently not in the
    /// other.
    #[serde(default = "yes")]
    pub completion_import_census: bool,
    /// **Name affinity**: rank a candidate higher when its name echoes the name of the thing being
    /// filled (`Customer customer = |`, the argument of `findByCustomerId(|)`). `true` by default.
    ///
    /// The `completion_smart_*` switches below are pushed to the ranking when the config is saved
    /// (see `completion_tuning` in bennu-be), for the same reason the census flag is: completion is
    /// the hot path and must not parse a TOML file per keystroke. Each one turns a *signal* off and
    /// never a candidate — nothing is filtered by them.
    #[serde(default = "yes")]
    pub completion_smart_name_affinity: bool,
    /// **Project usage**: rank a member higher when the project calls it often. `true` by default.
    #[serde(default = "yes")]
    pub completion_smart_project_usage: bool,
    /// **Call sequences**: rank a member higher when the project calls it right after the previous
    /// call in the chain (`open()` then `close()`). `true` by default.
    #[serde(default = "yes")]
    pub completion_smart_sequence: bool,
    /// **Chain completion**: also offer members of members that produce the expected type
    /// (`order.getCustomer().getName()`). `true` by default.
    #[serde(default = "yes")]
    pub completion_smart_chain: bool,
    /// **Context-aware candidates**: setters already called on a builder sink, a never-used local
    /// rises, a `catch` leads with the exceptions its `try` throws, a `case` with the enum constants
    /// not yet covered. `true` by default.
    #[serde(default = "yes")]
    pub completion_smart_context: bool,
    /// **Statement templates**: offer whole-statement completions that read the surrounding code
    /// (`iter`). `true` by default.
    #[serde(default = "yes")]
    pub completion_smart_statements: bool,
    /// **Ghost text for facts**: draw the continuations that are certain (`catch (X |` → `e`, the
    /// next uncovered `case`) ahead of the caret. `true` by default.
    #[serde(default = "yes")]
    pub completion_smart_ghost_text: bool,
    /// **Motion**: fade the completion popup in and uncover ghost text from the left as it appears. The durations
    /// come from the app's animation setting. `false` by default.
    #[serde(default)]
    pub completion_motion: bool,
    /// How strongly the learned signals (name affinity, project usage, call sequences) count, in
    /// percent of their designed weight: `0` ignores them, `100` is as designed, `250` is the
    /// ceiling. `100` by default.
    #[serde(default = "full_strength")]
    pub completion_smart_strength: u32,
    /// **Model suggestions** (experimental): a small local model finishes the line you are typing and the
    /// editor draws it as ghost text, to be taken with Tab. Off by default: unlike the other ghost text, which
    /// is derived from facts, this one is a guess, and a guess should be something the user asked for.
    #[serde(default)]
    pub flc_enabled: bool,
    /// The folder with the model files (`flc_prefill.onnx`, `flc.onnx`, `vocab.txt`, `flc.meta`). Empty = none,
    /// and then only the log-statement suggestions work. Point it at a personal copy to use an adapted model.
    #[serde(default)]
    pub flc_model_dir: String,
    /// How sure the model has to be, in percent, before its line is drawn. `70` by default.
    #[serde(default = "flc_default_confidence")]
    pub flc_min_confidence: u32,
    /// **Log statements**: complete a log call from the pattern the project uses most in that place (the entry
    /// line of a method, a `catch`). Counted once in the background, kept current as files change. `true` by
    /// default; it needs no model.
    #[serde(default = "yes")]
    pub flc_logs: bool,
    /// **Alternatives**: ask the model for three candidates and show the first one that passes the checks, instead
    /// of dropping the line when its only candidate does not. Several times the latency per suggestion (about 280 ms against 60). Off by default.
    #[serde(default)]
    pub flc_alternatives: bool,
    /// **Check**: run the model's line through Bennu's code checks and drop it when it names a method the receiver
    /// does not have, passes the wrong arguments, or otherwise invents something. A class that only needs an import
    /// is not an invention. Costs one file validation per suggestion. `true` by default.
    #[serde(default = "yes")]
    pub flc_check: bool,
    /// **Profile per project**: keep what Bennu learned about how this project is written (the arguments it always
    /// passes, the annotation shapes, the variable names) in the user's data folder, so the next start has it at once.
    /// Short pieces of source, never in a repository, never sent anywhere. `true` by default.
    #[serde(default = "yes")]
    pub flc_profile_project: bool,
    /// **Profile across projects**: let one project's profile help another where that one has seen too little. Can
    /// bring names from one project into another. `true` by default.
    #[serde(default = "yes")]
    pub flc_profile_global: bool,
    /// **Feedback**: count, as numbers only, how often each kind of ghost text is shown, taken with Tab and
    /// dismissed, per confidence bucket. Stored beside this file, never sent anywhere, and the only use is the
    /// summary and the threshold *offered* in Settings. `true` by default.
    #[serde(default = "yes")]
    pub flc_feedback: bool,
    /// **Learn from corrections**: remember what became of each ghost text once the user was done with it — kept,
    /// cut short, written on, rewritten, re-laid out or undone — as counters in the profile (see `bennu-learn`).
    /// Local, never sent anywhere. `false` by default: it is asked for, not assumed.
    #[serde(default)]
    pub flc_learn: bool,
    /// **Short commands**: the field `Alt+Shift+K` opens in a Java editor. `true` by default.
    #[serde(default = "yes")]
    pub cmd_enabled: bool,
    /// Short commands: the words that finish the one being typed, under the field. `true` by default.
    #[serde(default = "yes")]
    pub cmd_hints: bool,
    /// Short commands: with nothing typed, commands that fit the caret. `true` by default.
    #[serde(default = "yes")]
    pub cmd_suggest: bool,
    /// Short commands: the caret on a `//` comment opens the field with the comment as the command. `true` by default.
    #[serde(default = "yes")]
    pub cmd_comment: bool,
    /// Short commands: the code written is laid out by the formatter, in the project's style. `true` by default.
    #[serde(default = "yes")]
    pub cmd_format: bool,
    /// Short commands: the pause after the last key before the command is read, in milliseconds. 200 by default.
    #[serde(default = "cmd_debounce")]
    pub cmd_debounce_ms: u32,
    /// Short commands: the window's tour was seen (or skipped), so it no longer opens by itself. `false` by default.
    #[serde(default)]
    pub cmd_tour_seen: bool,
    /// `.http` files: colour a request block by its verb. `true` by default.
    #[serde(default = "yes")]
    pub http_tint: bool,
    /// `.http` files: colour the URL part by part, and the `{{variables}}`. `true` by default.
    #[serde(default = "yes")]
    pub http_url_colors: bool,
    /// `.http` files: show the URL a request resolves to after its line. `true` by default.
    #[serde(default = "yes")]
    pub http_resolved_url: bool,
    /// `.http` files: the `▶ Run` row over a request. `true` by default.
    #[serde(default = "yes")]
    pub http_lens_run: bool,
    /// `.http` files: the `cURL` row over a request. `true` by default.
    #[serde(default = "yes")]
    pub http_lens_curl: bool,
    /// `.http` files: the `⇢ Controller.handler` row over a request. `true` by default.
    #[serde(default = "yes")]
    pub http_lens_controller: bool,
    /// `.http` files: the `N usages` row over a variable or a named request. `true` by default.
    #[serde(default = "yes")]
    pub http_lens_usages: bool,
    /// `.http` files: the last answer over a request. `true` by default.
    #[serde(default = "yes")]
    pub http_lens_answer: bool,
    /// **Ignore commented-out code**: leave blocks of `//` lines that are code out of what the model reads, so it does
    /// not copy a version that was commented out. Prose comments stay. `false` by default.
    #[serde(default)]
    pub flc_ignore_commented_code: bool,
    /// Also keep the ghost text and what it became, as written, in a capped log beside the counters, for the day a
    /// model is trained on corrections. Needs `flc_learn`. `false` by default.
    #[serde(default)]
    pub flc_learn_keep_text: bool,
    /// A debugging aid: show a notification each time a correction is counted, with what became of the suggestion
    /// and how often that has happened. Needs `flc_learn`. `false` by default.
    #[serde(default)]
    pub flc_learn_notify: bool,
    /// **Names of declarations**: after a type, the variable name this project gives it (`Order ▌` → `order`).
    /// `true` by default.
    #[serde(default = "yes")]
    pub flc_layer_names: bool,
    /// **Lines copied from the project**: the rest of a line the project has most often written after the same last
    /// words. `true` by default.
    #[serde(default = "yes")]
    pub flc_layer_ngram: bool,
    /// **Creation arguments**: the arguments of a `new` the project always writes the same way. Off by default: on the
    /// public benchmark it was useful to the person typing in under one case in ten.
    #[serde(default)]
    pub flc_layer_creation: bool,
    /// **Repeated list items**: the call before the comma, again. Off by default, for the same reason.
    #[serde(default)]
    pub flc_layer_echo: bool,
    /// **Usual arguments and variables**: the grey suggestion built from how the project fills a call. On by default: the
    /// benchmark found it right as far as it writes in four cases out of ten, which its short suggestions hid.
    #[serde(default = "yes")]
    pub flc_layer_habits: bool,
    /// Absolute paths of the project roots the user has turned **spell-check** on for.
    ///
    /// A list of roots and not a switch, because that is the shape of the decision: spell-checking
    /// identifiers and comments is worth it on a codebase somebody is writing prose into and noise
    /// on a legacy one full of abbreviations, and answering that for one project says nothing about
    /// the next.
    ///
    /// Persisted for the reason the list exists at all: it used to live in memory for the length of
    /// a session, so every project — and every restart of the same project — asked again, and the
    /// dictionaries being installed already did not stop the asking. The dictionaries themselves
    /// are global and downloaded once; this is only who wants them used.
    #[serde(default)]
    pub spell_check_roots: Vec<String>,
    /// Absolute paths of the HTML files whose **own scripts** the user has allowed to run in the
    /// editor's preview, and asked to be remembered.
    ///
    /// A list of files rather than a switch, because that is the shape of the decision: "this
    /// report is mine and I look at it every day" says nothing about the next page that lands in
    /// the tree. Kept in the profile and never in `<repo>/.arbor/`: a permission file inside a
    /// repository is a permission file that gets committed, and then granted to everyone who
    /// clones it.
    pub html_scripts_allowed: Vec<String>,
    /// Let the dependency resolve reach the network when the local repository is short.
    ///
    /// `true` by default, and the default is the point: an editor whose whole job is to resolve
    /// types is not much use reporting nineteen of them as unresolvable and leaving you to go and
    /// run a command. IntelliJ, Eclipse and the VS Code Java pack all download here; being the one
    /// that does not was a principle applied past where it helped anyone.
    ///
    /// Off makes the resolve run `-o` — only what `~/.m2` already holds. Worth turning off on a
    /// metered connection, behind a VPN that makes the corporate repository slow, or anywhere the
    /// first resolve of a large project would stall on the network. Nothing else changes: the same
    /// Maven goal runs either way, and the shortfall is reported the same way when it is still
    /// short afterwards.
    pub maven_auto_download: bool,
    /// Open a `.md` file in the **live-preview** markdown editor rather than in the code editor.
    /// `true` by default: a README is read far more often than its markup is edited, and what it
    /// says is in the rendering. The editor's toolbar toggles it per user, not per file.
    pub markdown_live_preview: bool,
    /// Show Local History's diff as the two versions **side by side** rather than as a unified
    /// patch. `true` by default: the window's whole job is "what did this line used to be", and
    /// in a unified diff the old and the new form of a rewritten line are rows apart.
    ///
    /// Here rather than on a settings page because its control is the toggle in that window —
    /// a view mode is chosen where it is seen, and remembered so it is chosen once.
    pub history_diff_split: bool,
    /// Add the commit message to the Git Blame text drawn after a line (`false` by default: the
    /// author and age are what is read at a glance, and a long subject next to the code is the
    /// part that turns a margin note into clutter). The full message is always in the hover.
    pub blame_show_message: bool,
    /// Draw the profiler's numbers in the editor — an inline hint after each measured method and a
    /// gutter heat bar (`true` by default; nothing is drawn until a recording exists).
    pub profiler_hints: bool,
    /// Show Imber's ✦ button by the caret — on a doc comment, and on selected text (`true` by default).
    /// Off, the editor draws nothing there; Imber is still one shortcut or palette entry away.
    pub ask_chip: bool,
    /// Mark lines changed since HEAD in the editor gutter (`true` by default). Off, the editor never
    /// asks Corvus for the diff — no repository is opened and no HEAD blob is read for it.
    pub show_change_markers: bool,
    /// How long the DTO Lab's JVM may go without a question before it is stopped, in minutes. `10`
    /// by default. The JVM takes a second or two to start and holds a project's classes while it
    /// runs, so this trades the wait for the first answer after a pause against memory held idle.
    pub dtolab_idle_minutes: u32,
    /// Directory NAMES the Java indexer never walks into, on top of the ones it always skips
    /// (hidden directories, and `target/` except its generated sources). Names, not paths: the
    /// list is matched against each directory's own name at every depth.
    ///
    /// `target` in the list is redundant rather than harmful — the walker's own rule for it runs
    /// first, and that rule is the one that must win: it is what lets `target/generated-sources`
    /// (the only genuine source under `target/`) keep being indexed.
    pub excluded_dirs: Vec<String>,
    /// Which SQL dialect `.sql` buffers are **highlighted** as: `"oracle"`,
    /// `"postgres"`, or `"portable"` (the default). A setting and not a detection,
    /// because a `.sql` file in a Java project's resources carries nothing that says
    /// which engine it targets, and guessing wrong is visible: Oracle's `q'[…]'` and
    /// PostgreSQL's `$$ … $$` are each a broken string under the other's rules.
    /// `"portable"` uses the rules valid on both — the honest answer for a file
    /// nobody has classified. Empty is treated as `"portable"`.
    pub sql_dialect: String,
    /// How eagerly a string literal is taken for a regular expression without a `language=regex`
    /// comment: `"off"`, `"context"` (the pattern argument of `Pattern.compile`, `String.matches`,
    /// `@Pattern(regexp = …)`, `new RegExp(…)`, `Regex::new(…)`) or `"names"` (also a variable named
    /// like a pattern — a guess, so opt-in). Empty is treated as `"context"`.
    pub regex_detection: String,
    /// Patterns the user kept in the Regex Tester, by name.
    pub regex_saved: Vec<RegexPattern>,
    /// The patterns tried most recently in the Regex Tester, newest first. Capped by the frontend.
    pub regex_recent: Vec<RegexPattern>,
    /// Structural-search queries the user saved as templates.
    pub ssr_saved: Vec<SsrQuery>,
    /// The structural-search queries run most recently, newest first. Capped by the frontend.
    pub ssr_recent: Vec<SsrQuery>,
    /// Colour `TODO` / `FIXME` … in comments, by the keyword's kind. The TODO tool window scans for
    /// the same words (`comment_marker_keywords`), so the two always agree.
    pub comment_markers: bool,
    /// The words that mark a comment: the editor colours them and the TODO window lists them.
    /// Letters, digits and `_` only; an empty list falls back to the built-in eight.
    pub comment_marker_keywords: Vec<String>,
    /// Whether a marker must be written exactly as listed (`TODO`, not `todo`).
    pub comment_marker_case_sensitive: bool,
    /// A dot in the gutter on each line that holds a marker. Off by default: the scrollbar already points to them.
    pub comment_marker_gutter: bool,
    /// The build the split-button runs by default (and on Ctrl+F9): `"mvn"` (Maven compile) or
    /// `"validate"` (whole-project validation without compiling). Empty is treated as `"mvn"`.
    pub preferred_build_type: String,
    /// Whether to warm up the whole-project **validation cache** in the background right after a
    /// project finishes indexing, so the first explicit "Validate (no compile)" is instant (and the
    /// resolved data it computes is ready for navigation features). `true` by default; turn it off
    /// to avoid the one-shot background CPU on every open. The `#[serde(default)]` container fills a
    /// missing key from this struct's `Default` (→ `true`), so existing config files opt in.
    pub validate_on_open: bool,
    /// Which debug adapter to drive a native (Rust) debug session with: `codelldb`, `lldb-dap` or
    /// `gdb`. Empty = whichever is installed, in that order of preference.
    ///
    /// Worth pinning because the three are not interchangeable in the way that matters: only CodeLLDB
    /// renders Rust's own types, so a `Vec<T>` is its elements under one and a pointer and a length
    /// under the others. A pinned adapter that is missing is reported rather than silently replaced.
    #[serde(default)]
    pub debug_adapter: String,
    /// An explicit path to that adapter's executable, when it is somewhere the search does not look.
    #[serde(default)]
    pub debug_adapter_path: String,
    /// **Autosave**: write a modified buffer to disk automatically — after a short idle, on switching
    /// tabs, and when the window loses focus. `true` by default (IntelliJ-style); turn it off to save
    /// only explicitly (Ctrl+S).
    pub autosave: bool,
    /// **Fold runs of library frames** in the debugger's call stack: consecutive frames outside this
    /// project collapse into one expandable row. `true` by default — a stop inside a framework is
    /// forty frames of Spring and reflection around the three that are yours, and scrolling past
    /// them to find your own is what the fold exists to remove. Turn it off to see every frame.
    ///
    /// Here rather than per-repo because it is a preference about how *you* read a stack, not
    /// something about a project.
    pub collapse_library_frames: bool,
    /// **Packages a debugger step passes straight through**, as JDWP class-name patterns
    /// (`java.*`, `org.springframework.*`). Empty means "use the defaults" — see
    /// `bennu_be`'s `DEFAULT_STEP_EXCLUDES`, which is the JDK plus the machinery that sits
    /// between a caller and an injected bean.
    ///
    /// A pattern may carry a `*` at **one end only** — that is all the protocol accepts, and one
    /// with a star in the middle makes the VM refuse the whole step request, which reads as
    /// stepping having silently stopped working. Invalid entries are dropped rather than sent.
    ///
    /// Editable because the defaults are a judgement about whose code you are debugging: they
    /// make stepping into your own service usable and stepping into Spring impossible, and
    /// which of those you want is not something a default can know.
    pub step_excludes: Vec<String>,
    /// **Search the dependency jars too** in the Go-to navigator: two extra categories offering
    /// the classes and the files that are on the classpath but nowhere in the project tree —
    /// the `struts-default.xml` that declares an interceptor stack, a schema, a framework
    /// annotation whose package you are trying to remember.
    ///
    /// Off by default, and a setting rather than always-on, because it changes what the box
    /// *is*: with it on, the answer to a two-letter query includes a hundred thousand things
    /// you did not write. On a legacy project it is the difference between reading the
    /// framework and guessing at it; on a small one it is noise.
    ///
    /// It costs nothing until you type — those categories are searched in the backend, not
    /// shipped — but the first search after opening a project pays for listing the jars.
    pub search_dependencies: bool,
    /// **Auto-import on completion**: when accepting a type-name completion whose simple name resolves
    /// to a SINGLE class, add its `import` line automatically. `true` by default; off inserts just the
    /// name (import it later with Alt+Enter).
    pub auto_import: bool,
    /// **Java formatter — blank lines**: the most consecutive blank lines the formatter keeps
    /// between members. `1` by default; `0` removes them all.
    ///
    /// A setting because it is the one formatter decision people genuinely disagree about, and
    /// the one that shows up in a diff: a codebase written with two blank lines between methods
    /// gets its whole file rewritten by a formatter that keeps one.
    pub java_max_blank_lines: usize,
    /// **Java formatter — `case` bodies**: indent the statements under a `case` label one level
    /// in from it. `true` by default, which is the Sun/Oracle convention and IntelliJ's.
    pub java_indent_case_body: bool,
    /// **Java style** (Settings › Java Style): how generated code is written — and what a code template
    /// reads as `style`. Generated parameters and locals are `final`.
    pub java_final_params: bool,
    /// Locals are Lombok's `val`, where the project has Lombok.
    pub java_lombok_val: bool,
    /// Entities generated from a database table use Lombok's `@Getter`/`@Setter`. Written back by
    /// the Database tool window, so the last choice is the next default.
    pub java_entity_lombok: bool,
    /// Accessors of a generated entity are fluent: `name()` / `name(v)` returning `this`.
    pub java_entity_fluent: bool,
    /// The constructors a generated entity declares: `"default"` (none written — the one JPA needs is
    /// implicit) or `"all-args"` (one taking every column, plus the protected no-args one JPA then needs).
    pub java_entity_constructors: String,
    /// A generated entity carries Lombok's `@Builder` (with the constructors it needs). Lombok only.
    pub java_entity_builder: bool,
    /// What a generated entity's `equals`/`hashCode` compare: `"none"` (identity, nothing written) or
    /// `"id"` (the id fields — the form that stays stable across a persist).
    pub java_entity_equals: String,
    /// Which Picus connection each project is checked against, as `<connection id>=<project root>`.
    /// A flat list of strings rather than a table keyed by path: this struct is serialized as TOML,
    /// where a table has to follow every scalar. Opaque here — the frontend owns the pairing.
    pub picus_bindings: Vec<String>,
    /// What a MyBatis `${name}` stands for in a project, as `<root>\t<name>\t<value>`. Only the
    /// project knows (a table chosen by the caller, a column list); with a value the statement can
    /// be checked against the database. Opaque here — the frontend owns the format.
    pub mybatis_splices: Vec<String>,
    /// Locals are `var`, where the project is on Java 10 or later — Lombok's `val` winning where both apply.
    pub java_local_var: bool,
    /// A switch that yields a value is an arrow-style switch expression.
    pub java_switch_with_return: bool,
    /// A single-line generated body has a space inside its braces.
    pub java_space_in_braces: bool,
    /// Generated members are separated by a blank line.
    pub java_blank_line_between_members: bool,
    /// **Rust style** (Settings › Rust › Code Style): what a generated item's visibility is —
    /// `"pub"`, `"pub(crate)"` or `"private"`. What a code template reads as
    /// `style.rust.visibility`, already carrying its trailing space.
    ///
    /// Narrower than the Java half on purpose: `rustfmt` owns the formatting, and nothing here
    /// competes with it. These are the decisions a *generator* has to make and a formatter never
    /// touches.
    #[serde(default = "pub_crate")]
    pub rust_visibility: String,
    /// The traits a generated `struct` or `enum` derives, in the order they are written. Empty
    /// writes no `#[derive(…)]` line at all.
    #[serde(default = "debug_clone")]
    pub rust_derives: Vec<String>,
    /// Generated Rust items carry a `///` documentation line. `true` by default — a `pub` item
    /// without one is what `missing_docs` is about.
    #[serde(default = "yes")]
    pub rust_doc_comments: bool,
    /// How a generated fallible function says so: `"anyhow"`, `"thiserror"`, or `"std"` for a
    /// `Result<T, E>` spelled out. `"anyhow"` by default.
    #[serde(default = "anyhow")]
    pub rust_error_style: String,
    /// Inside an `impl`, write `Self` rather than the type's name. `true` by default, which is what
    /// Clippy's `use_self` asks for.
    #[serde(default = "yes")]
    pub rust_self_in_impl: bool,
    /// **Validation CPU budget**: the maximum worker threads the whole-project validation sweep
    /// (the background warm-up + the explicit "Validate — no compile") may use. `0` = auto (leave
    /// roughly half the cores free for the UI / go-to / completion); set a small number (e.g. `1` for
    /// single-threaded) so a big project's validation can't peg every core and freeze the editor.
    /// Doesn't affect the one-shot initial index build. `#[serde(default)]` fills a missing key with
    /// `0`, so existing config files get the auto behaviour.
    pub validation_threads: usize,
    /// **Indexing CPU budget**: the maximum worker threads the background sweeps may use — the
    /// initial index build, the reference walk behind find-usages, the encoding scan.
    ///
    /// `1` by default, which means **serial**. The previous behaviour was `available_parallelism −
    /// 2`, chosen to leave the foreground room and in practice leaving none: six saturated cores on
    /// an eight-core machine is felt as a stall in everything, the editor included, for as long as
    /// a large project takes to parse. A background job that makes the machine unusable has not
    /// earned its speed.
    ///
    /// Raise it when indexing feels slow and the machine has room — `0` restores the automatic
    /// budget. Distinct from [`validation_threads`](Self::validation_threads), which caps the
    /// separate whole-project validation sweep.
    pub index_threads: usize,
    /// **Local history**: keep a private record of what every project file used to be, so a
    /// save, a refactor or a delete can be undone long after the editor's own undo stack has
    /// moved on. `true` by default. Stored in Arbor's data directory, never inside the
    /// project — a history folder inside a repository is a folder that gets committed.
    pub local_history: bool,
    /// How many days of local history to keep. Labelled revisions, and each file's newest
    /// one, are kept regardless — a label is a promise, and a file whose only revision aged
    /// out would quietly stop having a history exactly when it is the last copy.
    pub local_history_days: u32,
    /// Ceiling on one project's local history, in megabytes. Over it, the oldest revisions go.
    pub local_history_max_mb: u64,
    /// Files bigger than this (megabytes) are not recorded. One 40 MB binary would spend the
    /// whole budget on a single revision that no diff can show anyway.
    pub local_history_max_file_mb: u64,
    /// Extra JDK install directories to search, **before** `JAVA_HOME` and each platform's standard
    /// install roots (see `bennu_classpath`'s `jdk_install_roots`). For a JDK installed somewhere
    /// non-standard — a portable SDK, an unpacked tarball — so the index can still resolve the
    /// standard library. Each is a JDK home (the dir holding `release`), or, on macOS, the `.jdk`
    /// bundle wrapping one.
    pub jdk_paths: Vec<String>,
    /// Per-project JDK override, keyed by absolute project-root path → Java version
    /// string (e.g. `"17"`). Present entries win over the pom-detected JDK.
    pub jdk_overrides: BTreeMap<String, String>,
    /// Per-project (or per-file) encoding override, keyed by absolute path → encoding
    /// label (e.g. `"Cp1252"`). Present entries win over the pom-declared encoding.
    pub encoding_overrides: BTreeMap<String, String>,
    /// How a file kind opens, keyed by lower-cased extension (`"df"`, `"tsv"`) → `"source"`,
    /// `"split"` (source with its preview beside it) or `"preview"` (the preview alone, as a full tab).
    /// By extension and not by file on purpose: how you like to read a dictionary or a table is a
    /// property of the kind of file, so closing one and opening another keeps the choice.
    pub file_view_modes: BTreeMap<String, String>,
    /// Which `application*.yml` / `application*.properties` a project's Spring
    /// `${placeholder}`s resolve against, keyed by absolute (forward-slashed) project root
    /// → absolute file path.
    ///
    /// A real project has several — `application.yml`, `application-dev.yml`, one per
    /// module — and which one is *running* is a launch argument, not something the sources
    /// reveal. So the editor doesn't guess: an absent entry resolves against the
    /// profile-less files (what Spring always loads), and an entry pins the user's choice.
    /// A stale path (the file was deleted or renamed) is ignored rather than breaking
    /// resolution.
    pub spring_property_files: BTreeMap<String, String>,
    /// Explicit **JSP → Struts action** binding, keyed by absolute (forward-slashed) JSP path →
    /// action qualified-name. For a view-only JSP (OGNL, no `<form>`) that maps to several actions
    /// — or none the reverse-lookup can see — the user pins which action the page's properties are
    /// checked/navigated against. Empty (the common case) → the binding is auto-resolved from the
    /// page's forms + the single reverse-lookup candidate.
    pub jsp_action_bindings: BTreeMap<String, String>,
    /// Which class a **session / request attribute** is, for one JSP: `"<jsp path>#session.user"`
    /// → the class's FQCN.
    ///
    /// A key written in Java (`session.put("user", …)`) is only typed automatically when every
    /// write agrees. The same key is routinely a different object in another flow, and nothing in
    /// the page says which — so the user picks, and the pick is stored per page.
    pub jsp_session_choices: BTreeMap<String, String>,
    /// Which declaration a **page variable** means on one JSP, when the page declares the name more than
    /// once with different values — `"<jsp path>#helper"` → the chosen declaration's value expression
    /// (`%{#session.dettaglio}`).
    ///
    /// A legacy page defines the helper it uses inside `<s:if>` / `<s:else>`, one declaration each, and
    /// which one a reference means is a fact about the request, not about the text. Stored as the
    /// expression rather than a position, so the pick survives edits above it and is ignored (not
    /// misapplied) once no declaration has that expression.
    pub jsp_var_choices: BTreeMap<String, String>,
    /// Which **dependencies contribute their Spring beans** to the Library beans view.
    ///
    /// Empty by default, and empty means no jar is ever opened — this reads a project's
    /// third-party code, which has to be asked for. The four axes are how a coordinate gets
    /// matched in practice: one artifact, a whole group, everything an organisation
    /// publishes (`com.acme.` — the trailing dot matters, since `com.acme` also admits
    /// `com.acmegroup`), or a naming convention (`acme-starter-`).
    ///
    /// The intended entries are your **own** shared modules, whose beans are plain
    /// `@Service` / `@Configuration` and therefore simply true. Allowlisting Spring Boot's
    /// own starters is allowed, but shows conditional beans — declarations Spring may or may
    /// not act on — which is why each one carries the conditions gating it and why none of
    /// them take part in injection resolution or in any diagnostic.
    ///
    /// A table, so it lives at the end: TOML requires every value before any table (see the
    /// note on this struct), and a scalar declared after this one would be read back as a
    /// key of it.
    pub library_beans: LibraryBeansConfig,
    /// **Language servers** — which ones may run, where their binaries are, and any the user
    /// added themselves. See [`LspConfig`].
    ///
    /// A table, so it must stay beside `library_beans` at the end of the struct.
    pub lsp: LspConfig,
    /// **Cargo / crates.io** — the one part of Bennu that reaches the network on its own. See
    /// [`CargoConfig`].
    ///
    /// A table: it stays at the end with the others.
    pub cargo: CargoConfig,
    /// **Maven Central** — the Java half of the same question crates.io answers for Rust. See
    /// [`MavenConfig`].
    ///
    /// A table: it stays at the end with the others.
    #[serde(default)]
    pub maven: MavenConfig,
    /// **First-run tour** — whether the user has been through Bennu's, and at which schema
    /// version. See [`OnboardingConfig`].
    ///
    /// Bennu's own, not the shell's: Corvus keeps the same two fields in `corvus/config.toml`,
    /// and finishing one tour is no reason to stop introducing the other product.
    ///
    /// A table: it stays at the end with the others.
    #[serde(default)]
    pub onboarding: OnboardingConfig,
    /// **New Project** — what the wizard remembers between runs. See [`NewProjectConfig`].
    ///
    /// A table: it stays at the end with the others.
    #[serde(default)]
    pub new_project: NewProjectConfig,
    /// **Profiler tools** — where the external profilers live. See [`ProfilerToolsConfig`].
    ///
    /// A table: it stays at the end with the others.
    #[serde(default)]
    pub profiler_tools: ProfilerToolsConfig,
    /// How the console draws the output of what Bennu runs. See [`LogViewConfig`].
    ///
    /// A table: it stays at the end with the others.
    #[serde(default)]
    pub log_view: LogViewConfig,
}

/// How the console draws program output.
///
/// **Purely presentational.** The buffer is never touched, so copy, save, search and the assistant
/// all still see the text the program wrote; this only decides what is drawn of it. The values of
/// the column fields are the frontend's own words (`time`/`rel`/`hide`, …) and are kept as strings
/// so a new choice there needs no change here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LogViewConfig {
    /// The clean view is on. Off draws every line as the program wrote it.
    pub clean: bool,
    /// `time` | `hide`.
    pub time: String,
    /// `text` | `letter` | `hide`.
    pub level: String,
    /// `hide` | `short` | `full`.
    pub thread: String,
    /// `abbr` | `last` | `full` | `hide`.
    pub logger: String,
    /// `show` | `hide` — every MDC entry (`tenant=acme`) of a line.
    pub mdc: String,
    /// MDC keys never drawn, whatever `mdc` says: the entry is removed, key and value.
    pub hidden_mdc: Vec<String>,
    /// Lowest level shown: `trace` … `error`.
    pub min_level: String,
    /// Collapse identical consecutive lines into one with a count.
    pub dedupe: bool,
    /// Fold the framework frames of a stack trace.
    pub fold_frames: bool,
    /// Packages that count as the user's code on top of the ones read from the project's sources.
    pub extra_own_packages: Vec<String>,
    /// Rules, applied top to bottom.
    pub rules: Vec<LogViewRule>,
}

impl Default for LogViewConfig {
    fn default() -> Self {
        Self {
            clean: false,
            time: "time".into(),
            level: "text".into(),
            thread: "hide".into(),
            logger: "abbr".into(),
            mdc: "show".into(),
            hidden_mdc: Vec::new(),
            min_level: "trace".into(),
            dedupe: true,
            fold_frames: true,
            extra_own_packages: Vec::new(),
            rules: Vec::new(),
        }
    }
}

/// One console rule: lines whose `field` matches are hidden, dimmed or highlighted.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LogViewRule {
    pub on: bool,
    /// `logger` | `message` | `thread` | `level`.
    pub field: String,
    /// `starts` | `contains` | `equals` | `regex`.
    pub op: String,
    pub value: String,
    /// `hide` | `dim` | `highlight`.
    pub action: String,
    /// CSS colour for `highlight`.
    pub color: String,
}

/// Where the profiler's external tools are, when the user says so.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ProfilerToolsConfig {
    /// A `samply` executable the user picked. Empty = use the copy Arbor downloaded, else the one
    /// on `PATH`. When set, it wins over both and a bad path is reported rather than skipped.
    pub samply_path: String,
}

/// What the New Project wizard remembers, so the common case is "type a name, Ctrl+Enter".
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct NewProjectConfig {
    /// The folder the last project was created in.
    pub last_location: String,
    /// The generator id the wizard opens on.
    pub last_generator: String,
    /// Whether "Create Git repository" was left on. Unset (`None`) reads as on.
    pub git_init: Option<bool>,
    /// Package-manager choice for the Node generators (`npm` / `pnpm` / `yarn`).
    pub package_manager: String,
    /// Group id / package prefix of the last Java project, offered as the next default.
    pub last_group: String,
}

/// Whether the user has been through Bennu's welcome tour.
///
/// `version` is a schema knob rather than a build number: the frontend re-opens the tour when
/// its own `CURRENT_ONBOARDING_VERSION` exceeds the stored one, which is how a release that
/// adds a genuinely new step gets to show it to somebody who has already been through the old
/// ones. `0` means never seen.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct OnboardingConfig {
    /// Finished or skipped at least once.
    pub completed: bool,
    /// The schema version that happened at.
    pub version: u32,
}

/// Cargo settings — specifically, Bennu's use of the crates.io index.
///
/// Everything else about a Rust project is read off the machine (the manifests, `Cargo.lock`, the
/// unpacked sources in `$CARGO_HOME`). Two questions cannot be: "is there a newer version of this
/// crate" and "what versions can I pick when adding one". Both are answered from
/// `index.crates.io`, and that deserves a switch rather than being an unannounced fact about the
/// editor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CargoConfig {
    /// Whether Bennu may query the crates.io index.
    ///
    /// `true` by default: a Rust editor that cannot say a dependency is three minor versions behind
    /// is missing something a Rust developer expects, and the traffic is one small text file per
    /// crate per [`Self::index_ttl_hours`]. Off makes Bennu entirely local again — version hints
    /// disappear, and adding a dependency still works, it just cannot offer the version list.
    pub crates_io: bool,
    /// How long a cached version list stays fresh, in hours.
    ///
    /// A day by default, which is the right order of magnitude for the question being asked: crates
    /// publish weekly at most, and "your dependency is behind" does not become more true by being
    /// checked hourly. `0` is read as the default rather than as "always refetch" — a TTL of zero
    /// would mean a request per crate per manifest open, which is exactly what the cache exists to
    /// prevent.
    pub index_ttl_hours: u32,
}

impl Default for CargoConfig {
    fn default() -> Self {
        Self { crates_io: true, index_ttl_hours: 24 }
    }
}

/// Maven Central — the one part of Bennu's **Java** side that reaches the network on its own.
///
/// The mirror image of [`CargoConfig`], and separate from it on purpose: the two switches are
/// pressed by different people for different reasons. A Java shop behind a corporate proxy that
/// only ever sees an internal Nexus wants this off and has no opinion about crates.io; a Rust
/// developer on a train is the other way round.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MavenConfig {
    /// Whether Bennu may read `maven-metadata.xml` from Maven Central — which is what the
    /// "newer version available" hints above a pom's dependencies are made of.
    ///
    /// `true` by default, and the traffic is one small XML file per artifact per
    /// [`Self::metadata_ttl_hours`]. Off makes the Java side entirely local again: the hints
    /// disappear, and nothing else changes — the classpath, the resolution and the diagnostics
    /// have never needed the network and still do not.
    pub central: bool,
    /// How long cached artifact metadata stays fresh, in hours.
    ///
    /// A day by default. A library does not release more than weekly, and "your dependency is four
    /// versions behind" does not become more true by being asked hourly. `0` reads as the default
    /// rather than as "always refetch" — that would be one request per dependency per pom open,
    /// which is exactly what the cache exists to prevent.
    pub metadata_ttl_hours: u32,
    /// Whether Bennu may ask OSV.dev which of a pom's dependencies have known vulnerabilities.
    ///
    /// `true` by default, because a vulnerability warning that has to be found and switched on is
    /// one most projects never see. Unlike [`Self::central`], it sends each dependency's
    /// `group:artifact` and version to a third party, so Settings → Java says so next to the toggle.
    /// Cached for [`Self::metadata_ttl_hours`].
    pub advisories: bool,
}

impl Default for MavenConfig {
    fn default() -> Self {
        Self { central: true, metadata_ttl_hours: 24, advisories: true }
    }
}

/// Language-server settings.
///
/// Bennu's Java intelligence is its own engine; every other language is served by an external
/// language server. The built-in catalogue (`bennu_lsp`'s `BUILTIN_SERVERS`) knows how to run
/// a handful of them, and [`servers`](Self::servers) is how a language nobody anticipated is
/// added without a new release.
///
/// Field order matters for TOML: the scalar and inline-array values are declared before the
/// map and the array-of-tables.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LspConfig {
    /// Master switch. `true` by default: a server is only ever started for a project whose
    /// root carries the matching manifest *and* whose binary is installed, so "on" costs
    /// nothing on a machine with nothing installed.
    pub enabled: bool,
    /// What rust-analyzer runs to produce **real** diagnostics on save: `check` or `clippy`.
    ///
    /// `check` by default, because it is what `cargo build` would have told you and it is the
    /// faster of the two. `clippy` is a superset — every `cargo check` error plus several hundred
    /// lints — and costs a slower build after each save, which on a large workspace is the
    /// difference between diagnostics landing in two seconds and in ten.
    ///
    /// Server-specific in an otherwise generic struct, which is deliberate rather than
    /// overlooked: it is the one such knob with a UI behind it, and the alternative — a free-form
    /// per-server JSON blob — cannot be safely edited by a toggle that does not know what else is
    /// in it. If a second one ever appears, a `[lsp.<server-id>]` section is its home, not a
    /// second scalar here.
    pub rust_check_command: String,
    /// Server ids the user turned off (`rust-analyzer`, or a custom server's id).
    ///
    /// A denylist rather than an allowlist so that a server added to the catalogue later
    /// works without the user editing anything — the same reason `step_excludes` is empty by
    /// default.
    pub disabled: Vec<String>,
    /// Explicit executable path per server id, for a binary discovery does not find (or a
    /// specific build the user wants). An absolute path wins over everything; a bare name is
    /// looked up like any command.
    pub server_paths: BTreeMap<String, String>,
    /// **User-defined servers**, for a language the catalogue does not cover. See
    /// [`CustomLspServer`]. An entry whose `id` matches a built-in replaces it, which is how
    /// a server is reconfigured rather than merely re-pointed.
    pub servers: Vec<CustomLspServer>,
    /// How long a language server with **no window showing its project** may sit idle before it is
    /// stopped, in seconds. `0` never stops one.
    ///
    /// Such a session exists because something asked a question about a project nobody has open —
    /// an AI client, in practice. Left alone it would live as long as the backend: rust-analyzer is
    /// most of a gigabyte resident, and the ceiling on how many is the number of projects that can
    /// be asked about, which is not a ceiling. This is the only thing that reclaims one.
    ///
    /// Ten minutes by default — long enough that a session of related questions never pays a cold
    /// restart, short enough that a machine does not accumulate them over an afternoon. A server a
    /// window opened is **never** stopped by this, whatever it says: something is on screen, and
    /// taking it away costs a rebuild the moment it is looked at.
    pub background_idle_timeout_secs: u64,
    /// How long a project may go **without being on screen or asked about** before everything it
    /// holds is released — its index, framework models and language servers — in seconds. `0`
    /// keeps every project loaded.
    ///
    /// A workspace keeps all its members listed, and before this it kept them all loaded: switching
    /// through five projects left five indexes and a rust-analyzer apiece until the workspace
    /// closed. The project on screen is never released; leaving it starts the clock. Coming back
    /// after it re-opens the project — the index is read back from its files on disk, a language
    /// server starts cold.
    ///
    /// Here rather than in a section of its own because it governs the same trade the setting above
    /// does — memory held against a cold start — and the two sit side by side in the settings.
    pub inactive_project_release_secs: u64,
}

impl Default for LspConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rust_check_command: "check".to_string(),
            disabled: Vec::new(),
            server_paths: BTreeMap::new(),
            servers: Vec::new(),
            background_idle_timeout_secs: 600,
            inactive_project_release_secs: 600,
        }
    }
}

/// One language server the user configured by hand.
///
/// The same fields the built-in catalogue carries, because the two are interchangeable by
/// design: anything Bennu can do for Rust it can do for a language whose server is described
/// here, with no code change.
///
/// All fields are scalars or inline arrays, so this serializes as an
/// `[[lsp.servers]]` array-of-tables.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CustomLspServer {
    /// Stable id — the key for a path override or a disable. Required; an entry without one
    /// is ignored.
    pub id: String,
    /// Display name. Falls back to `id` when empty.
    pub name: String,
    /// The LSP `languageId` to send in `didOpen` (`"zig"`, `"ruby"`). Falls back to `id`.
    ///
    /// Worth setting correctly: some servers branch on it, and it is also Bennu's own key for
    /// "which server owns this language".
    pub language: String,
    /// The executable. Looked up the same way a catalogue command is (an absolute path is
    /// used as-is).
    pub command: String,
    /// Arguments. Several servers default to a socket and need `--stdio` here.
    pub args: Vec<String>,
    /// File extensions it serves, without dots (`["zig"]`). Required — an entry serving no
    /// extension can never be selected.
    pub extensions: Vec<String>,
    /// Files whose presence marks a workspace root (`["build.zig"]`). Required, and the real
    /// gate: without a marker above the file there is no workspace to open, so nothing starts
    /// — which is what keeps a stray `.py` in a Java repo from spawning a Python server.
    pub root_markers: Vec<String>,
    /// `initializationOptions` as a **JSON string** (`'{"checkOnSave":true}'`).
    ///
    /// A string rather than a nested table because these are arbitrary server-defined JSON —
    /// booleans, nested objects, arrays of objects — and TOML cannot express all of it without
    /// a conversion whose edge cases would silently change what the server receives. Invalid
    /// JSON is ignored and logged rather than failing the whole config.
    pub initialization_options: String,
}

/// Which dependencies' beans are read. See [`BennuConfig::library_beans`].
///
/// Mirrors `bennu_spring::prelude::LibraryBeanAllowlist`, and deliberately does not reuse
/// it: this is the persisted wire shape, and `bennu-core` has no business depending on a
/// framework crate to describe its own config file. The one conversion lives where the two
/// meet (`bennu-be`), which is also the only place that could get it wrong.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LibraryBeansConfig {
    /// Exact group ids (`com.acme.platform`).
    pub group_id: Vec<String>,
    /// Group-id prefixes (`com.acme.`).
    pub group_id_prefix: Vec<String>,
    /// Exact artifact ids (`shared-security`).
    pub artifact_id: Vec<String>,
    /// Artifact-id prefixes (`acme-starter-`).
    pub artifact_id_prefix: Vec<String>,
}

/// `true`, for a `#[serde(default)]` on a boolean whose absence must not read as "off".
///
/// A bare `#[serde(default)]` on a `bool` is `false`, so a config written before a new
/// opt-out setting existed would silently arrive with the feature disabled.
/// A regular expression kept by the Regex Tester, with the test text and replacement it was tried
/// against. `flavour` is `"java"`, `"js"` or `"rust"`; `flags` are that flavour's flag letters.
/// A structural-search query kept in the config: a saved template (named) or a recent run (no name).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SsrQuery {
    /// The template's name; empty for a recent run.
    pub title: String,
    pub query: String,
    pub replacement: String,
    /// `"java"`, `"jsp"` or `"jsp-java"`.
    pub dialect: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RegexPattern {
    pub name: String,
    pub pattern: String,
    pub flags: String,
    pub flavour: String,
    pub text: String,
    pub replacement: String,
}

fn cmd_debounce() -> u32 {
    200
}

fn yes() -> bool {
    true
}

/// The designed strength of the learned completion signals, in percent — a bare
/// `#[serde(default)]` on a `u32` would be `0`, which silently turns them all off.
fn full_strength() -> u32 {
    100
}

/// The model's confidence threshold, in percent, for a config written before the setting existed.
fn flc_default_confidence() -> u32 {
    70
}

/// The default Rust visibility for generated items. `pub(crate)` rather than `pub`: a generator
/// that makes everything public writes a crate's API by accident.
fn pub_crate() -> String {
    "pub(crate)".to_string()
}

/// The two traits almost every generated type wants.
fn debug_clone() -> Vec<String> {
    vec!["Debug".to_string(), "Clone".to_string()]
}

// The assistant's settings live in `imber-core` (Corvus reads the same table); re-exported so this config keeps its shape.
pub use imber_core::prelude::{AssistantConfig, LimitsConfig, MAX_GENERAL_CONTEXT_CHARS};

/// The default error style — the one a binary reaches for.
fn anyhow() -> String {
    "anyhow".to_string()
}

impl Default for BennuConfig {
    fn default() -> Self {
        Self {
            default_encoding: "UTF-8".to_string(),
            indent_width: 4,
            indent_with_tabs: false,
            font_size: 13,
            word_wrap: false,
            show_whitespace: false,
            show_line_numbers: true,
            show_problem_markers: false,
            highlight_current_line: true,
            caret_style: "line".to_string(),
            caret_width: "normal".to_string(),
            caret_blink: "standard".to_string(),
            caret_color: "auto".to_string(),
            folding_enabled: true,
            assistant: AssistantConfig::default(),
            fold_block_comments: false,
            fold_imports: true,
            fold_sql_nested_queries: false,
            completion_auto_popup: true,
            completion_delay_ms: 150,
            completion_case_sensitive: false,
            completion_import_census: true,
            completion_smart_name_affinity: true,
            completion_smart_project_usage: true,
            completion_smart_sequence: true,
            completion_smart_chain: true,
            completion_smart_context: true,
            completion_smart_statements: true,
            completion_smart_ghost_text: true,
            completion_motion: false,
            completion_smart_strength: 100,
            flc_enabled: false,
            flc_model_dir: String::new(),
            flc_min_confidence: 70,
            flc_logs: true,
            flc_alternatives: false,
            flc_check: true,
            flc_profile_project: true,
            flc_profile_global: true,
            flc_feedback: true,
            flc_learn: false,
            cmd_enabled: true,
            cmd_hints: true,
            cmd_suggest: true,
            cmd_comment: true,
            cmd_format: true,
            cmd_debounce_ms: 200,
            cmd_tour_seen: false,
            http_tint: true,
            http_url_colors: true,
            http_resolved_url: true,
            http_lens_run: true,
            http_lens_curl: true,
            http_lens_controller: true,
            http_lens_usages: true,
            http_lens_answer: true,
            flc_ignore_commented_code: false,
            flc_learn_keep_text: false,
            flc_learn_notify: false,
            flc_layer_names: true,
            flc_layer_ngram: true,
            flc_layer_creation: false,
            flc_layer_echo: false,
            flc_layer_habits: true,
            spell_check_roots: Vec::new(),
            html_scripts_allowed: Vec::new(),
            log_view: LogViewConfig::default(),
            maven_auto_download: true,
            markdown_live_preview: true,
            history_diff_split: true,
            blame_show_message: false,
            profiler_hints: true,
            ask_chip: true,
            show_change_markers: true,
            dtolab_idle_minutes: 10,
            // The names the settings page has always shown in this box. `target` and `.idea` are
            // already skipped by the walker's own rules; `build` (a Gradle output tree) is not,
            // and is the one that earns the default.
            excluded_dirs: ["target", ".git", ".idea", "build"]
                .into_iter()
                .map(String::from)
                .collect(),
            sql_dialect: "portable".to_string(),
            regex_detection: "context".to_string(),
            regex_saved: Vec::new(),
            regex_recent: Vec::new(),
            ssr_saved: Vec::new(),
            ssr_recent: Vec::new(),
            comment_markers: true,
            comment_marker_keywords: ["TODO", "FIXME", "HACK", "XXX", "NOTE", "BUG", "OPTIMIZE", "DEPRECATED"]
                .into_iter()
                .map(String::from)
                .collect(),
            comment_marker_case_sensitive: true,
            comment_marker_gutter: false,
            preferred_build_type: "mvn".to_string(),
            validate_on_open: true,
            // Empty = whichever adapter is installed, preferring the one that renders Rust's own
            // types. Naming one here would pin every user to a debugger they may not have.
            debug_adapter: String::new(),
            debug_adapter_path: String::new(),
            autosave: true,
            collapse_library_frames: true,
            // Empty = the backend's defaults. Writing the list here would freeze a user's
            // config to whatever the defaults were the day they first saved it.
            step_excludes: Vec::new(),
            local_history: true,
            local_history_days: 7,
            local_history_max_mb: 256,
            local_history_max_file_mb: 4,
            search_dependencies: false,
            auto_import: true,
            // The formatter's own defaults, so a config file that predates these keys formats
            // exactly as it did before they existed.
            java_max_blank_lines: 1,
            java_indent_case_body: true,
            java_final_params: false,
            java_lombok_val: false,
            java_entity_lombok: false,
            java_entity_fluent: false,
            java_entity_constructors: "default".to_string(),
            java_entity_builder: false,
            java_entity_equals: "none".to_string(),
            picus_bindings: Vec::new(),
            mybatis_splices: Vec::new(),
            java_local_var: false,
            java_switch_with_return: true,
            java_space_in_braces: false,
            java_blank_line_between_members: true,
            rust_visibility: pub_crate(),
            rust_derives: debug_clone(),
            rust_doc_comments: true,
            rust_error_style: anyhow(),
            rust_self_in_impl: true,
            validation_threads: 0,
            index_threads: 1,
            jdk_paths: Vec::new(),
            jdk_overrides: BTreeMap::new(),
            encoding_overrides: BTreeMap::new(),
            file_view_modes: BTreeMap::new(),
            spring_property_files: BTreeMap::new(),
            jsp_action_bindings: BTreeMap::new(),
            jsp_session_choices: BTreeMap::new(),
            jsp_var_choices: BTreeMap::new(),
            library_beans: LibraryBeansConfig::default(),
            lsp: LspConfig::default(),
            cargo: CargoConfig::default(),
            maven: MavenConfig::default(),
            onboarding: OnboardingConfig::default(),
            new_project: NewProjectConfig::default(),
            profiler_tools: ProfilerToolsConfig::default(),
        }
    }
}

/// One project's editor **session** inside a workspace — its open tabs (which may include files
/// opened from OTHER workspace projects; the FE flags those as foreign) + the active tab. Nested
/// as an array-of-tables under [`BennuWorkspace`], so its fields are all scalars/inline-arrays.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ProjectSession {
    /// Absolute (forward-slashed) project root — the session key.
    pub root: String,
    /// The open editor tabs (file paths) in tab order, at last change.
    pub open_files: Vec<String>,
    /// The active tab (one of `open_files`), or empty.
    pub active_file: String,
    /// Where the caret was in each open tab, `"line:col"` (both 1-based) with an optional
    /// `":scrollTop"` suffix (pixels) for how far the page was scrolled, **positionally aligned
    /// with `open_files`**; `""` for a tab the caret never visited. Opaque here: the FE owns the
    /// format.
    ///
    /// A parallel array rather than a `path → caret` table because this struct is serialized as a
    /// TOML *array-of-tables* (`[[workspaces.projects]]`), where every field must be a scalar or
    /// an inline array — a nested table here would have to be emitted after the arrays and is the
    /// classic way to trip `toml`'s "values must be emitted before tables".
    ///
    /// Read defensively: a shorter (or absent) list means "no remembered caret" for the tabs it
    /// does not reach, which is exactly what a file written by an older build looks like.
    pub open_carets: Vec<String>,
    /// The tabs of the editor's **second pane**, in order, while it is split — a subset of
    /// `open_files`, which stays the whole list (so a build that knows no split still opens every
    /// tab, in one pane). Omitted when the editor is not split.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub split_files: Vec<String>,
    /// The active tab of the first pane, when split. `active_file` is the FOCUSED pane's, so the
    /// other pane's is what would otherwise be lost. Omitted when empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub first_active: String,
    /// The active tab of the second pane. Omitted when empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub split_active: String,
    /// Rows of Bennu's trees the user opened against their default, as `<tree>:<stable key>` —
    /// `project:core/src/main/java` (a folder, relative to the root), `maven:module/app/plugins`.
    /// Opaque here: the FE owns the key scheme. Two flat lists rather than a `key → open` table
    /// for the same array-of-tables reason as [`Self::open_carets`]. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expanded: Vec<String>,
    /// Rows closed against their default, same keys as [`Self::expanded`]. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collapsed: Vec<String>,
    /// Navigation history's **Back** stops (Ctrl+Alt+←), oldest first, each `"line:col:file"`.
    /// Opaque here: the FE owns the format. Flat lists for the same array-of-tables reason as
    /// [`Self::open_carets`]. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nav_back: Vec<String>,
    /// The **Forward** stops, same format as [`Self::nav_back`]. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nav_forward: Vec<String>,
}

/// One named **workspace** — an ordered set of Java projects, each with its own editor session,
/// so switching workspace reopens a whole different set of projects where the user left off. The
/// same project may belong to several workspaces (each keeps its own tabs). Mirrors Corvus's
/// `WorkspaceDef` (id / name / color) minus the git-specific parts (groups, repo registry).
///
/// Field order matters for TOML: the scalar fields precede the array-of-tables (`projects`), or
/// `toml` fails with "values must be emitted before tables".
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BennuWorkspace {
    /// Stable id (FE-generated uuid). Empty only in a legacy single-workspace file (migrated).
    pub id: String,
    /// Display name (e.g. "Backend legacy"). '' for the implicit default workspace.
    pub name: String,
    /// Palette index (0..11) for the workspace monogram — mirrors Corvus `color_idx`.
    pub color_idx: u8,
    /// Root of the active project (one of `projects[].root`), or '' when empty.
    pub active_project: String,
    /// The member projects + their sessions, in switch order.
    pub projects: Vec<ProjectSession>,
}

/// The persisted workspace store (`arbor/profiles/<active>/bennu/workspace.toml`) — every named
/// workspace plus which one is active. Kept in its own file (not `config.toml`): volatile session
/// state that churns on every tab open/close, distinct from the stable editor settings.
///
/// Field order matters for TOML: the scalar `active_id` precedes the array-of-tables `workspaces`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BennuWorkspaces {
    /// Id of the active workspace (one of `workspaces[].id`), or '' when there are none.
    pub active_id: String,
    /// Every workspace, in display order.
    pub workspaces: Vec<BennuWorkspace>,
}

// ── Persistence ────────────────────────────────────────────────────────────────

/// bennu's own config file: `arbor/profiles/<active>/bennu/config.toml`. Resolved
/// directly (not pushed by the shell) — `init_active_profile()` ran in `main`.
pub fn config_path() -> PathBuf {
    arbor_core::prelude::bennu_config_path("config.toml")
}

/// Read the bennu config. A missing / unparseable file yields defaults, never an
/// error — editor settings are non-critical and self-heal to defaults.
pub fn load() -> BennuConfig {
    if let Ok(text) = std::fs::read_to_string(config_path()) {
        if let Ok(cfg) = toml::from_str::<BennuConfig>(&text) {
            return cfg;
        }
    }
    BennuConfig::default()
}

/// Persist the bennu config to its own file (pretty TOML), creating the dir if
/// needed.
pub fn save(cfg: &BennuConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

/// bennu's workspace-session file: `arbor/profiles/<active>/bennu/workspace.toml`. Resolved
/// directly (not pushed by the shell) — `init_active_profile()` ran in `main`.
pub fn workspace_path() -> PathBuf {
    arbor_core::prelude::bennu_config_path("workspace.toml")
}

/// Read the workspace store. A missing / unparseable file yields an empty store, never an error
/// (a corrupt session must never block the window from opening).
///
/// **Migration**: a file written before named workspaces existed is a bare [`BennuWorkspace`]
/// (top-level `name` / `active_project` / `projects`). When the new [`BennuWorkspaces`] parse
/// yields no workspaces, we retry as the legacy shape and wrap the single workspace, so the last
/// session is preserved across the upgrade instead of silently dropped.
///
/// A file that is missing, unreadable, unparseable **or empty** falls back to `workspace.toml.bak`,
/// the last good copy [`save_workspaces`] keeps: a session torn in half by a crash mid-write must
/// restore the one before it, not an empty window that the first save then makes permanent.
pub fn load_workspaces() -> BennuWorkspaces {
    load_workspaces_from(&workspace_path())
}

/// The sibling file holding the last good store (`workspace.toml` → `workspace.toml.bak`).
fn workspace_backup_path(path: &std::path::Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    PathBuf::from(name)
}

/// A store read from `path`, or `None` when the file is absent, unparseable or holds no workspace.
fn read_workspaces(path: &std::path::Path) -> Option<BennuWorkspaces> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(parse_workspaces(&text)).filter(|s| !s.workspaces.is_empty())
}

fn load_workspaces_from(path: &std::path::Path) -> BennuWorkspaces {
    read_workspaces(path)
        .or_else(|| read_workspaces(&workspace_backup_path(path)))
        .unwrap_or_default()
}

/// Pure parse of a `workspace.toml` body into a [`BennuWorkspaces`], applying the legacy
/// single-workspace migration. Split from [`load_workspaces`] so the parse + migration is unit
/// testable without touching the filesystem.
fn parse_workspaces(text: &str) -> BennuWorkspaces {
    if let Ok(store) = toml::from_str::<BennuWorkspaces>(text) {
        if !store.workspaces.is_empty() {
            return store;
        }
    }
    // Legacy single-workspace file → wrap it into a default-named workspace.
    if let Ok(mut legacy) = toml::from_str::<BennuWorkspace>(text) {
        if !legacy.projects.is_empty() {
            if legacy.id.is_empty() {
                legacy.id = "default".to_string();
            }
            let active_id = legacy.id.clone();
            return BennuWorkspaces { active_id, workspaces: vec![legacy] };
        }
    }
    BennuWorkspaces::default()
}

/// Persist the workspace store (pretty TOML), creating the dir if needed.
///
/// **Atomic and serialised.** Requests reach the backend on a worker thread each, so two saves in
/// quick succession used to be able to interleave, and a plain `fs::write` truncates before it
/// writes — a kill or crash in between left an empty or half file, which read back as "no
/// session". Now: one writer at a time, the new text goes to a temp file and is renamed over the
/// old one, and the previous good file is kept as `workspace.toml.bak` first.
pub fn save_workspaces(store: &BennuWorkspaces) -> Result<(), String> {
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = WRITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    save_workspaces_to(&workspace_path(), store)
}

fn save_workspaces_to(path: &std::path::Path, store: &BennuWorkspaces) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(store).map_err(|e| e.to_string())?;
    // Keep the file we are about to replace, but only if it is itself a good one: copying a torn
    // file over the backup would throw away the one copy that still reads.
    if read_workspaces(path).is_some() {
        let _ = std::fs::copy(path, workspace_backup_path(path));
    }
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_auto_mode_reads_as_accept_edits_and_the_new_words_stay() {
        let read = |word: &str| toml::from_str::<AssistantConfig>(&format!("mode = \"{word}\"")).unwrap().mode;
        assert_eq!(read("auto"), "accept_edits", "the choice made with the old switch survives");
        assert_eq!(read("manual"), "manual");
        assert_eq!(read("accept_edits"), "accept_edits");
        assert_eq!(read("autonomous"), "autonomous");
        assert_eq!(toml::from_str::<AssistantConfig>("").unwrap().mode, "manual", "a file with no mode is the cautious one");
        // And what is written back is the new word.
        let text = toml::to_string_pretty(&toml::from_str::<AssistantConfig>("mode = \"auto\"").unwrap()).unwrap();
        assert!(text.contains("mode = \"accept_edits\""), "{text}");
    }

    fn ws(id: &str, name: &str, roots: &[&str]) -> BennuWorkspace {
        BennuWorkspace {
            id: id.to_string(),
            name: name.to_string(),
            color_idx: 3,
            active_project: roots.first().copied().unwrap_or("").to_string(),
            projects: roots
                .iter()
                .map(|r| ProjectSession {
                    root: (*r).to_string(),
                    open_files: vec![format!("{r}/A.java")],
                    active_file: format!("{r}/A.java"),
                    open_carets: vec!["12:5".to_string()],
                    ..Default::default()
                })
                .collect(),
        }
    }

    /// A temp directory that cleans up after itself.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("bennu-ws-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_torn_workspace_file_restores_the_previous_save() {
        let dir = Scratch::new("torn");
        let path = dir.0.join("workspace.toml");
        let first = BennuWorkspaces { active_id: "a".into(), workspaces: vec![ws("a", "One", &["/p/one"])] };
        let second = BennuWorkspaces { active_id: "a".into(), workspaces: vec![ws("a", "One", &["/p/one", "/p/two"])] };
        save_workspaces_to(&path, &first).unwrap();
        save_workspaces_to(&path, &second).unwrap();
        // A crash mid-write: the live file is left empty.
        std::fs::write(&path, "").unwrap();
        let read = load_workspaces_from(&path);
        assert_eq!(read.workspaces.len(), 1, "the backup is read instead of an empty store");
        assert_eq!(read.workspaces[0].projects.len(), 1, "it is the save before the last one");
        // And the next save does not overwrite the good backup with the torn file.
        save_workspaces_to(&path, &second).unwrap();
        assert_eq!(load_workspaces_from(&path).workspaces[0].projects.len(), 2);
    }

    #[test]
    fn a_missing_workspace_file_is_an_empty_store() {
        let dir = Scratch::new("missing");
        assert!(load_workspaces_from(&dir.0.join("workspace.toml")).workspaces.is_empty());
    }

    /// A workspace with **no projects** round-trips.
    ///
    /// This is the shape a freshly-created workspace has, and it is the shape the release
    /// data-loss report was about: workspaces appeared, projects did not. An empty
    /// array-of-tables is also the case a pretty TOML serializer is most likely to emit
    /// differently, so it is pinned rather than assumed.
    #[test]
    fn an_empty_workspace_round_trips() {
        let store = BennuWorkspaces {
            active_id: "w1".to_string(),
            workspaces: vec![ws("w1", "Scratch", &[])],
        };
        let text = toml::to_string_pretty(&store).expect("serializes");
        let back = parse_workspaces(&text);
        assert_eq!(back.active_id, "w1");
        assert_eq!(back.workspaces.len(), 1, "an empty workspace is still a workspace");
        assert_eq!(back.workspaces[0].name, "Scratch");
        assert!(back.workspaces[0].projects.is_empty());
    }

    /// The legacy migration must fire **only** on a legacy file. A real store whose workspaces
    /// happen to hold no projects is not one — reading it as legacy would drop every workspace in
    /// it, which is the same data loss by a different route.
    #[test]
    fn a_real_store_is_never_read_as_a_legacy_file() {
        let text = toml::to_string_pretty(&BennuWorkspaces {
            active_id: "w1".to_string(),
            workspaces: vec![ws("w1", "A", &[]), ws("w2", "B", &[])],
        })
        .expect("serializes");
        let back = parse_workspaces(&text);
        assert_eq!(back.workspaces.len(), 2);
    }

    /// A file written by a **newer** Bennu still loads. Every persisted struct here is
    /// `#[serde(default)]`, and this is what that buys: an added field does not turn one upgrade
    /// into an erased session, which without the default would be a parse error, then the legacy
    /// retry, then an empty store written back over the file.
    #[test]
    fn an_unknown_field_does_not_discard_the_file() {
        let text = "\
active_id = \"w1\"
future_flag = true

[[workspaces]]
id = \"w1\"
name = \"A\"
color_idx = 2
active_project = \"/p\"
theme = \"neon\"

[[workspaces.projects]]
root = \"/p\"
open_files = [\"/p/A.java\"]
active_file = \"/p/A.java\"
scroll = 42
";
        let back = parse_workspaces(text);
        assert_eq!(back.active_id, "w1");
        assert_eq!(back.workspaces.len(), 1);
        assert_eq!(back.workspaces[0].projects.len(), 1, "the session survived the unknown keys");
    }

    /// A store with nested projects round-trips through pretty TOML (field order — scalars before
    /// the `projects` / `workspaces` arrays-of-tables — must not trip "values before tables").
    #[test]
    fn workspaces_toml_round_trip() {
        let store = BennuWorkspaces {
            active_id: "w1".to_string(),
            workspaces: vec![ws("w1", "Backend", &["c:/a", "c:/b"]), ws("w2", "Portal", &["c:/a"])],
        };
        let text = toml::to_string_pretty(&store).expect("serialize");
        let back = parse_workspaces(&text);
        assert_eq!(back.active_id, "w1");
        assert_eq!(back.workspaces.len(), 2);
        assert_eq!(back.workspaces[0].name, "Backend");
        assert_eq!(back.workspaces[0].color_idx, 3);
        assert_eq!(back.workspaces[0].projects.len(), 2);
        assert_eq!(back.workspaces[0].projects[1].root, "c:/b");
        assert_eq!(back.workspaces[1].active_project, "c:/a");
    }

    /// The same project may live in more than one workspace — a shared root is not deduped away.
    #[test]
    fn shared_project_across_workspaces() {
        let store = BennuWorkspaces {
            active_id: "w2".to_string(),
            workspaces: vec![ws("w1", "A", &["c:/shared"]), ws("w2", "B", &["c:/shared"])],
        };
        let back = parse_workspaces(&toml::to_string_pretty(&store).unwrap());
        assert_eq!(back.workspaces[0].projects[0].root, "c:/shared");
        assert_eq!(back.workspaces[1].projects[0].root, "c:/shared");
    }

    /// A legacy single-workspace file (no `[[workspaces]]` table, top-level `projects`) migrates
    /// into a one-member store with a synthesized id, instead of being dropped.
    #[test]
    fn legacy_single_workspace_migrates() {
        let legacy = "active_project = \"c:/proj\"\n\
                      [[projects]]\n\
                      root = \"c:/proj\"\n\
                      open_files = [\"c:/proj/Main.java\"]\n\
                      active_file = \"c:/proj/Main.java\"\n";
        let store = parse_workspaces(legacy);
        assert_eq!(store.workspaces.len(), 1);
        assert_eq!(store.workspaces[0].id, "default");
        assert_eq!(store.active_id, "default");
        assert_eq!(store.workspaces[0].projects[0].root, "c:/proj");
    }

    /// The remembered carets survive the TOML round trip, and a file written before they existed
    /// still loads — with no carets rather than with none of its tabs.
    #[test]
    fn carets_round_trip_and_an_older_file_still_loads() {
        let store = BennuWorkspaces {
            active_id: "w1".to_string(),
            workspaces: vec![ws("w1", "Backend", &["c:/a"])],
        };
        let back = parse_workspaces(&toml::to_string_pretty(&store).unwrap());
        assert_eq!(back.workspaces[0].projects[0].open_carets, vec!["12:5".to_string()]);

        // Exactly what a session written by a build without this field looks like.
        let older = "active_id = \"w1\"\n\
                     [[workspaces]]\n\
                     id = \"w1\"\n\
                     active_project = \"/p\"\n\
                     [[workspaces.projects]]\n\
                     root = \"/p\"\n\
                     open_files = [\"/p/A.java\"]\n\
                     active_file = \"/p/A.java\"\n";
        let old = parse_workspaces(older);
        assert_eq!(old.workspaces[0].projects[0].open_files.len(), 1, "the tabs survived");
        assert!(old.workspaces[0].projects[0].open_carets.is_empty(), "no caret is remembered");
    }

    /// A split editor survives the TOML round trip, is left out of the file when there is none, and a
    /// session written before it existed still loads with all its tabs.
    #[test]
    fn a_split_round_trips_and_an_older_file_still_loads() {
        let mut store = BennuWorkspaces {
            active_id: "w1".to_string(),
            workspaces: vec![ws("w1", "Backend", &["c:/a", "c:/b"])],
        };
        {
            let first = &mut store.workspaces[0].projects[0];
            first.open_files = vec!["c:/a/A.java".into(), "c:/a/B.java".into(), "c:/a/C.java".into()];
            first.split_files = vec!["c:/a/C.java".into()];
            first.first_active = "c:/a/B.java".into();
            first.split_active = "c:/a/C.java".into();
        }
        let text = toml::to_string_pretty(&store).expect("serializes");
        let back = parse_workspaces(&text);
        let first = &back.workspaces[0].projects[0];
        assert_eq!(first.split_files, vec!["c:/a/C.java"]);
        assert_eq!((first.first_active.as_str(), first.split_active.as_str()), ("c:/a/B.java", "c:/a/C.java"));
        assert_eq!(first.open_files.len(), 3, "the whole list is still the whole list");

        let second = &back.workspaces[0].projects[1];
        assert!(second.split_files.is_empty() && second.first_active.is_empty());
        assert_eq!(text.matches("split_files").count(), 1, "an unsplit project writes nothing");

        let older = "active_id = \"w1\"\n\
                     [[workspaces]]\n\
                     id = \"w1\"\n\
                     active_project = \"/p\"\n\
                     [[workspaces.projects]]\n\
                     root = \"/p\"\n\
                     open_files = [\"/p/A.java\", \"/p/B.java\"]\n";
        let old = parse_workspaces(older);
        assert_eq!(old.workspaces[0].projects[0].open_files.len(), 2);
        assert!(old.workspaces[0].projects[0].split_files.is_empty());
    }

    /// Back / Forward stops survive the TOML round trip (a Windows path's colon included), and a
    /// project that has none writes nothing.
    #[test]
    fn navigation_stops_round_trip_and_an_empty_history_writes_nothing() {
        let mut store = BennuWorkspaces {
            active_id: "w1".to_string(),
            workspaces: vec![ws("w1", "Backend", &["c:/a", "c:/b"])],
        };
        store.workspaces[0].projects[0].nav_back = vec!["12:5:c:/a/A.java".to_string(), "3:1:c:/a/B.java".to_string()];
        store.workspaces[0].projects[0].nav_forward = vec!["40:2:c:/a/C.java".to_string()];

        let text = toml::to_string_pretty(&store).expect("serializes");
        let back = parse_workspaces(&text);
        assert_eq!(back.workspaces[0].projects[0].nav_back, vec!["12:5:c:/a/A.java", "3:1:c:/a/B.java"]);
        assert_eq!(back.workspaces[0].projects[0].nav_forward, vec!["40:2:c:/a/C.java"]);
        assert!(back.workspaces[0].projects[1].nav_back.is_empty());
        assert_eq!(text.matches("nav_back").count(), 1, "an empty list is not written");
    }

    /// The remembered tree rows survive the TOML round trip, are left out of the file when there
    /// are none, and a session written before they existed still loads with its tabs.
    #[test]
    fn tree_expansion_round_trips_and_an_older_file_still_loads() {
        let mut store = BennuWorkspaces {
            active_id: "w1".to_string(),
            workspaces: vec![ws("w1", "Backend", &["c:/a", "c:/b"])],
        };
        store.workspaces[0].projects[0].expanded =
            vec!["maven:module/app".to_string(), "project:core/src".to_string()];
        store.workspaces[0].projects[0].collapsed = vec!["maven:module/app/lifecycle".to_string()];

        let text = toml::to_string_pretty(&store).expect("serializes");
        let back = parse_workspaces(&text);
        let first = &back.workspaces[0].projects[0];
        assert_eq!(first.expanded, vec!["maven:module/app", "project:core/src"]);
        assert_eq!(first.collapsed, vec!["maven:module/app/lifecycle"]);
        assert_eq!(first.open_carets, vec!["12:5"], "the carets are not disturbed");

        let second = &back.workspaces[0].projects[1];
        assert!(second.expanded.is_empty() && second.collapsed.is_empty());
        assert_eq!(text.matches("expanded").count(), 1, "an empty list is not written");

        let older = "active_id = \"w1\"\n\
                     [[workspaces]]\n\
                     id = \"w1\"\n\
                     active_project = \"/p\"\n\
                     [[workspaces.projects]]\n\
                     root = \"/p\"\n\
                     open_files = [\"/p/A.java\"]\n\
                     active_file = \"/p/A.java\"\n";
        let old = parse_workspaces(older);
        assert_eq!(old.workspaces[0].projects[0].open_files.len(), 1, "the tabs survived");
        assert!(old.workspaces[0].projects[0].expanded.is_empty(), "nothing is remembered open");
    }

    /// An empty / unparseable body yields an empty store (no panic, no error).
    #[test]
    fn empty_body_yields_empty_store() {
        assert!(parse_workspaces("").workspaces.is_empty());
        assert!(parse_workspaces("!!! not toml").workspaces.is_empty());
    }

    /// A config written before `autosave` / `auto_import` existed loads with them ON — the
    /// container `#[serde(default)]` fills a missing field from `BennuConfig::default()` (→ `true`),
    /// so upgrading users opt in rather than silently getting `false`.
    #[test]
    fn config_defaults_fill_missing_toggle_keys() {
        let old = "default_encoding = \"UTF-8\"\nindent_width = 4\n";
        let cfg: BennuConfig = toml::from_str(old).expect("parse");
        assert!(cfg.autosave, "autosave defaults on");
        assert!(cfg.auto_import, "auto_import defaults on");
        // The Java formatter's style is the same story: a config written before these keys must
        // format exactly as it did, which means the formatter's own defaults and not `0`/`false`.
        assert_eq!(cfg.java_max_blank_lines, 1, "one blank line survives, as before");
        assert!(cfg.java_indent_case_body, "case bodies stay indented");
        assert!(!cfg.indent_with_tabs, "spaces, as before");
        // And round-trips.
        let back: BennuConfig = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
        assert!(back.autosave && back.auto_import);
        assert_eq!(back.java_max_blank_lines, 1);
        assert!(back.java_indent_case_body);
    }
}
