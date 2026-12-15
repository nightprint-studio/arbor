/**
 * Bennu product-config IPC — the typed per-profile `…/bennu/config.toml` the editor
 * persists (default encoding, indent width, extra JDK search paths, per-project JDK /
 * encoding overrides). Round-trips through the generic `bennu(...)` rpc bridge to the
 * `get_bennu_config` / `set_bennu_config` handlers in `bennu-be`.
 *
 * Kept in its own file so concurrent edits to the main bennu IPC surface don't race.
 */

import { bennu } from '../rpc';

/** Mirrors the BE `RegexPattern` — a regex the Regex Tester keeps, with the text it was tried on. */
export interface BennuRegexPattern {
  name: string;
  pattern: string;
  flags: string;
  /** `'java'` | `'js'` | `'rust'`. */
  flavour: string;
  text: string;
  replacement: string;
}

/** A structural-search query kept in the config — a saved template or a recent run. Mirrors the BE `SsrQuery`. */
export interface BennuSsrQuery {
  /** The template's name; empty for a recent run. */
  title: string;
  query: string;
  replacement: string;
  /** `'java'` | `'jsp'` | `'jsp-java'`. */
  dialect: string;
}

/** Mirrors the BE `AssistantConfig` — what a new assistant conversation starts with. No key: that lives
 *  in the credential vault. */
/** Mirrors the BE `LimitsConfig` — spending limits in euros; 0 switches one off. */
export interface BennuAssistantLimits {
  session_eur: number;
  day_eur: number;
  week_eur: number;
  month_eur: number;
  /** Euros per dollar: prices are in dollars. */
  eur_per_usd: number;
  warn_percent: number;
  /** Cost cap of one scheduled run in euros; 0 = no cap. */
  schedule_run_eur: number;
  /** Scheduled runs allowed per day; 0 = no cap. */
  schedule_runs_per_day: number;
  /** The account's credit balance in dollars, as read in the Claude Console; 0 = not entered. */
  credit_usd: number;
  /** When `credit_usd` was entered, epoch ms: what is left is estimated from what was spent since. */
  credit_set_at: number;
}

export interface BennuAssistantConfig {
  model: string;
  effort: string;
  mode: string;
  scope: string;
  max_context: number;
  allow_edits: boolean;
  allow_temp: boolean;
  extra_folders: string[];
  limits: BennuAssistantLimits;
  /** Chat only: no tools, no access to files. */
  chat_only: boolean;
  /** Read CLAUDE.md / AGENTS.md into the instructions. */
  use_instructions: boolean;
  /** Let the assistant use git. Off by default. */
  git_enabled: boolean;
  /** Hide authors behind made-up ids in git results. */
  hide_authors: boolean;
  /** Keep a visible step plan for multi-step work. */
  plan_enabled: boolean;
  /** Open projects one conversation may work across. */
  max_projects: number;
  /** Tool families switched off. */
  tool_families_off: string[];
  /** Let the assistant change a running Bevy game over BRP. Off by default. */
  bevy_write_enabled: boolean;
  debug_mutate_enabled?: boolean;
  /** Skills the user enabled, as `<scope>/<name>` ids. An allow-list: none until ticked. */
  skills_on: string[];
  /** Folders of skills picked by hand, besides the well-known ones. Each holds skill folders, or is one. */
  skill_folders?: string[];
  /** `ask_forks` | `ask_big` | `decide`. */
  decision_level: string;
  /** The user's own words about decisions. */
  decision_notes: string;
  /** Confirm a model / context-size change that makes a long conversation re-read its history. */
  confirm_cost_changes: boolean;
  /** Offer sub-agents. */
  subagents_enabled: boolean;
  /** Minutes an unused assistant debug session lives. */
  debug_idle_minutes: number;
  /** Requests one run may make before it stops and asks to be told to continue (5-300; 0 or absent: 40). */
  max_steps?: number;
  /** Start a run by itself when the debugger stops while the assistant is idle. */
  auto_continue_on_stop: boolean;
  /** Wrap code pasted into the composer in a fenced block with its language. */
  wrap_pasted_code: boolean;
  /** Keep the instructions and tool definitions in the provider's one-hour cache. */
  long_cache: boolean;
  /** Model for side jobs (compacting); empty picks the cheapest Haiku-class one. */
  side_model: string;
  /** The user's standing context for every conversation; empty adds nothing. */
  general_context?: string;
  /** Programs on this machine Imber may run (`run_tool`). */
  external_tools?: ExternalTool[];
  /** Opening a project that is not open in Bennu but that Imber may read: `ask` | `autonomous` | `allowed` | `never`. */
  open_projects?: OpenProjectsWord;
  /** A system notification when Imber waits for an answer and no Bennu window has the focus. */
  notify_questions?: boolean;
  /** A system notification when a run ends and no Bennu window has the focus. */
  notify_done?: boolean;
}

/** When Imber may open and index a project that is not open in Bennu (one outside its reach always asks for access). */
export type OpenProjectsWord = 'ask' | 'autonomous' | 'allowed' | 'never';

/** When a call of an external tool asks the user first. */
export type ExternalToolApproval = 'every_call' | 'conversation' | 'never';

/** Mirrors the BE `ExternalTool`: a program on this machine the user lets Imber run, with no shell in between. */
export interface ExternalTool {
  /** What Imber calls it: lowercase letters, digits, - and _. */
  name: string;
  /** What it does and when to use it — what the model reads. */
  description: string;
  /** Absolute path of the program. */
  program: string;
  /** Arguments always passed first. */
  args: string[];
  /** Imber may add its own arguments after the fixed ones. */
  extra_args: boolean;
  /** Variables always set. */
  env: Record<string, string>;
  /** Variables Imber may set; any other is refused. */
  env_keys: string[];
  /** It changes things rather than only reading: in manual mode every call asks. */
  writes: boolean;
  approval: ExternalToolApproval;
  /** Seconds before a call is stopped with its process tree (1-3600). */
  timeout_s: number;
  enabled: boolean;
}

/** Mirrors the BE `BennuConfig` (snake_case, field-for-field). */
export interface BennuConfig {
  /** Fallback text encoding when a project declares none. */
  default_encoding: string;
  /** Editor indentation width in spaces. */
  indent_width: number;
  /** Editor font size in pixels (8..32; `13` by default). */
  font_size: number;
  /** Indent with hard tab characters rather than spaces. Paired with `indent_width`, which
   *  stays the display width of one level either way. */
  indent_with_tabs: boolean;
  /** The assistant's defaults. */
  assistant: BennuAssistantConfig;
  /** Wrap long lines to the viewport instead of scrolling sideways. */
  word_wrap: boolean;
  /** Render spaces and tabs as visible glyphs. */
  show_whitespace: boolean;
  /** Show the line-number gutter. */
  show_line_numbers: boolean;
  /** Draw a marker in the gutter beside each line with a problem; the underline is always drawn. */
  show_problem_markers: boolean;
  /** Tint the line the caret sits on. */
  highlight_current_line: boolean;
  /** Caret shape (`line` | `block` | `underline`), line thickness (`thin` | `normal` | `thick`), blink
   *  (`smooth` | `standard` | `solid`) and colour (`auto` | `accent` | `#rrggbb`). */
  caret_style: string;
  caret_width: string;
  caret_blink: string;
  caret_color: string;
  /** Install code folding — the gutter arrows and the fold commands. */
  folding_enabled: boolean;
  /** Collapse a file's block comments when it opens (needs `folding_enabled`). */
  fold_block_comments: boolean;
  /** Collapse a file's import block when it opens (needs `folding_enabled`). */
  fold_imports: boolean;
  /** Also fold multi-line subqueries and CTE bodies in `.sql` files (needs `folding_enabled`). */
  fold_sql_nested_queries: boolean;
  /** Open the completion popup on its own while an identifier is being typed. */
  completion_auto_popup: boolean;
  /** How long typing must pause before that popup opens, in milliseconds. */
  completion_delay_ms: number;
  /** Require a candidate to start with the typed prefix, matching case. */
  completion_case_sensitive: boolean;
  /** Let the project's own `import` statements order type-name completion — how many files import
   *  each candidate, as a ranking term. Read on every completion, so turning it off stops the
   *  counts being used at once rather than at the next index build. */
  completion_import_census: boolean;
  /** Smart suggestions — each switch turns a ranking *signal* off, never a candidate. Pushed to the
   *  ranking on save, like the census flag. Name affinity: rank a candidate higher when it echoes
   *  the name of the thing being filled. */
  completion_smart_name_affinity: boolean;
  /** Rank a member higher when the project calls it often. */
  completion_smart_project_usage: boolean;
  /** Rank a member higher when the project calls it right after the previous call in the chain. */
  completion_smart_sequence: boolean;
  /** Also offer members of members that produce the expected type. */
  completion_smart_chain: boolean;
  /** Setters already called sink, `catch`/`case` lead with what fits, a never-used local rises. */
  completion_smart_context: boolean;
  /** Whole-statement templates that read the surrounding code. */
  completion_smart_statements: boolean;
  /** Ghost text for the continuations that are certain. */
  completion_smart_ghost_text: boolean;
  /** Fade the completion popup in and uncover ghost text as it appears. Off by default. */
  completion_motion: boolean;
  /** How strongly the learned signals count, in percent (0..250; 100 as designed). */
  completion_smart_strength: number;
  /** Model suggestions: a small local model finishes the line as ghost text. A guess, so off by default. */
  flc_enabled: boolean;
  /** The folder with the model files; empty = none. */
  flc_model_dir: string;
  /** How sure the model has to be, in percent, before its line is drawn. */
  flc_min_confidence: number;
  /** Complete a log call from the pattern the project uses most in that place. Needs no model. */
  flc_logs: boolean;
  /** Ask the model for three candidates and show the first that passes the checks. Several times slower. */
  flc_alternatives: boolean;
  /** Drop the model's line when Bennu's code checks say it invents a method, an argument or a variable. */
  flc_check: boolean;
  /** Count how often ghost text is shown, taken and dismissed (numbers only, never leaves the machine). */
  flc_feedback: boolean;
  /** Remember what became of each ghost text (kept, cut, rewritten, re-laid out, undone) as counters in the profile. */
  flc_learn: boolean;
  /** Leave commented-out code out of what the model reads. */
  flc_ignore_commented_code: boolean;
  /** Short commands: the field `Alt+Shift+K` opens in a Java editor. */
  cmd_enabled: boolean;
  /** Short commands: the words that finish the one being typed, under the field. */
  cmd_hints: boolean;
  /** Short commands: with nothing typed, commands that fit the caret. */
  cmd_suggest: boolean;
  /** Short commands: a `//` comment under the caret is the command. */
  cmd_comment: boolean;
  /** Short commands: the code written is laid out by the formatter. */
  cmd_format: boolean;
  /** Short commands: the pause after the last key before the command is read (ms). */
  cmd_debounce_ms: number;
  /** Short commands: the window's tour was seen or skipped; it no longer opens by itself. */
  cmd_tour_seen: boolean;
  /** `.http` files: a request block tinted by its verb. */
  http_tint: boolean;
  /** `.http` files: the URL coloured part by part, and the variables. */
  http_url_colors: boolean;
  /** `.http` files: the URL a request resolves to, after its line. */
  http_resolved_url: boolean;
  /** `.http` files: the ▶ Run row over a request. */
  http_lens_run: boolean;
  /** `.http` files: the cURL row over a request. */
  http_lens_curl: boolean;
  /** `.http` files: the ⇢ controller row over a request. */
  http_lens_controller: boolean;
  /** `.http` files: the N usages row over a variable or a named request. */
  http_lens_usages: boolean;
  /** `.http` files: the last answer over a request. */
  http_lens_answer: boolean;
  /** Also keep the ghost text and what it became, as written, in a capped local log. */
  flc_learn_keep_text: boolean;
  /** Debugging: a notification each time a correction is counted. */
  flc_learn_notify: boolean;
  /** Suggest the variable name after a type (`Order ▌` → `order`). */
  flc_layer_names: boolean;
  /** Suggest the rest of a line the project most often wrote after the same words. */
  flc_layer_ngram: boolean;
  /** Suggest the arguments of a `new` the project always writes the same way. Off by default. */
  flc_layer_creation: boolean;
  /** Suggest the call before the comma again, in a list that repeats itself. Off by default. */
  flc_layer_echo: boolean;
  /** Suggest the usual arguments and variables of a call. */
  flc_layer_habits: boolean;
  /** Keep what Bennu learned about each project (argument habits, annotation shapes, variable names) in the data folder. */
  flc_profile_project: boolean;
  /** Let one project's profile help another where that one has seen too little. */
  flc_profile_global: boolean;
  /** Directory names the Java indexer never walks into, on top of its own skips. */
  excluded_dirs: string[];
  /** Absolute paths of the project roots spell-check is turned on for. A list rather than a
   *  switch: it is worth it on a codebase somebody writes prose into and noise on a legacy one
   *  full of abbreviations, and answering for one project says nothing about the next. */
  spell_check_roots: string[];
  /** Absolute paths of HTML files whose own scripts may run in the editor's preview. */
  html_scripts_allowed: string[];
  /** Open `.md` files in the live-preview markdown editor rather than in the code editor. */
  /** Let the dependency resolve reach the network when `~/.m2` is short. `true` by default. */
  maven_auto_download: boolean;
  markdown_live_preview: boolean;
  /** Show Local History's diff side by side rather than as a unified patch. */
  history_diff_split: boolean;
  /** Add the commit message to the Git Blame text after a line. */
  blame_show_message: boolean;
  /** Draw the profiler's numbers in the editor (inline hint + gutter heat). */
  profiler_hints: boolean;
  /** Show Imber's ✦ button by the caret (on a doc comment and on selected text). */
  ask_chip: boolean;
  /** Mark lines changed since HEAD in the editor gutter. */
  show_change_markers: boolean;
  /** Minutes the DTO Lab's JVM may go without a question before it is stopped. */
  dtolab_idle_minutes: number;
  /** Which SQL dialect `.sql` buffers are highlighted as — `'oracle'` / `'postgres'` /
   *  `'portable'` (default). Highlighting only: a `.sql` file in a Java project carries nothing
   *  that says which engine it targets, and the two disagree about string quoting. */
  sql_dialect: string;
  /** How eagerly a string literal is taken for a regex without a `language=regex` comment:
   *  `'off'` | `'context'` (default) | `'names'`. */
  regex_detection: string;
  /** Patterns kept in the Regex Tester, by name. */
  regex_saved: BennuRegexPattern[];
  /** The patterns tried most recently in the Regex Tester, newest first. */
  regex_recent: BennuRegexPattern[];
  /** Structural-search queries the user saved as templates. */
  ssr_saved: BennuSsrQuery[];
  /** The structural-search queries run most recently, newest first. */
  ssr_recent: BennuSsrQuery[];
  /** Colour TODO / FIXME … in comments. */
  comment_markers: boolean;
  /** The words that mark a comment — shared by the editor and the TODO window. */
  comment_marker_keywords: string[];
  /** A marker must be written exactly as listed. */
  comment_marker_case_sensitive: boolean;
  /** A dot in the gutter on each line holding a marker. */
  comment_marker_gutter: boolean;
  /** The build the split-button runs by default (and on Ctrl+F9): `'mvn'` (Maven compile) or
   *  `'validate'` (whole-project validation without compiling). */
  preferred_build_type: string;
  /** Warm up the whole-project validation cache in the background right after indexing, so the
   *  first "Validate (no compile)" is instant. `true` by default; off avoids the background CPU. */
  validate_on_open: boolean;
  /** Autosave a modified buffer to disk automatically (after a short idle, on tab switch, and on
   *  window blur). `true` by default; off saves only on Ctrl+S. */
  autosave: boolean;
  /** Keep a private record of what every project file used to be. */
  local_history: boolean;
  /** How many days of it to keep. Labelled revisions never expire. */
  local_history_days: number;
  /** Ceiling on one project's history, in megabytes. */
  local_history_max_mb: number;
  /** Files bigger than this (megabytes) are not recorded. */
  local_history_max_file_mb: number;
  /** Fold runs of library frames in the debugger's call stack into one expandable row. */
  collapse_library_frames: boolean;
  /** Offer the classes and files inside the dependency jars in the Go-to navigator, as two extra
   *  categories searched in the backend. `false` by default. */
  search_dependencies: boolean;
  /** Class-name patterns a debugger step passes straight through (`java.*`,
   *  `org.springframework.*`). Empty = the backend defaults. A `*` is allowed at one end
   *  only; anything else is dropped rather than sent to the VM. */
  step_excludes: string[];
  /** Which adapter drives a native (Rust) debug session: `codelldb`, `lldb-dap`, `gdb` — or empty
   *  for whichever is installed, preferring the one that renders Rust's own types. */
  debug_adapter: string;
  /** An explicit path to that adapter's executable, when it is somewhere the search does not look. */
  debug_adapter_path: string;
  /** Auto-import on accepting a type-name completion whose simple name resolves to a SINGLE class.
   *  `true` by default; off inserts just the name (import later with Alt+Enter). */
  auto_import: boolean;
  /** Java formatter: the most consecutive blank lines kept between members. `0` removes them all. */
  java_max_blank_lines: number;
  /** Java formatter: indent the statements under a `case` label one level in from it. */
  java_indent_case_body: boolean;
  /** Java style — generated parameters and locals are `final`. */
  java_final_params: boolean;
  /** Java style — locals are Lombok's `val`, where the project has Lombok. */
  java_lombok_val: boolean;
  /** Java style — entities generated from a table use Lombok accessors. */
  java_entity_lombok: boolean;
  /** Java style — generated entity accessors are fluent. */
  java_entity_fluent: boolean;
  /** Java style — the constructors a generated entity declares: `default` (none) or `all-args`. */
  java_entity_constructors: string;
  /** Java style — a generated entity carries Lombok's `@Builder`. */
  java_entity_builder: boolean;
  /** Java style — what a generated entity's equals/hashCode compare: `none` or `id`. */
  java_entity_equals: string;
  /** The Picus connection each project is checked against, as `<connection id>=<project root>`. */
  picus_bindings: string[];
  /** What a MyBatis `${name}` stands for per project, as `<root>\t<name>\t<value>`. */
  mybatis_splices: string[];
  /** Java style — locals are `var`, where the project is on Java 10 or later. */
  java_local_var: boolean;
  /** Java style — a switch that yields a value is an arrow-style switch expression. */
  java_switch_with_return: boolean;
  /** Java style — a single-line generated body has a space inside its braces. */
  java_space_in_braces: boolean;
  /** Java style — generated members are separated by a blank line. */
  java_blank_line_between_members: boolean;
  /** **Rust style** — what a generated item is declared as: `"pub"`, `"pub(crate)"` or
   *  `"private"`. A template reads it as `style.rust.visibility`, trailing space included. */
  rust_visibility: string;
  /** The traits a generated `struct` / `enum` derives, in the order they are written. */
  rust_derives: string[];
  /** Generated Rust items carry a `///` line. */
  rust_doc_comments: boolean;
  /** How a generated fallible function says so: `"anyhow"`, `"thiserror"` or `"std"`. */
  rust_error_style: string;
  /** Inside an `impl`, write `Self` rather than the type's name. */
  rust_self_in_impl: boolean;
  /** Max worker threads the whole-project validation sweep may use. `0` = auto (leaves ~half the
   *  cores free for the UI / go-to); set a small number (e.g. `1`) so a big project's validation
   *  can't peg every core and freeze the editor. Doesn't affect the initial index build. */
  validation_threads: number;
  /** Max worker threads the background sweeps may use — the index build, the reference walk,
   *  the encoding scan. `1` (serial) by default; `0` = auto. Raise it when indexing feels slow
   *  and the machine has room to spare. */
  index_threads: number;
  /** Extra JDK install directories to search, on top of `JAVA_HOME` + the standard roots. */
  jdk_paths: string[];
  /** Per-project JDK override, keyed by absolute project-root path → Java version. */
  jdk_overrides: Record<string, string>;
  /** Per-project / per-file encoding override, keyed by absolute path → encoding label. */
  encoding_overrides: Record<string, string>;
  /** How a file kind opens, keyed by lower-cased extension → `source` | `split` | `preview`. */
  file_view_modes: Record<string, string>;
  /** Which dependencies contribute their Spring beans to the Library beans view. Empty by
   *  default, and empty means no jar is ever opened. */
  library_beans: LibraryBeansConfig;
  /** Per project (absolute, forward-slashed root → file): the property file `${…}` placeholders
   *  resolve against, pinned from the Spring panel. */
  spring_property_files: Record<string, string>;
  /** Per JSP (absolute, forward-slashed path → action qualified name): the Struts action a
   *  view-only page is checked and navigated against, pinned from the JSP itself. */
  jsp_action_bindings: Record<string, string>;
  /** Language servers — which may run, where their binaries are, and any the user added. */
  lsp: LspConfigDto;
  /** Cargo / crates.io — the Rust half of the only thing Bennu asks the network. */
  cargo: CargoConfigDto;
  /** Maven Central — the Java half of the same. */
  maven: MavenConfigDto;
}

/** Mirrors the BE `CargoConfig`. */
export interface CargoConfigDto {
  /** Whether Bennu may query the crates.io index — the version hints and the add dialog's version
   *  list. `true` by default; off makes Bennu entirely local again. */
  crates_io: boolean;
  /** How long a cached version list stays fresh, in hours. A day by default; `0` reads as the
   *  default rather than as "always refetch". */
  index_ttl_hours: number;
}

/** Mirrors the BE `MavenConfig`. */
export interface MavenConfigDto {
  /** Whether Bennu may read `maven-metadata.xml` from Maven Central — which is what the "newer
   *  version available" hints above a pom's dependencies are made of. `true` by default; off makes
   *  the Java side entirely local again and changes nothing else. */
  central: boolean;
  /** How long cached artifact metadata stays fresh, in hours. A day by default; `0` reads as the
   *  default rather than as "always refetch". */
  metadata_ttl_hours: number;
  /** Whether Bennu may ask OSV.dev which of a pom's dependencies have known vulnerabilities.
   *  `false` by default — unlike {@link central} it sends each dependency's coordinate and version
   *  to a third party, so it is opt-in. */
  advisories: boolean;
}

/** Mirrors the BE `LspConfig`. */
export interface LspConfigDto {
  /** Master switch. `true` by default — a server only starts for a project whose root carries
   *  the matching manifest AND whose binary is installed, so "on" costs nothing on a machine
   *  with nothing installed. */
  enabled: boolean;
  /** What rust-analyzer runs to produce **real** diagnostics on save: `check` or `clippy`.
   *
   *  `check` by default — it is what `cargo build` would have told you, and it is the faster of the
   *  two. `clippy` is a superset (every check error plus several hundred lints) at the cost of a
   *  slower build after every save. */
  rust_check_command: string;
  /** Server ids the user turned off. A denylist, so a server added to the catalogue later works
   *  without the user editing anything. */
  disabled: string[];
  /** Explicit executable path per server id, for a binary discovery does not find (or a specific
   *  build the user wants). An absolute path wins over everything. */
  server_paths: Record<string, string>;
  /** User-defined servers, for a language the catalogue does not cover. */
  servers: CustomLspServerDto[];
  /** How long a server with **no window showing its project** may sit idle before it is stopped,
   *  in seconds. `0` never stops one.
   *
   *  Such a session exists because something asked about a project nobody has open — an AI client,
   *  in practice. rust-analyzer is most of a gigabyte resident, and nothing else reclaims one. A
   *  server a window opened is never stopped by this. */
  background_idle_timeout_secs: number;
  /** How long a project may go without being on screen or asked about before its index, framework
   *  models and language servers are released, in seconds. `0` keeps every project loaded. The
   *  project on screen is never released. */
  inactive_project_release_secs: number;
}

/** Mirrors the BE `CustomLspServer` — the same fields the built-in catalogue carries, because the
 *  two are interchangeable by design. An entry whose `id` matches a built-in replaces it. */
export interface CustomLspServerDto {
  id: string;
  name: string;
  /** The LSP `languageId` (`'zig'`). Falls back to `id`. */
  language: string;
  command: string;
  args: string[];
  /** File extensions without dots. Required — an entry serving none can never be selected. */
  extensions: string[];
  /** Files marking a workspace root (`['build.zig']`). Required, and the real gate: without a
   *  marker above the file there is no workspace to open, so nothing starts. */
  root_markers: string[];
  /** `initializationOptions` as a JSON string. A string because these are arbitrary
   *  server-defined JSON and TOML cannot express all of it losslessly. */
  initialization_options: string;
}

/** Which dependency coordinates are read for their beans. Four axes because that is how a
 *  coordinate gets matched in practice: one artifact, a whole group, everything an
 *  organisation publishes (`com.acme.` — the trailing dot matters), or a naming convention. */
export interface LibraryBeansConfig {
  group_id: string[];
  group_id_prefix: string[];
  artifact_id: string[];
  artifact_id_prefix: string[];
}

/** Read the typed bennu config (BE returns defaults on a missing/corrupt file). */
export function getBennuConfig(): Promise<BennuConfig> {
  return bennu('get_bennu_config', {});
}

/** Persist the typed bennu config. The BE also re-seeds the classpath's extra JDK search
 *  dirs from `jdk_paths` so a change takes effect on the next index build. */
export function setBennuConfig(config: BennuConfig): Promise<void> {
  return bennu('set_bennu_config', { config });
}

/** One project's editor session inside a workspace — mirrors the BE `ProjectSession`. */
export interface ProjectSession {
  /** Absolute (forward-slashed) project root — the session key. */
  root: string;
  /** The open editor tabs (file paths) in tab order — may include files opened from OTHER
   *  workspace projects (the FE flags those as foreign). */
  open_files: string[];
  /** The active tab (one of `open_files`), or ''. */
  active_file: string;
  /** Where the caret was in each open tab, `"line:col"` (1-based), positionally aligned with
   *  {@link open_files}; `''` for a tab the caret never visited. May be shorter than — or absent
   *  from — a session written by an older build, so read it defensively. */
  open_carets?: string[];
  /** The tabs of the editor's second pane while it is split — a subset of {@link open_files}, which
   *  stays the whole list. Absent when the editor is not split. */
  split_files?: string[];
  /** The active tab of the first pane, when split ({@link active_file} is the focused pane's). */
  first_active?: string;
  /** The active tab of the second pane, when split. */
  split_active?: string;
  /** Tree rows opened against their default, as `<tree>:<stable key>` (`project:core/src`,
   *  `maven:module/app`) — see `components/bennu/tree-expansion.ts`. Absent when none. */
  expanded?: string[];
  /** Tree rows closed against their default, same keys as {@link expanded}. Absent when none. */
  collapsed?: string[];
  /** Navigation history's Back stops (Ctrl+Alt+←), oldest first, each `line:col:file` — see
   *  `components/bennu/nav-ring.ts`. Absent when none. */
  nav_back?: string[];
  /** The Forward stops, same form as {@link nav_back}. */
  nav_forward?: string[];
}

/** Mirrors the BE `BennuWorkspace` — one named workspace: an ordered set of Java projects with
 *  per-project sessions. Switching workspace reopens a whole different set of projects. The same
 *  project may belong to several workspaces (each keeps its own tabs). */
export interface BennuWorkspace {
  /** Stable id (FE-generated uuid). */
  id: string;
  /** Display name ('' for the implicit default workspace). */
  name: string;
  /** Palette index (0..11) for the workspace monogram. */
  color_idx: number;
  /** Root of the active project (one of `projects[].root`), or ''. */
  active_project: string;
  /** The member projects + their sessions, in switch order. */
  projects: ProjectSession[];
}

/** Mirrors the BE `BennuWorkspaces` — the whole store (its own `workspace.toml`, separate from the
 *  stable settings): every named workspace plus which is active. A pre-named-workspaces file is
 *  migrated to a single default-named workspace on read. */
export interface BennuWorkspaces {
  /** Id of the active workspace (one of `workspaces[].id`), or ''. */
  active_id: string;
  /** Every workspace, in display order. */
  workspaces: BennuWorkspace[];
}

/** Read the persisted workspace store (empty store on a missing/corrupt file). */
export function getBennuWorkspaces(): Promise<BennuWorkspaces> {
  return bennu('get_bennu_workspaces', {});
}

/** Persist the workspace store — call debounced on tab/project/switch/CRUD changes. */
export function setBennuWorkspaces(workspaces: BennuWorkspaces): Promise<void> {
  return bennu('set_bennu_workspaces', { workspaces });
}

/** Mirrors the BE `OnboardingConfig` — whether the user has been through Bennu's welcome tour,
 *  and at which schema version. `version: 0` means never seen.
 *
 *  Bennu's own rather than the shell's: Corvus keeps the same two fields in its own backend
 *  config, and finishing one product's tour is no reason to stop introducing the other. */
export interface BennuOnboarding {
  completed: boolean;
  version: number;
}

/** Read the welcome-tour state (defaults — never seen — on a missing/corrupt file). */
export function getBennuOnboarding(): Promise<BennuOnboarding> {
  return bennu('get_bennu_onboarding', {});
}

/** Record that the tour was finished or skipped. */
export function setBennuOnboarding(config: BennuOnboarding): Promise<void> {
  return bennu('set_bennu_onboarding', { config });
}
