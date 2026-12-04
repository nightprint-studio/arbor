/**
 * Bennu settings store — the editable, user-facing preferences for the Java
 * editor window (font/tab size, completion behaviour, folding, Java indexing).
 *
 * Rune store — the single approved shape: private `$state`, a returned object of
 * getters + setters (see CLAUDE.md · "Store pattern").
 *
 * PARTLY config-backed — the fields that reach `…/bennu/config.toml` (everything the editing
 * surface and the completion popup read, the Java sources block, autosave, SQL dialect, local
 * history) persist for real; the rest — the folding-independent Java style flags, the popup's
 * remaining knobs — live in memory until the whole typed `[bennu]` section lands. This store is
 * the SEAM:
 * a field graduates by having its setter call `persistConfigBacked()` and `loadConfig()`
 * hydrate it, and the consumer surface (getters/setters) never moves, so
 * `BennuSettingsModal` never changes. Do NOT reach for localStorage for any of these
 * (rule 11).
 */

import { getBennuConfig, setBennuConfig } from '$lib/ipc/bennu/config';
import {
  SMART_DEFAULTS,
  smartFromConfig,
  smartToConfig,
  type SmartCompletionSettings,
} from './smart-completion';
import { FLC_DEFAULTS, flcFromConfig, flcToConfig, type FlcSettings } from './flc-settings';
import { COMMANDS_DEFAULTS, commandsFromConfig, commandsToConfig, type CommandsSettings } from './commands-settings';
import { HTTP_DEFAULTS, httpFromConfig, httpToConfig, type HttpSettings } from './http-settings';

import {
  CARET_STYLES, CARET_WIDTHS, CARET_BLINKS,
  type CaretPreferences, type CaretStyle, type CaretWidth, type CaretBlink,
} from '$lib/components/shared/ui/code-editor/caret';

/** `value` when it is one of `allowed`, else `fallback` — a hand-edited config must not break the editor. */
function oneOf<T extends string>(allowed: readonly T[], value: string | undefined, fallback: T): T {
  return allowed.includes(value as T) ? (value as T) : fallback;
}

/** How the editor turns a Tab press into whitespace. */
export type IndentStyle = 'spaces' | 'tabs';

/** Source encodings Bennu can decode Java files as. Cp1252 / ISO-8859-1 are the
 *  common legacy declarations found in older Maven poms. */
export const SOURCE_ENCODINGS = ['UTF-8', 'Cp1252', 'ISO-8859-1'] as const;
export type SourceEncoding = (typeof SOURCE_ENCODINGS)[number];

/** SQL dialects a `.sql` buffer can be **highlighted** as. `portable` (the default) uses the
 *  rules valid on both engines — the honest answer for a script nobody has classified, and the
 *  reason this is a setting rather than a detection: nothing in a `.sql` file under a Java
 *  project's resources says which engine it targets. */
export const SQL_DIALECTS = ['portable', 'oracle', 'postgres'] as const;
export type SqlDialectSetting = (typeof SQL_DIALECTS)[number];

/**
 * The full editable settings snapshot. Field names are snake_case-free on the FE
 * (camelCase getters), but the shape maps directly onto a future `[bennu]` TOML
 * table — keep the grouping (editor / completion / folding / java) stable so the
 * BE mapping is mechanical.
 */
export interface BennuSettingsSnapshot {
  // Editor
  fontSize: number;
  tabSize: number;
  indentStyle: IndentStyle;
  wordWrap: boolean;
  showWhitespace: boolean;
  highlightCurrentLine: boolean;
  caretStyle: CaretStyle;
  caretWidth: CaretWidth;
  caretBlink: CaretBlink;
  /** `auto`, `accent` or `#rrggbb`. */
  caretColor: string;
  showLineNumbers: boolean;
  showProblemMarkers: boolean;
  /** Show the right-gutter overview strip (diagnostic marks + hover preview) in place of the
   *  native scrollbar — the IntelliJ error stripe that replaces the old minimap. */
  minimap: boolean;
  /** Draw indentation guides (faint vertical lines per level, active block brightened). */
  indentGuides: boolean;
  /** Pin the enclosing declaration lines (class › method) to the top while scrolling. */
  stickyScroll: boolean;
  /** Draw inlay hints — argument names at call sites, and the type a `var` was inferred as. */
  inlayHints: boolean;
  /** Draw how many places use each declaration, above it, and fade the name of one nothing
   *  reaches. Java only — it is the reference index answering. */
  usageCounts: boolean;
  /** Vertical margin guide column (IntelliJ's hard-wrap ruler). 0 = hidden. */
  rightMargin: number;
  /** Which SQL dialect `.sql` buffers are highlighted as. Config-backed. */
  sqlDialect: SqlDialectSetting;
  /** HTML files whose own scripts may run in the editor's preview — absolute paths, remembered
   *  across launches because the alternative is answering the same question about the same file
   *  every morning. Config-backed. */
  htmlScriptsAllowed: string[];
  /** Open `.md` files in the live-preview markdown editor rather than in the code editor.
   *  Config-backed; its control is the toggle in the editor's toolbar. */
  mavenAutoDownload: boolean;
  markdownLivePreview: boolean;
  /** Show Local History's diff as two columns rather than as a unified patch. Config-backed;
   *  its control is the toggle in that window, not a settings row. */
  historyDiffSplit: boolean;
  /** Add the commit message to the Git Blame text drawn after a line. Config-backed. */
  blameShowMessage: boolean;
  /** Draw the profiler's per-method numbers in the editor. Config-backed. */
  profilerHints: boolean;
  /** Show Imber's ✦ button by the caret (doc comment, selected text). Config-backed. */
  askChip: boolean;
  /** Mark lines changed since HEAD in the gutter; off, the editor makes no diff calls. Config-backed. */
  showChangeMarkers: boolean;
  /** Minutes the DTO Lab's JVM may go without a question before it is stopped. Config-backed. */
  dtoLabIdleMinutes: number;
  /** Autosave a modified buffer to disk (after a short idle, on tab switch, on window blur).
   *  Config-backed (persists to `…/bennu/config.toml`). */
  autosave: boolean;
  /** Keep a private record of what every project file used to be, so a save, a refactor or a
   *  delete can be undone long after the editor's own undo stack has moved on. Config-backed. */
  localHistory: boolean;
  /** Days of history to keep. Labelled revisions, and each file's newest one, are kept
   *  regardless. Config-backed. */
  localHistoryDays: number;
  /** Ceiling on one project's history, in megabytes. Config-backed. */
  localHistoryMaxMb: number;
  /** Files bigger than this (megabytes) are not recorded at all. Config-backed. */
  localHistoryMaxFileMb: number;
  /** Fold runs of library frames in the debugger's call stack into one expandable row.
   *  Config-backed — a preference about how you read a stack, not about a project. */
  collapseLibraryFrames: boolean;
  /** Offer the classes and files inside the DEPENDENCY jars in the Go-to navigator, as two
   *  extra categories. Config-backed. Off by default: it changes what the box is, and on a
   *  small project the classpath is noise around the answer. */
  searchDependencies: boolean;
  // Completion
  autoPopup: boolean;
  popupDelayMs: number;
  caseSensitive: boolean;
  /** Let the project's own imports order type-name completion. Config-backed, and read by the
   *  backend on every completion — turning it off stops the counts being used at once. */
  importCensus: boolean;
  autoImport: boolean;
  // Folding
  foldingEnabled: boolean;
  foldBlockComments: boolean;
  foldImports: boolean;
  foldSqlNestedQueries: boolean;
  // Java Style (drives the Generate flow's output formatting)
  /** Java formatter: most consecutive blank lines kept between members. */
  javaBlankLines: number;
  /** Java formatter: indent the statements under a `case` label one level in from it. */
  javaIndentCaseBody: boolean;
  finalParams: boolean;
  useLombokVal: boolean;
  entityLombok: boolean;
  entityFluent: boolean;
  entityConstructors: EntityConstructors;
  entityBuilder: boolean;
  entityEquals: EntityEquals;
  useLocalVar: boolean;
  switchWithReturn: boolean;
  spaceInBraces: boolean;
  blankLineBetweenMembers: boolean;
  // Rust Style (what a generator writes; `rustfmt` still owns the formatting)
  /** `pub` | `pub(crate)` | `private` — what a generated item's visibility is. */
  rustVisibility: RustVisibility;
  /** The traits a generated `struct` / `enum` derives, comma-separated as the field edits them. */
  rustDerives: string;
  rustDocComments: boolean;
  /** `anyhow` | `thiserror` | `std` — how a generated fallible function says so. */
  rustErrorStyle: RustErrorStyle;
  rustSelfInImpl: boolean;
  // Java
  defaultEncoding: SourceEncoding;
  rebuildIndexOnOpen: boolean;
  excludedDirs: string;
}

/** What a generated Rust item is declared as. */
export type RustVisibility = 'pub' | 'pub(crate)' | 'private';
/** The constructors a generated entity declares: none written (JPA's implicit no-args one) or one
 *  taking every column — with the protected no-args one JPA then needs. */
export type EntityConstructors = 'default' | 'all-args';
/** What a generated entity's equals/hashCode compare: nothing written (identity) or its id fields. */
export type EntityEquals = 'none' | 'id';

/** How a generated Rust function reports failure. */
export type RustErrorStyle = 'anyhow' | 'thiserror' | 'std';

/** Sensible defaults — IntelliJ-flavoured (4-space indent, auto-popup on, index
 *  rebuild on open, target/.git excluded). */
const DEFAULTS: BennuSettingsSnapshot = {
  fontSize: 13,
  tabSize: 4,
  indentStyle: 'spaces',
  wordWrap: false,
  showWhitespace: false,
  highlightCurrentLine: true,
  caretStyle: 'line',
  caretWidth: 'normal',
  caretBlink: 'standard',
  caretColor: 'auto',
  showLineNumbers: true,
  showProblemMarkers: false,
  minimap: true,
  indentGuides: true,
  stickyScroll: true,
  inlayHints: true,
  usageCounts: true,
  rightMargin: 120,
  sqlDialect: 'portable',
  htmlScriptsAllowed: [],
  mavenAutoDownload: true,
  markdownLivePreview: true,
  historyDiffSplit: true,
  blameShowMessage: false,
  profilerHints: true,
  askChip: true,
  showChangeMarkers: true,
  dtoLabIdleMinutes: 10,
  autosave: true,
  localHistory: true,
  localHistoryDays: 7,
  localHistoryMaxMb: 256,
  localHistoryMaxFileMb: 4,
  collapseLibraryFrames: true,
  searchDependencies: false,
  autoPopup: true,
  popupDelayMs: 150,
  caseSensitive: false,
  importCensus: true,
  autoImport: true,
  foldingEnabled: true,
  foldBlockComments: false,
  foldImports: true,
  foldSqlNestedQueries: false,
  javaBlankLines: 1,
  javaIndentCaseBody: true,
  finalParams: false,
  useLombokVal: false,
  entityLombok: false,
  entityFluent: false,
  entityConstructors: 'default',
  entityBuilder: false,
  entityEquals: 'none',
  useLocalVar: false,
  switchWithReturn: true,
  spaceInBraces: false,
  blankLineBetweenMembers: true,
  // `pub(crate)` rather than `pub`: a generator that makes everything public writes a crate's API
  // by accident.
  rustVisibility: 'pub(crate)',
  rustDerives: 'Debug, Clone',
  rustDocComments: true,
  rustErrorStyle: 'anyhow',
  rustSelfInImpl: true,
  defaultEncoding: 'UTF-8',
  rebuildIndexOnOpen: true,
  excludedDirs: 'target, .git, .idea, build',
};

function createSettingsStore() {
  // Editor
  let fontSize = $state(DEFAULTS.fontSize);
  let tabSize = $state(DEFAULTS.tabSize);
  let indentStyle = $state<IndentStyle>(DEFAULTS.indentStyle);
  let wordWrap = $state(DEFAULTS.wordWrap);
  let showWhitespace = $state(DEFAULTS.showWhitespace);
  let highlightCurrentLine = $state(DEFAULTS.highlightCurrentLine);
  let caretStyle = $state<CaretStyle>(DEFAULTS.caretStyle);
  let caretWidth = $state<CaretWidth>(DEFAULTS.caretWidth);
  let caretBlink = $state<CaretBlink>(DEFAULTS.caretBlink);
  let caretColor = $state(DEFAULTS.caretColor);
  let showLineNumbers = $state(DEFAULTS.showLineNumbers);
  let showProblemMarkers = $state(DEFAULTS.showProblemMarkers);
  let minimap = $state(DEFAULTS.minimap);
  let indentGuides = $state(DEFAULTS.indentGuides);
  let stickyScroll = $state(DEFAULTS.stickyScroll);
  let inlayHints = $state(DEFAULTS.inlayHints);
  let usageCounts = $state(DEFAULTS.usageCounts);
  let rightMargin = $state(DEFAULTS.rightMargin);
  let sqlDialect = $state<SqlDialectSetting>(DEFAULTS.sqlDialect);
  let autosave = $state(DEFAULTS.autosave);
  let localHistory = $state(DEFAULTS.localHistory);
  let localHistoryDays = $state(DEFAULTS.localHistoryDays);
  let localHistoryMaxMb = $state(DEFAULTS.localHistoryMaxMb);
  let localHistoryMaxFileMb = $state(DEFAULTS.localHistoryMaxFileMb);
  let collapseLibraryFrames = $state(DEFAULTS.collapseLibraryFrames);
  let searchDependencies = $state(DEFAULTS.searchDependencies);
  // Completion
  let autoPopup = $state(DEFAULTS.autoPopup);
  let popupDelayMs = $state(DEFAULTS.popupDelayMs);
  let caseSensitive = $state(DEFAULTS.caseSensitive);
  let importCensus = $state(DEFAULTS.importCensus);
  let smart = $state<SmartCompletionSettings>({ ...SMART_DEFAULTS });
  let flc = $state<FlcSettings>({ ...FLC_DEFAULTS });
  let commands = $state<CommandsSettings>({ ...COMMANDS_DEFAULTS });
  let http = $state<HttpSettings>({ ...HTTP_DEFAULTS });
  let autoImport = $state(DEFAULTS.autoImport);
  // Folding
  let foldingEnabled = $state(DEFAULTS.foldingEnabled);
  let foldBlockComments = $state(DEFAULTS.foldBlockComments);
  let foldImports = $state(DEFAULTS.foldImports);
  let foldSqlNestedQueries = $state(DEFAULTS.foldSqlNestedQueries);
  // Java Style
  let javaBlankLines = $state(DEFAULTS.javaBlankLines);
  let javaIndentCaseBody = $state(DEFAULTS.javaIndentCaseBody);
  let finalParams = $state(DEFAULTS.finalParams);
  let useLombokVal = $state(DEFAULTS.useLombokVal);
  let entityLombok = $state(DEFAULTS.entityLombok);
  /** `<connection id>=<project root>` pairs — see `picusConnectionFor`. */
  let picusBindings = $state<string[]>([]);
  /** `<root>\t<name>\t<value>` — see `mybatisSplicesFor`. */
  let mybatisSplices = $state<string[]>([]);
  const normalizeRoot = (root: string) => root.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
  let entityFluent = $state(DEFAULTS.entityFluent);
  let entityConstructors = $state<EntityConstructors>(DEFAULTS.entityConstructors);
  let entityBuilder = $state(DEFAULTS.entityBuilder);
  let entityEquals = $state<EntityEquals>(DEFAULTS.entityEquals);
  let useLocalVar = $state(DEFAULTS.useLocalVar);
  let switchWithReturn = $state(DEFAULTS.switchWithReturn);
  let spaceInBraces = $state(DEFAULTS.spaceInBraces);
  let blankLineBetweenMembers = $state(DEFAULTS.blankLineBetweenMembers);
  let rustVisibility = $state(DEFAULTS.rustVisibility);
  let rustDerives = $state(DEFAULTS.rustDerives);
  let rustDocComments = $state(DEFAULTS.rustDocComments);
  let rustErrorStyle = $state(DEFAULTS.rustErrorStyle);
  let rustSelfInImpl = $state(DEFAULTS.rustSelfInImpl);
  // Java
  let defaultEncoding = $state<SourceEncoding>(DEFAULTS.defaultEncoding);
  let rebuildIndexOnOpen = $state(DEFAULTS.rebuildIndexOnOpen);
  let excludedDirs = $state(DEFAULTS.excludedDirs);
  // Markdown + Local History
  let htmlScriptsAllowed = $state<string[]>([...DEFAULTS.htmlScriptsAllowed]);
  let mavenAutoDownload = $state(DEFAULTS.mavenAutoDownload);
  let markdownLivePreview = $state(DEFAULTS.markdownLivePreview);
  let historyDiffSplit = $state(DEFAULTS.historyDiffSplit);
  let blameShowMessage = $state(DEFAULTS.blameShowMessage);
  let profilerHints = $state(DEFAULTS.profilerHints);
  let askChip = $state(DEFAULTS.askChip);
  let showChangeMarkers = $state(DEFAULTS.showChangeMarkers);
  let dtoLabIdleMinutes = $state(DEFAULTS.dtoLabIdleMinutes);

  /** Keep the font size inside the range the settings stepper offers. A hand-edited
   *  `font_size = 2` in the config would otherwise render the settings modal itself
   *  unreadable, which is the one setting with no way back. */
  function clampFontSize(v: number): number {
    return Math.min(32, Math.max(8, Math.round(v) || DEFAULTS.fontSize));
  }

  /** The range the settings stepper offers; a hand-edited config outside it is brought back in. */
  function clampIdleMinutes(v: number): number {
    return Math.min(240, Math.max(1, Math.round(v) || DEFAULTS.dtoLabIdleMinutes));
  }

  /** Full snapshot — the shape a future `set_bennu_config` would persist. */
  function snapshot(): BennuSettingsSnapshot {
    return {
      fontSize, tabSize, indentStyle, wordWrap, showWhitespace,
      highlightCurrentLine, caretStyle, caretWidth, caretBlink, caretColor, showLineNumbers, showProblemMarkers, minimap, indentGuides, stickyScroll, inlayHints,
      usageCounts, rightMargin,
      sqlDialect, htmlScriptsAllowed, mavenAutoDownload, markdownLivePreview, historyDiffSplit, blameShowMessage, profilerHints, showChangeMarkers, dtoLabIdleMinutes, autosave,
      collapseLibraryFrames, searchDependencies,
      localHistory, localHistoryDays, localHistoryMaxMb, localHistoryMaxFileMb,
      autoPopup, popupDelayMs, caseSensitive, importCensus, autoImport,
      foldingEnabled, foldBlockComments, foldImports, foldSqlNestedQueries,
      javaBlankLines, javaIndentCaseBody,
      finalParams, useLombokVal, entityLombok, entityFluent, entityConstructors, entityBuilder, entityEquals, useLocalVar, switchWithReturn, spaceInBraces, blankLineBetweenMembers,
      rustVisibility, rustDerives, rustDocComments, rustErrorStyle, rustSelfInImpl,
      defaultEncoding, rebuildIndexOnOpen, excludedDirs, askChip,
    };
  }

  /** MOCK persistence — no-op today for the in-memory-only fields (folding, …).
   *  Wire to `set_bennu_config(snapshot())` when the whole typed `[bennu]` config lands (rule 11).
   *  The config-backed fields — every editor and completion preference, autosave, auto-import,
   *  SQL dialect, local history, the Java sources block — DON'T use this; see
   *  `persistConfigBacked`. */
  function persist() {
    // MOCK — in-memory only. Future: void setBennuConfig(snapshot()).catch(() => {});
    void snapshot();
  }

  /** Persist the config-backed fields — the editor and completion preferences, autosave,
   *  auto-import, SQL dialect, local history, the Java sources block — to
   *  `…/bennu/config.toml`. These are genuinely persisted (not mock). Read-modify-WRITE against
   *  the freshest config so a field another flow owns (build type, encoding, JDK paths, per-project
   *  overrides) is never clobbered. Fire-and-forget: a persistence hiccup must never block the UI. */
  async function persistConfigBacked() {
    try {
      const cur = await getBennuConfig();
      await setBennuConfig({
        ...cur,
        font_size: fontSize,
        word_wrap: wordWrap,
        show_whitespace: showWhitespace,
        show_line_numbers: showLineNumbers,
        show_problem_markers: showProblemMarkers,
        highlight_current_line: highlightCurrentLine,
        caret_style: caretStyle,
        caret_width: caretWidth,
        caret_blink: caretBlink,
        caret_color: caretColor,
        folding_enabled: foldingEnabled,
        fold_block_comments: foldBlockComments,
        fold_imports: foldImports,
        fold_sql_nested_queries: foldSqlNestedQueries,
        completion_auto_popup: autoPopup,
        completion_delay_ms: popupDelayMs,
        completion_case_sensitive: caseSensitive,
        completion_import_census: importCensus,
        ...smartToConfig(smart),
        ...flcToConfig(flc),
        ...commandsToConfig(commands),
        ...httpToConfig(http),
        default_encoding: defaultEncoding,
        excluded_dirs: excludedDirList(),
        html_scripts_allowed: htmlScriptsAllowed,
        maven_auto_download: mavenAutoDownload,
        markdown_live_preview: markdownLivePreview,
        history_diff_split: historyDiffSplit,
        blame_show_message: blameShowMessage,
        profiler_hints: profilerHints,
        ask_chip: askChip,
        show_change_markers: showChangeMarkers,
        dtolab_idle_minutes: dtoLabIdleMinutes,
        autosave,
        auto_import: autoImport,
        // ⚠️ The indentation pair persists HERE and not through `persist()`: it is what the Java
        // formatter indents by, so a value that lived only in memory meant reformatting a file
        // with four spaces on Monday and with whatever the default was on Tuesday.
        indent_width: tabSize,
        indent_with_tabs: indentStyle === 'tabs',
        java_max_blank_lines: javaBlankLines,
        java_indent_case_body: javaIndentCaseBody,
        // Java style: persisted, because the generators and every code template read it.
        java_final_params: finalParams,
        java_lombok_val: useLombokVal,
        java_entity_lombok: entityLombok,
        java_entity_fluent: entityFluent,
        java_entity_constructors: entityConstructors,
        java_entity_builder: entityBuilder,
        java_entity_equals: entityEquals,
        picus_bindings: picusBindings,
        mybatis_splices: mybatisSplices,
        java_local_var: useLocalVar,
        java_switch_with_return: switchWithReturn,
        java_space_in_braces: spaceInBraces,
        java_blank_line_between_members: blankLineBetweenMembers,
        // Rust style: persisted for the same reason Java's is — every code template reads it.
        rust_visibility: rustVisibility,
        rust_derives: derivesList(),
        rust_doc_comments: rustDocComments,
        rust_error_style: rustErrorStyle,
        rust_self_in_impl: rustSelfInImpl,
        sql_dialect: sqlDialect,
        collapse_library_frames: collapseLibraryFrames,
        search_dependencies: searchDependencies,
        local_history: localHistory,
        local_history_days: localHistoryDays,
        local_history_max_mb: localHistoryMaxMb,
        local_history_max_file_mb: localHistoryMaxFileMb,
      });
    } catch {
      /* non-critical — the in-memory value still applies for this session */
    }
  }

  /** Parsed excluded-directory list (trimmed, empties dropped) — the shape the config keeps
   *  and the indexer's walk consumes. Kept as a helper so the box's comma-separated text is
   *  split in one place. */
  function excludedDirList(): string[] {
    return commaList(excludedDirs);
  }

  /** The derives, as the list the config keeps. Same split as the excluded dirs, one definition. */
  function derivesList(): string[] {
    return commaList(rustDerives);
  }

  /** A comma-separated field as a list — trimmed, empties dropped. */
  function commaList(text: string): string[] {
    return text.split(',').map((s) => s.trim()).filter((s) => s.length > 0);
  }

  return {
    // ── Editor ────────────────────────────────────────────────────────────
    get fontSize() { return fontSize; },
    setFontSize(v: number) { fontSize = clampFontSize(v); void persistConfigBacked(); },
    get tabSize() { return tabSize; },
    setTabSize(v: number) { tabSize = v; void persistConfigBacked(); },
    get indentStyle() { return indentStyle; },
    setIndentStyle(v: IndentStyle) { indentStyle = v; void persistConfigBacked(); },
    get wordWrap() { return wordWrap; },
    setWordWrap(v: boolean) { wordWrap = v; void persistConfigBacked(); },
    get showWhitespace() { return showWhitespace; },
    setShowWhitespace(v: boolean) { showWhitespace = v; void persistConfigBacked(); },
    get highlightCurrentLine() { return highlightCurrentLine; },
    setHighlightCurrentLine(v: boolean) { highlightCurrentLine = v; void persistConfigBacked(); },
    get caretStyle() { return caretStyle; },
    setCaretStyle(v: CaretStyle) { caretStyle = v; void persistConfigBacked(); },
    get caretWidth() { return caretWidth; },
    setCaretWidth(v: CaretWidth) { caretWidth = v; void persistConfigBacked(); },
    get caretBlink() { return caretBlink; },
    setCaretBlink(v: CaretBlink) { caretBlink = v; void persistConfigBacked(); },
    get caretColor() { return caretColor; },
    setCaretColor(v: string) { caretColor = v; void persistConfigBacked(); },
    /** The four caret preferences as the editor takes them. */
    get caret(): CaretPreferences {
      return { style: caretStyle, width: caretWidth, blink: caretBlink, color: caretColor };
    },
    get showLineNumbers() { return showLineNumbers; },
    setShowLineNumbers(v: boolean) { showLineNumbers = v; void persistConfigBacked(); },
    get showProblemMarkers() { return showProblemMarkers; },
    setShowProblemMarkers(v: boolean) { showProblemMarkers = v; void persistConfigBacked(); },
    get minimap() { return minimap; },
    setMinimap(v: boolean) { minimap = v; persist(); },
    get indentGuides() { return indentGuides; },
    setIndentGuides(v: boolean) { indentGuides = v; persist(); },
    get stickyScroll() { return stickyScroll; },
    setStickyScroll(v: boolean) { stickyScroll = v; persist(); },
    get inlayHints() { return inlayHints; },
    setInlayHints(v: boolean) { inlayHints = v; persist(); },
    get usageCounts() { return usageCounts; },
    setUsageCounts(v: boolean) { usageCounts = v; persist(); },
    get rightMargin() { return rightMargin; },
    setRightMargin(v: number) { rightMargin = v; persist(); },
    get sqlDialect() { return sqlDialect; },
    setSqlDialect(v: SqlDialectSetting) { sqlDialect = v; void persistConfigBacked(); },
    get autosave() { return autosave; },
    setAutosave(v: boolean) { autosave = v; void persistConfigBacked(); },
    get localHistory() { return localHistory; },
    setLocalHistory(v: boolean) { localHistory = v; void persistConfigBacked(); },
    get localHistoryDays() { return localHistoryDays; },
    setLocalHistoryDays(v: number) { localHistoryDays = Math.max(1, v); void persistConfigBacked(); },
    get localHistoryMaxMb() { return localHistoryMaxMb; },
    setLocalHistoryMaxMb(v: number) { localHistoryMaxMb = Math.max(16, v); void persistConfigBacked(); },
    get localHistoryMaxFileMb() { return localHistoryMaxFileMb; },
    setLocalHistoryMaxFileMb(v: number) { localHistoryMaxFileMb = Math.max(1, v); void persistConfigBacked(); },
    get collapseLibraryFrames() { return collapseLibraryFrames; },
    get searchDependencies() { return searchDependencies; },
    async setSearchDependencies(v: boolean) {
      searchDependencies = v;
      await persistConfigBacked();
    },
    /** Awaited by its one caller, so a failed write shows up as the toggle not sticking rather
     *  than as a preference that quietly forgets itself on the next launch. */
    async setCollapseLibraryFrames(v: boolean) {
      collapseLibraryFrames = v;
      await persistConfigBacked();
    },

    // ── Completion ────────────────────────────────────────────────────────
    get autoPopup() { return autoPopup; },
    setAutoPopup(v: boolean) { autoPopup = v; void persistConfigBacked(); },
    get popupDelayMs() { return popupDelayMs; },
    setPopupDelayMs(v: number) { popupDelayMs = v; void persistConfigBacked(); },
    get caseSensitive() { return caseSensitive; },
    setCaseSensitive(v: boolean) { caseSensitive = v; void persistConfigBacked(); },
    get importCensus() { return importCensus; },
    setImportCensus(v: boolean) { importCensus = v; void persistConfigBacked(); },
    /** The smart-suggestions group (name affinity, project usage, chains, ghost text, strength). */
    get smart(): Readonly<SmartCompletionSettings> { return smart; },
    /** The model-suggestions group (the small local model, its folder and threshold, the log completion). */
    get flc(): Readonly<FlcSettings> { return flc; },
    /** The short commands' group. */
    get commands(): Readonly<CommandsSettings> { return commands; },
    setCommands<K extends keyof CommandsSettings>(key: K, value: CommandsSettings[K]) {
      commands = { ...commands, [key]: value };
      void persistConfigBacked();
    },
    /** What a `.http` buffer shows. */
    get http(): Readonly<HttpSettings> { return http; },
    setHttp<K extends keyof HttpSettings>(key: K, value: HttpSettings[K]) {
      http = { ...http, [key]: value };
      void persistConfigBacked();
    },
    setFlc<K extends keyof FlcSettings>(key: K, value: FlcSettings[K]) {
      flc = { ...flc, [key]: value };
      void persistConfigBacked();
    },
    setSmart<K extends keyof SmartCompletionSettings>(key: K, value: SmartCompletionSettings[K]) {
      smart = { ...smart, [key]: value };
      void persistConfigBacked();
    },
    get autoImport() { return autoImport; },
    setAutoImport(v: boolean) { autoImport = v; void persistConfigBacked(); },

    // ── Folding ───────────────────────────────────────────────────────────
    get foldingEnabled() { return foldingEnabled; },
    setFoldingEnabled(v: boolean) { foldingEnabled = v; void persistConfigBacked(); },
    get foldBlockComments() { return foldBlockComments; },
    setFoldBlockComments(v: boolean) { foldBlockComments = v; void persistConfigBacked(); },
    get foldImports() { return foldImports; },
    get foldSqlNestedQueries() { return foldSqlNestedQueries; },
    setFoldSqlNestedQueries(v: boolean) { foldSqlNestedQueries = v; void persistConfigBacked(); },
    setFoldImports(v: boolean) { foldImports = v; void persistConfigBacked(); },

    // ── Java Style (Generate output formatting) ────────────────────────────
    get javaBlankLines() { return javaBlankLines; },
    setJavaBlankLines(v: number) {
      javaBlankLines = Math.max(0, Math.min(5, Math.round(v) || 0));
      void persistConfigBacked();
    },
    get javaIndentCaseBody() { return javaIndentCaseBody; },
    setJavaIndentCaseBody(v: boolean) { javaIndentCaseBody = v; void persistConfigBacked(); },
    get finalParams() { return finalParams; },
    setFinalParams(v: boolean) { finalParams = v; void persistConfigBacked(); },
    get useLombokVal() { return useLombokVal; },
    setUseLombokVal(v: boolean) { useLombokVal = v; void persistConfigBacked(); },
    /** Generated entities use Lombok (`@Getter`/`@Setter`) instead of written accessors. Remembered:
     *  the Database tool window writes the last choice back here. */
    get entityLombok() { return entityLombok; },
    setEntityLombok(v: boolean) { entityLombok = v; void persistConfigBacked(); },
    /** Generated accessors are fluent (`name()` / `name(v)` returning `this`). */
    get entityFluent() { return entityFluent; },
    setEntityFluent(v: boolean) { entityFluent = v; void persistConfigBacked(); },
    /** The constructors a generated entity declares — see `EntityConstructors`. */
    get entityConstructors() { return entityConstructors; },
    setEntityConstructors(v: EntityConstructors) { entityConstructors = v; void persistConfigBacked(); },
    /** A generated entity carries Lombok's `@Builder` (Lombok accessors only). */
    get entityBuilder() { return entityBuilder; },
    setEntityBuilder(v: boolean) { entityBuilder = v; void persistConfigBacked(); },
    /** What a generated entity's equals/hashCode compare — see `EntityEquals`. */
    get entityEquals() { return entityEquals; },
    setEntityEquals(v: EntityEquals) { entityEquals = v; void persistConfigBacked(); },
    /** What each MyBatis `${name}` of `root` stands for, as `[name, value]` pairs. */
    mybatisSplicesFor(root: string): [string, string][] {
      const key = normalizeRoot(root);
      const out: [string, string][] = [];
      for (const entry of mybatisSplices) {
        const [r, name, ...value] = entry.split('\t');
        if (name && normalizeRoot(r) === key) out.push([name, value.join('\t')]);
      }
      return out;
    },
    /** Give `${name}` a value in `root`; an empty value forgets it. */
    setMybatisSplice(root: string, name: string, value: string) {
      const key = normalizeRoot(root);
      const rest = mybatisSplices.filter((e) => {
        const [r, n] = e.split('\t');
        return !(normalizeRoot(r) === key && n === name);
      });
      mybatisSplices = value.trim() ? [...rest, `${root}\t${name}\t${value}`] : rest;
      void persistConfigBacked();
    },
    /** The Picus connection a project was bound to, or `''`. */
    picusConnectionFor(root: string): string {
      const key = normalizeRoot(root);
      for (const entry of picusBindings) {
        const at = entry.indexOf('=');
        if (at > 0 && normalizeRoot(entry.slice(at + 1)) === key) return entry.slice(0, at);
      }
      return '';
    },
    /** Remember which connection `root` is checked against; `null` forgets the pairing. */
    bindPicusConnection(root: string, connectionId: string | null) {
      const key = normalizeRoot(root);
      const rest = picusBindings.filter((e) => normalizeRoot(e.slice(e.indexOf('=') + 1)) !== key);
      const next = connectionId ? [...rest, `${connectionId}=${root}`] : rest;
      if (next.length === picusBindings.length && next.every((e, i) => e === picusBindings[i])) return;
      picusBindings = next;
      void persistConfigBacked();
    },
    get useLocalVar() { return useLocalVar; },
    setUseLocalVar(v: boolean) { useLocalVar = v; void persistConfigBacked(); },
    get switchWithReturn() { return switchWithReturn; },
    setSwitchWithReturn(v: boolean) { switchWithReturn = v; void persistConfigBacked(); },
    get spaceInBraces() { return spaceInBraces; },
    setSpaceInBraces(v: boolean) { spaceInBraces = v; void persistConfigBacked(); },
    get blankLineBetweenMembers() { return blankLineBetweenMembers; },
    setBlankLineBetweenMembers(v: boolean) { blankLineBetweenMembers = v; void persistConfigBacked(); },

    // ── Rust Style (what a generator writes) ──────────────────────────────
    get rustVisibility() { return rustVisibility; },
    setRustVisibility(v: RustVisibility) { rustVisibility = v; void persistConfigBacked(); },
    get rustDerives() { return rustDerives; },
    setRustDerives(v: string) { rustDerives = v; void persistConfigBacked(); },
    /** The derives as the list the backend stores — trimmed, empties dropped. */
    rustDerivesList(): string[] { return derivesList(); },
    get rustDocComments() { return rustDocComments; },
    setRustDocComments(v: boolean) { rustDocComments = v; void persistConfigBacked(); },
    get rustErrorStyle() { return rustErrorStyle; },
    setRustErrorStyle(v: RustErrorStyle) { rustErrorStyle = v; void persistConfigBacked(); },
    get rustSelfInImpl() { return rustSelfInImpl; },
    setRustSelfInImpl(v: boolean) { rustSelfInImpl = v; void persistConfigBacked(); },

    // ── Java ──────────────────────────────────────────────────────────────
    get defaultEncoding() { return defaultEncoding; },
    setDefaultEncoding(v: SourceEncoding) { defaultEncoding = v; void persistConfigBacked(); },
    get rebuildIndexOnOpen() { return rebuildIndexOnOpen; },
    setRebuildIndexOnOpen(v: boolean) { rebuildIndexOnOpen = v; persist(); },
    get excludedDirs() { return excludedDirs; },
    setExcludedDirs(v: string) { excludedDirs = v; void persistConfigBacked(); },
    /** Parsed excluded-directory names — what the indexer's walk is given. */
    get excludedDirList() { return excludedDirList(); },

    // ── Markdown / Local History ──────────────────────────────────────────
    // Neither is on a settings page: each one's control is the toggle in the surface it belongs
    // to. Kept here because that is where a config-backed preference lives, wherever it is set.
    /** Whether this file's scripts were allowed and remembered. */
    htmlScriptsRemembered(path: string): boolean {
      return htmlScriptsAllowed.includes(path);
    },
    /** Remember (or forget) this file's scripts. Forgetting is the half that has to exist:
     *  a permission you cannot take back is not a permission, it is a one-way door. */
    setHtmlScriptsRemembered(path: string, remember: boolean) {
      const has = htmlScriptsAllowed.includes(path);
      if (remember === has) return;
      htmlScriptsAllowed = remember
        ? [...htmlScriptsAllowed, path]
        : htmlScriptsAllowed.filter((p) => p !== path);
      void persistConfigBacked();
    },
    get mavenAutoDownload() { return mavenAutoDownload; },
    setMavenAutoDownload(v: boolean) { mavenAutoDownload = v; void persistConfigBacked(); },
    get markdownLivePreview() { return markdownLivePreview; },
    setMarkdownLivePreview(v: boolean) { markdownLivePreview = v; void persistConfigBacked(); },
    get historyDiffSplit() { return historyDiffSplit; },
    setHistoryDiffSplit(v: boolean) { historyDiffSplit = v; void persistConfigBacked(); },
    get blameShowMessage() { return blameShowMessage; },
    setBlameShowMessage(v: boolean) { blameShowMessage = v; void persistConfigBacked(); },
    get profilerHints() { return profilerHints; },
    setProfilerHints(v: boolean) { profilerHints = v; void persistConfigBacked(); },
    get askChip() { return askChip; },
    setAskChip(v: boolean) { askChip = v; void persistConfigBacked(); },
    get showChangeMarkers() { return showChangeMarkers; },
    setShowChangeMarkers(v: boolean) { showChangeMarkers = v; void persistConfigBacked(); },
    get dtoLabIdleMinutes() { return dtoLabIdleMinutes; },
    setDtoLabIdleMinutes(v: number) { dtoLabIdleMinutes = clampIdleMinutes(v); void persistConfigBacked(); },

    /** Full snapshot (future `set_bennu_config` payload). */
    snapshot,

    /** Hydrate the config-backed fields — the editor and completion preferences, autosave,
     *  auto-import, SQL dialect, local history, the Java sources block — from
     *  `…/bennu/config.toml`. Call once at window boot. The mock in-memory fields keep their
     *  defaults until the full store is wired to the config. */
    async loadConfig() {
      try {
        const cfg = await getBennuConfig();
        fontSize = clampFontSize(cfg.font_size ?? DEFAULTS.fontSize);
        wordWrap = cfg.word_wrap ?? DEFAULTS.wordWrap;
        showWhitespace = cfg.show_whitespace ?? DEFAULTS.showWhitespace;
        showLineNumbers = cfg.show_line_numbers ?? DEFAULTS.showLineNumbers;
        showProblemMarkers = cfg.show_problem_markers ?? DEFAULTS.showProblemMarkers;
        highlightCurrentLine = cfg.highlight_current_line ?? DEFAULTS.highlightCurrentLine;
        caretStyle = oneOf(CARET_STYLES, cfg.caret_style, DEFAULTS.caretStyle);
        caretWidth = oneOf(CARET_WIDTHS, cfg.caret_width, DEFAULTS.caretWidth);
        caretBlink = oneOf(CARET_BLINKS, cfg.caret_blink, DEFAULTS.caretBlink);
        caretColor = cfg.caret_color || DEFAULTS.caretColor;
        foldingEnabled = cfg.folding_enabled ?? DEFAULTS.foldingEnabled;
        foldBlockComments = cfg.fold_block_comments ?? DEFAULTS.foldBlockComments;
        foldImports = cfg.fold_imports ?? DEFAULTS.foldImports;
        foldSqlNestedQueries = cfg.fold_sql_nested_queries ?? DEFAULTS.foldSqlNestedQueries;
        autoPopup = cfg.completion_auto_popup ?? DEFAULTS.autoPopup;
        popupDelayMs = cfg.completion_delay_ms ?? DEFAULTS.popupDelayMs;
        caseSensitive = cfg.completion_case_sensitive ?? DEFAULTS.caseSensitive;
        importCensus = cfg.completion_import_census ?? DEFAULTS.importCensus;
        smart = smartFromConfig(cfg);
        flc = flcFromConfig(cfg);
        commands = commandsFromConfig(cfg);
        http = httpFromConfig(cfg);
        // An unknown label from a hand-edited config would reach the BE as an encoding nothing
        // can decode with; the Select offers exactly these three.
        defaultEncoding = (SOURCE_ENCODINGS as readonly string[]).includes(cfg.default_encoding)
          ? (cfg.default_encoding as SourceEncoding)
          : DEFAULTS.defaultEncoding;
        // The box holds the list as the user typed it; the config holds it parsed.
        excludedDirs = (cfg.excluded_dirs ?? []).join(', ');
        htmlScriptsAllowed = cfg.html_scripts_allowed ?? [];
        mavenAutoDownload = cfg.maven_auto_download ?? DEFAULTS.mavenAutoDownload;
        markdownLivePreview = cfg.markdown_live_preview ?? DEFAULTS.markdownLivePreview;
        historyDiffSplit = cfg.history_diff_split ?? DEFAULTS.historyDiffSplit;
        blameShowMessage = cfg.blame_show_message ?? DEFAULTS.blameShowMessage;
        profilerHints = cfg.profiler_hints ?? DEFAULTS.profilerHints;
        askChip = cfg.ask_chip ?? DEFAULTS.askChip;
        showChangeMarkers = cfg.show_change_markers ?? DEFAULTS.showChangeMarkers;
        dtoLabIdleMinutes = clampIdleMinutes(cfg.dtolab_idle_minutes ?? DEFAULTS.dtoLabIdleMinutes);
        autosave = cfg.autosave;
        localHistory = cfg.local_history ?? DEFAULTS.localHistory;
        localHistoryDays = cfg.local_history_days ?? DEFAULTS.localHistoryDays;
        localHistoryMaxMb = cfg.local_history_max_mb ?? DEFAULTS.localHistoryMaxMb;
        localHistoryMaxFileMb = cfg.local_history_max_file_mb ?? DEFAULTS.localHistoryMaxFileMb;
        collapseLibraryFrames = cfg.collapse_library_frames ?? DEFAULTS.collapseLibraryFrames;
        searchDependencies = cfg.search_dependencies ?? DEFAULTS.searchDependencies;
        autoImport = cfg.auto_import;
        tabSize = cfg.indent_width || DEFAULTS.tabSize;
        indentStyle = (cfg.indent_with_tabs ?? false) ? 'tabs' : 'spaces';
        javaBlankLines = cfg.java_max_blank_lines ?? DEFAULTS.javaBlankLines;
        javaIndentCaseBody = cfg.java_indent_case_body ?? DEFAULTS.javaIndentCaseBody;
        finalParams = cfg.java_final_params ?? DEFAULTS.finalParams;
        useLombokVal = cfg.java_lombok_val ?? DEFAULTS.useLombokVal;
        entityLombok = cfg.java_entity_lombok ?? DEFAULTS.entityLombok;
        entityFluent = cfg.java_entity_fluent ?? DEFAULTS.entityFluent;
        entityConstructors = cfg.java_entity_constructors === 'all-args' ? 'all-args' : 'default';
        entityBuilder = cfg.java_entity_builder ?? DEFAULTS.entityBuilder;
        entityEquals = cfg.java_entity_equals === 'id' ? 'id' : 'none';
        picusBindings = cfg.picus_bindings ?? [];
        mybatisSplices = cfg.mybatis_splices ?? [];
        useLocalVar = cfg.java_local_var ?? DEFAULTS.useLocalVar;
        switchWithReturn = cfg.java_switch_with_return ?? DEFAULTS.switchWithReturn;
        spaceInBraces = cfg.java_space_in_braces ?? DEFAULTS.spaceInBraces;
        blankLineBetweenMembers = cfg.java_blank_line_between_members ?? DEFAULTS.blankLineBetweenMembers;
        // Narrowed rather than trusted: a hand-edited config naming a visibility that does not
        // exist would otherwise reach a template and be written into someone's source.
        rustVisibility = (['pub', 'pub(crate)', 'private'] as const).includes(
          cfg.rust_visibility as RustVisibility,
        )
          ? (cfg.rust_visibility as RustVisibility)
          : DEFAULTS.rustVisibility;
        rustDerives = (cfg.rust_derives ?? []).join(', ') || '';
        rustDocComments = cfg.rust_doc_comments ?? DEFAULTS.rustDocComments;
        rustErrorStyle = (['anyhow', 'thiserror', 'std'] as const).includes(
          cfg.rust_error_style as RustErrorStyle,
        )
          ? (cfg.rust_error_style as RustErrorStyle)
          : DEFAULTS.rustErrorStyle;
        rustSelfInImpl = cfg.rust_self_in_impl ?? DEFAULTS.rustSelfInImpl;
        // An unknown / empty label from a hand-edited config falls back to the default rather
        // than reaching the editor as an undefined dialect.
        sqlDialect = (SQL_DIALECTS as readonly string[]).includes(cfg.sql_dialect)
          ? (cfg.sql_dialect as SqlDialectSetting)
          : DEFAULTS.sqlDialect;
      } catch {
        /* keep defaults — BE absent / not ready */
      }
    },

    /** Restore every setting to its default. The two config-backed toggles are also persisted. */
    resetToDefaults() {
      fontSize = DEFAULTS.fontSize;
      tabSize = DEFAULTS.tabSize;
      indentStyle = DEFAULTS.indentStyle;
      wordWrap = DEFAULTS.wordWrap;
      showWhitespace = DEFAULTS.showWhitespace;
      highlightCurrentLine = DEFAULTS.highlightCurrentLine;
      caretStyle = DEFAULTS.caretStyle;
      caretWidth = DEFAULTS.caretWidth;
      caretBlink = DEFAULTS.caretBlink;
      caretColor = DEFAULTS.caretColor;
      showLineNumbers = DEFAULTS.showLineNumbers;
      showProblemMarkers = DEFAULTS.showProblemMarkers;
      minimap = DEFAULTS.minimap;
      indentGuides = DEFAULTS.indentGuides;
      stickyScroll = DEFAULTS.stickyScroll;
      inlayHints = DEFAULTS.inlayHints;
      usageCounts = DEFAULTS.usageCounts;
      rightMargin = DEFAULTS.rightMargin;
      sqlDialect = DEFAULTS.sqlDialect;
      htmlScriptsAllowed = [];
      markdownLivePreview = DEFAULTS.markdownLivePreview;
      historyDiffSplit = DEFAULTS.historyDiffSplit;
      blameShowMessage = DEFAULTS.blameShowMessage;
      profilerHints = DEFAULTS.profilerHints;
      askChip = DEFAULTS.askChip;
      showChangeMarkers = DEFAULTS.showChangeMarkers;
      dtoLabIdleMinutes = DEFAULTS.dtoLabIdleMinutes;
      autosave = DEFAULTS.autosave;
      localHistory = DEFAULTS.localHistory;
      localHistoryDays = DEFAULTS.localHistoryDays;
      localHistoryMaxMb = DEFAULTS.localHistoryMaxMb;
      localHistoryMaxFileMb = DEFAULTS.localHistoryMaxFileMb;
      autoPopup = DEFAULTS.autoPopup;
      popupDelayMs = DEFAULTS.popupDelayMs;
      caseSensitive = DEFAULTS.caseSensitive;
      importCensus = DEFAULTS.importCensus;
      smart = { ...SMART_DEFAULTS };
      flc = { ...FLC_DEFAULTS };
      commands = { ...COMMANDS_DEFAULTS };
      http = { ...HTTP_DEFAULTS };
      autoImport = DEFAULTS.autoImport;
      foldingEnabled = DEFAULTS.foldingEnabled;
      foldBlockComments = DEFAULTS.foldBlockComments;
      foldImports = DEFAULTS.foldImports;
      foldSqlNestedQueries = DEFAULTS.foldSqlNestedQueries;
      javaBlankLines = DEFAULTS.javaBlankLines;
      javaIndentCaseBody = DEFAULTS.javaIndentCaseBody;
      finalParams = DEFAULTS.finalParams;
      useLombokVal = DEFAULTS.useLombokVal;
      entityLombok = DEFAULTS.entityLombok;
      entityFluent = DEFAULTS.entityFluent;
      entityConstructors = DEFAULTS.entityConstructors;
      entityBuilder = DEFAULTS.entityBuilder;
      entityEquals = DEFAULTS.entityEquals;
      useLocalVar = DEFAULTS.useLocalVar;
      switchWithReturn = DEFAULTS.switchWithReturn;
      spaceInBraces = DEFAULTS.spaceInBraces;
      blankLineBetweenMembers = DEFAULTS.blankLineBetweenMembers;
      rustVisibility = DEFAULTS.rustVisibility;
      rustDerives = DEFAULTS.rustDerives;
      rustDocComments = DEFAULTS.rustDocComments;
      rustErrorStyle = DEFAULTS.rustErrorStyle;
      rustSelfInImpl = DEFAULTS.rustSelfInImpl;
      defaultEncoding = DEFAULTS.defaultEncoding;
      rebuildIndexOnOpen = DEFAULTS.rebuildIndexOnOpen;
      excludedDirs = DEFAULTS.excludedDirs;
      collapseLibraryFrames = DEFAULTS.collapseLibraryFrames;
      searchDependencies = DEFAULTS.searchDependencies;
      persist();
      void persistConfigBacked(); // the config-backed half also has to be written
    },
  };
}

export const bennuSettingsStore = createSettingsStore();
