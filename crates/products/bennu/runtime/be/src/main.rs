//! `bennu-be` — the headless Java-editor / analysis backend process for Model D.
//!
//! The bennu twin of `tyto-be` / `merula-be`, on the slim path: it serves the bennu
//! domains (open_project / project_tree / read_file / capabilities / completion /
//! diagnostics) over framed-stdio IPC, drives the leaf analysis crates
//! (`bennu-project`, later `bennu-index` / `bennu-classpath` / `bennu-java` / …), and
//! has **no plugin host, no `NsHost`, no credentials/OAuth, and no pushed config** —
//! it resolves its own `bennu_config_dir()` / `bennu_data_dir()` once
//! `init_active_profile()` has run.
//!
//! Each domain's handler functions live in their own module here, auto-advertised via
//! `Hello` and auto-routed by the shell's broker. Phase 0 wires the real project
//! model (capability detection, pom parse, encoding/JDK detection, file tree,
//! decoded reads) plus the completion / diagnostics stubs that route through the
//! native intel provider — so the FE binds the whole contract from day one.
//!
//! **stdout is the protocol channel** — all logs go to stderr.

use std::io::{self, Write};
use std::sync::Arc;

use bennu_core::prelude::BennuState;

// Self-test handlers (be_ping / be_echo) prove the framed-stdio handshake.
mod fd_limit;
mod selftest;

// The live Bevy inspector: a Bevy Remote Protocol client over `arbor-brp` — connection + reconnect,
// the entity snapshot, watch streams, resources, the type registry and the write verbs.
mod brp;

// The game Arbor is attached to, over either wire: the `dev` channel of the fulcrum games or the Bevy Remote Protocol.
// The neutral `bevy_game_*` tools and the choice of link; `brp` above stays the inspector's own connection.
mod link;

// `JobHandle`: register the background analysis warm-up as a tracked job in the shell registry
// (over the reverse channel) so it appears in the bennu Jobs overlay.
mod jobs;
mod task;

// Domain handler modules — each holds the `#[arbor_rpc::handler]`s for one bennu
// domain. They self-register via `inventory`, so `arbor_rpc::registry()` collects
// them and `Hello` advertises them by name.
//
// The typed product config (`get/set_bennu_config`): the editor's per-project JDK /
// encoding overrides + defaults, owned out-of-process here.
mod completion_tuning;
// Full-line completion: the project's log profile and the small local model (`bennu_flc_complete` and friends).
mod flc;
mod flc_annotations;
mod flc_arglist;
mod flc_derived;
mod flc_catch;
mod flc_assert;
mod flc_fit;
mod flc_missing;
mod flc_lambda;
mod flc_ngram;
mod flc_chain_next;
mod commands;
mod code_lookup;
mod bulk_edit;
mod commands_admin;
mod commands_files;
mod commands_library;
mod flc_locality;
mod flc_rejections;
mod flc_stubs;
#[cfg(test)]
mod flc_blitz;
mod flc_tests;
mod flc_chain;
mod flc_echo;
mod flc_body;
mod flc_choices;
mod flc_rank;
mod flc_check;
mod flc_mapper;
mod flc_names;
mod flc_generic_slot;
mod flc_habits;
#[cfg(test)]
mod flc_quality;
// Offline ML bench on public code (M1 cascade ablation, M2 type-driven synthesis coverage, M3 learned ranking).
#[cfg(test)]
mod mlbench;
// How often the ghost text is taken (`bennu_flc_feedback` / `bennu_flc_stats`): counters only, in the profile.
mod flc_created;
mod flc_format;
mod flc_memory;
mod learned;
mod learned_rules;
mod flc_member_args;
mod flc_sequence;
mod flc_stats;
// What became of each ghost text once the user was done with it (`bennu_learn_settled` / `bennu_learn_reset`), behind *Learn from corrections*.
mod learn;
mod flc_persist;
mod flc_profile;
mod flc_next;
mod flc_similar;
mod flc_words;
mod config_cmds;
// Project model: `bennu_open_project` / `bennu_project_tree` / `bennu_read_file` —
// pom parse + capability detection + JDK/encoding detection + file tree + decoded
// reads, all driven through the leaf `bennu-project` crate.
mod project;
mod line_splice;
// A Java buffer's declarations from the parse tree, for the Structure panel / File Structure.
mod java_structure;
// Giving back what opening a project took — see the module doc for why it is driven by the watched roots.
mod project_close;
// Isolated copies an assistant conversation works in: indexed like projects, never listed as one.
mod hidden_projects;
// What this backend holds in memory, for the process monitor's `__memory` breakdown.
mod memory_report;
// Local history — the record of what every project file used to be. Sits beside
// `project` because it is fed by the same write paths: a save, a rename, a change
// detected on disk.
mod history;
// The built-in AI assistant: its HTTP transport, the tools backed by Bennu's own handlers, the
// conversations on disk and the run each message starts. The loop and the rules are `bennu-assistant`.
mod assistant;
// Live runs: managed processes, recipes, loopback HTTP, the unified timeline and scenarios (Live panel + assistant tools).
mod live;
// What the Run console printed, kept (bounded) so the assistant can read the user's own runs.
mod run_console;
mod run_ready;
// Deleting project files, and taking it back — the two halves of one operation, built on
// the history that makes the second half possible.
mod file_ops;
// Capabilities: `bennu_capabilities` — re-detect the Spike-D capability bitset for a
// project without re-opening it.
mod capabilities;
// The queue every build, test run and validation takes a ticket in; plus who wrote what, for blaming a broken build.
mod build_queue;
mod build_attribution;
mod cargo_cmd;
mod cargo_intel;
// WGSL, for a project with no language server installed: naga for the diagnostics (the
// compiler wgpu really runs), a tolerant scanner for everything the editor wants while the
// file is still being typed.
// A `.ron`: brackets and syntax on every request, and — on the full tier — the document checked
// against the Rust type its `ron-studio:` directive names.
mod ron_intel;
// The profiler: record a JVM (JFR) / Node / native program, read the recording back as a call tree,
// and serve per-file numbers to the editor's inline hints. Parsing lives in `bennu-profile`.
mod profiler;
// A `.ptn` (Patina, the Voriz mod language): every question goes to the `language-intel` extension that serves
// the extension, with the whole mod in the request. See the module.
mod patina_intel;
mod shader_mesh;
mod shader_render;
mod shader_uniform;
mod wgsl_intel;
// The modules a shader can `#import` — the project's own, plus the `bevy_*` crate sources
// the project resolved. On this side because finding them is a question about a machine
// (which version cargo unpacked, and where), which `bennu-wgsl` will not ask.
mod wgsl_library;
// The crates.io index — the only part of the Cargo tooling that reaches the network. Its own module
// because of that, not because of its size: the switch, the cache and the TTL all live with it.
mod crates_io;
// The npm registry, and everything else a `package.json` is. Beside `crates_io` and not inside it:
// the two answer the same question about two ecosystems, and the day one of them grows a private
// registry or an auth token the other must not inherit it.
mod npm;
// The Dependencies tool window for a Node project (`bennu_node_*`): declared + locked versions, the
// tree read from the lockfile, OSV advisories, and which packages are behind on the registry.
mod node_deps;
// The Project tree's filesystem watcher — what makes a `git checkout` or an `npm install` show up
// without reopening the project.
mod tree_watch;
// What the same watcher hears about `.java` files, batched and fed into the symbol/reference index; and
// the per-file ordering of live-edit patches it shares with `bennu_did_change`.
mod external_sync;
mod edit_order;
// Its pure half: what a raw event means to the tree — classification, rename pairing, coalescing.
mod tree_changes;
// Code-intel: `bennu_completion` / `bennu_diagnostics` — completion serves from the
// per-project index the `index_service` builds; diagnostics stay a stub for now.
mod intel;
// Language servers — the other half of the code-intel seam. `lsp_registry` owns the server
// processes (one per workspace root + language), `lsp_route` is the per-language dispatch the
// SHARED handlers above ask first, and `lsp` holds the handlers that only exist for a
// server-backed language (semantic tokens, outline, format, code actions, lifecycle).
//
// Java never reaches these: `lsp_route::owns` is keyed on the file extension and a root marker,
// and no catalogue entry claims `.java` — Bennu's own engine is the better answer for it.
mod lsp;
mod lsp_registry;
mod lsp_wait;
mod lsp_route;
// Refactor rename (docs §5 #10-12): `bennu_rename_plan` (preview) / `bennu_rename_apply`
// (edits) — best-effort, config-aware, off the per-project semantic engine.
mod rename;
mod rename_queries;
// Refactor add parameter: `bennu_add_parameter_plan` (preview) and the quick fix on a call that
// passes one argument too many — planned like a rename, off the same engine.
mod add_parameter;
// Find-usages (docs §5 #7): `bennu_references` — the read-only twin of rename, reporting
// every resolved use site of the symbol under the caret off the same reference index.
mod references;
// Hover (editor hover card): `bennu_hover` — classifies the symbol under the caret off the
// per-project semantic engine and returns its signature / kind / owning type.
mod completion_doc;
mod completion_picked;
mod create_method_in;
mod generate_hint;
mod engine;
mod hover;
// What the editor draws AROUND a call rather than in it: `bennu_signature_help` (the parameter
// strip for the call the caret is inside) and `bennu_inlay_hints` (argument names, inferred `var`
// types). The same resolution serves both.
mod hints;
// `bennu_format` — reformat a buffer, routing to whichever engine knows the language: a server for
// the ones that have one, Bennu's own formatter for Java.
mod format;
// The layers the formatter's style is built from (global, detected, .editorconfig, project) and the settings page's handlers.
mod format_style;
// `bennu_optimize_imports` — drop the unused imports and reorder the rest. Java-only, and it reads
// the checker's own unused-import judgement so the command and the squiggle cannot disagree.
mod optimize_imports;
// `bennu_hierarchy_prepare` / `bennu_hierarchy_step` — the call and type hierarchy, routed the same
// way `format` is: a server for the languages that have one, the reference index for Java.
mod hierarchy;
// `bennu_implementations` — "go to implementation": the subtypes / overrides of the type or method
// under the caret, plus the MyBatis XML statement a mapper method is implemented by.
mod implementations;
// The repairs that need types — "add `throws IOException`", "fill in the missing enum cases". The
// text-only ones live in the pure `bennu-intentions` crate; both reach the editor through
// `intentions`, which is where Alt+Enter asks.
mod quick_fix;
// "Import static" for a static member written without its class — gated on the unresolved-name
// diagnostic, owners from the provider's static-member index — offered through `intentions`.
mod static_import;
// The repairs for a blank `final` field — constructor parameter, placeholder, not-final, Lombok's
// `@RequiredArgsConstructor` — offered on the whole declaration through `intentions`.
mod final_field_fixes;
// Go-to-declaration (Ctrl+Click / Ctrl+B): `bennu_declaration` — resolves the symbol under
// the caret to its declaration site (method / field / local / class) off the same engine.
mod declaration;
// Inherited members (Structure panel's lazy "Inherited" bucket): `bennu_inherited_members` —
// the members inherited from a type's superclass + interfaces (each tagged declaring-type +
// visibility + a project source when resolvable), off the same engine.
mod inherited;
// Validation-file modal context: `bennu_validation_context` — the action class + its
// writable bean properties + already-validated fields for a `<Action>-validation.xml`.
mod validation;
// Form analysis (form → parameters inspector): `bennu_form_analysis` — for a JSP, every
// relevant `<form>` (own, or on a fragment it includes, or on a page that includes it) with its
// complete include-expanded parameter set correlated against the action class (which fields
// bind, which are validated, and where each parameter comes from).
mod forms;
// JSP variable navigation: `bennu_jsp_nav` — go-to-declaration + find-usages for a page-scoped
// JSP variable (`<c:set var>` / `<s:set var>` / … + `${var}` / `%{var}` references), single-file.
mod jsp_nav;
// Action-property navigation + linting: `bennu_action_property_target` (go-to from a JSP form field
// / OGNL root, or a `*-validation.xml` `<field>`, to the action class's `get/set/is` accessor) and
// `bennu_action_property_lint` (a field that matches NO property of the resolved action → warning).
mod action_props;
mod action_props_nav;
mod jsp_var_decls;
mod session_types;
mod session_writes;
// MyBatis mapper-XML navigation: `bennu_mybatis_nav` — go-to from inside a mapper (a statement
// id → the Java interface method, `namespace` → the interface, `<include refid>` → its `<sql>`,
// a `resultMap="…"` → its `<resultMap>`).
mod mybatis_nav;
// MyBatis mapper-XML validation: a result `property` that is no member of the mapped class, a
// reference to a declaration the namespace lacks, an id declared twice, a class missing from a
// project package. Rides `bennu_diagnostics` — no handler of its own.
mod mybatis_check;
mod mybatis_sql;
// Resolving a tool's relative `file` against its `root`, refusing `..` — see the module.
mod project_paths;
// Mojibake check: `bennu_mojibake_check` — find UTF-8-decoded-as-Cp1252 corruption (`Ã©` → `é`,
// `â€™` → `'`) in a file, with the corrected character for a one-click fix.
mod mojibake;
// Encoding conversion: `bennu_encoding_convert_plan` / `_apply` / `_undo` — rewrite a file, folder or
// the whole project from one encoding to another, with a dry run, backups and a one-step undo.
mod encoding_convert;
// Opt-in phase timing (`ARBOR_BE_PERF=<ms>`) for completion, ghost text and go-to — stderr only.
mod perf;
// Alt+Enter intentions: `bennu_intentions_at` — every applicable quick-fix at the caret
// (parameterize logging, NP-safe equals, isEmpty()/boolean/negated-comparison simplifications),
// over the pure `bennu-intentions` catalog.
mod intentions;
// New-file scaffolding: `bennu_new_file` — a Java class/interface/enum/record (package inferred
// from the dir) / JSP / XML / plain file's name + initial content for the tree "New…" menu.
mod new_file;
// New-folder creation: `bennu_new_folder` — one line of typing becomes a directory chain
// (`assets/icons`), or a package (`it.acme.web`) under a Java source root. Only the levels that
// are missing get created.
mod new_folder;
// New-module creation: `bennu_new_module_context` (which poms a module could be added under, and
// what a child of each inherits) + `bennu_new_module`, which writes the folder, the pom, the source
// roots AND the parent's `<modules>` — the last of which is what separates a module from a
// directory that looks like one.
mod new_module;
// The New Project wizard: generators (Maven/Gradle/web apps, Spring, Quarkus, Cargo, Node CLIs), the
// staged run behind Create, and the allow-listed network behind the remote ones.
mod new_project;
// Copy/paste in the project tree: `bennu_paste_plan` (where each file would land, and what is in
// the way) + `bennu_paste_files`. A Java file has its `package` rewritten to where it lands — and,
// when the copy leaves its old package behind, the neighbours it referred to by simple name become
// imports, which is the half only the index can answer.
mod copy_paste;
// Index inspector: `bennu_index_stats` — a cheap snapshot of the per-project index (symbol
// + config counts, JDK level, build-ready flag) for an inspector panel.
mod index_stats;
// Typed, bounded views of the framework models for MCP and Imber: `bennu_endpoints`, `bennu_beans`,
// `bennu_entities`, `bennu_scheduled_jobs`, `bennu_config_properties`.
mod model_tools;
// Encoding report: `bennu_encoding_report` — the source files whose bytes weren't valid in the
// project's declared (Maven `sourceEncoding`) encoding (recovered + indexed, but flagged) for
// a future "non-compliant files" UI.
mod encoding_report;
// JDK status: `bennu_jdk_status` — how the project's JDK resolved (exact / fallback / none),
// for the titlebar warning (no JDK) + Problems entry (wrong-version JDK); and
// `bennu_module_jdk` — the level of the MODULE the open file is in, for a reactor whose modules
// do not all target the same one.
mod jdk_status;
// Build units: `bennu_build_units` — the line beside a module / crate row in the project tree
// (the language level it compiles at, and its packaging when that is not the default).
mod build_units;
// Index inspector entries: `bennu_index_entries` — the per-kind entry lists (members / jars
// / jdk / beans / actions / relations) behind each headline stat, off the built index.
mod inspect;
// The per-project index lifecycle: build the symbol index off-thread on open, cache
// the native provider, serve completion from it, and patch a single file on edit.
mod generate_override;
// Code generators (Spring Security, converters, HTTP clients, …): the context they read and the files they write.
mod code_generate;
mod endpoint_schema;
mod hirundo_endpoints;
mod index_service;
// Focus-aware rate limit for the per-file "done of total" progress events.
mod progress_gate;
// A program's and a build's output lines leave the process a batch to an event, not one each.
mod event_batch;
// Config-graph input discovery: walk the project tree to find struts/spring/tiles files
// (`WebInputs`) for the config-graph build.
mod web_discovery;
// Struts actions as rows of the generic Endpoints catalog, with the request chain — interceptors,
// results, the page each one finally renders — nested underneath. Host-owned for the same reason
// the library beans are: the config graph is discovered and parsed by the index build, and an
// extension would only be a second copy of it.
mod struts_endpoints;
// Class index (Go to Class): `bennu_class_index` — a fresh scan of the project's `.java`
// sources, one entry per declared type (fqcn + simple + file + decl line).
mod class_index;
// The syntax tree of the buffer in front of the user: `bennu_syntax_tree_of` /
// `bennu_syntax_path_at`. Answers "why did the parser read it that way" — the node kinds, the
// fields, and the punctuation that is so often the reason. Language-agnostic (`arbor-syntax`);
// a grammar registry decides what it can read, and it names what it cannot.
mod ast;
// The other half of that panel: `bennu_symbol_tree_of` renders the **declaration model** Bennu
// derives from the parse — types, members, signatures — in the same tree shape, so one panel
// draws both and the difference between "what the grammar built" and "what Bennu understood" is
// a tab rather than two components.
mod model_tree;
// Structural search & replace: `bennu_ssr_search` / `bennu_ssr_preview` / `bennu_ssr_apply` /
// `bennu_ssr_explain`. Finds code by its SHAPE rather than its text, counts it (`group`) and
// rewrites it — the language and the matching are `bennu-ssr`, this is the walk, the type
// oracle and the files.
mod ssr;
// The same two questions asked of the DEPENDENCY jars: `bennu_library_classes` /
// `bennu_library_files` search the classpath's hundreds of thousands of entries here rather
// than shipping them across the seam, and `bennu_library_file` extracts one to a read-only
// view the editor opens.
mod library_search;
// Manual index invalidation: `bennu_reindex` — drop + rebuild the whole semantic index for
// an open project (fresh generation dir, off-thread), the escape hatch behind the Index
// Inspector's "Rebuild" button. No compilation (that's `bennu_build`), just a re-scan.
mod reindex;
// Project health: vanished roots, reactor modules the disk lost, files no index covers.
mod project_health;
mod project_locate;
// TODO scan (TODO tool window): `bennu_todos` — a line scan of `.java`/`.xml`/`.jsp`/
// `.properties` for TODO/FIXME/XXX/HACK markers.
mod todos;
// Spell-check (editor niceties): `bennu_spellcheck` (declaration names + comments, split by
// case, checked against en_US/it_IT Hunspell + tech allow-list + custom dicts) /
// `bennu_dict_add` / `bennu_spell_status` / `bennu_download_dictionaries` (LibreOffice dicts).
mod soap_wsdl;
mod spell;
// Naming conventions (opt-in, per-repo): `bennu_get_naming_config` / `bennu_set_naming_config` /
// `bennu_naming_catalog`, plus the scan that merges a declaration whose name breaks the project's
// convention into the diagnostics funnel — each one carrying the name that would satisfy it, which
// is what the Alt+Enter fix renames to.
// Which checks a project reports and how loudly: `bennu_get/set_inspection_config` +
// `bennu_inspection_catalog`, and the policy the diagnostics funnel applies over everything.
mod inspections;
mod naming;
// The bulk half of the naming pack: `bennu_naming_fix_plan` plans every fix in a file or a whole
// project at once, as edits the editor applies (so one Undo takes it all back), with every name it
// refuses to touch reported by name.
mod naming_fix;
// Find in files (project-wide text search): `bennu_find_in_files` — a fresh, line-oriented
// scan of the project's text files for a query (plain / whole-word; regex is a
// case-insensitive substring fallback, as the `regex` crate isn't a dependency).
mod find;
// Build/run (docs §4 "il fondo"): `bennu_build` (mvn -q -o compile / javac fallback +
// error parser → structured diagnostics) / `bennu_run` (java <vm> -cp … streaming output,
// cwd + env, stdin piped) / `bennu_run_input` / `bennu_cancel_run`. Makes the Run/Debug
// buttons real + re-indexes target/classes.
mod build;
// What a launch's compile has to do: per-module inputs at the last successful compile, the upstream
// changes Maven's incremental compile misses, and the stale output wiped before compiling.
mod build_freshness;
// The Maven reactor as a build graph: the modules a module is built from, for the compile scope,
// the staleness model and the run classpath.
mod reactor;
// The other things a project is run with: the `deploy.sh` beside the pom, a `.cmd`, a `.ps1`.
// One handler (`bennu_run_script`) over the same streaming spawner the JVM runner uses, so a
// script gets the console tab, the stdin and the Stop that a Java run already has.
mod run_script;
// A run configuration's `.env` file, parsed at launch — the file is the source of truth, not a copy
// of it inside the configuration.
mod env_file;
// Killing a child and everything it started (`taskkill /T` on Windows) — shared by the two
// domains that launch long-lived children, `build`'s run and `tests`' `mvn test`.
mod child;
// The debugger (`bennu-jdwp`): launch with the agent connecting back to a port we opened first,
// install the project's breakpoints, and serve the stopped program — `bennu_get/set_breakpoints`,
// `bennu_debug_resume` / `_step` / `_detach` / `_variables` / `_expand` / `_watch`.
// What a live debug session must be able to do, whichever protocol it speaks — the seam between the
// ten `bennu_debug_*` handlers and the two protocols behind them (JDWP for a JVM, DAP for a native
// binary). Which debugger is in use is deliberately not a question the frontend can ask.
// A debug session over DAP: the Rust side of what `debug` is for Java. Spawns an adapter (CodeLLDB,
// lldb-dap, GDB 14+), runs the DAP handshake, and implements `debug_backend::DebugBackend` so the ten
// `bennu_debug_*` handlers reach it without knowing which protocol answered.
// Debugging a cargo target: build it with `--message-format=json`, read the executable's real path out
// of the artifact stream (composing `target/debug/<name>` is wrong on any project that configures a
// profile, a bin name, a target-dir or a cross target — and silently), then hand it to `debug_dap`.
mod cargo_debug;
mod debug_dap;
mod debug_backend;
mod debug_hotswap;
mod debug;
// Breakpoints in library source views (a `-sources.jar`, the JDK's `src.zip`): identified by the
// view's top-level class, since the class index knows nothing a library file declares.
mod debug_library;
// Reading a stopped program: a frame's variables, what is inside an object or an array, and
// watches (which are paths — `order.customer.name` — and deliberately not an expression
// language). Split from `debug` because the session lifecycle and the value tree are two jobs.
mod debug_value;
// JDK value types (BigDecimal, dates, enums, collections) read from their fields, since a row never calls `toString()`.
mod debug_known;
// The grammar of a watch, shared by both debuggers: a path — `order.customer.name`, `items[2]`,
// `*head` — and a refusal by name for anything else. The walk differs per protocol, the shape of
// what the user typed does not.
mod debug_path;
// What a Java breakpoint CONDITION is: an expression of the shared `bennu-debug-expr` language that
// reads the program and is boolean, with a refusal by name for everything outside it. Java-only — a
// native condition is the adapter's own expression and is forwarded untouched.
mod debug_cond;
// The Java side of the shared expression language: a stopped JVM (locals, fields, array elements,
// static fields and enum constants, strings, boxes) read over JDWP as a `DebugTarget`.
mod debug_jdwp_target;
// The Rust side of the same: the DAP variables tree read as a `DebugTarget`.
mod debug_dap_target;
// A breakpoint with a message instead of a stop: `{path}` placeholders read from the frame, printed
// to the run console while the program goes on.
mod debug_logpoint;
// What the program looked like when it stopped (location, stack, locals, captured values), taken at hit time
// for the AI assistant.
mod debug_snapshot;
// The Rust side of a watch: route a path to our own walk over the DAP variables tree, hand anything
// else to the adapter's evaluator in the right dialect, and say what Rust cannot evaluate at all
// rather than forwarding LLDB's C++ prose about a Rust type.
mod debug_expr;
// One value and everything under it as RON-shaped text, for the inspect modal. Walks the
// `DebugBackend` trait and nothing else, so it answers on a Java object graph and a Rust one alike.
mod debug_dump;
// One definition of "a bennu setting that belongs to this repository": the sections of
// `<repo>/.arbor/bennu/config.toml` — run configurations, breakpoints, the Tomcat link. Bennu's own
// file rather than the shared `.arbor/config.toml` these used to sit in, with a read-only
// fallback to the old location so nothing already configured disappears.
mod repo_config;
// Interpreting a child's output on its way to the console: `arbor-logscan` says what each
// line IS (level, timestamp, thread, url, path, exception, stack frame), and this layer
// resolves the frames' classes to project files through the index — the one half of the job
// a general-purpose log interpreter cannot do.
mod log;
// The undo/redo history of an open tab, kept across a restart.
mod editor_history;
mod log_files;
mod log_pattern;
mod run_deps_store;
// Dependency-classpath sourcing for the index: resolve a Maven project's `~/.m2` dep jars (cached
// across sessions by pom mtime) into a `ClassSource`, so validation/completion resolve library
// types (Spring, servlet, …), not just the JDK + project. Non-fatal — degrades to JDK-only.
mod dep_classpath;
// The Dependencies tool window (`bennu_dependencies`): every module's effective dependency list read
// out of the poms — inheritance, `${properties}`, `<dependencyManagement>` — matched against the jars
// `dep_classpath` already resolved. Reads files only; never runs Maven.
mod dependencies;
// `bennu_dependency_tree`: the resolved tree (who brought what in, which versions lost), from Maven.
mod dependency_tree;
// The local repository itself (`bennu_maven_*`): where it is, what is in it, which of this project's
// coordinates it does NOT have — and the one verb that changes that. The reporting half runs no
// process; the download is a job, because it is the only thing here that needs the network.
mod maven;
// The Gradle BUILD (`bennu_gradle_*`): the projects `settings.gradle` includes, their plugins and tasks,
// read out of the build scripts, plus the verbs that start Gradle — a task streamed into the Run
// console, and the classpath resolve that is Gradle's `go-offline`. `gradle_classpath` is the dependency
// tier for the symbol index.
mod gradle;
mod gradle_classpath;
// The Maven BUILD, as the tool window offers it (`bennu_maven_model` / `bennu_maven_goal`): the
// reactor and the plugins each pom configures, read out of the poms, plus the one verb that starts
// Maven — streaming into the same Run console a JVM launch and a cargo command use.
// A spreadsheet in the tree, as a grid (`bennu_read_sheet`). The reading is `bennu-sheet`'s;
// this is the one call that hands a viewer its rows.
mod sheet;
mod maven_goals;
// The abbreviations a Java file expands (`psf`, `sout`, `psvm`) — the table lives in `bennu-java`,
// the wire shaping here. Appended to the Java completion, never replacing it.
mod abbreviations;
// The user's postfix templates (`orders.logv`), merged into the Java completion beside the built-in ones.
mod postfix_templates;
// Maven Central (`bennu_maven_version_hints`): which of a pom's pinned dependencies have a newer
// release. The Java mirror of `crates_io`, and the only Java-side call that opens a socket — behind
// its own switch, its own cache and its own TTL, for the same three reasons.
mod maven_central;
// Known vulnerabilities of a pom's dependencies (OSV.dev) — opt-in, cached, bounded per request.
mod maven_advisories;
// The Java refactorings — extract method / variable / constant, inline variable / method. The
// transforms are the pure `bennu-refactor` crate; this is the two things it cannot do on its own:
// name a type with the project's resolver, and refuse when nothing can.
mod refactor;
// Extract interface — the dialog's model (methods, source root, packages) and its plan. The transform
// is `bennu-refactor`; this is the project knowledge it cannot have.
mod extract_interface;
// The project's Java packages, empty folders too (`bennu_project_packages`) — what every "where does
// the generated type go" field offers.
mod packages;
// The Spring beans an **allowlisted** dependency declares (`bennu_library_beans`): its jar's classes
// decoded for their annotations, grouped by artifact. Display only — a bean declared in a jar is a
// declaration Spring may or may not act on, so nothing here feeds resolution or a diagnostic.
mod library_beans;
// That scan, remembered on disk per ARTIFACT (not per project — two projects asking about the same
// jar are asking about the same bytes). Invalidated by the jar's mtime+size and by the extraction's
// own schema, because both the jar and the code that reads it can change the right answer.
mod library_bean_cache;
// One definition of "this classpath, unchanged" — path + mtime + size per jar, and the epoch every
// classpath-derived cache keys off. Central because the trap is shared: a jar's identity is not its
// path, and an in-place `-SNAPSHOT` reinstall is invisible to anything that thinks it is.
mod classpath_stamp;
// Noticing that a dependency was rebuilt WHILE Bennu is open — the one window the on-disk stamping
// cannot cover, because the dependency member tier is in memory by design. Re-stamps on a timer and
// rebuilds + emits `classpath-changed` when the jars move.
mod classpath_watch;
// "Download sources" for a Maven dependency: locate its ~/.m2 jar, derive coordinates, and fetch
// the `-sources.jar` via `mvn dependency:get` — behind the decompiled-tab banner.
mod sources_download;
// Go-to-declaration + hover INSIDE a library/JDK source view (`bennu_library_declaration` /
// `bennu_library_hover`): resolves the caret against the origin project's classpath resolver and
// opens the target's source view member-precise, chaining library → library.
mod library_nav;
// Project-wide "validation without compiling": `bennu_validate_project` — walks every `.java`,
// runs the editor's per-file validation over all of them, and returns timing stats (the compile-time
// proxy) + diagnostics. Shares `build`'s single-run guard so a validation and a Maven build can't run
// concurrently.
mod validate_project;
// Run configurations (per-repo `[bennu.run]` in `<repo>/.arbor/config.toml`):
// `bennu_get_run_config` / `bennu_set_run_config` — the IntelliJ-style named run targets
// the FE's run-configuration editor persists (filesystem, not localStorage).
mod run_config;
// Main-class discovery (run-config editor's picker): `bennu_main_classes` — a fresh
// `.java` scan for types declaring `public static void main(String[])`.
mod main_classes;
mod log_view;
// Framework extensions (`bennu-ext` + `bennu-spring` + `bennu-jpa`): `bennu_ext_*` (highlights /
// diagnostics / gutter / navigate / hover / completion / inline hint / catalog / overview) plus the
// few framework-specific settings verbs. Capability-gated and lazy — a project no extension applies
// to never walks a file. This module is the ONLY place the backend names a framework, and adding a
// third is one entry in `registry_for`.
mod frameworks;
// The i18n editor panel's one verb (`bennu_i18n_studio`): the translation under the caret, parsed,
// with the stylesheet and the other languages beside it. Answers off the LIVE buffer, so it is right
// on a line that is being typed — which the indexed catalogue behind `frameworks` cannot be.
mod fulcrum_i18n;
mod host_handle;
mod plugin_rpc;
// Tomcat JSP hot-swap (per-repo `[bennu.tomcat]`): `bennu_get/set_tomcat_config` (the link) +
// `bennu_detect_tomcat` (validate a Tomcat root + resolve the deployed context) + `bennu_hotswap_jsp`
// (copy one/all JSPs into the exploded webapp so Jasper recompiles them — no redeploy/restart).
mod tomcat;
// Running a web module ON Tomcat — `bennu_run_tomcat` (generated CATALINA_BASE + context.xml, started through the
// ordinary run machinery), plus the installs/download/scan/ports/secrets the Tomcat run-config form asks.
mod tomcat_run;
// Unit tests (`bennu-test`): `bennu_discover_tests` (what in the project IS a test) +
// `bennu_run_tests` / `bennu_cancel_tests` (run a scope of them through Maven, streaming
// per-class results as Surefire writes its reports). Shares the build's single-run lock —
// two Maven processes on one tree fight over `target/`.
mod tests;
// What the reactor's poms say about running tests, and the one edit that changes it:
// `bennu_test_selection_pinned` (does this pom make selecting a test impossible?) plus
// `bennu_plan_suite_property` / `bennu_apply_suite_property`, the button that rewrites a pinned
// `<test>` into a property defaulted to it. Reading and writing in one module on purpose — a fix
// that found a different element from the warning would be worse than no fix.
mod surefire_pom;
// The test classes this project will NOT run: `bennu_test_engine_gap` — JUnit 4 sources with no
// vintage engine on the classpath (or the reverse). They compile, Surefire never executes them,
// and the build is green, so nothing anywhere says a hundred classes were skipped.
mod test_engines;
// The same three verbs for a Cargo workspace: `bennu_discover_cargo_tests` (every `#[test]`, placed
// in its crate and target) + `bennu_run_cargo_tests`, which reads a live `cargo test` off its two
// output streams. Stop is still `bennu_cancel_tests` — one registry, one verb.
mod cargo_tests;
// I `#[test]` di una mod Patina (`.ptn`) dal binario `patina-test`, come eventi del pannello di cargo_tests (adattatore).
mod patina_tests;
// The other half of a test run: what it looked like once it FINISHED. The two runners above
// return the moment the child is up, which is right for a live tree and useless to a caller
// that cannot listen — so a `Collector` rides the same pumps and a `TestRunReport` comes out
// the far end, in one shape for both build systems.
mod test_report;
// What is inside a type (`bennu_type_shape`) — a DTO's fields, an interface's properties, one
// level per call. Asked by the framework panels when a row names a type worth opening; never by
// a catalog build, which would resolve hundreds of them to show two.
mod type_shape;
// The agent surface: the handful of verbs whose SHAPE differs for an AI client (one
// round trip where the editor takes four, and guidance in the reply rather than in a
// static description). Delegates to the domain modules above; re-implements nothing.
mod agent;
// The DTO Lab: a class tried out as JSON, validated for real on the project's own JVM, and turned
// into tests from a template the user owns.
mod dtolab;
mod dtolab_jvm;
mod dtolab_values;
// Code generated from templates the user owns — every kind, where they are kept, and their MCP tools.
mod templates;
mod templates_facts;
mod templates_imports;
mod templates_kinds;
mod templates_live;
mod templates_manage;
mod templates_render;
mod config_class;

fn main() {
    // The Unix watchdog is this same executable re-run with `--arbor-watchdog` (see
    // `arbor_process_ext::job`). It must do nothing but its job, so it is decided before anything
    // else — profile, runtime and protocol pipes included.
    if arbor_process_ext::prelude::run_watchdog_if_requested() {
        return;
    }
    // Inherited from the shell already; done again for a backend started on its own (a dev run, a test harness),
    // so `cargo`, `mvn` and the rest are found by everything it starts.
    arbor_process_ext::prelude::widen_process_path();

    // Seed the active profile FIRST — CRITICAL. Without this, `bennu_config_dir()` /
    // `bennu_data_dir()` (which the domain modules read directly) silently resolve the
    // `default` profile instead of the one the launcher spawned us on, so a dev
    // launcher would read config/data from the wrong (or empty) profile.
    arbor_core::prelude::init_active_profile();

    // Everything this backend starts — a service from Run, a test JVM, Maven and the JVMs behind it,
    // a language server — must die with it, however it dies. The orderly path below kills the live
    // runs; this covers the rest (a crash, the shell terminating us, a window closed mid-build),
    // which used to leave microservices running with their ports held and no UI left to stop them.
    // Before anything spawns, so there is no child that predates the guarantee.
    arbor_process_ext::prelude::kill_descendants_on_exit();

    // Before anything opens a file. A dependency jar is held open for the whole session, so a
    // project with 150 of them needs more descriptors than the 256 macOS hands a GUI app — and
    // running out does not announce itself as "too many open files" anywhere the user looks. See
    // `fd_limit`.
    fd_limit::raise_open_file_limit();

    // The inflected-form dictionaries behind short commands and questions about the manual: a few hundred
    // milliseconds to build, on a thread of their own, so the first command typed does not wait for them.
    bennu_commands::prelude::warm_up_lexicon();
    // The learned classifier of what kind of request a command is: trained once, off the start-up path.
    std::thread::spawn(bennu_commands::prelude::warm_up_intents);

    // Isolated copies an assistant conversation left behind (a crash, a deleted conversation, a stale one).
    assistant::sweep_worktrees_in_background();

    // Seed the classpath's extra JDK search directories from the settings (`jdk_paths`), so a
    // JDK installed somewhere non-standard is found. Re-seeded on config save (`config_cmds`).
    bennu_classpath::prelude::set_extra_jdk_homes(
        bennu_core::config::load().jdk_paths.iter().map(std::path::PathBuf::from).collect(),
    );

    // The framed-stdio plumbing (writer / sink / reverse channel / runtime), plus the
    // host-pure plugin host: `plugin_host` builds the `PluginHost` filtered to the `bennu`
    // product, its headless `AppCtx` and the hook dispatcher; `api_installer` publishes the
    // `arbor.*` namespaces that belong to no single product.
    //
    // Host-pure and not a bennu namespace set: there is no `bennu:` hook catalog yet, so a
    // plugin here gets `arbor:plugin_load`, the filesystem, settings, commands, the form DSL
    // and `arbor.ext` — which is what a plugin that draws a viewport over a shader needs. A
    // `bennu_plugin_ns` joins this line the day bennu has events of its own to fire.
    let mut app = arbor_be::App::new(arbor_be::BackendIo::new());
    app.plugin_host("bennu", arbor_plugin_core::prelude::host_pure_hook_dispatcher);
    // NOT host-pure any more: bennu publishes `arbor.shader`, so a plugin can ask the editor
    // what a WGSL material declares instead of parsing it again. See `plugin_ns`.
    //
    // Plus the platform's own namespace, which is nobody's product: `arbor.job` — a plugin
    // reporting progress needs the operations card wherever it is hosted. Corvus installs the
    // identical one — see `arbor-plugin-ns`.
    app.api_installer(bennu_plugin::prelude::bennu_api_installer(vec![
        Arc::new(arbor_plugin_ns::prelude::JobInstaller::new(
            arbor_plugin_ns::prelude::JobHostOps::new(app.host_caller()),
        )),
    ]));
    // Published so the plugin RPC adapter can reach the same host the App just built. Without
    // it the Plugin Manager opened from Bennu answers `unknown command: list_plugin_info`.
    host_handle::install(app.plugin_host_handle());

    // The state every handler gets: event egress + the reverse channel (for host
    // round-trips like reveal-in-explorer). `Arc`-shared across the dispatcher + any
    // background workers (the future indexing thread).
    // The egress every handler emits through — wrapped so the lines of a run or a build travel in
    // batches (see `event_batch`); every other event passes through as it was.
    let events = event_batch::OutputBatcher::wrap(app.sink());
    let state = Arc::new(BennuState::new(events).with_host_caller(app.host_caller()));

    // The method routing, declared as the inventory of `#[handler]`s this binary
    // links. `inventory("")` covers them all — bennu-be links only its own handlers.
    let dispatcher = arbor_be::Dispatcher::new(Arc::clone(&state), app.runtime_handle())
        .inventory("")
        // What this backend is holding, and for which project — asked for when somebody opens its
        // row in the process monitor. See `memory_report`.
        .memory(|_state| memory_report::report())
        // The Plugin Manager's own surface — enable/disable, reload, the info list, the
        // dependency graph. Generic in `arbor-plugin-rpc`, monomorphised onto bennu's state.
        .group(plugin_rpc::methods(), {
            let state = Arc::clone(&state);
            move || plugin_rpc::BennuRpcCtx::new(Arc::clone(&state))
        });

    // Serve over framed stdio until the shell disconnects. The `App`'s post-`Hello` hook
    // boot-loads the plugins that target bennu (or target nothing, meaning any product).
    let outcome = app.run(dispatcher);

    // Stop the language servers before this process goes away.
    //
    // Not strictly required — each child's stdin is a pipe we hold, so it sees EOF and exits on
    // its own — but doing it properly matters twice over: `shutdown` lets a server flush its
    // caches (so the next start is warm rather than a cold rebuild), and it happens *now* instead
    // of whenever the child notices. rust-analyzer is a gigabyte resident and a core busy; a
    // window close should not leave one of those behind for even a moment.
    //
    // Before the `exit(1)` below on purpose: the error path is exactly when an orphan is most
    // likely, since nothing else is going to clean up after a crashed backend.
    lsp_registry::LspRegistry::global().shutdown_all();

    // And the runs: every service and test run still going, with its whole tree. Killing the handle
    // is not enough for these — see `child::kill_tree` — so they go through the same path as Stop.
    build::kill_all_runs();
    tests::kill_all_runs();
    // And the services the Live panel or the assistant started.
    live::stop_everything();
    // And the programs the assistant left under the debugger.
    assistant::release_debug_sessions(None, "");

    if let Err(e) = outcome {
        eprintln!("bennu-be: serve loop ended with error: {e}");
        let _ = io::stderr().flush();
        std::process::exit(1);
    }
    // Clean EOF: the shell exited.
    let _ = io::stderr().flush();
}
