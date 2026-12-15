<script lang="ts">
  /**
   * BennuEditor — the tabbed editor area.
   *
   * A JetBrains-style tab strip (shared `Tabs`) over the open files, a goto-line
   * overlay (Ctrl+G), a footer Ln/Col, and the shared `CodeEditor` with the Java
   * `LanguageDescriptor`. Files are read through the project store (which respects the
   * `bennu_read_file` encoding); diagnostics come from `bennu_diagnostics` (Phase 0
   * stub returns []).
   *
   * Imports only shared/ui + the shared code-editor core + bennu-local store/lang.
   */
  import {
    Hash, FileCode2, MapPin, Scissors, Copy, ClipboardPaste, Target, SearchCode,
    PenLine, Wand2, Save, Eye, Table2, X, XCircle, XSquare, ArrowRightToLine, LocateFixed, ShieldCheck, Plus, BookOpen,
    History, UserSearch, GitBranch, GitCommitHorizontal, TextSelect,
    Braces, ArrowLeftRight, Package, FolderInput, CircleAlert, TriangleAlert, Check,
    DownloadCloud, FileDown, Variable, Database, ListPlus,
    Languages, CaseSensitive, FileCog, Hammer, PackagePlus, SquarePlus, FilePlus2, Wrench, Puzzle,
    Layers, Zap, Bookmark, Archive, Pencil, Search,
    // The gutter's ▶ and the two other things pressing it might have meant.
    Play, Bug, SlidersHorizontal, Beaker,
    // The ✦ on a doc comment.
    Sparkles,
  } from 'lucide-svelte';
  import { bennuDtoLabStore } from '$lib/stores/bennu/dtolab.svelte';
  import { tick, untrack } from 'svelte';
  import { fly } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import { animStore } from '$lib/stores/animations.svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import Tabs from '$lib/components/shared/ui/Tabs.svelte';
  import type { TabItem } from '$lib/components/shared/ui/Tabs.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import BennuImageView from './BennuImageView.svelte';
  import BennuDocxView from './BennuDocxView.svelte';
  import BennuFontView from './BennuFontView.svelte';
  import BennuSheetView from './BennuSheetView.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import { tooltip } from '$lib/actions/tooltip';
  import EncodingPill from '$lib/components/shared/internal/EncodingPill.svelte';
  import { fileEncodingOverride, reinterpretFile } from './encoding/reinterpret';
  import { stopwatch, timed } from './perf';
  import { contributionStore } from '$lib/stores/corvus/contribution.svelte';
  import { editorToolbarButtons, EDITOR_TOOLBAR_POINT } from '$lib/contributions/editor-toolbar';
  import { firePluginAction } from '$lib/ipc/plugin';
  import PluginIcon from '$lib/components/plugins/PluginIcon.svelte';
  import { languageForPath } from './languages';
  import {
    isImageFile, isJavaFile as isJavaFileOf, isJspFile as isJspFileOf, isTestSource,
    isLspFile as isLspFileOf, isRustFile as isRustFileOf, isMarkdownFile,
    isRunnableScript, isHtmlFile, isPatinaFile as isPatinaFileOf, hasPushedDiagnostics, supportsCodeNav, supportsDiagnostics,
    isSpringConfigFile,
  } from './file-kind';
  import BennuHtmlPreview from './BennuHtmlPreview.svelte';
  import BennuDelimitedPreview from './BennuDelimitedPreview.svelte';
  import BennuDictionaryPreview from './BennuDictionaryPreview.svelte';
  import { isDelimitedFile } from '$lib/utils/delimited';
  import { isDictionaryFile } from '$lib/utils/dictionary';
  import { fileViewModeStore } from '$lib/stores/bennu/file-view-mode.svelte';
  import BennuTemplatePreview from './templates/BennuTemplatePreview.svelte';
  import { TEMPLATE_LINK_CLASS } from './templates/template-link.svelte';
  import BennuBuiltinTemplateBanner from './templates/BennuBuiltinTemplateBanner.svelte';
  import { isBuiltinTemplatePath } from './templates/template-paths';
  import { isJinjaFile } from '$lib/utils/jinja-words';
  import BennuHtmlScriptsModal from './BennuHtmlScriptsModal.svelte';
  import ResizablePanel from '$lib/components/shared/ui/ResizablePanel.svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import MarkdownEditor from '$lib/components/shared/ui/MarkdownEditor.svelte';
  import MarkdownToolbar from '$lib/components/shared/ui/MarkdownToolbar.svelte';
  import { markdownFormatKeymap, NO_FORMAT, type EditorCommand, type FormatState } from '$lib/utils/markdown-format';
  import { bennuLspStore } from '$lib/stores/bennu/lsp.svelte';
  import {
    lspSemanticTokens, lspCodeActions, lspCodeLenses, lspExecuteCommand, lspExpandMacro,
    lspFolding, lspHighlights, lspLensLocations, lspSelectionRanges,
    lspSignatureHelp,
    type LspAction, type LspLens, type LspMacroExpansion, type LspSignature,
  } from '$lib/ipc/bennu/lsp';
  import { formatBuffer, optimizeImports } from '$lib/ipc/bennu/format';
  import {
    signatureHelp as ipcSignatureHelp, inlayHints as ipcInlayHints, type SignatureHelp,
    usageCounts as ipcUsageCounts, type UsageCount,
  } from '$lib/ipc/bennu/hints';
  import type { DiagnosticSeverity, SourceEdit, TreeNode } from '$lib/types/bennu';
  import Dropdown from '$lib/components/shared/ui/Dropdown.svelte';
  import JspSessionTypes from './JspSessionTypes.svelte';
  import JspVarDecls from './JspVarDecls.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import type { DropdownItem } from '$lib/components/shared/ui/Dropdown.svelte';
  import { ChevronDown, FileWarning, Regex as RegexIcon } from 'lucide-svelte';
  import { externalChangeStore } from '$lib/stores/bennu/external-change.svelte';
  import { CASE_LABELS, CASE_STYLES as CASE_MENU_STYLES, type CaseStyle } from '$lib/utils/case-convert';
  import { bennuRegexStore } from '$lib/stores/bennu/regex.svelte';
  import { shouldRememberCaret } from '$lib/stores/bennu/session-snapshot';
  import { literalUnderCaret, regexRequestFor, type EditorAccess } from './regex/open-in-tester';
  // The tab strip draws the same icons the project tree does — the shared file-type set, and
  // the lettered ring for a Java type's kind.
  import IconifyIconView from '@iconify/svelte';
  import { getFileIcon } from '$lib/utils/file-icons';
  import SymbolKindIcon from './SymbolKindIcon.svelte';
  import { javaKindStore } from '$lib/stores/bennu/java-kinds.svelte';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { forgetEditorHistory, loadEditorHistory, saveEditorHistory, type StoredHistory } from '$lib/ipc/bennu/editor-history';
  import { bennuGitStatusStore } from '$lib/stores/bennu/git-status.svelte';
  import { GIT_BADGE_COLOR, GIT_BADGE_LABEL } from '$lib/utils/git-badge';
  import { setFocusedTimeout, clearFocusedTimeout } from '$lib/utils/focused-timeout';
  import { bennuTestStore } from '$lib/stores/bennu/tests.svelte';
  import { discoverTests as ipcDiscoverTests } from '$lib/ipc/bennu/tests';
  import type { DiscoveredTest } from '$lib/types/bennu';
  import { completionNoteStore } from '$lib/stores/bennu/completion-note.svelte';
  import { bennuRunStore } from '$lib/stores/bennu/run.svelte';
  import { merulaPlayStore, isMerulaPath } from '$lib/stores/bennu/merula-play.svelte';
  import { bennuMainClassStore } from '$lib/stores/bennu/main-classes.svelte';
  import { emptyInvocation as emptyCargoInvocation } from '$lib/ipc/bennu/cargo';
  import { bennuHistoryStore } from '$lib/stores/bennu/history.svelte';
  import { bennuBlameStore } from '$lib/stores/bennu/blame.svelte';
  import { bennuChangeMarkersStore } from '$lib/stores/bennu/change-markers.svelte';
  import type { ChangeBlock } from '$lib/components/shared/ui/code-editor/change-gutter';
  import BennuChangePopup from './BennuChangePopup.svelte';
  import { copyToClipboard } from '$lib/utils/clipboard';
  import { bennuGitHistoryStore } from '$lib/stores/bennu/git-history.svelte';
  import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
  import { bennuHttp, isHttpFile } from '$lib/stores/bennu/http.svelte';
  import { endpointsInFile, endpointToHttpText, requestLineOf } from './http/controller-calls';
  import { NEW_HTTP_FILE } from './http/http-lang';
  import BennuEndpointPickerModal from './http/BennuEndpointPickerModal.svelte';
  import { httpLenses, type HttpLens } from './http/http-lenses';
  import { toCurl } from './http/http-curl';
  import { setHttpViewOptions } from './http/http-decorations';
  import { parseHttpBlocks } from './http/http-structure';
  import { endpointsDetected } from '$lib/ipc/hirundo';
  import { createFileFromTemplate } from '$lib/ipc/bennu/templates';
  import type { DetectedEndpoint } from '$lib/types/hirundo';
  import { generatorsStore } from '$lib/stores/bennu/generators.svelte';
  import { paletteIcon } from '$lib/utils/plugin-icons';
  import { bennuI18nStore } from '$lib/stores/bennu/i18n.svelte';
  import { isI18nBundle } from './i18n/bundle-path';
  import { markupEdit } from './i18n/markup-edit';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
  import { bennuProfilerStore } from '$lib/stores/bennu/profiler.svelte';
  import { heatMarks, type HeatMark } from './profiler/profiler-format';
  import { bennuDiagnosticsStore } from '$lib/stores/bennu/diagnostics.svelte';
  import { bennuPicusStore } from '$lib/stores/bennu/picus.svelte';
  import { entityLint } from './picus/entity-check';
  import { diagnostics as ipcDiagnostics, projectTree as ipcProjectTree } from '$lib/ipc/bennu';
  import {
    definition as ipcDefinition, references as ipcReferences,
    actionUsages as ipcActionUsages,
    declaration as ipcDeclaration,
    jspNav as ipcJspNav,
    jspIncludeTarget as ipcJspIncludeTarget,
    beanClass as ipcBeanClass,
    mybatisNav as ipcMybatisNav,
    mybatisUsages as ipcMybatisUsages,
    mapperStatement as ipcMapperStatement,
    implementations as ipcImplementations,
    actionPropertyTarget as ipcActionPropertyTarget,
    actionPropertyLint as ipcActionPropertyLint,
    strutsResultTarget as ipcStrutsResultTarget,
    strutsActionTarget as ipcStrutsActionTarget,
    strutsResultLint as ipcStrutsResultLint,
    decompiledSource as ipcDecompiledSource,
    downloadSources as ipcDownloadSources,
    libraryDeclaration as ipcLibraryDeclaration,
    jspActions as ipcJspActions, setJspAction as ipcSetJspAction, type JspActionBinding,
    renameApply as ipcRenameApply,
  } from '$lib/ipc/bennu/nav';
  import {
    extNavigate, extHighlights, extGutter, extActions, extRefresh, springEnvVar, xmlFetchSchema,
    type ExtHighlight, type ExtGutterMark, type ExtTarget, type ExtAction, type EnvVarView,
  } from '$lib/ipc/bennu/ext';
  import { queryMarks } from './jpa-query-marks';
  import { isSpringPropertyFile } from './config-props-lang';
  import { propertiesPath, yamlPath } from './config-path';
  import Breadcrumb from '$lib/components/shared/ui/Breadcrumb.svelte';
  import { isCargoManifest } from './cargo-toml-lang';
  import { cargoVersionHints, type CargoVersionHint } from '$lib/ipc/bennu/cargo';
  import {
    npmManifest, npmRunScript, npmVersionHints,
    type NpmScript, type NpmVersionHint,
  } from '$lib/ipc/bennu/npm';
  import { isPackageManifest } from './package-json-lang';
  import {
    isPomFile, pomVersionHints, pomAdvisories, type PomVersionHint, type PomAdvisory,
  } from '$lib/ipc/bennu/maven';
  import BennuEnvVarModal from './BennuEnvVarModal.svelte';
  import BennuMacroExpandModal from './BennuMacroExpandModal.svelte';
  import { makeByteToU16, makeU16ToByte } from '$lib/components/shared/ui/code-editor';
  import { offerEdits, selectionAfterEdits } from './offer-selection';
  import { bennuIndexStore } from '$lib/stores/bennu/index.svelte';
  import { decompiledStore } from '$lib/stores/bennu/decompiled.svelte';
  import { hasDeclarationEngine, opensReadOnly } from './patina-nav';
  import { patinaTestMarks, patinaModDirOf, type PatinaTestMark } from './patina-tests';
  import { bennuCargoTestStore } from '$lib/stores/bennu/cargo-tests.svelte';
  // The gutter's breakpoints and the paused line — both are the debugger's state seen from
  // the editor, and both are read-only here: the store owns them and persists them.
  import { bennuDebugStore, canonFile } from '$lib/stores/bennu/debug.svelte';
  // Which lines compile to bytecode — the gutter offers a breakpoint only on those.
  import { isFontFile, isSpreadsheetFile, isWordFile, opensAsPreview } from '$lib/utils/preview-files';
  import { breakpointableLines } from './breakpoint-lines';
  import { breakpointLanguageOf, libraryClassOfSource, outerClass } from './library-breakpoints';
  import { buildDiagnosticsFor } from './build-diags';
  import { spellcheck as ipcSpellcheck, type SpellHit } from '$lib/ipc/bennu/spell';
  import { mojibakeCheck as ipcMojibakeCheck } from '$lib/ipc/bennu/mojibake';
  import {
    intentionsAt as ipcIntentionsAt, type IntentionOffer, type DiagRef,
  } from '$lib/ipc/bennu/intentions';
  import {
    addParameterForCall, createClass, createMethodIn, moveTargets, refactorings, refactorPlan,
    type MoveTarget, type RefactorPlan,
  } from '$lib/ipc/bennu/refactor';
  import BennuMoveTargetPicker from './BennuMoveTargetPicker.svelte';
  import { chooseOffer, lineSpan, noOfferReason, type RefactorWords } from './refactor-words';
  import { validationTarget as ipcValidationTarget } from '$lib/ipc/bennu/validation';
  import { bennuSpellStore } from '$lib/stores/bennu/spell.svelte';
  import type {
    EditorDiagnostic, EditorViewSnapshot, SemanticToken,
  } from '$lib/components/shared/ui/code-editor';
  import type { EditorView, KeyBinding } from '@codemirror/view';
  import { sqlCommentEdits } from './inner-lang/comment';
  import { createSqlFoldFeed } from '$lib/components/picus/sql-folds';
  import { bennuIntentionsStore } from '$lib/stores/bennu/intentions.svelte';
  import { bennuRefactorStore } from '$lib/stores/bennu/refactor.svelte';
  import { bennuNamingStore } from '$lib/stores/bennu/naming.svelte';
  import { bennuHierarchyStore } from '$lib/stores/bennu/hierarchy.svelte';
  import { bennuContextMenuStore } from '$lib/stores/bennu/contextmenu.svelte';
  import { bennuAssistantStore } from '$lib/stores/bennu/assistant.svelte';
  import { declarationOnLine, docLanguageOf, docTargets, type DocTarget } from './assistant/doc-comments';
  import {
    actionPrompt, actionsFor as assistantActionsFor, askDraft, lineOfByte, lineOfOffset,
    type ActionContext, type ActionId as AssistantActionId,
  } from './assistant/assistant-actions';
  import { actionsFor, docPrompt, type DocActionId } from './assistant/doc-actions';
  import { groupedMenuItems } from './assistant/menu-groups';
  import { askAssistant, draftInAssistant } from './assistant/assistant-launch';
  import { WRITING_ACTIONS, writingDraft, writingPrompt, type WritingActionId } from './assistant/assistant-writing';
  import { bennuNavStore, type NavPlace } from '$lib/stores/bennu/nav-history.svelte';
  import { NavFlow } from './nav-flow';
  import { lineEditsOf } from './nav-ring';
  import type { ChangeSet, Text as CmText } from '@codemirror/state';
  import { bennuAstStore } from '$lib/stores/bennu/ast.svelte';
  import type { MenuAction, MenuItem } from '$lib/components/shared/ContextMenu.svelte';
  import { orderIntentions, type GenerateMode, type IntentionItem } from './bennu-intentions';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  // Path identity is one function, not one per component: the BE speaks forward slashes and the
  // FE carries native separators, so a `===` between them is quietly false on Windows — and the
  // bug it causes is always a silent fallback rather than a visible error.
  import { baseName, isSamePath, rootOwning } from '$lib/utils/paths';
  import type { PaneIndex } from '$lib/stores/bennu/editor-panes';
  import { tabDragStore } from '$lib/stores/tab-drag.svelte';

  let {
    /** Open the Generate modal in `mode` (routed to the window's BennuGenerateModal).
     *  Passed down so the Alt+Enter "Generate…" intentions can trigger it. */
    onGenerate,
    onOverride,
    pane = 0,
  }: {
    /** Which of the editor's two panes this instance is. It shows that pane's tabs and that pane's
     *  active file; only the focused pane drives the status bar and the syntax-tree panel. */
    pane?: PaneIndex;
    onGenerate?: (mode: GenerateMode) => void;
    /** Alt+Enter → "Implement / override methods": the window hosts the picker, so the offer is
     *  relayed rather than handled here. */
    onOverride?: () => void;
  } = $props();

  type EditorController = {
    focus: () => void;
    /** Ask for completions at the caret — the explicit request. */
    requestCompletion: () => boolean;
    getValue: () => string;
    getSelectionText: () => string;
    selectionLines: () => { start: number; end: number; empty: boolean };
    insertSnippetAtByte: (
      startByte: number,
      endByte: number,
      text: string,
      stops: readonly { start: number; end: number; group?: number }[],
    ) => void;
    replaceLines: (fromLine: number, toLine: number, text: string) => void;
    changeBlocks: () => ChangeBlock[];
    openSearch: (query?: string) => void;
    scrollToLineCol: (line: number, col?: number) => void;
    /** Scroll to a remembered pixel offset, retried until the layout exists. */
    restoreScrollTop: (top: number) => void;
    /** The undo history of the live document and the hash of the text it applies to. */
    historySnapshot: () => { history: unknown; hash: number } | null;
    /** Which document the mounted view actually holds — see `nav-flow`'s `ready`. */
    documentKey: () => string | undefined;
    /** Whether a line is visible right now, as opposed to having been asked for. */
    isLineVisible: (line: number) => boolean;
    /** Where a line sits in the viewport, in pixels — what tells a landing that drifted from one
     *  that held. See `nav-flow`'s `lineOffset`. */
    lineOffset: (line: number) => number | null;
    /** Bring a line back into view without moving the caret or taking the focus. */
    revealLine: (line: number) => void;
    /** Where a byte offset lands, without moving anything. See `nav-flow`'s `lineOfByteOffset`. */
    lineColOfByteOffset: (byteOffset: number) => { line: number; col: number } | null;
    scrollToByteOffset: (byteOffset: number) => void;
    replaceByteRange: (startByte: number, endByte: number, text: string) => void;
    coordsAtCaret: () => { x: number; y: number; top: number } | null;
    coordsAtLine: (line: number) => { x: number; top: number; bottom: number } | null;
    coordsAtByteOffset: (byteOffset: number) => { x: number; y: number } | null;
    setCaretAtCoords: (x: number, y: number) => boolean;
    wordAtCaret: () => string | null;
    convertCase: (style: CaseStyle | 'cycle') => boolean;
    refAtCaret: () => string | null;
    caretByteOffset: () => number;
    /** Select a byte range — what a click in the syntax-tree panel does over here. */
    selectByteRange: (startByte: number, endByte: number) => void;
    /** The primary selection, in UTF-16 document offsets. */
    selectionRange: () => { from: number; to: number; head: number; empty: boolean };
    /** The primary selection in UTF-8 bytes — the frame every backend span is in. */
    selectionByteRange: () => { start: number; end: number; empty: boolean };
    /** Several byte-range replacements as ONE undo step — a formatter's edit list. */
    replaceByteRanges: (
      edits: readonly { startByte: number; endByte: number; text: string }[],
    ) => number;
    /** Replace the semantic-highlight layer (byte spans → token marks). */
    setSemanticTokens: (tokens: SemanticToken[]) => void;
    /** Replace the occurrence-highlight layer — where else the symbol under the caret appears. */
    setDocumentHighlights: (
      spans: readonly { start: number; end: number; kind: string }[],
    ) => void;
    /** Fold or unfold: the block at the caret, or every block. */
    runFold: (action: 'fold' | 'unfold' | 'foldAll' | 'unfoldAll') => void;
    /** Replace the fold ranges a provider supplied. */
    setFoldRanges: (
      ranges: readonly { start: number; end: number; placeholder?: string }[],
    ) => void;
    /** Replace the unused-declaration layer — the names of members nothing in the project reaches. */
    setUnusedRanges: (spans: readonly { start: number; end: number }[]) => void;
    /** Replace the inlay hints — the text drawn between the code, never in it. */
    setInlayHints: (
      hints: readonly { offset: number; label: string; before?: boolean; tooltip?: string }[],
    ) => void;
    /** Show the parameter-hint strip for the call the caret is inside, or clear it with `null`. */
    setSignatureHint: (
      info: {
        label: string;
        params: readonly { start: number; end: number }[];
        active: number;
        anchor: number;
        doc?: string | null;
        overload?: { index: number; count: number } | null;
      } | null,
    ) => void;
    /** Replace the code lenses drawn above the items of the buffer. */
    setCodeLenses: (
      lenses: readonly {
        start: number;
        title: string;
        actionable: boolean;
        key: number;
        tone?: 'muted' | 'accent';
      }[],
    ) => void;
    /** Select a byte range WITHOUT scrolling — what expand-selection needs, since it grows a range
     *  the caret is already inside. */
    setSelectionBytes: (startByte: number, endByte: number) => void;
    insertAtCursor: (text: string) => void;
    copySelection: () => void;
    cutSelection: () => void;
    pasteClipboard: () => void;
  };
  let editorComp = $state<EditorController | null>(null);

  // This pane's file and tabs. With one pane that is "the active file" and "the open files"; with two,
  // each instance reads its own, so everything below that says `activePath` means THIS editor's file.
  const activePath = $derived(projectStore.paneActive(pane));
  const openPaths = $derived(projectStore.paneTabs(pane));
  /** Whether this pane has the focus — the only one whose caret the status bar shows and whose file the
   *  syntax-tree panel follows. */
  const paneFocused = $derived(projectStore.focusedPane === pane);
  /**
   * The open tab is an image, so this area shows a preview instead of an editor.
   *
   * Checked here rather than deeper down because it changes what the whole area *is*: there is no
   * document, so the toolbar's actions, the breadcrumb, the diagnostics badge and the Ln/Col footer
   * all have nothing to say. A `CodeEditor` mounted on an image would be an empty buffer whose
   * every keystroke is an edit to a file that has no text.
   */
  const isImageTab = $derived(isImageFile(activePath));
  const isDocxTab = $derived(isWordFile(activePath));
  const isSheetTab = $derived(isSpreadsheetFile(activePath));
  const isFontTab = $derived(isFontFile(activePath));
  /**
   * A markdown document, which opens **rendered**.
   *
   * Unlike the three above it still has a buffer — it is edited, saved and made dirty like any
   * other file, and the live preview edits it in place (the markup is revealed on the line the
   * caret is on). What changes is only which editor is mounted, so the toolbar, the tab strip
   * and Ctrl+S all keep working. The toggle beside them mounts the code editor instead, for
   * when the markup itself is the thing being worked on.
   */
  const isMarkdownTab = $derived(isMarkdownFile(activePath));
  const markdownLive = $derived(isMarkdownTab && bennuSettingsStore.markdownLivePreview);
  /** A tab with no buffer behind it — a viewer, not an editor. The toolbar and the caret
   *  footer are both about a document, so neither belongs above or below one. Keyed on the
   *  shared predicate rather than on the kinds listed above, because the last kind added
   *  (`.docx`) got its viewer and kept the toolbar — two rows naming the same file. */
  const isPreviewTab = $derived(opensAsPreview(activePath) || projectStore.isViewerOnly(activePath));

  // Per-tab cursor + scroll, so switching away and back restores where you left off.
  // The editor remounts on tab switch ({#key activePath}); it emits `onViewState` while
  // a tab is active and reads `initialState` for the returning tab from this map. The snapshot
  // carries the tab's undo/redo HISTORY as well as its cursor and scroll — a remount builds a
  // fresh CodeMirror state, so without it everything you had typed in a file you came back to
  // was still there and none of it was undoable.
  //
  // ⚠️ Filed under the key the EDITOR reports, never under `activePath`. The last snapshot a tab
  // produces is the one emitted as it is torn down, and it is torn down *because* `activePath`
  // has already become the next file — so reading it in the callback wrote the outgoing tab's
  // cursor, scroll and undo history under the incoming tab's name. What that looked like:
  // Back into a file restored a snapshot from whenever it was first opened (the top of it), and
  // the file you had just jumped INTO got a foreign scroll offset applied a frame after it
  // landed. Both read as "navigation puts me at line 1 of the class".
  const viewStates = new Map<string, EditorViewSnapshot>();
  // A closed tab's snapshot goes with it. The history is the largest thing in there, and it is
  // bounded by the tabs you have open rather than by everything you have opened this session.
  //
  // "Closed" means closed in the project that is showing. `openFilePaths` is that project's tabs, so a tab of
  // ANOTHER workspace project is not in it — and it is not closed, only out of sight. Pruning it too is what
  // made switching projects cost you every file's undo history and scroll in the one you left.
  // A renamed or moved file keeps its cursor, scroll and undo history: re-filed under the new path
  // before the tab is re-pointed — after it, the prune below sees the old path closed and drops them,
  // which is how a rename-class refactor used to put you at line 1 with nothing to undo.
  $effect(() => projectStore.onRelocated((from, to) => {
    for (const map of [viewStates, diskHistories] as Map<string, unknown>[]) {
      const held = map.get(from);
      if (held === undefined) continue;
      map.delete(from);
      map.set(to, held);
    }
  }));

  $effect(() => {
    const open = new Set(projectStore.openFilePaths);
    const activeRoot = projectStore.project?.root ?? null;
    for (const path of [...viewStates.keys()]) {
      if (open.has(path)) continue;
      const owner = historyRoot(path);
      if (owner && owner !== activeRoot) continue;
      viewStates.delete(path);
      diskHistories.delete(path);
      if (owner) void forgetEditorHistory(owner, path).catch(() => {});
    }
  });

  // ── The undo history, kept on disk ───────────────────────────────────────────
  //
  // `viewStates` keeps a tab's history while Arbor runs; this keeps it when it does not. It is written when
  // a tab is left and a moment after typing in it, and read back the first time a tab is shown without a live
  // snapshot — a restart. The editor refuses a history recorded against other text (the file changed while
  // Arbor was closed), so a stale one costs nothing but the undo it would have given.
  const diskHistories = new Map<string, StoredHistory>();
  /** Tabs whose history has been asked for, answered or not — the editor must not mount before the answer,
   *  because the history can only be given to it as it is created. */
  let historyKnown = $state<Record<string, true>>({});
  /** True while the shown tab may have a history on disk that has not been read yet. Only a tab the project
   *  remembers a caret for can have one: nobody undoes in a file they never touched. */
  const historyPending = $derived(
    !!activePath && !viewStates.has(activePath) && !historyKnown[activePath]
      && projectStore.caretOf(activePath) !== null && historyRoot(activePath) !== null,
  );
  $effect(() => {
    const path = activePath;
    const root = path ? historyRoot(path) : null;
    if (!path || !root || !historyPending) return;
    const settle = () => { historyKnown = { ...historyKnown, [path]: true }; };
    // A backend that does not answer must not keep the file from opening: the history is a convenience.
    const giveUp = setTimeout(settle, 1500);
    void loadEditorHistory(root, path)
      .then((stored) => { if (stored) diskHistories.set(path, stored); })
      .catch(() => {})
      .finally(() => { clearTimeout(giveUp); settle(); });
  });

  /** The workspace project a file belongs to — the key its history is kept under. */
  function historyRoot(path: string): string | null {
    const canon = path.replace(/\\/g, '/').toLowerCase();
    let best: string | null = null;
    for (const p of projectStore.workspaceProjects) {
      const r = p.root.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
      if ((canon === r || canon.startsWith(r + '/')) && (!best || p.root.length > best.length)) best = p.root;
    }
    return best ?? projectStore.project?.root ?? null;
  }

  function persistHistory(path: string, history: unknown, hash: number | undefined) {
    const root = historyRoot(path);
    if (!root || hash === undefined) return;
    // A tab that has just been closed hands over its history as it goes; keeping it would undo the forgetting.
    if (root === projectStore.project?.root && !projectStore.openFilePaths.includes(path)) return;
    void saveEditorHistory(root, path, hash, history).catch(() => {});
  }

  let historyTimer: ReturnType<typeof setTimeout> | undefined;
  /** The shown tab's history, written once typing pauses: leaving the tab writes it too, but closing the
   *  window under it does not run that. */
  function scheduleHistorySave() {
    clearTimeout(historyTimer);
    historyTimer = setTimeout(() => {
      const path = activePath;
      const snap = path ? editorComp?.historySnapshot() : null;
      if (path && snap) persistHistory(path, snap.history, snap.hash);
    }, 1200);
  }
  $effect(() => () => clearTimeout(historyTimer));

  /** What a tab's editor starts from: the live snapshot of a tab already visited, else its history from disk. */
  function startState(path: string): EditorViewSnapshot | undefined {
    const live = viewStates.get(path);
    if (live) return live;
    const stored = diskHistories.get(path);
    return stored ? { anchor: 0, head: 0, scrollTop: 0, history: stored.history, historyHash: stored.hash } : undefined;
  }
  // The editor language for the active file — Java (tree-sitter) or a CodeMirror
  // built-in / legacy mode (XML, JSP, YAML, JSON, …) picked by extension.
  const editorLanguage = $derived(languageForPath(activePath));
  // Struts validation files get a dedicated editor toolbar (the "New validator" flow).
  const isValidationFile = $derived(activePath?.toLowerCase().endsWith('-validation.xml') ?? false);
  // Emmet Tab-expansion is markup-only: JSP + HTML (where the abbreviations pay off).
  const emmetEnabled = $derived(!!activePath && /\.(jsp|jspf|tag|html?|xhtml)$/i.test(activePath));


  /** The workspace project a path belongs to (longest-prefix root match), or undefined when
   *  it's outside every workspace project — for badging a "foreign" tab with its owner. */
  function owningName(path: string): string | undefined {
    const canon = path.replace(/\\/g, '/').toLowerCase();
    let best: { root: string; name: string } | undefined;
    for (const p of projectStore.workspaceProjects) {
      const r = p.root.toLowerCase();
      if (canon === r || canon.startsWith(r.endsWith('/') ? r : `${r}/`)) {
        if (!best || p.root.length > best.root.length) best = p;
      }
    }
    return best?.name;
  }

  // A tab whose file isn't under the active project's root is "foreign" (opened from another
  // workspace project): badge it with the owning project's name so it's clear where it lives.
  //
  // An **external change** to a file with unsaved edits outranks that badge. It is the only
  // tab state that means "this file needs a decision from you": autosave is paused for it, so
  // without a mark on the tab the file would just quietly stop saving. The tooltip says so
  // rather than leaving the badge to be guessed at.
  const tabs = $derived<TabItem[]>(
    openPaths.map((p) => {
      const foreign = projectStore.isForeign(p);
      const conflicted = projectStore.isConflicted(p);
      const from = foreign ? `  ·  from ${owningName(p) ?? 'another project'}` : '';
      // The same icon the tree shows for this file — a Java type's kind as a lettered ring,
      // anything else as its file-type icon. A tab strip where every tab wore the identical
      // generic glyph was spending the space without answering anything with it.
      const java = p.toLowerCase().endsWith('.java');
      // The same colour the project tree gives this file's name, so a changed file reads as
      // changed in the strip too.
      const gitBadge = bennuGitStatusStore.badgeFor(p, false);
      const gitNote = gitBadge ? `  ·  ${GIT_BADGE_LABEL[gitBadge]}` : '';
      return {
        id: p,
        label: baseName(p),
        labelColor: gitBadge ? GIT_BADGE_COLOR[gitBadge] : undefined,
        icon: java ? SymbolKindIcon : IconifyIconView,
        iconProps: java
          ? { kind: javaKindStore.kindOf(p) }
          : { icon: getFileIcon(baseName(p)), width: 16, height: 16 },
        iconSize: 16,
        // Not your file: a dependency's source or a file owned by another project. Tinted in
        // both states — the badge is read once and then stops being noticed, while "edits
        // here go nowhere" is true every time you glance at the strip.
        //
        // A test source gets a quieter mark of the same kind, in the green the project tree
        // already gives a test root. `external` outranks it: "edits here go nowhere" is a
        // warning, and which kind of code a tab holds is not.
        tone: foreign
          ? ('external' as const)
          : isTestSource(p)
            ? ('test' as const)
            : undefined,
        title: conflicted
          ? `${p}${from}  ·  changed on disk — autosave paused until you choose a version`
          : `${p}${from}${gitNote}`,
        badge: conflicted ? 'disk' : foreign ? (owningName(p) ?? 'ext') : undefined,
      };
    }),
  );

  // ── Caret position (footer, via the UI store) ────────────────────────────────
  let caretLine = $state(1);
  /** The line a selection starts on, or `null` with no selection — where the assistant's mark goes. */
  let selectionStartLine = $state<number | null>(null);
  let caretCol = $state(1);
  /** The document `caretLine`/`caretCol` belong to — the editor that REPORTED them, which during a
   *  tab switch is not yet the active file. Plain `let`: only read inside closures. */
  let caretFile: string | null = null;

  // ── Navigation history (Ctrl+Alt+←/→) ─────────────────────────────────────────
  //
  // **A stop is the place a NAVIGATION left.** Go to declaration, a usage, a structure or find
  // hit, a diagnostic, a switch to another tab — those navigate, and each records where you were
  // when it started. Arrow keys, a click and page-down are reading and record nothing. The present
  // is never stored: Back hands the history where you are, and it goes onto Forward
  // (`nav-ring.ts`, IntelliJ's two-stack model). Stored lines move with edits (`onDocChange`).
  //
  // ⚠️ The mechanism itself lives in `nav-flow.ts` and is **unit-tested** (`nav-flow.test.ts`).
  // It is there and not here because every failure this had was a question about ORDER — a tab is
  // active before its text arrives, a scroll runs before a layout exists, a second jump starts
  // before the first lands — and order is precisely what cannot be asked cleanly of a component
  // wrapped around CodeMirror. What this file owns is the wiring: what "ready" means, what a
  // scroll is, where the caret is. What the flow owns is when.
  const navFlow = new NavFlow({
    activeFile: () => activePath,
    openFile: (file) => projectStore.openFile(file),
    // The three conditions that make a line number mean something. The second is the one the old
    // design could not ask at all: the editor **on screen** is the one for this file. A tab switch
    // changes `activeFilePath` at once and rebuilds the view a beat later, and in that gap a
    // scroll goes to the OUTGOING file's editor — which is then destroyed, taking the scroll with
    // it. The third is the empty-buffer case: line 400 of no text is line 1, and afterwards
    // nothing can tell that apart from a jump to line 1 that worked.
    ready: (file) => {
      if (!isSamePath(file, activePath)) return false;
      const held = editorComp?.documentKey();
      if (!held || !isSamePath(held, file)) return false;
      return (projectStore.sourceOf(file)?.length ?? 0) > 0;
    },
    scrollTo: (line, col) => editorComp?.scrollToLineCol(line, col),
    inView: (line) => editorComp?.isLineVisible(line) ?? false,
    // What keeps a landing landed. See `NavHost.lineOffset`: for about half a second after a file
    // opens the editor keeps changing the height of what is ABOVE the caret — the usage counts, the
    // inlay hints, a fold resolving — and every one of those slides the line just jumped to.
    lineOffset: (line) => editorComp?.lineOffset(line) ?? null,
    // A reveal and not a scroll: by the time a correction is needed the reader may be typing in
    // the search field, and `scrollToLineCol` ends by focusing the editor.
    reveal: (line) => editorComp?.revealLine(line),
    // Asked only after `ready`, which is the whole point of it being here: a byte offset read
    // against the file being LEFT resolves to a line in the wrong document.
    lineOfByteOffset: (file, offset) =>
      isSamePath(file, activePath)
        ? editorComp?.lineColOfByteOffset(offset) ?? null
        : null,
    // A frame, not a microtask: what is being waited for is a buffer arriving and an editor
    // mounting, both of which the browser only finishes between frames.
    settle: () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())),
    // Attributed to the document that reported the caret, never to the active file: a panel jump
    // switches the tab before its go-to runs, and the outgoing editor's line filed under the
    // incoming file's path was a stop that existed in neither — which is where Back then went.
    caret: () => (caretFile ? { file: caretFile, line: caretLine, col: caretCol } : null),
    sameFile: (a, b) => isSamePath(a, b),
    ring: {
      leave: (p) => bennuNavStore.leave(p),
      arrive: (p) => bennuNavStore.arrive(p),
    },
  });

  // The reader taking the wheel ends the post-landing hold. Capture-phase on the document: wheel,
  // touch and scrollbar drags all begin as one of these, and a programmatic scroll is none of them.
  $effect(() => {
    const release = () => navFlow.releaseHold();
    const events = ['wheel', 'touchstart', 'pointerdown', 'keydown'] as const;
    for (const ev of events) document.addEventListener(ev, release, { capture: true, passive: true });
    return () => {
      for (const ev of events) document.removeEventListener(ev, release, { capture: true });
    };
  });

  // A new project: where the flow thinks the reader was belongs to the old one, and the first
  // arrival would record it as a stop. (The store itself is reset by the window.)
  let navRoot: string | null | undefined;
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    if (root === navRoot) return;
    navRoot = root;
    untrack(() => navFlow.reset());
  });

  /**
   * Every navigation this editor performs, of any kind, goes through here.
   *
   * The one thing it adds over the flow is the **claim**: a navigation names the place, so the
   * "restore the caret a restart lost" effect below must not fire for that tab and drag the view
   * to yesterday's line. Claiming it in one place is what stops a new go-to path from forgetting.
   */
  function goTo(place: NavPlace, record: boolean) {
    restoredCaretFor = place.file;
    return navFlow.go(place, { record });
  }

  /**
   * A place the history remembers may be in another project of the workspace: the one you came from. Showing
   * it means switching to that project first, or the file would open as a foreign tab of the one on screen.
   * Only the history's own places go through here — an ordinary go-to into another project's file keeps opening
   * it where you are.
   */
  async function enterOwnerOf(file: string) {
    const owner = rootOwning(projectStore.workspaceRoots, file);
    if (!owner || isSamePath(owner, projectStore.project?.root)) return;
    await projectStore.switchProject(owner);
    // The editor reacts to the new project (its flow forgets where the reader was) a beat after the switch.
    await tick();
  }

  /**
   * Open `file` and land on `line` — the one way the editor navigates, across files or inside one.
   *
   * Every caller used to write the steps out, and they are not steps: they are one navigation
   * whose halves the history has to be told about together.
   */
  async function openAt(file: string, line: number, col = 1) {
    await goTo({ file, line, col }, true);
  }

  /** A navigation the editor performs itself (go-to-declaration inside one file, Ctrl+G, a marker
   *  jump). The panels do not need this: they all go through `requestGoto`, which the relay
   *  records. */
  function noteNavigation(line: number, col = 1) {
    const file = activePath;
    if (file) void goTo({ file, line, col }, true);
  }

  function onCaret(line: number, col: number, info?: { key?: string; user: boolean }) {
    caretLine = line; caretCol = col;
    // The assistant's mark sits where a selection starts, not where it ends (where the caret is).
    const sel = editorComp?.selectionRange();
    selectionStartLine = sel && !sel.empty ? lineOfOffset(editorComp?.getValue() ?? '', sel.from) : null;
    caretFile = info?.key ?? activePath ?? null;
    if (paneFocused) bennuUiStore.setCaret(line, col);
    templateCaret = { line, col };

    // Occurrence highlighting keys off this, through a `$state` rather than a direct call so the
    // effect owns the debounce and the cancellation in one place.
    if (editorComp) highlightCaret = editorComp.caretByteOffset();

    // An expand-selection run describes one document state and one starting caret. Moving the caret
    // any other way ends it — otherwise the next press would apply a link computed for a position
    // the caret has left, and select the wrong text.
    if (!steppingSelection) forgetSelectionChain();

    // The other direction of the syntax-tree panel: open it down to whatever the caret is in.
    // This is what makes it a reading tool — you point at the construct you do not understand
    // and it says what the grammar called it.
    if (bennuUiStore.rightPanel === 'ast' && editorComp) {
      void bennuAstStore.revealAt(editorComp.caretByteOffset());
    }

    // The reporting document, not the active one: a late caret from the outgoing editor must not
    // be remembered — or recorded — as a line of the file being switched to.
    const path = caretFile;
    if (!path) return;

    // Remembered across restarts (debounced hard in the store — this runs on every arrow key).
    // The live `viewStates` snapshot is finer while the window is open; this is the part that
    // survives closing it.
    // Not every report is the reader's: a restored tab mounts BEFORE its text arrives, and loading it
    // reports the caret at 1:1 — which, remembered, replaced the position the restore below was about to
    // read, so the tab came back at the top. Only a user's own move, or a position the restore has
    // already dealt with (`restoredCaretFor`), is worth keeping.
    if (shouldRememberCaret(info?.user, restoredCaretFor, path)) projectStore.rememberCaret(path, line, col);

    // And the history. Whether this event is an arrival, reading or transit is the flow's
    // question, not this one's — see `nav-flow.ts`.
    navFlow.onCaret({ file: path, line, col }, info?.user ?? false);
  }

  /** Ctrl+Alt+← — back to where the last navigation started. */
  export function navBack() {
    void stepHistory('back');
  }
  /** Ctrl+Alt+→ — forward again after a Back. */
  export function navForward() {
    void stepHistory('forward');
  }

  /**
   * One step through the history, from where the reader is (or, mid-flight, from where the previous
   * step was going). `record: false`: the history has already moved the present onto the opposite
   * stack, and recording here would truncate Forward.
   *
   * A stop in a file that cannot be opened any more (deleted, renamed away) is forgotten and the
   * step continues past it, instead of Back getting stuck on it.
   */
  async function stepHistory(dir: 'back' | 'forward') {
    for (let attempt = 0; attempt < 20; attempt++) {
      const here = navFlow.here;
      const place = dir === 'back' ? bennuNavStore.back(here) : bennuNavStore.forward(here);
      if (!place) return;
      try {
        await enterOwnerOf(place.file);
        await goTo(place, false);
        return;
      } catch {
        bennuNavStore.forget(place.file);
      }
    }
  }

  /** Ctrl+Shift+Backspace — back to where you were last TYPING.
   *
   *  A separate history from the jump ring on purpose: "where was I reading" and "where was I
   *  editing" are different questions, and mixing them is half of what made stepping back
   *  useless. Pressing it again walks further back through the session's edits. */
  export function navLastEdit() {
    const place = bennuNavStore.stepEdit();
    if (!place) return;
    // An edit place is not in the jump ring, so going there IS a navigation.
    void enterOwnerOf(place.file).then(() => goTo(place, true));
  }

  /** Ctrl+Shift+E — go to a place picked from Recent Locations. */
  export function navToPlace(place: NavPlace) {
    void enterOwnerOf(place.file).then(() => goTo(place, true));
  }

  // ── Restore the caret a restart lost ─────────────────────────────────────────
  //
  // `viewStates` restores a tab you switched away from, but it dies with the window: reopening
  // Bennu brought the tabs back and put every one of them at the top of the file. The store
  // remembers a line/col per tab in the persisted session, and this places it.
  //
  // It waits for the BUFFER, not just for the tab. On a restored session the active file's text
  // is fetched *after* `activeFilePath` is set, so the editor mounts empty — and a jump to line
  // 400 of an empty document lands on line 1 and stays there once the text arrives. Reading
  // `sourceOf` makes this re-run when the text lands, which is the moment the line exists.
  //
  // Once per tab activation: a live view state (a tab you have already been in) is the finer
  // answer, and a go-to that asked for a specific line outranks both — hence the relays below
  // claim the tab through this same flag.
  let restoredCaretFor: string | null = null;
  /** The tab the guard above was last about. */
  let restoreSeenTab: string | null = null;
  /** The tab whose editor was mounted on an empty document, its text arriving afterwards. */
  let textArrivedLate: string | null = null;
  // Tabs whose remembered scroll has been dealt with, so a later report of theirs is the reader's
  // own scrolling and worth persisting. Before that the editor reports the 0 of a fresh mount.
  const scrollArmed = new Set<string>();

  /**
   * Put a restored tab's caret and scroll back. The editor of the tab may not be mounted yet, and its
   * layout is not measured until a frame after the text lands — so a restore that finds either missing
   * tries again for a few frames instead of doing nothing, which is what "the file opens at the top
   * every now and then" looked like.
   */
  function applyRestoredView(
    path: string, caret: { line: number; col: number } | null, atTop: boolean, scroll: number, attempt = 0,
  ) {
    if (activePath !== path) return;
    const ed = editorComp;
    if (!ed) {
      if (attempt < 30) requestAnimationFrame(() => applyRestoredView(path, caret, atTop, scroll, attempt + 1));
      return;
    }
    if (caret && !atTop) ed.scrollToLineCol(caret.line, caret.col);
    // After the caret, which centres its line: the remembered offset is where the page really was.
    if (scroll > 0) {
      requestAnimationFrame(() => { if (activePath === path) editorComp?.restoreScrollTop(scroll); });
    }
  }
  $effect(() => {
    const path = activePath;
    const source = path ? projectStore.sourceOf(path) : '';
    // Leaving a tab ends its activation: coming back to it — from another project, or from a project with no
    // tab at all — is a new one. Without this the guard still held the old path, the restore was skipped as
    // "already done", and the tab came back at the top.
    if (path !== restoreSeenTab) { restoreSeenTab = path; restoredCaretFor = null; textArrivedLate = null; }
    // The editor mounts as soon as the tab is shown, which on a project switch can be before its text is read:
    // it was then created on an empty document, and the snapshot it was given (caret, scroll) clamped to 0.
    if (path && !source && !isPreviewTab) textArrivedLate = path;
    if (!path || !source || isPreviewTab || historyPending) return;
    if (restoredCaretFor === path) return;
    // A live snapshot is the finer answer — unless the view never saw the text it describes.
    if (viewStates.has(path) && textArrivedLate !== path) { scrollArmed.add(path); restoredCaretFor = path; return; }
    restoredCaretFor = path;
    const caret = projectStore.caretOf(path);
    const scroll = caret?.scroll ?? 0;
    const atTop = !caret || (caret.line === 1 && caret.col === 1);
    if (atTop && scroll <= 0) { scrollArmed.add(path); return; } // nothing remembered: `restoredCaretFor` is already set above
    void tick().then(() => {
      scrollArmed.add(path);
      if (activePath !== path) return;
      // No history call here: restoring the caret is not a navigation. It only moves where the
      // reader is settled in this tab, which is what the next jump records as its origin.
      applyRestoredView(path, caret, atTop, scroll);
      // After the caret, which centres its line: the remembered offset is where the page really was.
    });
  });

  // ── Goto relays: Structure / Outline / Problems / Find request a jump; scroll there. ──
  //
  // **One request, one jump.** These used to read `editorComp` inside the tracked scope, and
  // `editorComp` is `$state` that changes on every tab switch (the editor remounts under
  // `{#key activePath}`). So the LAST go-to re-fired on every switch and dragged the freshly
  // activated tab to that stale line — which is what "switching tabs loses the cursor position"
  // actually was: the restored caret was not lost, it was overwritten a frame later.
  //
  // The fix is to depend on the request alone and consume its nonce, then perform the jump after
  // `tick()`. The wait is load-bearing rather than cosmetic: a CROSS-FILE go-to is
  // `openFile(f)` followed by `requestGoto(line)`, so at the instant the effect runs the mounted
  // editor may still be the OLD file's. After the flush, `editorComp` is the one for the file the
  // jump was asked about.
  /**
   * The panels' door into the editor: a nonce ticks, and the editor navigates.
   *
   * Every panel navigation arrives here — usages, dependencies, tests, structure, the catalog,
   * TODOs, find-in-files, build diagnostics — so one call covers all of them. What it does NOT do
   * any more is any of the settling: it hands the destination to the flow, which owns waiting for
   * a buffer, scrolling once there is one, and recording the stop where the caret actually landed.
   *
   * The `tick()` is still load-bearing and for the same reason as before: a cross-file jump is
   * `openFile(f)` and then `requestGoto(line)`, so at the instant this effect runs
   * `activeFilePath` may still be the file being LEFT. Reading it before the flush filed the
   * destination's line number against the origin's path.
   */
  let consumedGotoNonce = 0;
  $effect(() => {
    const t = bennuUiStore.gotoTarget;
    if (!t || t.nonce === consumedGotoNonce) return;
    consumedGotoNonce = t.nonce;
    void tick().then(() => {
      const file = activePath;
      if (!file) return;
      // A go-to names the place; the remembered caret must not overrule it when the buffer lands.
      void goTo({ file, line: t.line, col: t.col }, true);
    });
  });

  // ── Goto-by-byte-offset relay ────────────────────────────────────────────────
  //
  // Every destination a backend answers with is a **byte offset**: a `<form>` tag, the `<action>`
  // element a JSP reference resolves to, a diagnostic's span. This used to do the whole thing
  // here — one `tick()`, then map the offset and scroll — and that was a hole the line relay
  // beside it did not have: `tick()` is a flush, not a buffer, so for a cross-file jump the offset
  // was mapped against whatever document the editor still happened to be holding, and the line it
  // resolved to belonged to the file being left.
  //
  // It is the flow's job now (`goToOffset`), which waits for the buffer before reading the offset
  // at all — one code path, one set of rules, and one place it is tested.
  let consumedGotoOffsetNonce = 0;
  $effect(() => {
    const t = bennuUiStore.gotoOffsetTarget;
    if (!t || t.nonce === consumedGotoOffsetNonce) return;
    consumedGotoOffsetNonce = t.nonce;
    const file = activePath;
    if (!file) return;
    // A go-to names the place; the remembered caret must not overrule it when the buffer lands.
    restoredCaretFor = file;
    void navFlow.goToOffset(file, t.offset);
  });

  // ── Edits → store ────────────────────────────────────────────────────────────
  /** Bumped on every edit — what the document-keyed effects (inlay hints) depend on.
   *  A counter rather than the text: they re-read the buffer themselves, and depending on a
   *  megabyte string would re-run them on a change that produced the same text. */
  let docRevision = $state(0);

  function onInput(text: string) {
    if (activePath) {
      projectStore.setSource(activePath, text);
    }
    docRevision += 1;
  }

  /**
   * Every change to the buffer, with CodeMirror's own record of what moved.
   *
   * The history remembers lines, and a line number is only true until someone types above it: the
   * stops in this file move with the text. A change made IN the editor is also where you were
   * typing (Ctrl+Shift+Backspace) — taken from the change itself, because the caret event for it
   * arrives after the change and `caretLine` is still the line before.
   */
  function onDocChange(
    c: { changes: ChangeSet; before: CmText; after: CmText; external: boolean },
    key?: string,
  ) {
    const file = key ?? activePath;
    if (!file) return;
    bennuNavStore.applyEdits(file, lineEditsOf(c.changes, c.before, c.after));
    if (c.external) return;
    scheduleHistorySave();
    let end = 0;
    c.changes.iterChanges((_fromA, _toA, _fromB, toB) => { end = toB; });
    const line = c.after.lineAt(end);
    bennuNavStore.noteEdit({ file, line: line.number, col: end - line.from + 1 });
  }

  // ── The markdown mount ───────────────────────────────────────────────────────
  //
  // The live-preview editor takes its document once, at mount, and keys off `docKey` — it has
  // no controlled `value` the way `CodeEditor` does, because a preview that re-read the buffer
  // on every keystroke would re-render the document under the caret. So the two ways the text
  // can change are told apart here: an edit *from* the editor is already in the store and must
  // not remount it; a change from anywhere else (a reload from disk, a revert, a plugin writing
  // the file) must.
  let mdRemounts = $state(0);
  /** The text the mounted markdown editor is known to hold — what it last emitted, or what it
   *  was mounted with. */
  let mdMountedText: string | null = null;
  /** The file that mount belongs to, so the first render of a tab is not read as a change. */
  let mdMountedPath: string | null = null;
  const mdDocKey = $derived(`${activePath ?? ''}#${mdRemounts}`);
  /** Where each markdown tab was left (caret + scroll), like `viewStates` is for the code editor: the
   *  rendered editor is rebuilt on a tab switch, and without this every return lands on line 1. */
  const mdViewStates = new Map<string, { anchor: number; head: number; scrollTop: number }>();
  /** `mdDocKey` is `<path>#<n>` — the path is what a tab is. */
  const mdPathOfKey = (key: string) => key.slice(0, key.lastIndexOf('#'));
  /** The live-preview editor, for the one thing only it can do: land on a heading in a file
   *  that a link has just opened. Typed by what is asked of it rather than by the component,
   *  so this stays a contract and not a handle to poke at. */
  let mdComp = $state<{
    goToAnchor(slug: string): boolean;
    exec(command: EditorCommand): boolean;
  } | null>(null);
  /** What the caret is in, for the formatting strip's pressed buttons. */
  let mdFormat = $state<FormatState>(NO_FORMAT);
  /** The `Alt` formatting chords, shared with Garrulus. Module-stable so the editor is not rebuilt. */
  const mdExtensions = [markdownFormatKeymap];

  /**
   * Every file in the project, for the link completion behind `[…](`.
   *
   * Read once per project rather than from `projectStore.tree`: that one is the sidebar's, and
   * the sidebar expands folders lazily — completing only inside the folders you happened to
   * click open is the kind of half-answer that teaches people the feature doesn't work.
   */
  let mdFiles = $state<string[]>([]);
  const projectFileIndex = () => mdFiles;

  $effect(() => {
    const root = markdownLive ? projectStore.project?.root : null;
    if (!root) return;
    let live = true;
    void ipcProjectTree(root)
      .then((tree) => {
        if (live) mdFiles = flattenFiles(tree);
      })
      .catch(() => {
        // A completion list is not worth a toast: the headings still complete.
      });
    return () => {
      live = false;
    };
  });

  function flattenFiles(node: TreeNode, into: string[] = []): string[] {
    if (node.is_dir) for (const child of node.children) flattenFiles(child, into);
    else into.push(node.path);
    return into;
  }

  $effect(() => {
    if (!markdownLive || !activePath) return;
    const path = activePath;
    const text = projectStore.sourceOf(path); // tracked: the store's copy
    // Writes to state from inside an effect — untracked, or this re-enters itself.
    untrack(() => {
      if (mdMountedPath !== path) {
        // First render of this tab: the editor is mounting with exactly this text, so there is
        // nothing to remount for. Bumping here would tear down the mount that just happened.
        mdMountedPath = path;
        mdMountedText = text;
        return;
      }
      if (text === mdMountedText) return; // our own edit, already in the editor
      mdMountedText = text;
      mdRemounts += 1;
    });
  });

  function onMarkdownInput(text: string) {
    mdMountedText = text;
    onInput(text);
  }

  // ── HTML preview ────────────────────────────────────────────────────────────
  //
  // Rendering asks nothing. The frame is sandboxed with no origin of its own, so a page that
  // only lays itself out cannot touch anything — and a dialog in front of every preview is a
  // dialog that gets dismissed without being read, which is worse than none.
  //
  // **Running the page's own scripts** is the decision, and it is asked once per file. The answer
  // can be kept for the session or remembered across launches (`bennuSettingsStore`), because a
  // report you open every morning should not ask every morning — and it can be taken back from
  // the preview's own bar, because a permission with no way out is not a permission.
  const isHtmlTab = $derived(isHtmlFile(activePath));
  /** Files previewing right now. Per session and per file: it is a view state, not a setting. */
  const htmlPreviewOpen = new SvelteSet<string>();
  /** Scripts allowed for this session only — the "just this once" answer. The remembered ones
   *  live in the config; this set is what the two are unioned from. */
  const htmlScriptsOnce = new SvelteSet<string>();
  /** The file whose scripts dialog is open. */
  let htmlAsk = $state<string | null>(null);
  let htmlFullscreen = $state(false);

  const htmlPreviewing = $derived(!!activePath && isHtmlTab && htmlPreviewOpen.has(activePath));
  const htmlScriptsOn = $derived(
    !!activePath
      && (htmlScriptsOnce.has(activePath) || bennuSettingsStore.htmlScriptsRemembered(activePath)),
  );

  // A tab switch leaves the enlarged preview behind: it belongs to the page you were looking at,
  // and the next file opening full-window because the last one did would be a surprise.
  $effect(() => {
    void activePath;
    untrack(() => { htmlFullscreen = false; });
  });

  /** The bar's one switch. On asks; off is immediate and forgets both answers — taking a
   *  permission back has to be as cheap as it was to give, or nobody does it. */
  function toggleHtmlScripts(next: boolean) {
    const path = activePath;
    if (!path) return;
    if (next) { htmlAsk = path; return; }
    htmlScriptsOnce.delete(path);
    bennuSettingsStore.setHtmlScriptsRemembered(path, false);
  }

  function allowHtmlScripts(remember: boolean) {
    const path = htmlAsk;
    htmlAsk = null;
    if (!path) return;
    if (remember) bennuSettingsStore.setHtmlScriptsRemembered(path, true);
    else htmlScriptsOnce.add(path);
  }

  // ── Template preview ────────────────────────────────────────────────────────
  //
  // A Jinja template beside what it renders to, from the unsaved buffer. Per session and per file,
  // like the HTML preview: it is where you are looking, not a setting.
  const isJinjaTab = $derived(!!activePath && isJinjaFile(activePath));
  /** A Spring configuration file: a `@ConfigurationProperties` class can be written from its keys. */
  const isSpringConfigTab = $derived(isSpringConfigFile(activePath));
  // A `.tsv` / `.csv` as a table beside its source — opt-in per file and per session, like the page preview.
  const isDelimitedTab = $derived(isDelimitedFile(activePath));
  const isDictionaryTab = $derived(isDictionaryFile(activePath));
  // How this KIND of file opens (source / split / preview alone) is remembered per extension, not per
  // file, and survives a restart — see `file-view-mode.svelte.ts`. A file too large for the editor has
  // no source to show, so it is always the preview alone.
  const viewerOnlyTab = $derived(projectStore.isViewerOnly(activePath));
  const viewMode = $derived(fileViewModeStore.modeFor(activePath));
  const tableFull = $derived(isDelimitedTab && (viewerOnlyTab || viewMode === 'preview'));
  const dictFull = $derived(isDictionaryTab && (viewerOnlyTab || viewMode === 'preview'));
  const tablePreviewing = $derived(isDelimitedTab && viewMode === 'split');
  const dictPreviewing = $derived(isDictionaryTab && viewMode === 'split');
  /** The text a previewed table / dictionary shows: the buffer, or the viewer's own read of a big file. */
  const previewText = $derived(
    !activePath ? '' : viewerOnlyTab ? projectStore.viewerTextOf(activePath) : projectStore.sourceOf(activePath),
  );
  const previewLoading = $derived(!!activePath && projectStore.viewerLoading(activePath));
  /** A preview's inline edit (a table row, a dictionary entry) — written to the buffer, or to disk for a file the editor cannot hold. */
  const editPreviewLines = (from: number, to: number, text: string | null): Promise<boolean> =>
    activePath ? projectStore.replaceLines(activePath, from, to, text) : Promise.resolve(false);
  /** Toolbar toggle: the source alone ⇄ its preview beside it (and out of a full-tab preview). */
  function toggleFilePreview() {
    if (!activePath) return;
    void fileViewModeStore.setModeFor(activePath, viewMode === 'source' ? 'split' : 'source');
  }
  /** Palette entry: toggle the table / dictionary preview of the open file. `false` when it has none. */
  export function togglePreview(): boolean {
    if (!activePath || !(isDelimitedTab || isDictionaryTab) || viewerOnlyTab) return false;
    toggleFilePreview();
    return true;
  }
  /** Whether the open file is a table or a dictionary, i.e. has a preview to toggle. */
  export function hasTogglablePreview(): boolean {
    return !!activePath && (isDelimitedTab || isDictionaryTab) && !viewerOnlyTab;
  }
  /** The preview's own control: beside the source ⇄ the preview alone. */
  function setPreviewFull(full: boolean) {
    if (activePath) void fileViewModeStore.setModeFor(activePath, full ? 'preview' : 'split');
  }
  const templatePreviewOpen = new SvelteSet<string>();
  const templatePreviewing =$derived(!!activePath && isJinjaTab && templatePreviewOpen.has(activePath));
  /** The caret for the template preview's linked lines — a fresh object per move, so a click back on the line
   *  the link already comes from still counts as the caret moving. */
  let templateCaret = $state({ line: 1, col: 1 });
  /** The template lines a selection in the preview was written by, lit here while the preview is open. */
  let templateLinkLines = $state<number[]>([]);
  function onTemplateSourceLines(lines: number[]) {
    templateLinkLines = lines;
    const first = lines[0];
    if (first && editorComp && !editorComp.isLineVisible(first)) editorComp.revealLine(first);
  }

  /**
   * A link in a rendered markdown document pointed at a file: open it in a tab.
   *
   * The editor has already resolved it against the document's own directory, so what arrives is
   * an absolute path. A file outside the project opens all the same — a README linking to a
   * sibling repository's notes is a normal thing to write, and refusing it would only send the
   * reader to a file manager.
   */
  function openMarkdownLink(path: string, anchor: string | null) {
    void projectStore
      .openFile(path)
      .then(() => {
        if (anchor) jumpToAnchorWhenReady(path, anchor);
      })
      .catch(() => {
        toastStore.show(`Could not open ${path.split(/[\\/]/).pop() ?? path}`, 'info');
      });
  }

  /**
   * The `#uso` half of a `guida.md#uso` link, once the file it names is the open one.
   *
   * The editor that saw the click is about to be replaced by the one for the file being opened,
   * so there is nothing to ask until that one exists. Rather than guess how many frames a mount
   * takes, ask every frame until the jump lands — it stops on the first success, and gives up
   * after about a third of a second, which is the honest answer for a heading that isn't there.
   */
  function jumpToAnchorWhenReady(path: string, slug: string, tries = 20) {
    const want = path.replace(/\\/g, '/');
    requestAnimationFrame(() => {
      if ((activePath ?? '').replace(/\\/g, '/') === want && mdComp?.goToAnchor(slug)) return;
      if (tries > 0) jumpToAnchorWhenReady(path, slug, tries - 1);
    });
  }

  /** The caret, for the footer. Deliberately not `onCaret`: that one drives occurrence
   *  highlighting, the navigation history and the expand-selection run, all of which read
   *  `editorComp` — which is the code editor, and is not mounted here. */
  function onMarkdownCaret(line: number, col: number) {
    caretLine = line;
    caretCol = col;
    if (paneFocused) bennuUiStore.setCaret(line, col);
  }

  // The status bar follows the pane that has the focus: when it changes hands, this editor's caret is
  // what the footer should now say.
  $effect(() => {
    if (paneFocused) bennuUiStore.setCaret(caretLine, caretCol);
  });

  // ── The syntax-tree panel, both directions ───────────────────────────────────
  /** Only while the panel is open. A tree costs a round trip per pause in typing, and one
   *  computed for a panel nobody is looking at is a round trip spent on nothing. */
  const astOpen = $derived(bennuUiStore.rightPanel === 'ast');

  // Fed from the STORE's copy of the buffer rather than from `onInput`, so switching files
  // re-parses too — an editor that only reacted to typing would keep showing the previous
  // file's tree until you touched this one.
  $effect(() => {
    const path = activePath;
    // Only the focused pane's file: two editors feeding one panel would swap its tree on every
    // keystroke in whichever was typed in last.
    if (!paneFocused) return;
    if (!astOpen || !path) {
      if (!astOpen) bennuAstStore.clear();
      return;
    }
    bennuAstStore.follow(projectStore.sourceOf(path) ?? '', path);
  });

  // A node was clicked over there: select its bytes here. Keyed on the request's timestamp so
  // clicking the same node twice still re-selects — the second click means "show me again".
  let lastAstSelect = 0;
  $effect(() => {
    const req = bennuAstStore.selectRequest;
    if (!req || req.at === lastAstSelect) return;
    lastAstSelect = req.at;
    // After the flush, like the go-to relays above — and for the same reason: the editor that
    // has to perform the selection may not be mounted yet at the moment the request lands.
    void tick().then(() => editorComp?.selectByteRange(req.start, req.end));
  });

  // ── Diagnostics (byte spans) from the backend, re-fetched per active file ─────
  // For a JSP the backend extracts + checks the `action="…"` refs (unknown → warning
  // squiggle). Re-fetched when the index rebuilds too (`buildRevision`), so squiggles
  // appear once the config graph finishes building after a fresh open.
  let diags = $state<EditorDiagnostic[]>([]);

  /**
   * The backend's severity as CodeMirror understands it.
   *
   * `weak` — a style finding, which is what a naming-convention violation is — has no CodeMirror
   * equivalent, so it is drawn with the softest level the lint gutter has. The distinction is not
   * lost: the wire value reaches the Problems panel unchanged, which groups it on its own. Mapping
   * here rather than widening `shared/ui/code-editor` keeps that widget's severities 1:1 with
   * CodeMirror's, which is the promise it makes to every other product.
   */
  function cmSeverity(s: DiagnosticSeverity): EditorDiagnostic['severity'] {
    return s === 'weak' ? 'hint' : s;
  }

  $effect(() => {
    const path = activePath;
    void bennuIndexStore.buildRevision; // re-run when the index (config graph) rebuilds
    // …and when the project's naming conventions are saved, so a rule change repaints on the next
    // debounce rather than on the next time the file is reopened.
    void bennuNamingStore.revision;
    if (!path) { diags = []; return; }
    // Only the files an analyzer understands are validated. Asking about a `.rs` / `.dig` /
    // `.toml` buffer would hand it to the Java validator once per keystroke, for an answer
    // that can only ever be empty.
    if (!supportsDiagnostics(path)) { diags = []; return; }
    // Java files validate the LIVE buffer — track the source so the check re-runs on edit,
    // debounced so a burst of keystrokes coalesces. JSP checks read the file on the backend, so
    // they don't depend on the buffer.
    const isJava = /\.java$/i.test(path);
    // The live buffer goes with **every** request except a JSP's.
    //
    // It used to go only with Java, XML and the tool configs — whichever checks were computed from
    // the text rather than from the project. That stopped being the line the moment the encoding
    // check arrived: it reads a character the buffer holds, so a request that sent no buffer got
    // no encoding answer, which is precisely the silence a corrupted `è` in a message bundle used
    // to meet. JSP checks resolve against the project config on the backend and genuinely do not
    // need it.
    const src = isJspFileOf(path) ? undefined : projectStore.sourceOf(path);
    let cancelled = false;
    let fullDone = false;
    // The FULL (resolver-backed) pass — the authoritative set: drives the editor squiggles AND the
    // shared Problems-panel store (so the active-file section updates live and stays correct after
    // you switch away).
    const runFull = () => {
      // `live`: if a newer request for this file is already queued behind this one, the backend skips it
      // (it fails with a "superseded" error, swallowed below like any other failure — see `ipcDiagnostics`).
      void timed('diagnostics (full) round trip', () => ipcDiagnostics(path, src, true, true))
        .then((ds) => {
          if (cancelled) return;
          fullDone = true;
          diags = ds.map((d) => ({ from: d.start, to: d.end, severity: cmSeverity(d.severity), message: d.message, code: d.code }));
          bennuDiagnosticsStore.setActiveFileDiagnostics(path, ds);
        })
        // A full-pass FAILURE (backend error/panic) must NOT blank the editor: keep whatever the
        // fast pure-AST pass already painted, so a single failing resolver check can't make all
        // validation — syntax included — appear to vanish. An empty *success* still clears via the
        // `.then` above.
        .catch(() => {});
    };
    if (hasPushedDiagnostics(path)) {
      // A language server's diagnostics are PUSHED — they already exist by the time they are
      // asked for, so the two-tier schedule below would buy nothing. One short-debounced read,
      // plus a re-read whenever the server publishes for this file (which for Rust is when
      // `cargo check` finishes, seconds after a save, long after any keystroke debounce).
      const read = () => {
        void ipcDiagnostics(path, src, true)
          .then((ds) => {
            if (cancelled) return;
            diags = ds.map((d) => ({ from: d.start, to: d.end, severity: cmSeverity(d.severity), message: d.message, code: d.code }));
            bennuDiagnosticsStore.setActiveFileDiagnostics(path, ds);
          })
          .catch(() => {});
      };
      const t = setFocusedTimeout(read, 150);
      const detach = bennuLspStore.onDiagnosticsPublished((file) => {
        if (!cancelled && isSamePath(file, path)) read();
      });
      return () => { cancelled = true; clearFocusedTimeout(t); detach(); };
    }
    if (isJava) {
      // Two-tier validation (IntelliJ's fast-syntax-then-semantic model) so a big file stays
      // responsive while typing: a FAST pure-AST pass (syntax / structure / unused imports) paints
      // squiggles almost immediately (~120ms), then the FULL resolver-backed pass (unknown members,
      // types, inheritance — the ~0.7s one on a large class) replaces it with the complete set
      // (~600ms idle). The full set is a superset, so it simply supersedes; the fast pass touches
      // ONLY the editor (not the Problems store) so the panel never shows a briefly-incomplete set,
      // and `fullDone` stops a late fast response from clobbering an already-applied full set.
      const tFast = setFocusedTimeout(() => {
        void ipcDiagnostics(path, src, false)
          .then((ds) => {
            if (cancelled || fullDone) return;
            diags = ds.map((d) => ({ from: d.start, to: d.end, severity: cmSeverity(d.severity), message: d.message, code: d.code }));
          })
          .catch(() => {});
      }, 120);
      const tFull = setFocusedTimeout(runFull, 600);
      return () => { cancelled = true; clearFocusedTimeout(tFast); clearFocusedTimeout(tFull); };
    }
    // Every other file the analyzers understand (XML, the tool configs, a JSP) used to be asked
    // for on the keystroke itself — `src` is tracked, so each edit re-ran this effect and sent
    // the whole buffer to the backend before the previous answer had come back. The same
    // debounce as the pushed-diagnostics path, and held back while the window is in the
    // background like everything else here.
    const tOther = setFocusedTimeout(runFull, 250);
    return () => { cancelled = true; clearFocusedTimeout(tOther); };
  });

  // ── Spell-check (opt-in per project) — merged into the editor as hint squiggles ──
  // Runs against the live buffer (debounced), only when spell-check is enabled for
  // the project and dictionaries are installed. Each misspelled word carries quick-fix
  // actions: replace-with-suggestion + add-to-dictionary (project / global).
  let spellDiags = $state<EditorDiagnostic[]>([]);
  // The text `spellDiags` were computed against. Their offsets mean nothing in any other text: another
  // layer updating while a spell check is still being debounced re-pushes the whole merged list, and
  // the stale spell offsets used to land on whatever the edit had moved under them — the wrong line,
  // until the new answer arrived. A layer older than the buffer is left out instead.
  let spellFor = $state('');
  // Mojibake squiggles are an on-demand check (palette command), not auto-run — populated by
  // `checkMojibake()`, cleared when the active file changes so they never leak across files.
  let mojibakeDiags = $state<EditorDiagnostic[]>([]);
  // "Unknown property on action" warnings for a JSP form field / OGNL root or a
  // `*-validation.xml` `<field>` whose name isn't a property of the resolved action class. Runs
  // against the LIVE buffer (offsets match the editor), debounced, only on JSP / validation files;
  // re-runs when the index (config graph) rebuilds so the action resolves once it's ready.
  let propertyDiags = $state<EditorDiagnostic[]>([]);
  // "JSP not found" / "not a property of action" on a Struts config XML's `<result>` targets (live
  // buffer, debounced, re-run on index rebuild).
  let strutsDiags = $state<EditorDiagnostic[]>([]);
  // Known vulnerabilities of a pom's pinned dependencies (OSV.dev) — the opt-in network check, so
  // they arrive asynchronously, well after the synchronous pom diagnostics, and live apart from
  // them. See the effect that fills it, below the pom version hints.
  let advisoryDiags = $state<EditorDiagnostic[]>([]);
  // The last build's compiler errors/warnings for THIS file, placed in the buffer. Derived
  // rather than fetched: the run store already holds them, and re-deriving on every build
  // means a rebuild that fixes an error clears its mark without anyone clearing anything.
  //
  // Dropped the moment the buffer moves past the build. A compiler diagnostic describes the text
  // the compiler read, and its line/column are re-mapped against the CURRENT buffer — so an edit
  // that fixes the error does not remove the mark, it slides it onto whatever line now sits there.
  // One `cannot find symbol` rode an edit onto an unrelated method and read as a false positive on
  // code that compiles. Live validation covers the file from here until the next build.
  const buildDiags = $derived(
    activePath
      && projectStore.project
      && projectStore.editedAt(activePath) <= bennuRunStore.diagnosticsAt
      ? buildDiagnosticsFor(
          projectStore.project.root,
          activePath,
          projectStore.sourceOf(activePath),
          bennuRunStore.diagnostics,
        )
      : [],
  );
  /**
   * Diagnostics that say a NAME resolves to nothing — an undefined variable, method, class, field
   * or import. They are painted as red text rather than underlined: the identifier is the whole
   * problem, and a coloured word reads more directly than a line beneath it.
   */
  const UNDEFINED_NAME_CODES = new Set([
    'unresolved-symbol', 'unresolved-call', 'unresolved-type', 'unresolved-import',
    'unresolved-super-method', 'unknown-member', 'unknown-field', 'unknown-enum-case-label',
  ]);
  // Declared here, ahead of `allDiags` that reads it; the effect that fills it is further down, beside the
  // native-SQL comment that explains it.
  let nativeSqlDiags = $state<EditorDiagnostic[]>([]);
  // The entity this file declares, against the database the project is paired with: a field with no
  // column behind it is a finding about that field, so it is drawn on it — not only listed in the Database
  // window. Empty without a connection, and for a file that declares no entity.
  const entityDriftDiags = $derived.by((): EditorDiagnostic[] => {
    const path = activePath;
    if (!path || !/\.java$/i.test(path) || !bennuPicusStore.connected) return [];
    return entityLint(bennuPicusStore.checks, projectStore.sourceOf(path), (f) => isSamePath(f, path)).map((l) => ({
      from: l.from,
      to: l.to,
      severity: cmSeverity('warning' as DiagnosticSeverity),
      message: l.message,
      code: l.code,
    }));
  });
  const allDiags = $derived(
    [...diags, ...buildDiags, ...(activePath && spellFor === projectStore.sourceOf(activePath) ? spellDiags : []), ...mojibakeDiags, ...propertyDiags, ...strutsDiags, ...advisoryDiags, ...nativeSqlDiags, ...entityDriftDiags, ...httpDiags]
      .map((d) => (d.code && UNDEFINED_NAME_CODES.has(d.code) ? { ...d, emphasis: 'text' as const } : d)),
  );

  /**
   * The diagnostics a quick-fix could act on, in the shape the backend wants.
   *
   * Only the ones with a `code`: a fix is keyed by kind, so a diagnostic without one has no fix to
   * look up. That drops the build output and the spell hits, which is right — the first is a
   * compiler's word about a file on disk, and the second already carries its own actions.
   */
  function diagRefsForFixes(): DiagRef[] {
    const out: DiagRef[] = [];
    for (const d of allDiags) {
      if (d.code) out.push({ code: d.code, start: d.from, end: d.to });
    }
    return out;
  }

  // ── Semantic highlight (language-server backed languages) ───────────────────────
  //
  // A LAYER over the base highlight, not a replacement: the CodeMirror mode colours the file the
  // instant it opens, and this refines it once the server answers — a struct told apart from a
  // trait, a macro from a function, a `mut` binding from an immutable one.
  //
  // Debounced longer than the diagnostics read because the payload is every token in the file,
  // and re-requested when the server *becomes* ready so a file opened during startup does not
  // stay coarsely coloured until the next keystroke.
  //
  // Deliberately NOT gated on the server's advertised feature list. The request is cheap and the
  // backend answers `[]` for a file no server serves — whereas gating meant this one feature
  // depended on a chain (status → root match → feature list) that nothing else in the editor
  // touches, so a break anywhere in it showed up as "everything is white" while go-to and
  // completion carried on working. Ask, and tolerate an empty answer: the same shape as the rest.
  //
  // The re-fetch trigger is the server's `state` as a `$derived` **string**, not the statuses
  // object: a server reports progress several times a second while it indexes, and an effect
  // reading the statuses directly would re-request every token in the file on each of those ticks.
  const lspState = $derived(bennuLspStore.statusFor(activePath)?.state ?? null);
  //
  // A `.ptn` takes the same road with no server behind it: its tokens are Patina's own highlighting, answered by the Patina
  // package (see `patina-lang.ts`), the same rule and palette as fulcrum's studio. Lexical and a few milliseconds, so it is
  // asked sooner — what it replaces is the instant layer, and the shorter the wait the less the colours shift.
  $effect(() => {
    const path = activePath;
    const patina = !!path && isPatinaFileOf(path);
    if (!path || !(isLspFileOf(path) || patina)) {
      editorComp?.setSemanticTokens([]);
      bennuLspStore.setTokenCount(0);
      return;
    }
    void lspState; // re-request when the server becomes ready (or dies)
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void lspSemanticTokens(path, src)
        .then((tokens) => {
          // A late answer for a tab the user has already left must not paint over the new one.
          if (cancelled || activePath !== path) return;
          editorComp?.setSemanticTokens(tokens);
          // Recorded so the footer can say how many landed. "All white" has two causes — none
          // arrived, or they arrived and lost the colour fight — and they look identical.
          bennuLspStore.setTokenCount(tokens.length);
        })
        .catch(() => {});
    }, patina ? 60 : 250);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Folding, from the server ────────────────────────────────────────────────────
  //
  // Same shape as the semantic tokens above and for the same reasons: pushed rather than pulled,
  // debounced, keyed on the server's readiness, and dropped when a late answer belongs to a tab the
  // user has left. Longer debounce than the tokens — a fold arrow appearing a beat late costs
  // nothing, where a colour does.
  $effect(() => {
    const path = activePath;
    // A `.sql` file folds from `picus-parse`'s reading of the text, not from a language server — see
    // `picus/sql-folds.ts`. `editorLanguage` is a dependency because a dialect change remounts the editor.
    if (path && path.toLowerCase().endsWith('.sql') && editorComp) {
      void editorLanguage;
      const held = editorComp;
      const feed = createSqlFoldFeed(
        (ranges) => held.setFoldRanges(ranges),
        (sent) => held.getValue() === sent,
      );
      feed.request(projectStore.sourceOf(path), bennuSettingsStore.foldSqlNestedQueries);
      return () => feed.dispose();
    }
    if (!path || !isLspFileOf(path)) {
      editorComp?.setFoldRanges([]);
      return;
    }
    void lspState;
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void lspFolding(path, src)
        .then((ranges) => {
          if (cancelled || activePath !== path) return;
          editorComp?.setFoldRanges(ranges);
        })
        .catch(() => {});
    }, 400);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Code lenses ─────────────────────────────────────────────────────────────────
  //
  // The counts a server draws above an item — "3 implementations", "12 references".
  //
  // The longest debounce of the pushed layers, because it is the most expensive answer: the backend
  // resolves every lens individually (a server sends them with no title at all), so a file of a
  // hundred items is a hundred round-trips inside one request. A count that lags a keystroke is
  // worth having; one that re-queries per keystroke is a server permanently busy counting.
  //
  // Which lenses arrive is decided in the server's init options, not here — Bennu asks only for the
  // ones it can honour when pressed (see `catalogue.rs`'s `lens_options`).
  //
  // Two kinds share the layer, because a lens is a *place plus a label plus an action* and where it
  // came from is nobody's business but the press handler's:
  //
  //   * a **language server's** — the counts above an item;
  //   * a **manifest version hint** — "1.0.219 available" above an outdated dependency, which is the
  //     same shape and wants the same surface. A `Cargo.toml` has no language server at all, which is
  //     exactly why the layer is gated on the host's press handler rather than on one.
  type EditorLens =
    | { kind: 'lsp'; lens: LspLens }
    | { kind: 'version'; hint: CargoVersionHint }
    // The npm hint is the same offer with one difference that matters: its span excludes the
    // quotes, so the replacement is the bare version rather than a quoted one. Kept as its own
    // variant rather than normalised into the Cargo one, because a span that means two things
    // depending on where it came from is the kind of detail that eats a quote six months later.
    | { kind: 'npm-version'; hint: NpmVersionHint }
    // The Maven one is the same offer for the third ecosystem, and its span is the version's TEXT
    // inside `<version>…</version>` — no quotes either side to preserve, unlike the two above.
    | { kind: 'pom-version'; hint: PomVersionHint }
    | { kind: 'script'; script: NpmScript; manager: string }
    // How many places use a declaration — the count above every member of a Java file. Muted,
    // because it is information you may happen to want rather than an offer: forty accented rows
    // above forty members would make the file unreadable.
    | { kind: 'usages'; mark: UsageCount }
    // A row of a `.http` file: ▶ Run over a request, its last answer, the uses of a variable.
    | { kind: 'http'; lens: HttpLens };
  let lenses: EditorLens[] = [];

  /** Push the current list, keyed by index — the key only has to identify a lens within the list the
   *  editor is showing right now, which is what comes back on a press. */
  function pushLenses(next: EditorLens[]) {
    lenses = next;
    editorComp?.setCodeLenses(
      next.map((entry, key) => {
        if (entry.kind === 'lsp') {
          return {
            start: entry.lens.start,
            title: entry.lens.title,
            actionable: !!entry.lens.command,
            key,
          };
        }
        if (entry.kind === 'http') {
          return { start: entry.lens.start, title: entry.lens.title, actionable: !!entry.lens.press, ...(entry.lens.tone ? { tone: entry.lens.tone } : {}), key };
        }
        if (entry.kind === 'script') {
          // The manager's own name, not a generic "Run": which of npm / yarn / pnpm / bun a
          // repository uses is a thing people get wrong, and a control that says what it will
          // actually type is a control you can trust without checking.
          return {
            start: entry.script.offset,
            title: `▶ ${entry.manager} ${entry.script.name}`,
            actionable: true,
            tone: 'accent' as const,
            key,
          };
        }
        if (entry.kind === 'usages') {
          const m = entry.mark;
          // The word, not just the number: "3" above a method is a number with no unit, and the
          // one place a reader meets this is above a member they were reading for another reason.
          //
          // And nothing else. The backend already left out everything a framework calls, so what
          // arrives is worth a row — there is no reason left to explain, and a row that explains
          // itself above every member is what made a test file unreadable.
          return {
            start: m.decl,
            // A Patina function adds its gas estimate after the count ("3 usages · ~gas 24 · cx 3"); over the mod's budget the row takes the accent tone.
            title: (m.count === 0 ? 'no usages' : `${m.count} usage${m.count === 1 ? '' : 's'}`) + (m.note ? ` · ${m.note}` : ''),
            actionable: m.count > 0,
            ...(m.warn ? { tone: 'accent' as const } : {}),
            key,
          };
        }
        // The three version hints — Cargo, npm, Maven — draw identically, and deliberately: they
        // are the same offer about three ecosystems, and a reader who has learnt what the arrow
        // means in one manifest should not have to learn it again in the next.
        return {
          start: entry.hint.offset,
          // An arrow and the accent tone, because this one is an OFFER rather than a count: it
          // has to survive being glanced past, and a grey line above a line of code reads as a
          // comment. The word stays so the first one is unambiguous.
          title: `↑ ${entry.hint.latest} available`,
          actionable: true,
          tone: 'accent' as const,
          key,
        };
      }),
    );
  }

  $effect(() => {
    const path = activePath;
    if (!path || !isLspFileOf(path)) {
      // Not cleared for a manifest or a Java file: those buffers' lenses come from the effects
      // below, and clearing here would race them into an empty layer on every keystroke.
      if (
        !isCargoManifest(path) &&
        !isPackageManifest(path) &&
        !isPomFile(path) &&
        !isJavaFileOf(path) &&
        !isPatinaFileOf(path) &&
        !isHttpFile(path)
      ) {
        pushLenses([]);
      }
      return;
    }
    void lspState;
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void lspCodeLenses(path, src)
        .then((found) => {
          if (cancelled || activePath !== path) return;
          pushLenses(found.map((lens) => ({ kind: 'lsp' as const, lens })));
        })
        .catch(() => {});
    }, 600);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Version hints (Cargo.toml) ──────────────────────────────────────────────────
  //
  // "There is a newer release of this crate", above the dependency it is about.
  //
  // The longest debounce in the editor by some margin. Behind it is the crates.io index: cached on
  // disk with a TTL of a day, so in the steady state this is a file read, but on a cold cache it is
  // one small HTTP request per dependency. A dependency being one minor version behind does not
  // become more true by being checked while you type.
  //
  // Only what is *certainly* outdated is drawn — a pin, a range, a `path` or an inherited dependency
  // says nothing. See `requirement_admits` in `bennu-cargo` for why the test errs towards silence.
  $effect(() => {
    const path = activePath;
    if (!path || !isCargoManifest(path)) return;
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void cargoVersionHints(path, src)
        .then((hints) => {
          if (cancelled || activePath !== path) return;
          pushLenses(hints.map((hint) => ({ kind: 'version' as const, hint })));
        })
        .catch(() => {});
    }, 900);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Version hints (pom.xml) ─────────────────────────────────────────────────────
  //
  // The same offer as the Cargo one above, for the ecosystem where it was missing entirely: a Java
  // project could be told a dependency was missing from `~/.m2`, but never that a newer one exists
  // — the local repository can only ever know about versions somebody here has already adopted, so
  // by its measure a dependency nobody has updated is permanently current.
  //
  // Only what the pom itself pins: a `<version>` inherited from a parent or a BOM, or written as a
  // `${property}`, is left alone. See `maven_central.rs` for why.
  $effect(() => {
    const path = activePath;
    if (!path || !isPomFile(path)) return;
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    // The same long debounce, for the same reason: behind it is one request per dependency.
    const t = setFocusedTimeout(() => {
      void pomVersionHints(path, src)
        .then((hints) => {
          if (cancelled || activePath !== path) return;
          pushLenses(hints.map((hint) => ({ kind: 'pom-version' as const, hint })));
        })
        .catch(() => {});
    }, 900);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Known vulnerabilities (pom.xml) ─────────────────────────────────────────────
  //
  // A warning on the version a pom pins when OSV.dev knows of a vulnerability in it, naming the CVE
  // and the version that fixes it. Off by default (`[maven] advisories`): the backend answers `[]`
  // until the user agrees to send coordinates to a third party, so asking here costs one cheap call.
  //
  // Asynchronous by construction — a request can take seconds on a cold cache — and therefore kept
  // out of the pom's own diagnostics, which are synchronous and must not wait for the network. The
  // previous answer stays drawn while the next one is fetched, and is dropped on leaving the file:
  // a warning anchored to byte offsets of a buffer that is no longer there would land on whatever
  // sits at them now.
  function advisoryMessage(a: PomAdvisory): string {
    const n = a.advisories.length;
    const lines = a.advisories.slice(0, 4).map((v) => {
      const tag = v.cve ?? v.id;
      const sev = v.severity !== 'unknown' ? ` (${v.severity})` : '';
      const fix = v.fixed ? ` — fixed in ${v.fixed}` : '';
      return `${tag}${sev}${v.summary ? `: ${v.summary}` : ''}${fix}`;
    });
    const more = n > lines.length ? [`…and ${n - lines.length} more`] : [];
    return [`${a.coord} ${a.current} has ${n} known ${n === 1 ? 'vulnerability' : 'vulnerabilities'}`,
      ...lines, ...more].join('\n');
  }
  $effect(() => {
    const path = activePath;
    if (!path || !isPomFile(path)) { advisoryDiags = []; return; }
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void pomAdvisories(path, src)
        .then((found) => {
          if (cancelled || activePath !== path) return;
          advisoryDiags = found.map((a) => ({
            from: a.start,
            to: a.end,
            severity: 'warning' as const,
            code: 'maven-vulnerable-dependency',
            message: advisoryMessage(a),
          }));
        })
        .catch(() => {});
    }, 1200);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── package.json: run controls, and version hints ───────────────────────────────
  //
  // Two sources in one layer, because they belong on the same buffer and the layer is per-buffer:
  // the scripts arrive at once (a parse of the text, no network) and the hints arrive later (one
  // registry request per dependency, cached for a day). Pushed together on each pass so a slow
  // hints answer cannot wipe out the run controls that were already there — which is what
  // pushing them separately did, and it read as controls that flickered.
  //
  // The run controls are drawn from the BUFFER, so a script added a second ago has one before the
  // file is saved.
  let npmScripts = $state<NpmScript[]>([]);
  let npmManager = $state('npm');
  let npmHints = $state<NpmVersionHint[]>([]);

  $effect(() => {
    const path = activePath;
    if (!path || !isPackageManifest(path)) return;
    const src = projectStore.sourceOf(path);
    let cancelled = false;

    // Short: this is a parse of text the editor already has, and a run control that appears half a
    // second after you finish typing a script name looks broken.
    const scripts = setFocusedTimeout(() => {
      void npmManifest(path, src)
        .then((m) => {
          if (cancelled || activePath !== path) return;
          npmScripts = m.scripts;
          npmManager = m.package_manager;
        })
        .catch(() => {});
    }, 250);

    // Long, for the same reason the Cargo one is: behind it is a request per dependency. A package
    // being one minor version behind does not become more true by being checked while you type.
    const hints = setFocusedTimeout(() => {
      void npmVersionHints(path, src)
        .then((found) => {
          if (cancelled || activePath !== path) return;
          npmHints = found;
        })
        .catch(() => {});
    }, 900);

    return () => { cancelled = true; clearFocusedTimeout(scripts); clearFocusedTimeout(hints); };
  });

  // The two halves, merged. A `$effect` rather than a call at each arrival so the layer is written
  // once per change of either.
  $effect(() => {
    if (!isPackageManifest(activePath)) return;
    const manager = npmManager;
    pushLenses([
      ...npmScripts.map((script) => ({ kind: 'script' as const, script, manager })),
      ...npmHints.map((hint) => ({ kind: 'npm-version' as const, hint })),
    ]);
  });

  // Leaving a manifest drops what was read for it: the next one's scripts arrive a moment after it
  // opens, and showing the previous file's in the meantime is worse than showing none.
  $effect(() => {
    const path = activePath;
    if (isPackageManifest(path)) return;
    untrack(() => {
      npmScripts = [];
      npmHints = [];
    });
  });

  /**
   * A lens was pressed.
   *
   * Every lens rust-analyzer draws is a **client** command, so there is nothing to execute on the
   * server: `showReferences` arrives with the locations it counted already in its arguments, because
   * counting them meant querying them. So the first thing tried is reading that list — no request,
   * and exactly the places the lens promised.
   *
   * The fallbacks are in order of how much they assume. A single location is a jump, because a list
   * of one is a click for nothing. Several go to the usages popover, the same surface Alt+F7 fills.
   * A command carrying no locations at all is something else entirely (a runnable), so it is handed
   * to the server — and if the server does not own it either, the press says so rather than being
   * swallowed, which is the difference between a control that failed and one that looks broken.
   */
  /**
   * The `runnable` behind a rust-analyzer Run / Debug lens, or `null` for any other lens.
   *
   * Shaped defensively: the argument is whatever the server sent, and a version that changes the
   * payload should make the lens do nothing rather than launch `cargo undefined`. Only the cargo
   * kind is honoured — rust-analyzer can also emit a `shell` runnable, which is a different
   * program with a different working directory and not something to guess at.
   */
  function rustRunnableOf(lens: LspLens): {
    label: string;
    cargoArgs: string[];
    cargoExtraArgs: string[];
    executableArgs: string[];
    workspaceRoot: string;
  } | null {
    if (lens.command !== 'rust-analyzer.runSingle' && lens.command !== 'rust-analyzer.debugSingle') {
      return null;
    }
    const first = lens.arguments?.[0] as
      | { label?: unknown; kind?: unknown; args?: Record<string, unknown> }
      | undefined;
    const args = first?.args;
    if (!args || (typeof first?.kind === 'string' && first.kind !== 'cargo')) return null;
    const strings = (v: unknown): string[] =>
      Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
    const cargoArgs = strings(args.cargoArgs);
    if (cargoArgs.length === 0) return null;
    return {
      label: typeof first?.label === 'string' ? first.label : lens.title,
      cargoArgs,
      cargoExtraArgs: strings(args.cargoExtraArgs),
      executableArgs: strings(args.executableArgs),
      workspaceRoot: typeof args.workspaceRoot === 'string' ? args.workspaceRoot : '',
    };
  }

  async function onLensPress(key: number) {
    const entry = lenses[key];
    if (!entry) return;
    if (entry.kind === 'version') {
      updateDependencyVersion(entry.hint);
      return;
    }
    if (entry.kind === 'usages') {
      // The same surface Alt+F7 fills, at the declaration's own name — pressing a count asks for
      // the list it counted, which is the only thing the number leaves you wanting.
      const src = editorComp?.getValue() ?? '';
      void runFindUsages(
        src,
        entry.mark.start,
        editorComp?.coordsAtByteOffset(entry.mark.start) ?? null,
        entry.mark.name,
      );
      return;
    }
    if (entry.kind === 'http') {
      pressHttpLens(entry.lens);
      return;
    }
    if (entry.kind === 'pom-version') {
      if (!editorComp) return;
      // The span is the text BETWEEN the tags, already trimmed — see `version_span` in the pom
      // parser. Writing the element here would produce `<version><version>6.1.14</version>`.
      editorComp.replaceByteRange(entry.hint.start, entry.hint.end, entry.hint.latest);
      toastStore.show(`${entry.hint.coord} → ${entry.hint.latest}`, 'success');
      return;
    }
    if (entry.kind === 'npm-version') {
      if (!editorComp) return;
      // The bare version: this span is the string's CONTENTS, quotes excluded — see the variant's
      // comment. Writing a quoted value here would produce `""6.0.0""`.
      editorComp.replaceByteRange(entry.hint.start, entry.hint.end, entry.hint.latest);
      toastStore.show(`${entry.hint.name} → ${entry.hint.latest}`, 'success');
      return;
    }
    if (entry.kind === 'script') {
      const root = projectStore.project?.root;
      const file = activePath;
      if (!root || !file) return;
      void npmRunScript(root, file, entry.script.name)
        .then(() => bennuUiStore.showBottom('run'))
        .catch((e) => toastStore.show(`${entry.manager} ${entry.script.name}: ${e}`, 'error'));
      return;
    }
    const path = activePath;
    const lens = entry.lens;
    if (!path || !lens.command || !editorComp) return;

    // rust-analyzer's own ▶ Run / Debug. The server has already worked out the exact cargo
    // invocation — which package, which binary, which test and with `--exact` — so the runner is
    // handed those arguments **verbatim** rather than re-deriving them from the file. Re-deriving
    // is how the ▶ above a `#[test]` ends up running the whole suite.
    const runnable = rustRunnableOf(lens);
    if (runnable) {
      const root = projectStore.project?.root;
      if (!root) return;
      const [command, ...rest] = runnable.cargoArgs;
      // ⚠️ rust-analyzer ends a test runnable's `cargoArgs` with a bare `--`, because in its own
      // client the two lists are concatenated. Here the separator is added by the invocation
      // builder before `args`, so leaving this one in produces `cargo test … -- -- name --exact`
      // and the second `--` reaches the test harness as a filter that matches nothing: the ▶
      // above one test would run zero.
      while (rest.length && rest[rest.length - 1] === '--') rest.pop();
      bennuUiStore.showBottom('run');
      void bennuRunStore.runCargoCommand(
        root,
        {
          ...emptyCargoInvocation(command || 'run'),
          // Everything after the subcommand, as the server wrote it. `extra` is appended to the
          // argv untouched, which is exactly what "the flags rust-analyzer chose" needs.
          extra: [...rest, ...runnable.cargoExtraArgs],
          args: runnable.executableArgs,
        },
        runnable.label,
        { debug: lens.command === 'rust-analyzer.debugSingle', workingDir: runnable.workspaceRoot },
      );
      return;
    }

    const source = editorComp.getValue();
    const anchor = editorComp.coordsAtByteOffset(lens.start);
    const result = await lspLensLocations(path, source, lens.title, lens.arguments).catch(() => null);
    const hits = result?.usages ?? [];

    if (hits.length === 1) {
      const hit = hits[0];
      void openAt(hit.file, hit.line);
      return;
    }
    if (hits.length > 1) {
      bennuRefactorStore.startUsages(anchor, lens.title);
      bennuRefactorStore.setUsages(result?.target_label ?? lens.title, hits);
      return;
    }
    const ran = await lspExecuteCommand(path, lens.command, lens.arguments).catch(() => false);
    if (!ran) toastStore.show(`Nothing to show for “${lens.title}”`, 'info');
  }

  /**
   * Write the newer version into the manifest.
   *
   * Through CodeMirror, so it is one undo step and the buffer stays the authority — the alternative,
   * having the backend rewrite the file, would leave the open buffer disagreeing with the disk.
   *
   * The span the backend sent includes the quotes, so the replacement is a whole TOML value. Nothing
   * else is touched: a bare `"1.0.150"` becomes `"1.0.219"` and a `{ version = "…" }` keeps its table.
   * The lens list is left alone — the buffer changed, and the effect above is about to re-ask.
   */
  function updateDependencyVersion(hint: CargoVersionHint) {
    if (!editorComp) return;
    editorComp.replaceByteRange(hint.start, hint.end, `"${hint.latest}"`);
    toastStore.show(`${hint.name} → ${hint.latest}`, 'success');
  }

  // ── Occurrence highlighting ─────────────────────────────────────────────────────
  //
  // Where else the symbol under the caret appears. Keyed on the CARET, which makes it the most
  // frequently re-run effect in the editor — hence the shortest debounce that is still longer than a
  // keypress, and a request the backend gives a two-second timeout: a highlight that arrives after
  // the caret has moved on decorates the wrong thing, so late is worse than never.
  let highlightCaret = $state(0);
  $effect(() => {
    const path = activePath;
    const caret = highlightCaret;
    if (!path || !isLspFileOf(path)) {
      editorComp?.setDocumentHighlights([]);
      return;
    }
    const src = editorComp?.getValue() ?? '';
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void lspHighlights(path, src, caret)
        .then((spans) => {
          // Both guards matter: the tab may have changed, and the caret may have moved to a
          // position this answer says nothing about.
          if (cancelled || activePath !== path) return;
          editorComp?.setDocumentHighlights(spans);
        })
        .catch(() => {});
    }, 220);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Parameter hints ─────────────────────────────────────────────────────────────
  //
  // The signature of the call the caret is inside, in the strip above the line. Keyed on the caret
  // like occurrence highlighting, and for the same reason: what you want to know changes with every
  // comma. Both engines answer it — Bennu's resolver for Java, the language server for everything
  // else — into the same shared widget, so the two look and behave identically.
  //
  // On demand only (Ctrl+P): a strip that opens by itself whenever the caret rests on a call is in
  // the way more often than it helps, and it used to have no way out. Escape closes it, and so does
  // the caret leaving the call — it does not come back on its own when the caret returns.
  let parameterInfoOn = $state(false);

  /** Show the parameter info for the call at the caret, or close it when it is already up. */
  export function toggleParameterInfo() {
    parameterInfoOn = !parameterInfoOn;
  }

  /** Escape: close the parameter info if it is up; otherwise leave the key to whoever wants it. */
  function dismissParameterInfo(): boolean {
    if (!parameterInfoOn) return false;
    parameterInfoOn = false;
    return true;
  }

  // ── .http files: ▶ on every request, Ctrl+Enter on the caret, problems underlined ───────────────

  const httpFile = $derived(isHttpFile(activePath));

  /** The request under the caret is run. Returns false (the key is left alone) outside a .http file. */
  function runHttpAtCaret(): boolean {
    if (!httpFile || !activePath || !editorComp) return false;
    const line = editorComp.lineColOfByteOffset(editorComp.caretByteOffset())?.line ?? 1;
    void bennuHttp.run(activePath, editorComp.getValue(), line);
    return true;
  }

  $effect(() => {
    const path = activePath;
    if (!httpFile || !path) return;
    const text = projectStore.sourceOf(path);
    void bennuHttp.loadEnvs(path);
    // After a pause in typing: the outline for the gutter and the problems for the squiggles.
    const timer = setTimeout(() => void bennuHttp.refresh(path, text), 300);
    return () => clearTimeout(timer);
  });

  // ── Spring controllers: a call arrow on every mapped method ───────────────────────────────────

  let controllerCalls = $state<DetectedEndpoint[]>([]);
  $effect(() => {
    const path = activePath;
    const projectRoot = projectStore.project?.root;
    if (!path || !projectRoot || !isJavaFileOf(path)) { controllerCalls = []; return; }
    let current = true;
    void endpointsInFile(projectRoot, path).then((r) => { if (current) controllerCalls = r; }).catch(() => { if (current) controllerCalls = []; });
    return () => { current = false; };
  });
  const controllerMarks = $derived(
    controllerCalls.map((e) => ({ line: e.line, glyph: '⇢', tooltip: `Call ${(e.methods[0] ?? 'GET').toUpperCase()} ${e.path} — run it with Hirundo`, className: 'cm-run-gutter' })),
  );

  /** The request for an endpoint, as .http text, with a base URL to start from when no environment gives one. */
  async function controllerRequest(e: DetectedEndpoint, dirFile: string) {
    await bennuHttp.loadEnvs(dirFile);
    const hasBase = bennuHttp.envs.some((env) => env.vars.includes('baseUrl'));
    return endpointToHttpText(e, { baseUrl: hasBase ? undefined : 'http://localhost:8080' });
  }

  async function runControllerCall(e: DetectedEndpoint) {
    const projectRoot = projectStore.project?.root;
    if (!projectRoot) return;
    const dirFile = `${projectRoot}/controller-call.http`;
    const text = await controllerRequest(e, dirFile);
    await bennuHttp.run(dirFile, text, requestLineOf(text));
  }

  /** The request goes into `requests.http` at the project root — created if it is not there, else copied for you to paste. */
  async function generateControllerRequest(e: DetectedEndpoint) {
    const projectRoot = projectStore.project?.root;
    if (!projectRoot) return;
    const file = `${projectRoot.replace(/[\\/]+$/, '')}/requests.http`;
    const text = await controllerRequest(e, file);
    try {
      await createFileFromTemplate(projectRoot, file, `${NEW_HTTP_FILE.split('\n').slice(0, 2).join('\n')}\n\n${text}`);
      await projectStore.openFile(file);
    } catch {
      try { await navigator.clipboard.writeText(text); } catch { /* the toast says what to do */ }
      toastStore.show('requests.http already exists: the request is on your clipboard, paste it there.', 'info');
    }
  }

  /** The grey rows of a `.http` buffer: Run, the last answer, the uses of a variable. Rebuilt after a pause in typing and after each run. */
  $effect(() => {
    const path = activePath;
    if (!path || !isHttpFile(path)) return;
    const src = projectStore.sourceOf(path);
    const history = bennuHttp.history;
    void history.length; // a run adds an entry: that is what redraws the "last answer" row
    const lastAnswer = (title: string) => {
      const h = history.find((x) => x.file === path && x.name === title);
      return h ? `${h.status ?? 'failed'}${h.time_ms != null ? ` · ${h.time_ms} ms` : ''}` : null;
    };
    const endpoints = httpEndpoints;
    const h = bennuSettingsStore.http;
    // The view options first: pushing the lenses is a transaction, and it is what redraws the text with them.
    setHttpViewOptions({ tint: h.tint, urlColors: h.urlColors, resolvedUrl: h.resolvedUrl });
    const show = { run: h.lensRun, curl: h.lensCurl, controller: h.lensController, usages: h.lensUsages, answer: h.lensAnswer };
    const t = setTimeout(() => pushLenses(httpLenses(src, path, lastAnswer, endpoints, show).map((lens) => ({ kind: 'http' as const, lens }))), 250);
    return () => clearTimeout(t);
  });

  /** The project's Spring endpoints, so a request can name the handler that answers it. */
  let httpEndpoints = $state<DetectedEndpoint[]>([]);
  $effect(() => {
    const root = projectStore.project?.root;
    if (!root || !httpFile) { httpEndpoints = []; return; }
    let current = true;
    void endpointsDetected(root).then((r) => { if (current) httpEndpoints = r; }).catch(() => { if (current) httpEndpoints = []; });
    return () => { current = false; };
  });

  function pressHttpLens(lens: HttpLens) {
    const press = lens.press;
    if (!press || !activePath || !editorComp) return;
    if (press.kind === 'endpoint') {
      void openAt(press.file, press.line);
      return;
    }
    if (press.kind === 'curl') {
      const text = editorComp.getValue();
      const block = parseHttpBlocks(text).find((b) => b.request === press.line);
      if (!block) return;
      void navigator.clipboard.writeText(toCurl(text, block)).then(
        () => toastStore.show('Copied as cURL.', 'success'),
        () => toastStore.show('The clipboard is not available.', 'error'),
      );
      return;
    }
    if (press.kind === 'run') {
      void bennuHttp.run(activePath, editorComp.getValue(), press.line);
      return;
    }
    // The uses of a variable: one is a jump, several fill the same popover Alt+F7 does.
    if (press.hits.length === 1) {
      void openAt(activePath, press.hits[0].line, press.hits[0].col);
      return;
    }
    bennuRefactorStore.startUsages(editorComp.coordsAtByteOffset(press.at) ?? null, press.name);
    bennuRefactorStore.setUsages(press.name, press.hits);
  }

  /** The picker's choice becomes a request at the end of the open `.http` file, caret on it. */
  async function insertEndpointRequest(e: DetectedEndpoint) {
    bennuHttp.closeImport();
    const path = activePath;
    if (!path || !editorComp || !httpFile) return;
    const text = editorComp.getValue();
    await bennuHttp.loadEnvs(path);
    const needsBase = !bennuHttp.envs.some((env) => env.vars.includes('baseUrl')) && !/^\s*@baseUrl\s*=/m.test(text);
    const request = endpointToHttpText(e);
    const lead = text === '' || text.endsWith('\n\n') ? '' : text.endsWith('\n') ? '\n' : '\n\n';
    const end = new TextEncoder().encode(text).length;
    editorComp.replaceByteRange(end, end, lead + request);
    const baseLine = '@baseUrl = http://localhost:8080\n\n';
    if (needsBase) editorComp.replaceByteRange(0, 0, baseLine);
    const before = (text + lead).split('\n').length - 1;
    await openAt(path, before + requestLineOf(request) + (needsBase ? 2 : 0));
  }

  function showControllerMenu(call: DetectedEndpoint, event: MouseEvent) {
    const items: MenuItem[] = [
      { id: 'run', label: `Run ${(call.methods[0] ?? 'GET').toUpperCase()} ${call.path}` },
      { id: 'generate', label: 'Generate the request in a .http file' },
    ];
    bennuContextMenuStore.show(event.clientX, event.clientY, items, (id) => {
      if (id === 'run') void runControllerCall(call);
      else void generateControllerRequest(call);
    });
  }

  const httpGutterMarks = $derived(
    httpFile
      ? bennuHttp.outline.map((o) => ({ line: o.request_line, glyph: '▶', tooltip: `Run ${o.title} (Ctrl+Enter)`, className: 'cm-run-gutter' }))
      : [],
  );
  const httpDiags = $derived(httpFile ? bennuHttp.diagnostics : []);

  // The palette's "Run request at cursor": a tick the editor answers.
  let lastHttpTick = bennuHttp.runAtCaretTick;
  $effect(() => {
    const tick = bennuHttp.runAtCaretTick;
    if (tick === lastHttpTick) return;
    lastHttpTick = tick;
    untrack(() => { runHttpAtCaret(); });
  });

  const editorKeyBindings: KeyBinding[] = [
    { key: 'Mod-Enter', run: () => runHttpAtCaret() },
    { key: 'Mod-p', run: () => { toggleParameterInfo(); return true; } },
    { key: 'Escape', run: () => dismissParameterInfo() },
    // Ctrl+/ inside a query written as a text block comments with the query's own `--`; anything that
    // reaches Java around it falls through to the ordinary `//`.
    { key: 'Mod-/', run: (view: EditorView) => commentQueryLines(view) },
  ];

  function commentQueryLines(view: EditorView): boolean {
    if (!activePath || !isJavaFileOf(activePath)) return false;
    const range = view.state.selection.main;
    const edits = sqlCommentEdits(view.state.doc.toString(), 'java', range.from, range.to);
    if (!edits) return false;
    if (edits === 'hql') {
      // Handled, and nothing written: a `//` would be part of the query, and a `--` is read by Hibernate as two
      // minus signs — it is how a query ends up failing at start-up with "missing ')'".
      toastStore.show('HQL has no comments — Hibernate reads `--` as minus signs. Remove the lines, or write the query as native SQL.', 'warning');
      return true;
    }
    view.dispatch({ changes: edits.map((e) => ({ from: e.from, to: e.to, insert: e.insert })), userEvent: 'input.comment' });
    return true;
  }

  // Cleared eagerly on a caret that is not in a call, rather than waiting for the answer: leaving
  // the last signature up while you type the next statement is worse than a flicker, because it
  // reads as a claim about the line you are on now.
  $effect(() => {
    const path = activePath;
    const caret = highlightCaret;
    if (!parameterInfoOn || !path || (!isJavaFileOf(path) && !isLspFileOf(path))) {
      editorComp?.setSignatureHint(null);
      return;
    }
    const src = editorComp?.getValue() ?? '';
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      const fetch = isJavaFileOf(path)
        ? ipcSignatureHelp(path, src, caret).then(javaSignatureToHint)
        : lspSignatureHelp(path, src, caret).then(lspSignatureToHint);
      void fetch
        .then((hint) => {
          if (cancelled || activePath !== path) return;
          // Not inside a call (any more): the request is spent, so moving back in stays quiet.
          if (!hint) parameterInfoOn = false;
          editorComp?.setSignatureHint(hint);
        })
        .catch(() => {});
    }, 160);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  /** Bennu's own answer, which already carries a span per parameter. */
  function javaSignatureToHint(s: SignatureHelp | null) {
    if (!s) return null;
    return {
      label: s.label,
      params: s.params.map(([start, end]) => ({ start, end })),
      active: s.active,
      anchor: s.anchor,
      overload: s.overload ? { index: s.overload[0], count: s.overload[1] } : null,
    };
  }

  /**
   * A language server's answer, which marks only the ACTIVE parameter's span.
   *
   * The widget takes a span per parameter and an index, so the server's single span becomes a
   * one-element list with index 0 — the same thing said in the shape the widget speaks. Rebuilding
   * the other spans by searching the label for each parameter's text is what the previous,
   * never-wired version did, and it goes wrong the moment two parameters share a type.
   */
  function lspSignatureToHint(s: LspSignature | null) {
    if (!s) return null;
    const start = s.active_start ?? null;
    const end = s.active_end ?? null;
    const params = start !== null && end !== null ? [{ start, end }] : [];
    return {
      label: s.label,
      params,
      active: 0,
      // The server reports no anchor; the caret is inside the call, which is close enough to put
      // the strip over the right line.
      anchor: editorComp?.caretByteOffset() ?? 0,
      doc: s.doc ?? null,
      overload: null,
    };
  }

  // ── Inlay hints ─────────────────────────────────────────────────────────────────
  //
  // Argument names and inferred types, drawn between the code. Keyed on the DOCUMENT rather than
  // the caret — they annotate the file, not the position — with a longer debounce, because a hint
  // that is one keystroke stale is invisible while a request per keystroke is not.
  //
  // Off unless the setting is on, and cleared when it is turned off, so the toggle is immediate
  // rather than effective from the next edit.
  $effect(() => {
    const path = activePath;
    const revision = docRevision;
    const on = bennuSettingsStore.inlayHints;
    // A library's parameter names come from its source, which can arrive mid-session: a
    // "Download sources" that lands makes names knowable in every file that calls that artifact,
    // and without this dependency they would appear only after the next keystroke in each one.
    const sources = decompiledStore.sourcesRevision;
    if (!path || !on || !isJavaFileOf(path)) {
      editorComp?.setInlayHints([]);
      return;
    }
    void revision;
    void sources;
    const src = editorComp?.getValue() ?? '';
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void ipcInlayHints(path, src)
        .then((hints) => {
          if (cancelled || activePath !== path) return;
          editorComp?.setInlayHints(hints);
        })
        .catch(() => {});
    }, 400);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Profiler hints ──────────────────────────────────────────────────────────────
  //
  // What the profiler measured, drawn on the method it belongs to ("38% CPU · 120 ms self") with a
  // heat bar in the gutter. The declarations are read from the LIVE buffer and matched to the
  // recording by qualified name, so the hints follow the code while it is edited; a buffer changed
  // since the recording is flagged stale and drawn dimmed rather than silently trusted.
  //
  // Debounced like the other document-keyed layers, and silent when there is nothing to show: no
  // recording means no request at all.
  let profilerMarks = $state<HeatMark[]>([]);
  $effect(() => {
    const path = activePath;
    const revision = docRevision;
    const on = bennuSettingsStore.profilerHints;
    void bennuProfilerStore.metricsEpoch;
    // The colours are the project's thresholds, so a change to them redraws the marks.
    const thresholds = bennuProfilerStore.thresholds;
    if (on) bennuProfilerStore.ensureLoaded();
    if (!path || !on || !bennuProfilerStore.hasRecordings || !/\.(java|[cm]?[jt]sx?|vue|svelte|rs)$/i.test(path)) {
      profilerMarks = [];
      return;
    }
    void revision;
    const src = editorComp?.getValue() ?? '';
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void bennuProfilerStore.metricsFor(path, src).then((fm) => {
        if (cancelled || activePath !== path) return;
        if (fm && projectStore.editedAt(path) > fm.created_ms) fm = { ...fm, stale: true };
        profilerMarks = heatMarks(fm, true, thresholds);
      });
    }, 700);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Usage counts, and what nothing reaches ──────────────────────────────────────
  //
  // How many places use each declaration, drawn above it, and the name of one nothing reaches drawn
  // faint. Both from one answer, because they are one fact: the count IS the information, and
  // "unused" is what a count of zero means when it is safe to believe it.
  //
  // Keyed on the DOCUMENT, like the inlay hints, and on the index revision as well — this reads the
  // whole-project reference index, so a count is wrong until the index has caught up with the file
  // that changed. That dependency is what makes a method you have just stopped calling go grey
  // without the file it is declared in being touched.
  //
  // The debounce is the longest of the three pushed layers on purpose: a count that is one keystroke
  // stale is invisible, and asking for it per keystroke would walk the index per keystroke.
  $effect(() => {
    const path = activePath;
    const revision = docRevision;
    const on = bennuSettingsStore.usageCounts;
    const indexed = bennuIndexStore.buildRevision;
    // A `.ptn` file gets the same rows from the Patina package — and, for a function, its static gas estimate as the row's note.
    const countable = !!path && (isJavaFileOf(path) || isPatinaFileOf(path));
    if (!path || !on || !countable) {
      // Only the unused layer is cleared here. The lens layer belongs to whichever effect owns this
      // buffer, and clearing it for a `Cargo.toml` because Java has nothing to say would wipe the
      // version hints that effect had just pushed.
      editorComp?.setUnusedRanges([]);
      if (isJavaFileOf(path) || isPatinaFileOf(path)) pushLenses([]);
      return;
    }
    void revision;
    void indexed;
    const src = editorComp?.getValue() ?? '';
    // A library source view is under no project: its uses are in the index of the project it was
    // opened from, which the backend needs to be told (see `libraryOrigin`).
    const origin = libraryOrigin();
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void ipcUsageCounts(path, src, origin)
        .then((marks) => {
          if (cancelled || activePath !== path) return;
          pushLenses(marks.map((mark) => ({ kind: 'usages' as const, mark })));
          editorComp?.setUnusedRanges(marks.filter((m) => m.unused));
        })
        .catch(() => {});
    }, 600);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Expand / shrink selection ───────────────────────────────────────────────────
  //
  // The server answers with the WHOLE chain from the token under the caret out to the file, so
  // expanding walks a list already in hand and shrinking walks back down it. One request per run,
  // not one per keypress — which is the difference between this feeling instant and feeling remote.
  //
  // The chain is dropped as soon as the buffer changes or the caret is moved by anything other than
  // an expand: it describes a document state, and applying a stale link would select the wrong text.
  let selectionChain: [number, number][] = [];
  let selectionDepth = 0;
  /** Set while a chain step is dispatching, so the caret listener does not read its own selection
   *  change as the user moving away and discard the chain. */
  let steppingSelection = false;

  function forgetSelectionChain() {
    selectionChain = [];
    selectionDepth = 0;
  }

  /** Grow or shrink the selection by one syntactic step. Returns false when there is nothing to do,
   *  so the key can fall through. */
  async function stepSelection(direction: 1 | -1): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || !isLspFileOf(path)) return false;

    if (selectionChain.length === 0) {
      if (direction < 0) return false; // nothing to shrink back to
      const src = editorComp.getValue();
      const chain = await lspSelectionRanges(path, src, editorComp.caretByteOffset()).catch(
        () => [] as [number, number][],
      );
      if (chain.length === 0 || activePath !== path) return false;
      selectionChain = chain;
      // The first link is the token the caret is in. Selecting it IS the first expansion, so the
      // depth starts below it and the step below moves onto it.
      selectionDepth = -1;
    }

    const next = selectionDepth + direction;
    if (next < 0) {
      // Shrunk past the innermost link: the run is over and the caret keeps what it has.
      forgetSelectionChain();
      return false;
    }
    if (next >= selectionChain.length) return false;

    selectionDepth = next;
    const [start, end] = selectionChain[next];
    steppingSelection = true;
    editorComp.setSelectionBytes(start, end);
    // Cleared after the dispatch has been observed, not synchronously: the selection listener runs
    // from CodeMirror's update cycle, which is a microtask away.
    setTimeout(() => { steppingSelection = false; }, 0);
    return true;
  }

  // ── Server-initiated edits (`workspace/applyEdit`) ──────────────────────────────
  //
  // Some refactorings are delivered this way: the server computes the edit only when its command
  // runs, then asks the client to apply it. Applied through CodeMirror like every other edit, so
  // it lands in the undo history — the backend never writes a buffer.
  $effect(() => {
    const detachEdit = bennuLspStore.onServerEdit((edits, fileOps) => {
      if (fileOps.length) {
        // Bennu edits buffers; it does not create, move or delete files for a server. Saying so
        // is the point: a silently half-applied refactoring leaves a project that does not build
        // with nothing on screen to explain why.
        toastStore.show(
          `This refactoring also needs: ${fileOps.join(', ')} — do it yourself and re-run`,
          'warning',
        );
      }
      if (!edits.length) return;
      void applyServerEdits(edits);
    });
    const detachMessage = bennuLspStore.onServerMessage((level, text) => {
      toastStore.show(text, level === 'error' ? 'error' : level === 'warning' ? 'warning' : 'info');
    });
    return () => { detachEdit(); detachMessage(); };
  });

  /** Apply a server's edits and say so when some file would not take them.
   *
   *  The splicing itself lives in the project store (`applyEdits`) — a file rename's implied edits
   *  were the third caller of the same six lines, and the step they all need is "read what is there
   *  now, splice byte spans, write it back through the save guard". */
  async function applyServerEdits(edits: SourceEdit[]) {
    const failed = await projectStore.applyEdits(edits);
    if (failed) {
      toastStore.show(`Could not apply the change in ${failed} file(s)`, 'error');
    }
  }

  // ── Framework syntax marks (Spring `${…}` / `#{…}` / `{pathVar}`) ────────────────
  // A property placeholder inside a Java string literal is, to the Java grammar, one
  // undifferentiated string — which is exactly why a typo in it is invisible. These marks
  // colour the parts the framework actually reads: the key, the default, the SpEL bean
  // reference, the path variable. Debounced with the buffer, and byte→UTF-16 mapped
  // because the backend speaks bytes and the editor speaks code units.
  let springMarks = $state<{ from: number; to: number; className: string }[]>([]);
  /**
   * The spans where a framework annotation names a **type as a string** — a
   * `@ConditionalOnClass(name = "…")`.
   *
   * Kept beside the marks rather than read back out of them, because they answer a different
   * question: the marks are a colour, this is where Ctrl+B has somewhere to go. The backend
   * decides what counts (`spring::class_ref`), so the editor never has to guess whether a string
   * holds a class name — it follows what was coloured.
   *
   * The go-to needs it because the framework extension cannot answer for a LIBRARY class: its
   * target is a file and an offset, and a class inside a jar has neither. From the span the editor
   * reaches the same decompiled view every other library go-to uses.
   */
  let classRefSpans = $state<{ from: number; to: number; fqcn: string }[]>([]);
  let springGutter = $state<ExtGutterMark[]>([]);
  /** What the active frameworks offer to write into this buffer — the toolbar's contents.
   *  Contributed rather than enumerated here: whether this file is an entity or a repository is
   *  a question about Java, and it is answered on the same debounce as the marks, off the LIVE
   *  buffer, so a class you have just annotated grows its buttons without waiting for a
   *  reindex. */
  let fwActions = $state<ExtAction[]>([]);
  // The environment-override card, when the right-click menu asked for one. Local to the
  // editor because that menu is the only thing that opens it.
  let envVarView = $state<EnvVarView | null>(null);
  $effect(() => {
    const path = activePath;
    // Java / JSP / XML, plus the Spring property files — those carry no diagnostics but do
    // carry the gutter's usage counts, which is the whole point of opening one.
    const wantsFramework =
      !!path
      && (supportsDiagnostics(path)
        || /(^|[\\/])(application|bootstrap)[^\\/]*\.(ya?ml|properties)$/i.test(path)
        // A fulcrum translation bundle. TOML has one opinion about `'$red.bold{{n}} left'` — it is a
        // string — which is exactly why a mistake inside it survives review, and the marks below are
        // what make its structure visible. Asked for on every bundle, panel open or not: the
        // colouring is not a feature of the panel.
        || isI18nBundle(path)
        // A Rust source. Named explicitly rather than left to `supportsDiagnostics`, which only
        // admits a `.rs` once a language server has claimed it: the ECS gutter marks are Bennu's
        // own and must not blink out because rust-analyzer is absent, misconfigured or still
        // starting.
        || isRustFileOf(path));
    if (!path || !wantsFramework) {
      springMarks = []; classRefSpans = []; springGutter = []; fwActions = []; return;
    }
    const src = projectStore.sourceOf(path);
    void bennuIndexStore.buildRevision; // new beans / new keys after a rebuild
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void extHighlights(path, src)
        .then((hs) => {
          if (cancelled) return;
          springMarks = toSpringMarks(src, hs);
          classRefSpans = toClassRefSpans(src, hs);
        })
        // No framework on this project (or an older backend) — no marks, no noise.
        .catch(() => { if (!cancelled) { springMarks = []; classRefSpans = []; } });
      void extGutter(path, src)
        .then((gs) => { if (!cancelled) springGutter = gs; })
        .catch(() => { if (!cancelled) springGutter = []; });
      void extActions(path, src)
        .then((as) => { if (!cancelled) fwActions = as; })
        // Keep the buttons that were there. A failed call means "I don't know", not "this file
        // has nothing" — and blanking on it is how a backend that is merely busy reads as an
        // editor whose toolbar has broken. The marks above do clear, because a stale squiggle
        // sits at an offset the buffer may no longer have; a button carries no offset.
        .catch(() => {});
    }, 220);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  /*
   * ── The i18n panel, both directions ───────────────────────────────────────────────────────────
   *
   * The panel is a tool window on the right and has no handle on this component, so the store between
   * them carries traffic each way — see `bennuI18nStore` for why an *intent* travels rather than a
   * computed edit.
   */

  /** Feed the panel: the value under the caret, re-read on every move and every keystroke. */
  $effect(() => {
    const path = activePath;
    // Only while the panel is open. The markup COLOURING above is unconditional; this is the panel's
    // own data, and asking for it with nothing on screen would be a round trip per keystroke for
    // nobody.
    if (bennuUiStore.rightPanel !== 'i18n' || !path || !isI18nBundle(path)) {
      bennuI18nStore.reset();
      return;
    }
    // Both dependencies are the point: the caret moving means a different translation, the buffer
    // changing means the same one says something else. `sourceOf` is the tracked one — reading the
    // document off the component would not re-run this on a keystroke.
    void caretLine;
    void caretCol;
    void projectStore.sourceOf(path);
    void bennuIndexStore.buildRevision; // a new stylesheet / a new sibling language after a scan
    void bennuI18nStore.retry; // a rescan changed the project's capabilities, not the buffer
    if (!editorComp) return;
    // The text and the offset must come from the SAME document. `caretByteOffset()` measures against
    // the editor's own, so the text has to be the editor's own too — the store's copy is updated from
    // `oninput` and is a tick behind mid-keystroke, which is exactly when this runs. A value's span is
    // a few bytes wide, so a few bytes of drift is the difference between finding it and finding
    // nothing.
    bennuI18nStore.track(path, editorComp.getValue(), editorComp.caretByteOffset());
  });

  /**
   * Write what the panel's toolbar asked for.
   *
   * The selection is read HERE, at the moment the button was pressed, and clamped into the value —
   * without the clamp a selection spanning the closing quote would write `$bold{` inside the string
   * and `}` outside it, producing a file TOML can no longer parse from one click on a button whose
   * job is to be safe.
   */
  $effect(() => {
    const req = bennuI18nStore.request;
    if (!req) return;
    // Untracked: this reads the view and the buffer to compute an edit, and every one of those reads
    // would otherwise re-run the effect on the change the edit itself causes.
    untrack(() => {
      const view = bennuI18nStore.view;
      const base = view?.content_start;
      if (!editorComp || !view || base == null) { bennuI18nStore.consume(); return; }

      const raw = editorComp.selectionByteRange();
      const valueEnd = base + new TextEncoder().encode(view.raw).length;
      const start = Math.min(Math.max(raw.start, base), valueEnd);
      const end = Math.min(Math.max(raw.end, start), valueEnd);
      // A caret outside the value entirely (the panel was open, then the caret moved to the key)
      // collapses to a clamped point, which is still inside the value — so the construct lands in the
      // text rather than being written nowhere.
      const text = start === raw.start && end === raw.end ? editorComp.getSelectionText() : '';

      const edit = markupEdit(req.insert, { start, end, text });
      if (edit) {
        editorComp.replaceByteRange(edit.start, edit.end, edit.text);
        editorComp.setSelectionBytes(edit.selectStart, edit.selectEnd);
        editorComp.focus();
      }
      bennuI18nStore.consume();
    });
  });

  /** Every key above the caret in a YAML or `.properties` file — the status bar's trail. Recomputed from
   *  the live text on each caret move; a configuration file is small enough that this is cheaper than
   *  keeping a parse in step. */
  const configCrumbs = $derived.by(() => {
    const path = activePath;
    if (!path) return [];
    const lower = path.toLowerCase();
    const yaml = lower.endsWith('.yml') || lower.endsWith('.yaml');
    if (!yaml && !lower.endsWith('.properties')) return [];
    const lines = projectStore.sourceOf(path).split(/\r?\n/);
    const segments = yaml ? yamlPath(lines, caretLine) : propertiesPath(lines, caretLine);
    return segments.map((s) => ({ label: s.label, value: s.line }));
  });

  /** Glyph per gutter-mark kind. Text, not an icon set: the shared editor draws whatever
   *  string it is given, so a new kind costs a character here and nothing anywhere else. */
  const GUTTER_GLYPHS: Record<string, string> = {
    // Same scheme as entity ⇄ repository: a letter naming where the click goes. On a bean `I` goes to
    // where it is injected, on an injection point `B` goes to the bean that satisfies it.
    bean: 'I',
    inject: 'B',
    // The same `B`, for an injection only a dependency can satisfy (an allowlisted artifact, Spring Boot's
    // auto-configuration): drawn in another colour and dashed, because it says what Spring MAY register.
    'inject-library': 'B',
    endpoint: '»',   // » a route enters here
    // A letter badge naming where the click goes, not what this is: on an entity `R` takes you to
    // its repository, on a repository `E` to its entity. A box-drawing glyph at 10px meant nothing
    // to anyone who had not read the tooltip, and was too small to hit.
    entity: 'R',
    repository: 'E',
    // The ECS declarations. Distinct glyphs rather than one for all four, because the question a
    // mark answers is different for each: a component is data on an entity, a resource is a
    // singleton, an event is a buffer, a bundle is a recipe.
    component: '◈',  // ◈ a component — points at the systems that read and write it
    resource: '▣',   // ▣ a resource — points at the systems that read and write it
    message: '✉',    // ✉ a buffered message — points at its readers and writers
    event: '✳',      // ✳ an observer event — points at the observers that handle it
    bundle: '▦',     // ▦ a bundle — points at what it inserts
    states: '⬡',     // ⬡ a States enum
  };

  const springGutterMarks = $derived(
    springGutter.map((g) => ({
      line: g.line,
      // For a usage mark the COUNT is the glyph: beside a property key, `2` says more in one
      // character than any icon could, and an unmarked line is the signal that nothing reads it.
      glyph: g.kind === 'usage' ? String(g.targets.length) : (GUTTER_GLYPHS[g.kind] ?? '•'),
      tooltip: g.targets.length > 0 ? `${g.tooltip} — click to open` : g.tooltip,
      className: `cm-fw-gutter cm-fw-gutter-${g.kind}`,
    })),
  );

  // ── The ▶ beside a `main` ────────────────────────────────────────────────────
  //
  // IntelliJ's green arrow, and the reason it is worth copying is not that it saves a menu: it is
  // that it says *this class is a way in*. On a legacy project with four modules and eleven
  // entry points, which file starts the thing is a question people answer by grepping.
  //
  // Two facts have to meet, and they come from different places on purpose. WHICH line is a
  // question about the buffer in front of you — including the one you are typing right now, which
  // no index has seen. WHAT to run is a question about the project, and it is answered by the
  // backend's own entry-point scan (`bennuMainClassStore`), so the class that gets launched is the
  // one the compiler will agree exists rather than a name assembled out of a `package` line that
  // may be wrong. No entry, no arrow — a ▶ that fails when pressed is worse than none.

  /** `public static void main(String[] args)`, in any of its spellings. */
  const MAIN_METHOD = /^[^\S\r\n]*(?:public\s+)?(?:static\s+final\s+|final\s+static\s+|static\s+)void\s+main\s*\(\s*(?:final\s+)?String\s*(?:\[\s*\]|\.{3})/;

  /** The entry points the backend found in THIS file. Loaded once per project (the store caches
   *  and joins concurrent callers), and only for a Java project — a Cargo one has no such scan. */
  const fileEntryPoints = $derived.by(() => {
    const root = projectStore.project?.root;
    const path = activePath;
    if (!root || !path || projectStore.isCargo || !isJavaFile) return [];
    const here = path.replace(/\\/g, '/');
    return bennuMainClassStore.forRoot(root).filter((e) => e.source_file === here);
  });

  $effect(() => {
    const root = projectStore.project?.root;
    if (!root || projectStore.isCargo || !isJavaFile) return;
    // Cached per project: this is a no-op after the first Java file of the session.
    void bennuMainClassStore.load(root);
  });

  /** The 1-based lines of this buffer that declare a `main`. Read off the live text, so the
   *  arrow appears with the method rather than after the next index build. */
  const mainLines = $derived.by(() => {
    if (!activePath || fileEntryPoints.length === 0) return [] as number[];
    const out: number[] = [];
    const lines = projectStore.sourceOf(activePath).split('\n');
    for (let i = 0; i < lines.length; i++) if (MAIN_METHOD.test(lines[i])) out.push(i + 1);
    return out;
  });

  /**
   * A script is runnable as a whole, so its arrow goes on its first meaningful line — the shebang
   * when it has one, because that line IS the statement "this file is a program", and line 1
   * otherwise.
   *
   * Nothing is checked about the machine here. A `.bat` on a Mac still gets an arrow, and pressing
   * it prints the reason in the console: a greyed-out control teaches nothing, and the refusal
   * names the interpreter and where it was looked for.
   */
  const scriptRunLine = $derived.by(() => {
    if (!activePath || !isRunnableScript(activePath)) return 0;
    const first = projectStore.sourceOf(activePath).split('\n', 1)[0] ?? '';
    return first.startsWith('#!') ? 1 : 1;
  });

  // ── The test arrows ──────────────────────────────────────────────────────────
  //
  // A ▶ beside every test class and every test case in the open file — the affordance you reach
  // for first, and the one Bennu had nowhere except a shortcut you had to know about
  // (Ctrl+Shift+F10) and a panel you had to open.
  //
  // Deliberately NOT a second glyph for Debug. The column is already shared by the run arrow and
  // the framework marks, and a test file would grow two icons per method — twice the width for a
  // choice that is made once in twenty presses. The arrow opens the same Run/Debug menu the entry
  // point's arrow already opens, so it is one vocabulary rather than a new gesture.
  //
  // Discovered from the file on DISK, which is what `bennu_discover_tests` reads and what Maven
  // would run: an arrow beside a `@Test` you have typed but not saved would offer to run something
  // the runner cannot see. Re-asked on the document revision, debounced with the other per-file
  // work, so it catches up a moment after a save.
  let fileTests = $state<DiscoveredTest[]>([]);
  $effect(() => {
    const path = activePath;
    const root = projectStore.project?.root;
    void docRevision;
    if (!path || !root || !isJavaFileOf(path)) {
      fileTests = [];
      return;
    }
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void ipcDiscoverTests(root, { file: path })
        .then((found) => {
          if (!cancelled && activePath === path) fileTests = found;
        })
        .catch(() => {});
    }, 400);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  /** What a test arrow on a given line runs. */
  type TestTarget = { selector: string; method?: string; label: string; disabled: boolean };

  /** Line → what its arrow runs. A class line runs the class, a case line runs the case. */
  const testTargets = $derived.by(() => {
    const out = new Map<number, TestTarget>();
    for (const t of fileTests) {
      const simple = t.selector.split('$').pop() ?? t.selector;
      // An abstract base holds shared cases and cannot be instantiated — Surefire would refuse it,
      // so there is nothing to press. Its METHODS are not offered either: they run as part of
      // whatever concrete class inherits them, which is a different class from this file.
      // A suite, or the outer class of @Nested tests, has no case of its own but still runs the ones below it.
      if (!t.is_abstract && (t.methods.length > 0 || t.container)) {
        out.set(t.line, { selector: t.selector, label: simple, disabled: t.disabled });
        for (const m of t.methods) {
          out.set(m.line, {
            selector: t.selector,
            method: m.name,
            label: `${simple}.${m.name}`,
            disabled: t.disabled || m.disabled,
          });
        }
      }
    }
    return out;
  });

  const testGutterMarks = $derived(
    [...testTargets.entries()].map(([line, target]) => ({
      line,
      glyph: '▶',
      // A disabled test still gets an arrow, and the tooltip says why pressing it is unusual:
      // Surefire runs what it is told and reports it skipped, which is occasionally exactly what
      // you want to confirm. An arrow that vanished would look like the test had.
      tooltip: target.disabled ? `Run ${target.label} (disabled — will report as skipped)` : `Run ${target.label}`,
      className: 'cm-run-gutter',
    })),
  );

  // Le prove di una mod `.ptn`: un ▶ sull'attributo `#[test]`, che lancia quella prova col binario `patina-test` e ne mostra
  // l'esito nel pannello dei test (adattatore sugli eventi di Cargo). Dal testo del buffer, non dal disco: il banco rilegge i file
  // al lancio, quindi una prova non salvata non gira — salvare e' gia' il gesto prima di premere.
  const patinaTestMarksHere = $derived.by(() => {
    if (!activePath || !isPatinaFileOf(activePath) || !patinaModDirOf(activePath)) return [] as PatinaTestMark[];
    return patinaTestMarks(projectStore.sourceOf(activePath));
  });
  const patinaGutterMarks = $derived(
    patinaTestMarksHere.map((m) => ({ line: m.line, glyph: '▶', tooltip: `Run ${m.name}`, className: 'cm-run-gutter' })),
  );

  const runGutterMarks = $derived(
    scriptRunLine
      ? [{
          line: scriptRunLine,
          glyph: '▶',
          tooltip: `Run ${activePath?.split(/[\\/]/).pop() ?? 'this script'}`,
          className: 'cm-run-gutter',
        }]
      : mainLines.map((line) => ({
          line,
          glyph: '▶',
          tooltip: fileEntryPoints[0]?.spring_boot
            ? `Run ${fileEntryPoints[0].fqcn} (Spring Boot)`
            : `Run ${fileEntryPoints[0]?.fqcn ?? 'this class'}`,
          className: 'cm-run-gutter',
        })),
  );

  /**
   * The two gutters are one column, so they are merged here — the run arrow first, because a line
   * that is both an entry point and a framework mark is a line you press to RUN. Nothing in the
   * project marks a `main` line today; the order is stated so that the day something does, the
   * answer is decided rather than incidental.
   */
  /** The lines the ▶ owns — a script's one line, every `main`, and every test in a Java file. */
  const runLines = $derived([...runGutterMarks, ...testGutterMarks].map((m) => m.line));

  // Git Blame margin (Corvus supplies the data, by path — see the store). The fetch follows the
  // active file; the column draws nothing until the margin is toggled on.
  $effect(() => { bennuBlameStore.ensure(activePath); });
  const blameAnnotations = $derived(bennuBlameStore.annotationsFor(activePath));
  $effect(() => {
    const reason = bennuBlameStore.noneReason(activePath);
    if (reason) toastStore.show('No Git Blame for this file: ' + reason, 'info');
  });

  // Change gutter: lines that differ from HEAD. The diff is asked of Corvus a moment after typing
  // stops, and not at all when the setting is off or the project is not in a repository. The git
  // status summary is read so a commit or checkout elsewhere re-diffs against the new HEAD.
  $effect(() => {
    void bennuGitStatusStore.summary;
    bennuChangeMarkersStore.request(activePath, activePath ? projectStore.sourceOf(activePath) : '');
  });
  const changeHunks = $derived(bennuChangeMarkersStore.hunksFor(activePath));

  let changePopup = $state<{ block: ChangeBlock; x: number; y: number } | null>(null);
  /** What the block's lines say now — the right-hand side of the popup's diff. */
  const changePopupNewText = $derived.by(() => {
    const p = changePopup;
    if (!p || p.block.hunk.kind === 'removed') return '';
    return (activePath ? projectStore.sourceOf(activePath) : '').split('\n').slice(p.block.fromLine - 1, p.block.toLine).join('\n');
  });

  function openChangePopup(block: ChangeBlock, event: MouseEvent) {
    changePopup = { block, x: event.clientX, y: event.clientY };
  }

  /** Put the block back as HEAD has it. For an added block that means removing its lines. */
  function revertChangeBlock() {
    const p = changePopup;
    if (!p) return;
    const { hunk, fromLine, toLine } = p.block;
    if (hunk.kind === 'removed') editorComp?.replaceLines(fromLine, fromLine - 1, hunk.old_text);
    else editorComp?.replaceLines(fromLine, toLine, hunk.old_text);
    changePopup = null;
  }

  /** Jump to the change after (`+1`) or before (`-1`) the caret line, wrapping round. Also what the
   *  popup's arrows do, and what the palette's Next / Previous change call. */
  export function gotoChange(direction: 1 | -1, fromLine?: number) {
    const blocks = editorComp?.changeBlocks() ?? [];
    if (blocks.length === 0) return;
    const here = fromLine ?? caretLine;
    const ahead = direction === 1
      ? blocks.find((b) => b.fromLine > here) ?? blocks[0]
      : [...blocks].reverse().find((b) => b.fromLine < here) ?? blocks[blocks.length - 1];
    editorComp?.scrollToLineCol(ahead.fromLine, 1);
    if (changePopup) changePopup = { block: ahead, x: changePopup.x, y: changePopup.y };
  }

  // ── The ✦ on a comment ────────────────────────────────────────────────────────
  //
  // A button on every doc comment — and, under the caret, on a declaration that has none — that opens
  // the ways the assistant can help with it. The request carries the file, the lines and the
  // declaration, so nobody types a class and a method name into a chat. Java and Rust only: the two
  // languages with a doc-comment convention the assistant is told.
  const docLanguage = $derived(docLanguageOf(activePath));
  const docTargetList = $derived.by<DocTarget[]>(() => {
    if (!docLanguage || !activePath || isDecompiledView) return [];
    return docTargets(projectStore.sourceOf(activePath), docLanguage, caretLine);
  });
  // The assistant's chip: a small button by the caret, only while it has something to offer — the caret is
  // inside a doc comment, or text is selected. It is not in the gutter, where it competed with the run,
  // test and bean marks and was missing whenever one of them took the line.
  const chipComment = $derived(
    docTargetList.find((t) => t.kind === 'comment' && caretLine >= t.line && caretLine <= t.endLine) ?? null,
  );
  let chipTick = $state(0);
  // `top` is where the chip goes, in viewport pixels: on its own row above the caret's, never on the text
  // of the line — or below it when the caret is on the editor's first rows, where above would be the tab
  // strip and the breadcrumb (the chip is `position: fixed`, so nothing clips it to the editor).
  let askChip = $state<{ x: number; top: number } | null>(null);
  let editorWrapEl = $state<HTMLElement | undefined>();
  const ASK_CHIP_HEIGHT = 20;
  const ASK_CHIP_GAP = 6;
  $effect(() => {
    const on = bennuSettingsStore.askChip && !!activePath && !isDecompiledView && !isMarkdownTab
      && (chipComment !== null || selectionStartLine !== null);
    void caretLine; void chipTick;
    if (!on) { askChip = null; return; }
    const at = editorComp?.coordsAtCaret();
    const box = editorWrapEl?.getBoundingClientRect();
    // A caret scrolled out of the editor has no chip: it would float over whatever is above or below.
    if (!at || !box || at.y <= box.top || at.top >= box.bottom) { askChip = null; return; }
    const above = at.top - ASK_CHIP_HEIGHT - ASK_CHIP_GAP;
    askChip = { x: at.x, top: above >= box.top + 4 ? above : at.y + ASK_CHIP_GAP };
  });
  // Scrolling moves the caret on screen without moving it in the text: look again.
  $effect(() => {
    const again = () => { chipTick++; };
    window.addEventListener('scroll', again, true);
    return () => window.removeEventListener('scroll', again, true);
  });

  function onChipClick(event: MouseEvent) {
    if (chipComment) onDocGutterClick(chipComment, event);
    else showAssistantMenu(event.clientX, event.clientY + 14);
  }

  /** Where the actions of a doc comment open: just above the comment's first line, wherever it was pressed. */
  function commentAnchor(target: DocTarget, fallback: MouseEvent): { x: number; y: number; above: boolean } {
    const at = editorComp?.coordsAtLine(target.line);
    // The comment's own first line is off-screen above: open below the pointer as any menu would.
    return at ? { x: at.x, y: at.top, above: true } : { x: fallback.clientX, y: fallback.clientY, above: false };
  }

  /** What the assistant is being asked about, read from the editor now. */
  function assistantContext(): ActionContext | null {
    const file = activePath;
    if (!file) return null;
    const source = projectStore.sourceOf(file);
    const sel = editorComp?.selectionRange();
    const selection = sel && !sel.empty ? source.slice(sel.from, sel.to) : null;
    const fromLine = sel && !sel.empty ? lineOfOffset(source, sel.from) : caretLine;
    const toLine = sel && !sel.empty ? lineOfOffset(source, sel.to) : caretLine;
    const root = projectStore.project?.root;
    const shown = root && file.startsWith(root) ? file.slice(root.length).replace(/^[\\/]+/, '').replace(/\\/g, '/') : file;
    const problems = bennuDiagnosticsStore.activeFileDiagnostics
      .filter((d) => d.severity === 'error' || d.severity === 'warning')
      .filter((d) => lineOfByte(source, d.start) <= toLine && lineOfByte(source, Math.max(d.start, d.end - 1)) >= fromLine)
      .map((d) => ({ severity: d.severity, message: d.message }));
    const lang = docLanguage;
    return {
      file: shown, language: lang, fromLine, toLine, selection,
      lineText: source.split(/\r?\n/)[fromLine - 1] ?? '',
      problems,
      declaration: lang && !selection ? declarationOnLine(source, lang, fromLine) : null,
      undocumented: docTargetList.some((t) => t.kind === 'undocumented' && t.line === fromLine),
    };
  }

  async function runAssistantAction(id: AssistantActionId, c: ActionContext) {
    if (id === 'ask') {
      await draftInAssistant(askDraft(c));
      return;
    }
    // Documentation has a richer request (the language's convention), built when the declaration is known.
    const doc = id === 'document' && docLanguage ? docTargetList.find((t) => t.kind === 'undocumented' && t.line === c.fromLine) : null;
    const prompt = doc && docLanguage ? docPrompt('write', doc, c.file, docLanguage) : actionPrompt(id, c);
    await askAssistant(prompt);
  }

  function showAssistantMenu(x: number, y: number) {
    const c = assistantContext();
    if (!c) return;
    const items: MenuItem[] = groupedMenuItems(assistantActionsFor(c), Sparkles);
    bennuContextMenuStore.show(x, y, items, (id) => void runAssistantAction(id as AssistantActionId, c));
  }

  // ── The assistant on a passage of Markdown ───────────────────────────────────────────────────────
  //
  // Select prose in a README and a small button appears at the end of the selection; it offers to improve,
  // shorten, expand, fix or translate the passage. The assistant makes the change as an exact edit of the
  // file, so it arrives as a proposal like any other.
  let mdSelection = $state<{ text: string; x: number; y: number } | null>(null);
  // A selection belongs to the document it was made in.
  $effect(() => { void activePath; mdSelection = null; });

  function showWritingMenu(x: number, y: number) {
    const selection = mdSelection;
    const file = activePath;
    if (!selection || !file) return;
    const root = projectStore.project?.root;
    const shown = root && file.startsWith(root) ? file.slice(root.length).replace(/^[\\/]+/, '').replace(/\\/g, '/') : file;
    const ctx = { file: shown, text: selection.text };
    const items: MenuItem[] = WRITING_ACTIONS.map((a) => ({ id: a.id, label: a.label, icon: Sparkles }));
    bennuContextMenuStore.show(x, y, items, (id) => {
      const action = id as WritingActionId;
      if (action === 'ask') void draftInAssistant(writingDraft(ctx));
      else void askAssistant(writingPrompt(action, ctx));
    });
  }

  /** Ask the assistant about where the caret is — what the margin mark does, from the keyboard and the palette. */
  export function askAssistantHere() {
    const at = editorComp?.coordsAtByteOffset(editorComp.caretByteOffset());
    showAssistantMenu(at?.x ?? 200, (at?.y ?? 200) + 18);
  }

  function onDocGutterClick(target: DocTarget, event: MouseEvent) {
    const file = activePath;
    const lang = docLanguage;
    if (!file || !lang) return;
    const actions = actionsFor(target);
    const items: MenuItem[] = groupedMenuItems(actions, Sparkles);
    const where = commentAnchor(target, event);
    bennuContextMenuStore.show(where.x, where.y, items, (id) => {
      void askAboutDocs(id as DocActionId, target, file, lang);
    }, { above: where.above });
  }

  async function askAboutDocs(action: DocActionId, target: DocTarget, file: string, lang: 'java' | 'rust') {
    const root = projectStore.project?.root;
    const shown = root && file.startsWith(root) ? file.slice(root.length).replace(/^[\\/]+/, '').replace(/\\/g, '/') : file;
    await askAssistant(docPrompt(action, target, shown, lang));
  }

  /** A `.merula` file plays as a whole, so its one ▶ (■ while it plays) sits on the first line. */
  const merulaGutterMarks = $derived(
    isMerulaPath(activePath)
      ? [{
          line: 1,
          glyph: merulaPlayStore.isPlaying(activePath) ? '■' : '▶',
          tooltip: merulaPlayStore.isPlaying(activePath)
            ? 'Stop playing this file (Ctrl+Shift+C)'
            : 'Play this file (Ctrl+Shift+C)',
          className: 'cm-run-gutter',
        }]
      : [],
  );

  const allGutterMarks = $derived([
    ...merulaGutterMarks,
    ...runGutterMarks,
    // A test's arrow after an entry point's, on the rare line that is both — pressing ▶ on a
    // `main` means run the program.
    ...testGutterMarks.filter((m) => !runGutterMarks.some((r) => r.line === m.line)),
    ...patinaGutterMarks,
    ...springGutterMarks.filter((g) => !runLines.includes(g.line)),
    ...httpGutterMarks,
    ...controllerMarks.filter((m) => !runLines.includes(m.line)),
  ]);

  /**
   * ▶ pressed: run it, or offer the other things you might have meant.
   *
   * A menu rather than an immediate launch, because Debug is the other half of the gesture and
   * IntelliJ's own arrow opens one too. A file declaring **two** entry points (a secondary class
   * with its own `main`) lists both: picking the first silently would be a launch of something
   * you did not press.
   */
  function onRunGutterClick(line: number, event: MouseEvent) {
    const root = projectStore.project?.root;
    if (!root) return;
    // A test line first: it is the more specific claim about the line, and a class that happens to
    // declare a `main` beside its cases is still a test class when you press the arrow on a case.
    const test = testTargets.get(line);
    if (test) {
      showTestRunMenu(root, test, event);
      return;
    }
    // A script has one way to be run and no debugger behind it, so the arrow just runs it —
    // a menu with a single entry is a click spent on nothing.
    if (activePath && isRunnableScript(activePath)) {
      const path = activePath;
      // Whatever is in the buffer is what should run: a script is edited and run in the same
      // breath, and launching the version on disk would run the line you just fixed. A refused
      // save is a conflict — the store raises it, and running the old text on top of that would
      // be the second wrong thing to do about it.
      void projectStore.saveActive().then((ok) => {
        if (ok || !projectStore.isDirty(path)) void bennuRunStore.runScript(root, path);
      });
      return;
    }
    const entries = fileEntryPoints;
    if (entries.length === 0) return;
    void line;
    const simple = (fqcn: string) => fqcn.split('.').pop() ?? fqcn;
    const items: MenuItem[] = entries.flatMap((e, i) => [
      { id: `run:${i}`, label: `Run ${simple(e.fqcn)}`, icon: Play,
        shortcut: i === 0 && entries.length === 1 ? 'Shift+F10' : undefined },
      { id: `debug:${i}`, label: `Debug ${entries.length > 1 ? simple(e.fqcn) : ''}`.trim(), icon: Bug },
    ]);
    items.push({ separator: true, id: 'sep-run', label: '' });
    // The escape hatch from an ad-hoc launch: arguments, VM flags, a working directory. The
    // arrow deliberately runs with none of those, so this is where you go when you need them.
    items.push({ id: 'edit', label: 'Edit configurations…', icon: SlidersHorizontal });

    bennuContextMenuStore.show(event.clientX, event.clientY, items, (id) => {
      if (id === 'edit') { bennuUiStore.openRunConfig(); return; }
      const [what, at] = id.split(':');
      const entry = entries[Number(at)];
      if (!entry) return;
      void bennuRunStore.runMainClass(root, {
        mainClass: entry.fqcn,
        module: entry.module ?? '',
        label: simple(entry.fqcn),
        debug: what === 'debug',
      });
    });
  }

  /**
   * The two things you do to a test, in the menu the entry point's arrow already opens.
   *
   * A menu on the press rather than a second icon in the column: Debug is chosen once in twenty
   * presses, and paying for it with a permanent second glyph beside every case in the file is the
   * wrong trade. Right-click lands here too, so the habit works either way.
   */
  function showTestRunMenu(root: string, target: TestTarget, event: MouseEvent) {
    const items: MenuItem[] = [
      { id: 'run', label: `Run ${target.label}`, icon: Play, shortcut: 'Ctrl+Shift+F10' },
      { id: 'debug', label: `Debug ${target.label}`, icon: Bug },
    ];
    bennuContextMenuStore.show(event.clientX, event.clientY, items, (id) => {
      const debug = id === 'debug';
      if (target.method) {
        void bennuTestStore.runCase(root, target.selector, target.method, debug);
      } else {
        void bennuTestStore.runClass(root, target.selector, debug);
      }
    });
  }

  /**
   * Clicking a gutter icon opens what it points at — and when it points at more than one
   * thing, it asks.
   *
   * Silently picking one is the wrong answer twice over: it hides that there were others, and
   * the one it picks is the one *we* ranked rather than the one you meant. A bean injected in
   * six places has six real answers, so the menu is anchored at the pointer and lists them all.
   */
  function onGutterClick(line: number, event: MouseEvent) {
    if (line === 1 && activePath && isMerulaPath(activePath)) {
      void merulaPlayStore.toggle(activePath);
      return;
    }
    const patinaTest = patinaTestMarksHere.find((m) => m.line === line);
    if (patinaTest && activePath) {
      const modDir = patinaModDirOf(activePath);
      if (modDir) void bennuCargoTestStore.runPatina(modDir, [patinaTest.name]);
      return;
    }
    const call = controllerCalls.find((c) => c.line === line);
    if (call && !runLines.includes(line)) {
      showControllerMenu(call, event);
      return;
    }
    if (httpFile && activePath && editorComp && bennuHttp.outline.some((o) => o.request_line === line)) {
      void bennuHttp.run(activePath, editorComp.getValue(), line);
      return;
    }
    if (runLines.includes(line)) {
      onRunGutterClick(line, event);
      return;
    }
    onSpringGutterClick(line, event);
  }

  function onSpringGutterClick(line: number, event: MouseEvent) {
    const mark = springGutter.find((g) => g.line === line);
    if (!mark || mark.targets.length === 0) return;
    if (mark.targets.length === 1) {
      openDefinitionFile(mark.targets[0].file, mark.targets[0].offset);
      return;
    }
    showTargetPicker(mark.targets, event.clientX, event.clientY);
  }

  /** A menu over `targets`, anchored at a point. Each row names the target and, under it, what
   *  kind of site it is — which is how you tell two injections of the same bean apart. */
  function showTargetPicker(targets: ExtTarget[], x: number, y: number) {
    const items: MenuItem[] = targets.map((t, i) => ({
      id: String(i),
      label: t.detail ? `${t.label} — ${t.detail}` : t.label,
      icon: Target,
    }));
    bennuContextMenuStore.show(x, y, items, (id) => {
      const t = targets[Number(id)];
      if (t) openDefinitionFile(t.file, t.offset);
    });
  }

  const decompiledCtx = $derived(decompiledStore.ctx(activePath));
  // Declared before its first reader below (the breakpoint block); a derived is lazy, but the
  // declaration order is what the type-checker and a future eager read both go by.
  const isDecompiledView = $derived(
    !!decompiledCtx ||
      ((activePath?.includes('/decompiled/') ?? false) && projectStore.isForeign(activePath ?? '')),
  );

  // ── Breakpoints (the flag gutter) ─────────────────────────────────────────────

  /**
   * Whether this file can hold a breakpoint at all.
   *
   * Java **and Rust**: both have a debugger behind them now, and the two are the same gesture in the
   * same margin — see `debug_backend` on the backend side. A **library** source view takes them too
   * when it is real source (a `-sources.jar`, the JDK's `src.zip`); a decompiled stub does not,
   * because its line numbers mean nothing to the VM — see `library-breakpoints.ts`. Everything else
   * (a `.properties`, a `.xml`) compiles to nothing at all: offering a gutter there is offering a
   * click that can only ever be pending.
   */
  /** The buffer of a library view — read only there, to tell real source from a stub and to name
   *  its class. Empty for a project file, so typing in one does not re-run any of this. */
  const libraryViewSource = $derived(
    isDecompiledView && activePath ? projectStore.sourceOf(activePath) : '',
  );
  const breakLanguage: 'java' | 'rust' | null = $derived(
    breakpointLanguageOf({
      path: activePath,
      language: !activePath ? null : isJavaFileOf(activePath) ? 'java' : isRustFileOf(activePath) ? 'rust' : null,
      libraryView: isDecompiledView,
      source: libraryViewSource,
    }),
  );
  const canBreak = $derived(breakLanguage !== null);
  /** The top-level class a library view declares — its breakpoints' identity. `undefined` for a
   *  project file, and for a view that takes no breakpoints. */
  const libraryClass: string | undefined = $derived(
    isDecompiledView && breakLanguage && activePath
      ? (libraryClassOfSource(activePath, libraryViewSource) ?? undefined)
      : undefined,
  );

  /**
   * The gutter's dots: solid where the VM accepted the breakpoint, hollow where it is waiting
   * for a class to load, muted where it is disabled.
   *
   * The distinction is the whole value of showing verification: "waiting for the class to
   * load" resolves itself the moment the program touches it, and "that line has no code"
   * never will — and staring at a breakpoint that will never be hit is the single most
   * expensive way to misread a debugger.
   */
  const breakpointMarks = $derived.by(() => {
    const root = projectStore.project?.root;
    if (!root || !activePath || !canBreak) return [];
    return bennuDebugStore.breakpointsIn(root, activePath, libraryClass).map((b) => {
      const status = bennuDebugStore.statusOf(b.file, b.line);
      const restricted = !!b.condition.trim() || b.hit_count > 1;
      const classes = ['cm-bp'];
      if (!b.enabled) classes.push('cm-bp-off');
      else if (status && !status.verified) classes.push('cm-bp-pending');
      // Marked distinctly whatever else it is: a breakpoint that does not stop is the single most
      // expensive thing to misread in a debugger, and "it has a condition on it" is the answer
      // ninety per cent of the time. The dot has to say so without being clicked.
      if (restricted) classes.push('cm-bp-cond');
      // Set by the assistant: its own marker, so the user can tell at a glance whose it is.
      if (b.by_assistant) classes.push('cm-bp-ai');
      const noun = b.log_message ? 'Logpoint' : 'Breakpoint';
      return {
        line: b.line,
        className: classes.join(' '),
        tooltip: [
          `${b.by_assistant ? `${noun} set by Imber` : noun}${b.enabled ? '' : ' (disabled)'}`,
          b.log_message ? `prints "${b.log_message}"` : '',
          b.condition.trim() ? `stops when ${b.condition.trim()}` : '',
          b.hit_count > 1 ? `every ${b.hit_count} hits` : '',
          status?.hits ? `hit ${status.hits}×` : '',
          status?.condition_error || status?.message || '',
        ]
          .filter(Boolean)
          .join(' — '),
      };
    });
  });

  /**
   * The lines a breakpoint may be set on — those that compile to bytecode.
   *
   * Recomputed off the live buffer on a debounce, like the framework marks above: it is a scan
   * of one file, but it is not worth doing per keystroke, and being a beat stale only means the
   * line you are halfway through typing does not offer a dot yet.
   */
  let breakpointable = $state<Set<number>>(new Set());
  $effect(() => {
    if (!canBreak || !activePath) {
      breakpointable = new Set();
      return;
    }
    const src = projectStore.sourceOf(activePath);
    // The language decides the reading: a Rust `fn` line takes a breakpoint (LLDB binds it to the
    // prologue) where a Java method signature does not, and Rust's lifetimes and raw strings would
    // desync a scanner written for Java literals.
    const language = breakLanguage ?? 'java';
    const t = setFocusedTimeout(() => { breakpointable = breakpointableLines(src, language); }, 200);
    return () => clearFocusedTimeout(t);
  });

  /** A new identity per recomputation, which is what tells the editor its column has changed. */
  const canFlagLine = $derived.by(() => {
    const lines = breakpointable;
    return (line: number) => lines.has(line);
  });

  function onBreakpointClick(line: number) {
    const root = projectStore.project?.root;
    if (root && activePath && canBreak) {
      bennuDebugStore.toggleBreakpoint(root, activePath, line, libraryClass);
    }
  }

  /**
   * Set or clear a breakpoint on the caret's line (Ctrl+F8).
   *
   * Here rather than in the window's key handler because the rule about *where* a breakpoint
   * may go is a property of the buffer, and the buffer is here — routing the shortcut through
   * the store directly would be a second answer to the same question.
   */
  export function toggleBreakpointAtCaret(): boolean {
    const root = projectStore.project?.root;
    if (!root || !activePath || !canBreak) return false;
    if (!breakpointable.has(caretLine)) {
      const existing = bennuDebugStore
        .breakpointsIn(root, activePath, libraryClass)
        .some((b) => b.line === caretLine);
      if (!existing) return false;
    }
    bennuDebugStore.toggleBreakpoint(root, activePath, caretLine, libraryClass);
    return true;
  }

  /** Right-click a breakpoint: enable/disable it, or drop it. On a line with none it just
   *  offers to set one, so the menu is never empty and never lies about what is there. */
  function onBreakpointContext(line: number, e: MouseEvent) {
    const root = projectStore.project?.root;
    if (!root || !activePath || !canBreak) return;
    const path = activePath;
    const cls = libraryClass;
    const existing = bennuDebugStore.breakpointsIn(root, path, cls).find((b) => b.line === line);
    // The breakpoint's own file, not the tab's: a library breakpoint may have been set on a view
    // cached at another path, and it is its stored file every edit below is keyed by.
    const at = existing?.file ?? path;
    const conditional = !!existing?.condition.trim() || (existing?.hit_count ?? 0) > 1;
    const items: MenuItem[] = existing
      ? [
          // First, because it is the reason to open this menu on a breakpoint that already exists
          // — enabling and removing are both one click away in the gutter itself.
          { id: 'condition', label: conditional ? 'Edit condition…' : 'Add condition…' },
          { id: 'toggle', label: existing.enabled ? 'Disable breakpoint' : 'Enable breakpoint' },
          { id: 'remove', label: 'Remove breakpoint' },
          { id: 'sep', label: '', separator: true },
          { id: 'clear', label: 'Remove all breakpoints in this project' },
        ]
      : [{ id: 'add', label: 'Set breakpoint' }];
    bennuContextMenuStore.show(e.clientX, e.clientY, items, (id) => {
      if (id === 'add') bennuDebugStore.toggleBreakpoint(root, path, line, cls);
      else if (id === 'remove') bennuDebugStore.removeBreakpoint(root, at, line);
      else if (id === 'clear') bennuDebugStore.clearBreakpoints(root);
      // The list, focused on this one. A popup hanging off the gutter would be a second place to
      // edit the same thing, and one the keyboard could not reach.
      else if (id === 'condition') bennuUiStore.openBreakpoints({ file: at, line });
      else if (id === 'toggle' && existing) {
        bennuDebugStore.setBreakpointEnabled(root, at, line, !existing.enabled);
      }
    });
  }

  /** Editing moved lines the gutter had dots on — follow them (see the store). */
  function onBreakpointsMoved(moves: readonly { from: number; to: number }[]) {
    const root = projectStore.project?.root;
    if (root && activePath) bennuDebugStore.moveBreakpoints(root, activePath, moves);
  }

  /**
   * The line the debugger is stopped on — a whole-line band, not a mark over the text.
   *
   * Only when the *selected frame* is in this file: the panel drives which frame you are
   * looking at, and highlighting frame 0's line in a file you are not looking at would put a
   * marker where nothing is happening.
   */
  const pausedLine = $derived.by(() => {
    const frame = bennuDebugStore.currentFrame;
    if (!frame?.line || !activePath) return [];
    const here = frame.file
      ? canonFile(frame.file).toLowerCase() === canonFile(activePath).toLowerCase()
      // A library frame carries no file: its view is recognised by the class it declares. Only a
      // real-source view has one — a stub's lines are not the frame's lines.
      : !!libraryClass && !!frame.class && outerClass(frame.class) === libraryClass;
    if (!here) return [];
    return [{ line: frame.line, className: 'cm-paused-line' }];
  });
  const editorLineHighlights = $derived([
    ...pausedLine,
    ...(templatePreviewing ? templateLinkLines.map((line) => ({ line, className: TEMPLATE_LINK_CLASS })) : []),
  ]);

  /** Map backend byte spans to the editor's UTF-16 offsets + a CSS class per kind. */
  function toSpringMarks(src: string, hs: ExtHighlight[]) {
    const toU16 = makeByteToU16(src);
    const marks = hs.map((h) => ({
      from: toU16(h.start),
      to: toU16(h.end),
      // `spring.placeholder.key` → `cm-fw-spring-placeholder-key`. An unknown kind still
      // gets a class, so a backend that adds one degrades to "styled neutrally" rather
      // than to nothing.
      className: `cm-fw cm-fw-${h.kind.replace(/\./g, '-')}`,
    }));
    // A query's tint comes from the backend; its tokens from the lexer Picus shares (`jpa-query-marks`).
    for (const m of [...marks]) {
      if (m.className.endsWith('cm-fw-jpa-query-native')) marks.push(...queryMarks(src, m.from, m.to, true));
      else if (m.className.endsWith('cm-fw-jpa-query')) marks.push(...queryMarks(src, m.from, m.to, false));
    }
    return marks;
  }

  /** The class-naming spans among the highlights, with the text they hold — what a Ctrl+B inside
   *  one has to follow. `spring.class-name` is the backend's word for "this string is a type". */
  function toClassRefSpans(src: string, hs: ExtHighlight[]) {
    const toU16 = makeByteToU16(src);
    return hs
      .filter((h) => h.kind === 'spring.class-name')
      .map((h) => {
        const from = toU16(h.start);
        const to = toU16(h.end);
        return { from, to, fqcn: src.slice(from, to).trim() };
      })
      .filter((s) => s.fqcn.length > 0);
  }
  // Error / warning counts for the editor's top-right status badge (IntelliJ-style).
  const diagCounts = $derived.by(() => {
    let errors = 0, warnings = 0;
    for (const d of allDiags) {
      if (d.severity === 'error') errors++;
      else if (d.severity === 'warning') warnings++;
    }
    return { errors, warnings };
  });
  $effect(() => { void activePath; mojibakeDiags = []; });

  // Action binding for a JSP view (the reverse view→action picker). Fetched when a JSP is open;
  // `bindingRev` bumps after the user pins/clears an action so the lint + this both re-run.
  let jspBinding = $state<JspActionBinding | null>(null);
  let bindingRev = $state(0);
  $effect(() => {
    const path = activePath;
    void bennuIndexStore.buildRevision;
    void bindingRev;
    if (!path || !isJspFileOf(path)) { jspBinding = null; return; }
    let cancelled = false;
    // Debounced like every other `buildRevision`-driven fetch in this file: the counter ticks
    // once per index-progress event — thousands during a reference walk, and all of them at once
    // when a backgrounded window drains its event backlog on regaining focus. The timer is reset
    // by each re-run, so a burst costs one request instead of one per tick.
    const t = setFocusedTimeout(() => {
      void ipcJspActions(path).then((b) => { if (!cancelled) jspBinding = b; }).catch(() => { if (!cancelled) jspBinding = null; });
    }, 250);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });
  /** Pin (qname) or clear (null) the JSP's bound action, then re-fetch + re-lint. */
  async function selectJspAction(qname: string | null) {
    const path = activePath;
    if (!path) return;
    await ipcSetJspAction(path, qname).catch(() => {});
    bindingRev += 1;
  }
  // The toolbar label for the action picker (the effective action's simple name, or a prompt).
  const jspActionLabel: string | null = $derived.by(() => {
    const b = jspBinding;
    if (!b || !b.candidates.length) return null;
    if (!b.effective) return 'Pick action';
    const opt = b.candidates.find((c) => c.qname === b.effective);
    return opt ? opt.simple : (b.effective.split('/').pop() ?? b.effective);
  });
  // The picker menu: each reverse-lookup candidate (pin it), plus "Auto" to clear the pin. A pinned
  // action shows a check; the sole auto-resolved candidate is effective without a pin.
  const jspActionMenu: DropdownItem[] = $derived.by(() => {
    const b = jspBinding;
    if (!b || !b.candidates.length) return [];
    // Several actions routinely share one implementation class — a legacy config declares the
    // same class under three namespaces — and for THIS question they are one answer: the
    // properties OGNL is checked against come from the class. So one row per class. Three rows
    // reading `DettaglioComunicazioniAction` are not duplicates, they are a choice with no
    // difference, and the label was showing the one thing they have in common while hiding the
    // one thing that separates them.
    const groups = new Map<string, { simple: string; fqcn: string | null; qnames: string[] }>();
    for (const c of b.candidates) {
      const key = c.class_fqcn ?? c.qname;
      const group = groups.get(key);
      if (group) group.qnames.push(c.qname);
      else groups.set(key, { simple: c.simple, fqcn: c.class_fqcn ?? null, qnames: [c.qname] });
    }
    // Two classes of the same simple name in different packages would still read alike; there
    // the package IS the distinguishing fact, so it goes on the row.
    const seen = new Set<string>();
    const ambiguous = new Set<string>();
    for (const g of groups.values()) {
      if (seen.has(g.simple)) ambiguous.add(g.simple);
      seen.add(g.simple);
    }
    const items: DropdownItem[] = [{ kind: 'separator', label: 'Check OGNL against action' }];
    for (const g of groups.values()) {
      items.push({
        kind: 'item',
        id: g.qnames[0],
        label: ambiguous.has(g.simple) ? (g.fqcn ?? g.qnames[0]) : g.simple,
        // Which action(s) the row stands for — the row is otherwise a class name with no
        // route attached, and on a page reached three ways that is the interesting part.
        subtitle: g.qnames.join(' · '),
        active: g.qnames.some((q) => q === b.effective),
        // Any of them pins the same class, so the first is as good an answer as the others.
        onclick: () => void selectJspAction(g.qnames[0]),
      });
    }
    items.push({ kind: 'separator' });
    items.push({ kind: 'item', id: '__auto', label: 'Auto (clear pin)', active: !b.bound, onclick: () => void selectJspAction(null) });
    return items;
  });

  $effect(() => {
    const path = activePath;
    void bennuIndexStore.buildRevision;
    void bindingRev;
    if (!path || isJavaFile) { propertyDiags = []; return; }
    const isValidation = path.toLowerCase().endsWith('-validation.xml');
    if (!isJspFileOf(path) && !isValidation) { propertyDiags = []; return; }
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void ipcActionPropertyLint(path, src)
        .then((hits) => {
          if (cancelled) return;
          propertyDiags = hits.map((h) => ({
            from: h.start,
            to: h.end,
            severity: 'warning' as const,
            message: h.kind === 'variable'
              ? `“${h.name}” is not a property of ${h.action} (the class this page variable stands for)`
              : `“${h.name}” is not a property of action ${h.action}`,
          }));
        })
        .catch(() => { if (!cancelled) propertyDiags = []; });
    }, 350);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // Native SQL in a Java file, checked by the database the project is paired with: the server's own
  // rejection of a string (a column that is not there, a join on nothing) lands as a red squiggle at the
  // place it names, in the string. Only with a connection open; it asks again only about the string an
  // edit touched, and stays silent when it cannot ask.
  $effect(() => {
    const path = activePath;
    const lower = path?.toLowerCase() ?? '';
    const src = path ? projectStore.sourceOf(path) : '';
    // Java files (native SQL strings) and MyBatis mappers (their statements).
    const isMapper = lower.endsWith('.xml') && src.includes('<mapper');
    const live = !!path && (lower.endsWith('.java') || isMapper) && bennuPicusStore.connected;
    if (!path || !live) { nativeSqlDiags = []; return; }
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void (isMapper ? bennuPicusStore.mapperDiagnostics(src) : bennuPicusStore.nativeDiagnostics(path, src))
        .then((hits) => {
          if (cancelled) return;
          nativeSqlDiags = hits.map((h) => ({
            from: h.from,
            to: h.to,
            severity: cmSeverity('error' as DiagnosticSeverity),
            message: `Database: ${h.message}`,
          }));
        })
        .catch(() => { if (!cancelled) nativeSqlDiags = []; });
    }, 600);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // Struts config XML: lint the `<result>` targets (JSP-not-found + OGNL-not-a-property). Only on a
  // non-validation `.xml` (validation.xml is covered by the property lint above).
  $effect(() => {
    const path = activePath;
    void bennuIndexStore.buildRevision;
    const isXml = !!path && path.toLowerCase().endsWith('.xml');
    const isValidation = !!path && path.toLowerCase().endsWith('-validation.xml');
    if (!path || !isXml || isValidation) { strutsDiags = []; return; }
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void ipcStrutsResultLint(path, src)
        .then((hits) => {
          if (cancelled) return;
          strutsDiags = hits.map((d) => ({
            from: d.start,
            to: d.end,
            severity: cmSeverity(d.severity as DiagnosticSeverity),
            message: d.message,
          }));
        })
        .catch(() => { if (!cancelled) strutsDiags = []; });
    }, 350);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  function spellDiagOf(h: SpellHit, root: string): EditorDiagnostic {
    const actions = h.suggestions.slice(0, 4).map((s) => ({
      name: `Replace with “${s}”`,
      apply: (view: EditorView, from: number, to: number) =>
        view.dispatch({ changes: { from, to, insert: s } }),
    }));
    actions.push({
      name: 'Add to project dictionary',
      apply: () => void bennuSpellStore.addToDictionary(h.word, 'project', root),
    });
    actions.push({
      name: 'Add to global dictionary',
      apply: () => void bennuSpellStore.addToDictionary(h.word, 'global', root),
    });
    return { from: h.start, to: h.end, severity: 'hint', message: `“${h.word}” may be misspelled`, actions };
  }

  $effect(() => {
    const path = activePath;
    const root = projectStore.project?.root ?? null;
    // Re-run when the dictionaries change (download / add-word).
    void bennuSpellStore.revision;
    if (!path || !bennuSpellStore.activeFor(root)) { spellDiags = []; return; }
    const src = projectStore.sourceOf(path);
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void ipcSpellcheck(path, src)
        .then((hits) => {
          if (cancelled) return;
          spellFor = src;
          spellDiags = hits.map((h) => spellDiagOf(h, root!));
        })
        .catch(() => { if (!cancelled) spellDiags = []; });
    }, 450);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  // ── Goto-line overlay (Ctrl+G) ───────────────────────────────────────────────
  let gotoOpen = $state(false);
  /** Overlay slide duration: 0 under `prefers-reduced-motion` (or when animations are off). */
  const overlayMs = $derived(
    typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : animStore.dBase,
  );
  let gotoValue = $state('');
  let gotoInputEl = $state<HTMLInputElement | null>(null);

  /** Jumps to `line` (1-based), as Ctrl+G does. */
  export function gotoLine(line: number) {
    if (!activePath || !(line > 0)) return;
    noteNavigation(line, 1);
    editorComp?.scrollToLineCol(line, 1);
    editorComp?.focus();
  }

  export function openGoto() {
    if (!activePath) return;
    gotoOpen = true; gotoValue = '';
    queueMicrotask(() => gotoInputEl?.focus());
  }
  /** Open the editor's in-buffer search panel (Ctrl+F when the pane is focused). */
  export function openSearch(query?: string) { editorComp?.openSearch(query); }
  /** Fold or unfold: the block at the caret, or every block — the palette's fold entries. */
  export function runFold(action: 'fold' | 'unfold' | 'foldAll' | 'unfoldAll') { editorComp?.runFold(action); }
  /**
   * Ask for completions at the caret — the explicit request behind `Ctrl+Shift+Space`.
   *
   * The note is cleared first so every press answers for itself: either a popup opens, or a fresh
   * line appears in the footer saying why it did not. A leftover message from the previous press
   * would be the one thing worse than silence — an answer to a question nobody just asked.
   */
  export function requestCompletion() {
    completionNoteStore.clear();
    // After a `tick`, for the same reason `focusEditor` waits: the Command Palette entry closes an
    // overlay in the same gesture, and asking while that overlay is still mounted opens a popup the
    // teardown then blurs shut. From the keyboard nothing is pending and the tick costs a frame.
    void tick().then(() => {
      // `false` means the buffer carries no completion machinery at all — the language has no
      // source, or the view is gone. It is the one outcome that never reaches a completion source,
      // so it is the one the sources cannot report: without this the press would be silent for a
      // reason none of the other messages covers.
      if (editorComp && !editorComp.requestCompletion()) {
        completionNoteStore.say('No completions available in this file');
      }
    });
  }
  /**
   * Put the caret back in the buffer.
   *
   * After a `tick`, deliberately. Every caller is closing something that has just written to the
   * file — a rename, an intention, a generated body — and that write flows back through the store
   * into the editor's controlled value. Focusing before that settles focuses a view the update then
   * takes focus away from again, which is what left the tab drawn as if the pane were inactive
   * until you clicked into the code.
   */
  export function focusEditor() { void tick().then(() => editorComp?.focus()); }
  /** The editor's current selection text ('' when nothing selected) — used by the window to
   *  seed Find-in-project / Go-to navigator fields from what the user highlighted. */
  export function getSelectedText(): string { return editorComp?.getSelectionText() ?? ''; }
  /** The selection as byte offsets, `null` when nothing is selected — for a command that works on the
   *  lines you picked rather than on the caret. */
  export function selectionBytes(): { start: number; end: number } | null {
    const range = editorComp?.selectionByteRange();
    return range && !range.empty ? { start: range.start, end: range.end } : null;
  }
  /** The 1-based line the caret is on — what "run the test at the caret" resolves against. */
  export function getCaretLine(): number { return caretLine; }

  /** Grow the selection by one syntactic step (Alt+Shift+Right). */
  export function expandSelection(): Promise<boolean> { return stepSelection(1); }
  /** Shrink it back by one (Alt+Shift+Left). */
  export function shrinkSelection(): Promise<boolean> { return stepSelection(-1); }

  /** Toolbar action on a Java action class: resolve its `<Class>-validation.xml` (naming
   *  convention), create it from a skeleton if missing, open it, and pop the validator chain
   *  builder so the user can add rules straight away. No-op (with a toast) off a Java file. */
  export async function createValidationFile() {
    const file = activePath;
    if (!file) return;
    let target;
    try { target = await ipcValidationTarget(file); } catch { target = null; }
    if (!target) { toastStore.show('Not a Java action class', 'info'); return; }
    if (!target.exists) {
      await projectStore.saveText(target.path, target.content); // write the fresh skeleton
      toastStore.show('Created validation file', 'success');
    }
    await projectStore.openFile(target.path);
    bennuUiStore.openValidationCreator();
  }

  /**
   * Palette "Check file for mojibake": scan the active buffer for corrupted characters and answer
   * with a summary.
   *
   * ## What it still draws, and what it no longer does
   *
   * The same scan now rides ordinary validation, so on a file that has diagnostics the squiggles
   * are **already there** — and adding a second set over the same spans put two messages in one
   * hover and made it a paragraph tall. So this command draws its own only where validation does
   * not reach, which is the case it is still the only door for.
   *
   * Either way it answers out loud. That is what an on-demand check is for: "no mojibake found" is
   * a real answer to a question you asked, and it is the one thing a squiggle cannot say.
   *
   * One-shot (recomputed each run); cleared on file switch.
   */
  export async function checkMojibake() {
    const path = activePath;
    if (!path || !editorComp) return;
    const src = editorComp.getValue();
    let hits: Awaited<ReturnType<typeof ipcMojibakeCheck>> = [];
    try { hits = await ipcMojibakeCheck(path, src); } catch { hits = []; }
    if (activePath !== path) return; // file switched mid-scan → drop
    mojibakeDiags = supportsDiagnostics(path)
      ? []
      : hits.map((h) => ({
        from: h.start,
        to: h.end,
        severity: 'warning' as const,
        // A hit with no fix is the OTHER corruption: a byte that could not be decoded at all.
        // Nothing can be known about what it was, so there is nothing to offer — and the
        // "Replace with …" this used to build from an empty fix would have DELETED the
        // character, which is the one edit that makes the file worse.
        message: h.fix
          ? `Mojibake: “${h.bad}” should be “${h.fix}”.`
          : 'Unreadable character — the file is not in the encoding it is being decoded with. Reload it in the right one.',
        actions: h.fix
          ? [{
            name: `Replace with “${h.fix}”`,
            apply: (view: EditorView, from: number, to: number) =>
              view.dispatch({ changes: { from, to, insert: h.fix } }),
          }]
          : [],
      }));
    const broken = hits.filter((h) => !h.fix).length;
    const garbled = hits.length - broken;
    toastStore.show(
      hits.length ? mojibakeSummary(garbled, broken) : 'No broken characters found',
      hits.length ? 'warning' : 'success',
    );
  }

  /** "3 mojibake sequences", "2 unreadable characters", or both — named apart because only one of
   *  the two can be repaired from the text. */
  function mojibakeSummary(garbled: number, broken: number): string {
    const parts: string[] = [];
    if (garbled) parts.push(`${garbled} mojibake sequence${garbled === 1 ? '' : 's'}`);
    if (broken) parts.push(`${broken} unreadable character${broken === 1 ? '' : 's'}`);
    return `${parts.join(' and ')} found`;
  }

  // ── Intentions (Alt+Enter) ────────────────────────────────────────────────────
  /** Pick the Alt+Enter list icon for an intention offer by its stable id. The colour is the
   *  section's (see `BennuIntentionsOverlay`), so the icon only has to say what the row does. */
  function intentionIcon(o: IntentionOffer) {
    const id = o.id;
    if (id.startsWith('import-class:') || id.startsWith('import-static:')) return PackagePlus;
    if (id === 'create-method' || id === 'create-method-in') return SquarePlus;
    if (id === 'create-class') return FilePlus2;
    if (id.startsWith('declare-throws:') || id.startsWith('surround-try:')) return ShieldCheck;
    if (id === 'fill-enum-switch' || id === 'add-parameter') return ListPlus;
    if (id === 'log-parameterize') return Braces;
    if (id === 'np-equals') return ArrowLeftRight;
    if (id === 'change-package') return Package;
    if (id === 'move-to-package') return FolderInput;
    if (id === 'rename-type-to-file') return CaseSensitive;
    if (id === 'rename-file-to-type') return FileCog;
    if (id === 'generate-constructor') return Hammer;
    if (id === 'generate-getters-setters') return ArrowLeftRight;
    if (id === 'override-methods') return Layers;
    if (id.startsWith('naming-fix:')) return CaseSensitive;
    // A framework extension's offers are namespaced `<extension>.<name>`.
    if (id.includes('.')) return Puzzle;
    return o.category === 'fix' ? Wrench : Wand2;
  }

  /**
   * Run an intention that is an action rather than an edit.
   *
   * The two rename actions differ only in whether the user is shown the plan first, and the BE
   * decides which: a local or a parameter cannot be referred to from outside its file, so its
   * rename is exact and applying it on the spot is the whole gesture. Anything that can reach
   * another file opens the preview with the suggestion filled in — the name is pre-computed either
   * way, so the modal opens on the answer rather than on an empty field.
   */
  async function runIntentionAction(o: IntentionOffer, path: string) {
    if (o.action === 'move-to-package') { await moveFileToPackage(path); return; }
    if (o.action === 'create-class') { await createMissingClass(path, o); return; }
    if (o.action === 'create-method-in') { await createMethodInReceiver(path, o); return; }
    if (o.action === 'add-parameter') { openAddParameter(); return; }
    if (o.action === 'extract-interface') { openExtractInterface(); return; }
    if (o.action === 'add-parameter-from-call') { await addParameterFromCall(path, o); return; }
    if (o.action === 'override-methods') { onOverride?.(); return; }
    if (o.action === 'generate-constructor') { onGenerate?.('constructor'); return; }
    if (o.action === 'generate-getters-setters') { onGenerate?.('getters-setters'); return; }
    if (o.action === 'rename-file') { await renameFileTo(path, o.replacement); return; }
    if (o.action !== 'rename-symbol' && o.action !== 'rename-symbol-preview') return;
    if (!editorComp) return;

    const source = editorComp.getValue();
    // The offer's offsets are bytes (the BE coordinate); the buffer is UTF-16.
    const b2u = makeByteToU16(source);
    const current = source.slice(b2u(o.start), b2u(o.end));
    if (o.action === 'rename-symbol-preview') {
      bennuRefactorStore.openRename({
        file: path,
        source,
        offset: o.start,
        initialName: current,
        suggestedName: o.replacement,
      });
      return;
    }
    try {
      const { edits, file_rename } = await ipcRenameApply(path, source, o.start, o.replacement);
      if (!edits.length) { toastStore.show('Nothing to rename here', 'info'); return; }
      const failed = await projectStore.applyEdits(edits);
      // The file the rename takes with it — after the edits, which are addressed to the old path.
      if (file_rename) {
        const base = file_rename.to.split('/').pop() ?? file_rename.to;
        await projectStore.renameFile(file_rename.from, base).catch((e: unknown) => {
          toastStore.show(`Renamed, but the file could not be renamed: ${e}`, 'error');
        });
      }
      if (failed) toastStore.show(`Renamed, but ${failed} file(s) could not be written`, 'error');
      else toastStore.show(`Renamed to “${o.replacement}”`, 'success');
    } catch {
      toastStore.show('Rename failed', 'error');
    }
  }

  /**
   * Rename the open file itself (the `rename-file` intention).
   *
   * The file only — no edit, because there is nothing in the source to change: this is the half of
   * the file-name/type-name disagreement where the **type** is the name worth keeping. The store
   * saves, moves, re-points the tab and refreshes the tree, which is why this does not do any of
   * that itself.
   */
  async function renameFileTo(path: string, base: string) {
    if (!base) return;
    try {
      await projectStore.renameFile(path, base);
      toastStore.show(`Renamed the file to ${base}`, 'success');
    } catch (e) {
      toastStore.show(`Could not rename the file: ${e}`, 'error');
    }
  }

  /** Move the file into the folder matching its declared package (the `move-to-package` intention).
   *  Delegates to the store (save → move → re-point tab → refresh tree) and reports the outcome. */
  /**
   * Create the file for a type that does not resolve, then open it.
   *
   * Opening it is half the gesture: the file is empty on purpose, so the only reason to make it is
   * to start writing in it, and leaving the user to go and find it in the tree is the difference
   * between a repair and a chore.
   */
  async function createMissingClass(path: string, offer: IntentionOffer) {
    if (!editorComp) return;
    const source = editorComp.getValue();
    try {
      const created = await createClass(path, source, offer.start, offer.end);
      await projectStore.openFile(created);
      toastStore.show(`Created ${created.split('/').pop() ?? created}`, 'success');
    } catch (e) {
      toastStore.show(`Couldn't create the class: ${e}`, 'error');
    }
  }

  /**
   * Write a method into the class of the object it was called on (the `create-method-in`
   * intention).
   *
   * The edits are addressed by file — the member, plus an import per type the target was missing —
   * so the same `applyEdits` a rename uses writes them. The target is then opened: a method that
   * was just created is one you are about to fill in, and leaving it invisible in another file is
   * the half of the gesture that would have to be done by hand.
   */
  async function createMethodInReceiver(path: string, offer: IntentionOffer) {
    if (!editorComp) return;
    const source = editorComp.getValue();
    try {
      const edits = await createMethodIn(path, source, offer.start, offer.end);
      if (!edits.length) {
        toastStore.show('Nothing to create there', 'info');
        return;
      }
      // An edit addressed to the file that is OPEN goes through the editor, not through the file
      // writer — which is the same file often enough to matter: a nested class lives in its outer's
      // source, so calling into one from the class around it targets the buffer you are standing
      // in. Written past the editor, the document is rewritten and saved while CodeMirror's undo
      // history knows nothing about it, so the next Ctrl+Z replays an older transaction against
      // text that has moved underneath — which does not undo the insertion, it shreds the file.
      const here = edits.filter((e) => isSamePath(e.file, path));
      const elsewhere = edits.filter((e) => !isSamePath(e.file, path));
      applyGeneratedEdits(
        here.map((e) => ({ start: e.start, end: e.end, replacement: e.new_text })),
      );
      const failed = elsewhere.length ? await projectStore.applyEdits(elsewhere) : 0;
      if (failed) {
        toastStore.show(`Created, but ${failed} file(s) could not be written`, 'error');
        return;
      }
      const target = edits[0].file;
      // Only when it is somewhere else: opening the file you are already in would scroll you away
      // from the call you were writing.
      if (!isSamePath(target, path)) await projectStore.openFile(target).catch(() => {});
      toastStore.show(`Created ${offer.replacement}() in ${baseName(target)}`, 'success');
    } catch (e) {
      toastStore.show(`Couldn't create the method: ${e}`, 'error');
    }
  }

  /**
   * Add the parameter a call is already passing (the `add-parameter-from-call` quick fix).
   *
   * The plan is recomputed against the buffer as it is now and comes back as edits for every file
   * the method touches — the declaration, its overrides, every other call. The store writes them as
   * one bulk edit, and routes the ones for the open file through the editor so Ctrl+Z undoes the lot.
   * A refusal arrives as the rejection and is shown as it is: it names what stands in the way.
   */
  async function addParameterFromCall(path: string, offer: IntentionOffer) {
    if (!editorComp) return;
    const source = editorComp.getValue();
    try {
      const edits = await addParameterForCall(path, source, offer.start, offer.end);
      if (!edits.length) { toastStore.show('Nothing to add there', 'info'); return; }
      const files = new Set(edits.map((e) => e.file)).size;
      const failed = await projectStore.applyEdits(edits);
      if (failed) toastStore.show(`Added, but ${failed} file(s) could not be written`, 'error');
      else toastStore.show(`Added a parameter to ${offer.replacement}() · ${edits.length} edit(s) in ${files} file(s)`, 'success');
    } catch (e) {
      toastStore.show(`Couldn't add the parameter: ${e}`, 'error');
    }
  }

  /** What the Regex Tester needs of this buffer: its text, the selection, and a way to write a range back. */
  function regexAccess(): EditorAccess {
    return {
      path: activePath,
      text: () => editorComp?.getValue() ?? '',
      selection: () => {
        const s = editorComp?.selectionRange();
        return { from: s?.from ?? 0, to: s?.to ?? 0 };
      },
      replace: (from, to, text) => {
        if (!editorComp) return;
        const u2b = makeU16ToByte(editorComp.getValue());
        editorComp.replaceByteRange(u2b(from), u2b(to), text);
      },
      detection: bennuRegexStore.detection,
    };
  }

  /** Open the Regex Tester on the string literal under the caret (writing edits back into it), on the
   *  selection, or empty. */
  export function openRegexTester() {
    bennuRegexStore.open(regexRequestFor(regexAccess()));
  }

  /** Open the *Add parameter* dialog for the method under the caret — on its declaration or on a
   *  call of it. The BE finds the method from the caret; a caret on anything else is answered in
   *  the dialog itself. */
  export function openAddParameter(prefill?: { type?: string; name?: string; value?: string }) {
    if (!activePath || !editorComp) return;
    bennuRefactorStore.openAddParameter({
      file: activePath,
      source: editorComp.getValue(),
      offset: editorComp.caretByteOffset(),
      method: editorComp.wordAtCaret() ?? '',
      prefill,
    });
  }

  /** Open the *Extract interface* dialog for the class or record the caret is inside. The BE finds
   *  the type from the caret; a caret outside any is answered in the dialog itself. */
  export function openExtractInterface() {
    if (!activePath || !editorComp) return;
    bennuRefactorStore.openExtractInterface({
      file: activePath,
      source: editorComp.getValue(),
      offset: editorComp.caretByteOffset(),
    });
  }

  /**
   * Apply the plan the *Extract interface* dialog computed.
   *
   * Exported because the dialog is mounted beside the editor like every other Bennu overlay, and
   * the one thing it cannot own is the buffer the `implements` clause lands in. Only against the
   * file it was planned for: a plan applied after switching tabs would edit the wrong text.
   */
  export async function applyExtractInterface(plan: RefactorPlan) {
    const req = bennuRefactorStore.extractInterfaceCtx;
    bennuRefactorStore.closeExtractInterface();
    if (!req) return;
    await applyRefactorPlan(req.file, plan);
  }

  async function moveFileToPackage(path: string) {
    try {
      const newPath = await projectStore.moveFileToPackage(path);
      toastStore.show(`Moved to ${newPath}`, 'success');
    } catch (e) {
      toastStore.show(`Couldn't move file: ${e}`, 'error');
    }
  }

  /**
   * A server's code actions, in the order they should be read.
   *
   * Three tiers, and the reason is that they answer different questions. A **fix** answers "this is
   * wrong, make it right" and is why you pressed the key — it goes first, and the one the server
   * marked `preferred` goes first among those, since that is the server saying "this is the obvious
   * one". A **refactoring** answers "this is fine, change its shape". A **disabled** row is neither:
   * it is there to say why, so it sits at the bottom instead of pushing the actionable rows down.
   *
   * Stable within a tier, so the server's own ordering survives — it knows more about relevance at a
   * caret than a sort here could.
   */
  function orderedActions(actions: readonly LspAction[]): LspAction[] {
    const rank = (a: LspAction): number => {
      if (a.disabled) return 3;
      if (a.kind.startsWith('refactor') || a.kind.startsWith('source')) return 2;
      return a.preferred ? 0 : 1;
    };
    return [...actions].sort((x, y) => rank(x) - rank(y));
  }

  export async function openIntentions() {
    if (!activePath || !editorComp) return;
    const path = activePath;
    const anchor = editorComp.coordsAtCaret();
    // Context-aware, Rust-backed intentions resolved by bennu-be in one round-trip: the pure
    // `bennu-intentions` catalog returns every quick-fix applicable at the caret (parameterize
    // logging, NP-safe equals, isEmpty()/boolean/negated-comparison simplifications).
    //
    // Asked for EVERY file, not only a Java one: the naming-convention fix rides in the same
    // answer and covers the languages a server serves too. The handler itself is what knows which
    // of its offers are Java-only — a guard here would have to know that as well, and the two
    // would drift the first time a language-agnostic offer was added.
    const dynamic: IntentionItem[] = [];
    {
      const src = editorComp.getValue();
      const offset = editorComp.caretByteOffset();
      // The diagnostics travel with the request so the offers can include a FIX for the ones under
      // the caret. They are the editor's own, already computed and already drawn — revalidating the
      // file to rediscover them would run every check in it for the sake of one squiggle.
      const offers = await ipcIntentionsAt(path, src, offset, diagRefsForFixes()).catch(() => []);
      if (activePath === path) {
        for (const o of offers) {
          dynamic.push({
            id: o.id,
            label: o.label,
            icon: intentionIcon(o),
            category: o.category ?? 'intention',
            preferred: o.preferred,
            // A non-edit action is dispatched by whoever owns it — a filesystem move by the
            // store, a rename by the semantic engine (never by splicing the identifier in place,
            // which would leave every use of it behind). A plain edit applies the byte-range
            // replacement — or, when the offer touches several places (a rewrite and its import),
            // all of them as one undo. An offer that names a selection (the placeholder it wrote)
            // applies the same way and then selects it.
            run: o.action
              ? () => void runIntentionAction(o, path)
              : o.select
                ? () => applyOfferSelecting(o)
                : o.edits?.length
                ? () => void editorComp?.replaceByteRanges(
                  (o.edits ?? []).map((e) => ({ startByte: e.start, endByte: e.end, text: e.text })),
                )
                : () => editorComp?.replaceByteRange(o.start, o.end, o.replacement),
          });
        }
      }
    }
    // A language server's code actions ARE this language's Alt+Enter list: for Rust that is
    // "import HashMap", "fill match arms", "add missing lifetime", each computed with full type
    // knowledge. Offered in the same popup as the Java intentions rather than in a second menu —
    // the user's gesture is "what can you do here", and which engine answers is not their problem.
    if (isLspFileOf(path)) {
      const src = editorComp.getValue();
      const sel = editorComp.selectionRange();
      const u2b = makeU16ToByte(src);
      const start = u2b(sel.from);
      const end = u2b(sel.to);
      // Both questions asked at once. Expanding a macro is not a code action — it is
      // rust-analyzer's own request — but "what can you do where I am standing" is one gesture, so
      // it belongs in the same list rather than behind a chord you have to know about.
      //
      // Asked speculatively rather than guessed from the text: the server answers `null` off a
      // macro call straight from its syntax tree, which costs a fraction of the assists request
      // running beside it, and it answers with the *name*. A `ident!`-shaped regex here would both
      // offer the row on `a != b` and miss a caret inside a nested expansion. The answer is also
      // the expansion itself, so picking the row opens the modal with nothing left to wait for.
      const [actions, macro] = await Promise.all([
        lspCodeActions(path, src, start, end).catch(() => []),
        isRustFileOf(path)
          ? lspExpandMacro(path, src, editorComp.caretByteOffset()).catch(() => null)
          : Promise.resolve(null),
      ]);
      if (activePath === path) {
        if (macro) {
          dynamic.push({
            id: 'expand-macro',
            label: `Expand ${macro.name}!`,
            icon: Wand2,
            category: 'intention',
            run: () => { macroView = macro; },
          });
        }
        for (const a of orderedActions(actions)) {
          // A disabled action is shown with its reason rather than hidden: "cannot extract:
          // selection crosses a block" tells you what to change, an absent menu item does not.
          const label = a.disabled ? `${a.title} — ${a.disabled}` : a.title;
          dynamic.push({
            id: `lsp:${a.title}`,
            label,
            icon: a.kind.startsWith('refactor') ? Wand2 : Braces,
            // A server's own kinds map onto the sections: `quickfix` repairs, `refactor` reshapes,
            // anything else (`source.organizeImports`, an unkinded assist) improves.
            category: a.kind.startsWith('quickfix')
              ? 'fix'
              : a.kind.startsWith('refactor') ? 'refactor' : 'intention',
            preferred: a.preferred && !a.disabled,
            disabled: !!a.disabled,
            run: a.disabled ? () => {} : () => void runCodeAction(path, a),
          });
        }
      }
    }
    // The Java refactorings — extract method / variable / constant, inline variable / method. In the
    // same list as everything else for the same reason the server's assists are: the gesture is
    // "what can you do here", and which engine answers is not the user's problem.
    //
    // Asked with the SELECTION and not the caret, because that is what half of them are about: a
    // run of statements is an extract-method and the same caret with nothing selected is not.
    if (isJavaFileOf(path)) {
      const src = editorComp.getValue();
      const sel = editorComp.selectionByteRange();
      const offers = await refactorings(path, src, sel.start, sel.end).catch(() => []);
      if (activePath === path) {
        for (const offer of offers) {
          // A refusal is a row, greyed, carrying its reason — see `bennu/refactor.ts`.
          dynamic.push({
            id: `refactor:${offer.id}`,
            label: offer.reason ? `${offer.label} — ${offer.reason}` : offer.label,
            icon: Wand2,
            category: 'refactor',
            disabled: !!offer.reason,
            run: offer.reason
              ? () => {}
              // A row that ends in `…` asks which type rather than editing. Two different
              // gestures, and the backend says which this is — the editor does not read it off
              // the label.
              : offer.picks_target
                ? () => void pickMoveTarget(path, offer)
                : () => void runRefactoring(path, offer.id),
          });
        }
      }
    }

    // The Generate flows arrive with the Java offers: the backend is what can tell a caret among a
    // class's members from one inside a method or on an unimported type, where they do not belong.
    const items = orderIntentions(dynamic);
    if (!items.length) {
      toastStore.show('No context actions here', 'info');
      return;
    }
    bennuIntentionsStore.openWith(items, anchor);
  }

  /**
   * Apply a chosen refactoring.
   *
   * The plan is asked for **again** here rather than carried from the menu: opening the list and
   * picking a row are two moments, and a keystroke between them would leave the edits describing
   * text that no longer exists. The backend recomputes against the buffer sent with this call, so
   * the offsets always belong to the document they land in.
   *
   * Everything arrives as one `replaceByteRanges`, so the whole refactoring — the call, the moved
   * body, the import — is one undo.
   */
  async function runRefactoring(path: string, id: string, target?: MoveTarget) {
    const src = editorComp?.getValue() ?? '';
    const sel = editorComp?.selectionByteRange() ?? { start: 0, end: 0, empty: true };
    let plan: RefactorPlan;
    try {
      plan = await refactorPlan(path, src, sel.start, sel.end, id, target);
    } catch (e) {
      toastStore.show(String(e), 'error');
      return;
    }
    await applyRefactorPlan(path, plan);
  }

  /**
   * A refactoring the short command named in words (`estrai le righe 40-60 in un metodo calcolaSconto`, `sposta il
   * metodo in PrezzoService`): the lines it said are selected, the row of the Alt+Enter list it names is planned and
   * applied as if picked, and what it introduced is renamed to the name it said. A move to a class the list does not
   * carry is asked of the index; a class the index does not know opens the picker.
   */
  export async function runRefactorWords(words: RefactorWords) {
    const path = activePath;
    if (!path || !editorComp) return;
    if (words.lines) {
      const span = lineSpan(editorComp.getValue(), words.lines[0], words.lines[1]);
      if (!span) {
        toastStore.show(`Bennu: il file non ha la riga ${words.lines[0]}`, 'info');
        return;
      }
      editorComp.selectRange(span.from, span.to);
    }
    const src = editorComp.getValue();
    const sel = editorComp.selectionByteRange();
    const offers = await refactorings(path, src, sel.start, sel.end).catch(() => []);
    if (activePath !== path) return;
    const choice = chooseOffer(offers, words);
    if (!choice) {
      toastStore.show(noOfferReason(offers, words), 'info');
      return;
    }
    if (choice.picks) {
      const targets = await moveTargets(path, src, sel.start, sel.end, choice.offer.id).catch(() => []);
      const target = targets.find((t) => t.name === words.target);
      if (!target) {
        void pickMoveTarget(path, choice.offer);
        return;
      }
      await runRefactoring(path, choice.offer.id, target);
    } else {
      await runRefactoring(path, choice.offer.id);
    }
    // the plan leaves its introduced name selected: that is what the said name goes on
    if (words.name && choice.offer.name && editorComp.getSelectionText() === choice.offer.name && words.name !== choice.offer.name) {
      openRename(words.name);
    }
  }

  /**
   * Write a planned refactoring: its new file, its edits to other files, then its edits to this
   * buffer. Shared by every refactoring that arrives as a {@link RefactorPlan} — the Alt+Enter rows
   * and the dialogs that ask a question first (*Extract interface*).
   */
  async function applyRefactorPlan(path: string, plan: RefactorPlan) {
    if (activePath !== path) return;
    // The backend planned those edits against the file **on disk**, because it does not hold the
    // editor's buffers. An unsaved buffer for that file is different text, so every offset after
    // the first difference is wrong — and the apply path would drop the edits with "did not match"
    // and no way to say why. Saying it here, before anything moves, is the whole difference.
    const unsaved = plan.other_files.filter((f) => projectStore.isDirty(f));
    if (unsaved.length) {
      toastStore.show(
        `Save ${unsaved.map((f) => baseName(f)).join(', ')} first — this refactoring edits it, and the plan was made against what is on disk`,
        'warning',
      );
      return;
    }
    // A refactoring that also writes ANOTHER file — a member pulled up into its superclass, a
    // nested class given its own file — lands there first. The buffer edit is the one the user can
    // undo with a keystroke; doing it last means an interrupted apply leaves the code it came from
    // intact rather than a member deleted and written nowhere.
    if (plan.new_file) {
      const written = await projectStore.saveText(plan.new_file.path, plan.new_file.text);
      if (!written) {
        toastStore.show(`Couldn't create ${baseName(plan.new_file.path)}`, 'error');
        return;
      }
    }
    const elsewhere = plan.edits.filter((e) => e.file);
    if (elsewhere.length) {
      const failed = await projectStore.applyEdits(
        elsewhere.map((e) => ({ file: e.file, start: e.start, end: e.end, new_text: e.text })),
      );
      if (failed) {
        toastStore.show(`Could not apply the change in ${failed} file(s)`, 'error');
        return;
      }
    }
    editorComp?.replaceByteRanges(
      plan.edits
        .filter((e) => !e.file)
        .map((e) => ({ startByte: e.start, endByte: e.end, text: e.text })),
    );
    if (plan.new_file) {
      toastStore.show(`Created ${baseName(plan.new_file.path)}`, 'success');
    }
    if (plan.other_files.length) {
      toastStore.show(
        `Also changed ${plan.other_files.map((f) => baseName(f)).join(', ')}`,
        'info',
      );
    }
    // The introduced name is the one thing worth typing over, so the caret goes there. Nothing is
    // pre-selected: a rename is a separate, undoable gesture, and doing it for the user is how a
    // refactoring becomes something you have to undo twice.
    if (plan.caret !== null) editorComp?.selectByteRange(plan.caret, plan.caret + plan.name.length);
    if (plan.unresolved_type) {
      toastStore.show(
        `Declared with \`var\` — the type could not be resolved${
          bennuIndexStore.indexing ? ' while the index is still building' : ''
        }.`,
        'warning',
      );
    }
  }

  /**
   * Apply the move the picker's chosen target settles — the second half of {@link pickMoveTarget}.
   *
   * Exported because the picker is mounted beside the editor rather than inside it, the way every
   * other Bennu overlay is: it owns its visibility from the store, and the one thing it cannot own
   * is the buffer the edits land in.
   */
  export async function applyMoveTarget(target: MoveTarget) {
    const req = bennuRefactorStore.moveReq;
    bennuRefactorStore.closeMove();
    if (!req) return;
    // Only against the file it was asked about: a target chosen after switching tabs describes a
    // member that is not under the caret any more.
    if (activePath !== req.file) return;
    await runRefactoring(req.file, req.id, target);
  }

  /**
   * Ask which type a member is moving into, then run the move with that answer.
   *
   * The candidates come from the **index**, not the buffer, which is the whole reason this step
   * exists — a superclass in another file and a subtype declared elsewhere are invisible to the
   * list Alt+Enter was answered from. They are fetched while the picker is already open, so the
   * gesture never waits on a project that is still building; it says so instead.
   */
  async function pickMoveTarget(path: string, offer: { id: string; label: string; name: string }) {
    const src = editorComp?.getValue() ?? '';
    const sel = editorComp?.selectionByteRange() ?? { start: 0, end: 0, empty: true };
    bennuRefactorStore.startMove({
      id: offer.id,
      title: offer.label,
      member: offer.name,
      file: path,
    });
    try {
      const found = await moveTargets(path, src, sel.start, sel.end, offer.id);
      // The tab may have changed while the index answered; a list for another file is not an
      // answer to this question.
      if (bennuRefactorStore.moveReq?.file !== path) return;
      bennuRefactorStore.setMoveTargets(found);
    } catch (e) {
      bennuRefactorStore.closeMove();
      toastStore.show(String(e), 'error');
    }
  }

  /**
   * Run a language server's code action.
   *
   * Two halves, and both can be present: inline `edits` are applied straight away, and a
   * `command` asks the server to compute the rest — which comes back as a `workspace/applyEdit`
   * and lands through the same path (see the `onServerEdit` effect). Some actions are edits-only,
   * some are command-only, and rust-analyzer uses both.
   */
  async function runCodeAction(path: string, action: LspAction) {
    if (action.file_ops.length) {
      toastStore.show(
        `This action also needs: ${action.file_ops.join(', ')} — Bennu won't move files for a server`,
        'warning',
      );
    }
    if (action.edits.length) {
      await applyServerEdits(action.edits);
    }
    if (action.command) {
      const ok = await lspExecuteCommand(path, action.command, action.arguments);
      if (!ok) toastStore.show(`“${action.title}” could not be run`, 'error');
    }
  }

  /**
   * Format the buffer with the language's own formatter (`rustfmt`, for Rust).
   *
   * Byte-span edits applied through CodeMirror rather than a whole-document replace: the caret
   * keeps its place, the change is one undo step, and a formatter that only touched three lines
   * does not mark the whole file dirty.
   */
  export async function formatDocument() {
    const path = activePath;
    if (!path || !editorComp) return;
    // Java is formatted by Bennu's own formatter, a `.ptn` by the Patina package (`patina-fmt`, styled by the
    // project's `patina-fmt.toml`) and everything else by its server, and the backend routes between them — so
    // the only files with no formatter are the ones that are none of those.
    const patina = isPatinaFileOf(path);
    if (!isLspFileOf(path) && !isJavaFileOf(path) && !patina) {
      toastStore.show('No formatter for this file type', 'info');
      return;
    }
    const src = editorComp.getValue();
    // A selection narrows a Java or a Patina format to it (the language servers format whole files).
    const range = isJavaFileOf(path) || patina ? selectionBytes() ?? undefined : undefined;
    // The Patina formatter refuses a document that does not parse and says why: that sentence is shown, not
    // swallowed into "Already formatted" (which would say the opposite — that there was nothing to fix).
    const failed: { message: string | null } = { message: null };
    const edits = await formatBuffer(
      path,
      src,
      bennuSettingsStore.tabSize,
      bennuSettingsStore.indentStyle !== 'tabs',
      range,
    ).catch((e) => {
      if (patina) failed.message = String(e);
      return [];
    });
    if (failed.message) {
      toastStore.show(`Couldn't format: ${failed.message}`, 'error');
      return;
    }
    if (!edits.length) {
      // A formatter that returns nothing has nothing to change — which is the good outcome, and
      // worth saying so the user does not press it again wondering.
      toastStore.show('Already formatted', 'info');
      return;
    }
    editorComp.replaceByteRanges(
      edits.map((e) => ({ startByte: e.start, endByte: e.end, text: e.new_text })),
    );
  }

  /** Convert the selection (or the identifier at each caret) to a naming style; `'cycle'` moves it one step round. */
  export function convertCase(style: CaseStyle | 'cycle') {
    if (!editorComp?.convertCase(style)) toastStore.show('Put the caret in a name, or select the text to convert', 'info');
  }

  /** Format just the selected code of a Java buffer — `formatDocument` already narrows to a selection. */
  export async function formatSelection() {
    if (!selectionBytes()) {
      toastStore.show('Select the code to format first', 'info');
      return;
    }
    await formatDocument();
  }

  /**
   * Drop the imports the file does not use and put the rest in order.
   *
   * Java only — the answer comes from the same `unused-import` judgement the squiggles do, and no
   * other language here has one. One edit over the whole import block, so it is one undo step.
   */
  export async function optimizeImportsInBuffer() {
    const path = activePath;
    if (!path || !editorComp) return;
    if (!isJavaFileOf(path)) {
      toastStore.show('Imports can only be optimized in a Java file', 'info');
      return;
    }
    const edits = await optimizeImports(path, editorComp.getValue()).catch(() => []);
    if (!edits.length) {
      // Deliberately not "already in order": a file with a comment written among its imports is
      // also left alone (reordering would strand the comment above a different import), and
      // claiming it was already tidy would be a lie in that case.
      toastStore.show('No import changes', 'info');
      return;
    }
    editorComp.replaceByteRanges(
      edits.map((e) => ({ startByte: e.start, endByte: e.end, text: e.new_text })),
    );
  }

  /** Insert text at the caret (Generate modal → editor). Mirrors merula's insert. */
  export function insertAtCursor(text: string) { editorComp?.insertAtCursor(text); }

  /** The buffer and the caret in it, in the byte coordinates every backend span uses. `null` when
   *  no editor is mounted — a generator has nothing to work from. */
  export function caretContext(): { source: string; offset: number } | null {
    if (!editorComp) return null;
    return { source: editorComp.getValue(), offset: editorComp.caretByteOffset() };
  }

  /**
   * Apply a generator's byte-range edits as ONE undo step.
   *
   * One step because they are one action: the methods and the imports they need are not two things
   * the user did, and undoing half of it leaves code that does not compile. The backend already
   * ordered them highest-offset-first for callers that apply them one at a time; the editor's own
   * batch API remaps for us, so the order here does not matter.
   */
  export function applyGeneratedEdits(
    edits: readonly { start: number; end: number; replacement: string }[],
  ) {
    if (!editorComp || edits.length === 0) return;
    editorComp.replaceByteRanges(
      edits.map((e) => ({ startByte: e.start, endByte: e.end, text: e.replacement })),
    );
  }

  // A rename (or a server's edit, or a file rename's implied ones) that touches the file on screen
  // goes through the editor as ONE undo step, instead of the store writing the file and the editor
  // swapping its whole document — which empties the undo history. See `setLiveEditApplier`.
  $effect(() =>
    projectStore.setLiveEditApplier((file, edits) => {
      if (!editorComp || !activePath || !isSamePath(file, activePath)) return false;
      return (
        editorComp.replaceByteRanges(
          edits.map((e) => ({ startByte: e.start, endByte: e.end, text: e.new_text })),
        ) > 0
      );
    }),
  );

  /**
   * Apply an Alt+Enter offer's edits as ONE undo step, then select the range its `select` names —
   * `this.client = null;` with `null` selected, so typing the real value replaces it.
   *
   * The range is resolved in bytes of the edited document before dispatching (the pure
   * `selectionAfterEdits`), and `selectByteRange` maps it to UTF-16 against the buffer the edits just
   * produced. A selection that resolves to nothing still applies the edits.
   */
  /**
   * Runs the Alt+Enter intention `id` at the caret, as if picked from the popup — what a short command that names one
   * (`converti i field dell'interfaccia in getter`) asks for. `false` (with a toast) when it does not apply here.
   */
  export async function runIntention(id: string, notHere: string): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp) return false;
    const offers = await ipcIntentionsAt(path, editorComp.getValue(), editorComp.caretByteOffset(), []).catch(() => []);
    const o = offers.find((x) => x.id === id);
    if (!o || activePath !== path) {
      toastStore.show(notHere, 'info');
      return false;
    }
    if (o.select) applyOfferSelecting(o);
    else if (o.edits?.length) editorComp.replaceByteRanges(o.edits.map((e) => ({ startByte: e.start, endByte: e.end, text: e.text })));
    else editorComp.replaceByteRange(o.start, o.end, o.replacement);
    editorComp.focus();
    return true;
  }

  function applyOfferSelecting(offer: IntentionOffer) {
    if (!editorComp || !offer.select) return;
    const edits = offerEdits(offer);
    const range = selectionAfterEdits(edits, offer.select);
    editorComp.replaceByteRanges(edits.map((e) => ({ startByte: e.start, endByte: e.end, text: e.text })));
    if (range) editorComp.selectByteRange(range.start, range.end);
    editorComp.focus();
  }

  /**
   * Insert generated code **as a snippet**: re-indented where it lands, with its tab stops armed.
   *
   * The same path an accepted abbreviation takes, so generated members behave in the buffer exactly
   * as a template typed inline does — Tab walks the holes, and two holes written with one number
   * are filled together.
   */
  export function insertGeneratedSnippet(
    offset: number,
    text: string,
    stops: readonly { start: number; end: number; group?: number }[],
  ) {
    editorComp?.insertSnippetAtByte(offset, offset, text, stops);
  }

  // ── Rename (Shift+F6) — inline ────────────────────────────────────────────────
  // An IntelliJ-style in-place rename: a small field anchored at the caret, pre-filled
  // with the symbol, that only accepts Java-identifier characters. Enter applies the
  // rename across the project (via `bennu_rename_apply`); Shift+Enter escalates to the
  // full preview modal; Esc cancels. The modal (BennuRenameModal) stays as that
  // preview surface.
  interface InlineRenameCtx { file: string; source: string; offset: number; initialName: string; }
  let renameOpen = $state(false);
  let renameName = $state('');
  let renameCtx = $state<InlineRenameCtx | null>(null);
  let renameAnchor = $state<{ x: number; y: number } | null>(null);
  let renameBusy = $state(false);
  let renameInputEl = $state<HTMLInputElement | null>(null);
  let renameBoxEl = $state<HTMLDivElement | null>(null);

  const JAVA_IDENT = /^[A-Za-z_$][A-Za-z0-9_$]*$/;
  const renameValid = $derived(
    !!renameCtx && JAVA_IDENT.test(renameName) && renameName !== renameCtx.initialName,
  );

  /** The identifier under the caret, if any. */
  export function wordAtCaret(): string | null {
    return editorComp?.wordAtCaret() ?? null;
  }

  /** Open the inline rename for the symbol under the caret. No-op (with a toast) when
   *  the caret isn't on an identifier. `suggested`: the new name a short command already said
   *  (`rinomina in customerName`): the field opens on it. */

  export function openRename(suggested?: string) {
    if (!activePath || !editorComp) return;
    const initial = editorComp.wordAtCaret() ?? '';
    if (!initial) { toastStore.show('Place the caret on a symbol to rename', 'info'); return; }
    renameCtx = {
      file: activePath,
      source: editorComp.getValue(),
      offset: editorComp.caretByteOffset(),
      initialName: initial,
    };
    renameAnchor = editorComp.coordsAtCaret();
    renameName = suggested || initial;
    renameOpen = true;
    queueMicrotask(() => renameInputEl?.select());
  }

  function closeInlineRename(refocus = true) {
    renameOpen = false;
    renameCtx = null;
    renameAnchor = null;
    if (refocus) focusEditor();
  }

  /** Strip anything that can't appear in a Java identifier as it's typed (spaces, `.`,
   *  `(`, …) so an invalid name can never be entered — a leading digit is still caught
   *  by `renameValid` (the commit stays disabled). */
  function onRenameInput() {
    const cleaned = renameName.replace(/[^A-Za-z0-9_$]/g, '');
    if (cleaned !== renameName) renameName = cleaned;
  }

  async function commitInlineRename() {
    const ctx = renameCtx;
    if (!ctx || !renameValid || renameBusy) return;
    const target = renameName;
    renameBusy = true;
    try {
      const { edits, file_rename } = await ipcRenameApply(ctx.file, ctx.source, ctx.offset, target);
      if (!edits.length) { toastStore.show('Nothing to rename here', 'info'); closeInlineRename(); return; }
      // The splicing is the store's (see `applyEdits`) — this only counts what it was asked to do,
      // for a message that says how far the rename reached.
      const files = new Set(edits.map((e) => e.file)).size;
      const failed = await projectStore.applyEdits(edits);

      // Then the file, if the type is what the file is named after. AFTER the edits, because the
      // edits are addressed to the old path — and not optional: Java ties a public top-level type
      // to its filename, so renaming one without the other leaves code that does not compile. This
      // is the half the inline path used to drop on the floor.
      let moved = '';
      if (file_rename) {
        const base = file_rename.to.split('/').pop() ?? file_rename.to;
        try {
          await projectStore.renameFile(file_rename.from, base);
          moved = ` · file renamed to ${base}`;
        } catch (e) {
          toastStore.show(`Renamed, but the file could not be renamed to ${base}: ${e}`, 'error');
          closeInlineRename();
          return;
        }
      }

      if (failed) {
        toastStore.show(`Renamed, but ${failed} file(s) could not be written`, 'error');
      } else {
        toastStore.show(
          `Renamed to “${target}” · ${edits.length} edit(s) in ${files} file(s)${moved}`,
          'success',
        );
      }
      closeInlineRename();
    } catch {
      toastStore.show('Rename failed', 'error');
    } finally {
      renameBusy = false;
    }
  }

  /** Escalate to the full preview modal (BennuRenameModal), carrying the caret context. */
  function openRenamePreview() {
    const ctx = renameCtx;
    closeInlineRename(false);
    if (ctx) bennuRefactorStore.openRename(ctx);
  }

  function onRenameKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && e.shiftKey) { e.preventDefault(); e.stopPropagation(); openRenamePreview(); }
    else if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); void commitInlineRename(); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeInlineRename(); }
  }

  /** Close the inline field when focus leaves it (unless it moves to the Preview
   *  button inside the same box). */
  function onRenameBlur(e: FocusEvent) {
    const box = renameBoxEl;
    if (box && e.relatedTarget instanceof Node && box.contains(e.relatedTarget)) return;
    closeInlineRename(false);
  }

  // ── Find usages (Alt+F7) ──────────────────────────────────────────────────────

  /** Core find-usages: query `bennu_references` at an explicit byte `offset` and fill the
   *  popover anchored at `anchor`, labelled `word`. Graceful: an unresolvable target shows
   *  the empty state, never throws. Shared by the caret-driven `findUsages` (Alt+F7) and
   *  the Ctrl+Click-on-a-declaration fallback (which passes the CLICK offset, not the
   *  caret). */
  async function runFindUsages(
    source: string,
    offset: number,
    anchor: { x: number; y: number } | null,
    word: string | null,
    ref: string | null = null,
  ) {
    if (!activePath) return;
    bennuRefactorStore.startUsages(anchor, word);
    try {
      // JSP/XML: the Java reference index is meaningless here. Resolve a page-scoped JSP
      // variable first (a `<c:set var>`/`${var}` under the caret → all its references),
      // then fall back to a Struts action reference (`action="…"` → every JSP that uses it).
      //
      // A server-backed buffer skips this branch: `bennu_references` is the right call for it
      // (the backend routes it to the server), and the JSP resolvers below would be asked about
      // a page that does not exist.
      if (!isJavaFile && !isLspBuffer && !isPatinaBuffer) {
        // A MyBatis mapper has its own idea of a use: the references to a `<resultMap>` / `<sql>`
        // across the project's mappers, or the Java callers of a statement.
        if (activePath.toLowerCase().endsWith('.xml') && isMapperSource(source)) {
          const mapperUsages = await ipcMybatisUsages(activePath, source, offset).catch(() => null);
          if (mapperUsages) {
            bennuRefactorStore.setUsages(mapperUsages.target_label, mapperUsages.usages);
            return;
          }
        }
        const nav = await ipcJspNav(activePath, source, offset).catch(() => null);
        if (nav && nav.usages.length) {
          bennuRefactorStore.setUsages(nav.label, nav.usages);
          return;
        }
        if (ref) {
          const av = await ipcActionUsages(activePath, ref).catch(() => null);
          if (av && av.usages.length) {
            bennuRefactorStore.setUsages(av.target_label, av.usages);
            return;
          }
        }
        bennuRefactorStore.setUsages(nav?.label ?? null, nav?.usages ?? []);
        return;
      }

      const res = await ipcReferences(activePath, source, offset, libraryOrigin());
      if (res && res.usages.length) {
        bennuRefactorStore.setUsages(res.target_label, res.usages);
        return;
      }
      bennuRefactorStore.setUsages(res?.target_label ?? null, res?.usages ?? []);
    } catch {
      bennuRefactorStore.setUsages(null, []);
    }
  }

  /**
   * The project file a **library source view** was opened from, or `undefined` for a project buffer.
   *
   * Inside a library view the buffer is under no project root, so the backend cannot tell from its
   * path which index holds the use sites or the implementors — it needs to be told. The registered
   * context is the precise answer but not always present: a tab restored from a previous session, or
   * one reached through the library→library chain, has the view without the registration.
   * `isDecompiledView` recognises those (it also tests the path), and the open project's root serves
   * as the origin just as well — the backend only uses it to pick a slot, and any path inside the
   * project picks the same one.
   */
  function libraryOrigin(): string | undefined {
    return decompiledCtx?.originFile ?? (isDecompiledView ? projectStore.project?.root : undefined);
  }

  /** Find usages of the symbol under the caret (Alt+F7) — opens the popover anchored
   *  there and fills it from `bennu_references`. */
  /**
   * Usages of the **component this file is** — the answer `findUsages` cannot give.
   *
   * A `.svelte` file has no declaration inside it to put the caret on: the file *is* the
   * component, and `<Foo />` in another file refers to the module rather than to anything
   * written here. Its server bridges that with a generated TypeScript shim, and the shim's
   * declaration sits at **the very start of the file** — so asking for references at offset 0 is
   * asking about the component, and it answers with the imports and the tags.
   *
   * A separate verb rather than a fallback inside Alt+F7: an Alt+F7 that quietly changes its
   * subject when the caret is not on a name would be answering a question nobody asked.
   */
  export async function findComponentUsages() {
    if (!activePath || !editorComp) return;
    await runFindUsages(
      editorComp.getValue(),
      0,
      editorComp.coordsAtCaret(),
      activePath.split(/[\\/]/).pop()?.replace(/\.svelte$/, '') ?? null,
    );
  }

  export async function findUsages() {
    if (!activePath || !editorComp) return;
    await runFindUsages(
      editorComp.getValue(),
      editorComp.caretByteOffset(),
      editorComp.coordsAtCaret(),
      editorComp.wordAtCaret(),
      // The reference token (a JSP `action="…"` value) for the Struts-action fallback.
      editorComp.refAtCaret(),
    );
  }

  // ── Macro expansion (Alt+Shift+M) ───────────────────────────────────────────────

  /** The expansion on screen, or null. Editor-owned because it is about the caret. */
  let macroView = $state<LspMacroExpansion | null>(null);

  /**
   * Expand the macro at the caret and show it.
   *
   * `quiet` is for the modal's own Re-expand: an explicit gesture deserves to be told when the caret
   * is not in a macro, but a re-expand that finds nothing should leave what is on screen alone rather
   * than replacing an expansion you were reading with an empty modal.
   */
  async function expandMacroAtCaret(quiet = false) {
    const path = activePath;
    if (!path || !editorComp || !isLspFileOf(path)) return;
    const found = await lspExpandMacro(path, editorComp.getValue(), editorComp.caretByteOffset())
      .catch(() => null);
    if (!found) {
      if (!quiet) toastStore.show('No macro call at the caret', 'info');
      return;
    }
    macroView = found;
  }

  /** Show what the macro at the caret expands to (Alt+Shift+M). */
  export function expandMacro() { void expandMacroAtCaret(); }

  // ── Call / type hierarchy (Ctrl+Shift+H / Ctrl+H) ──────────────────────────────

  /**
   * Build a hierarchy from the caret and show it in the bottom dock.
   *
   * The panel is opened first, before the answer is in: the tree takes a round-trip to prepare and
   * another per level, and a key that appears to do nothing for a second reads as a key that does
   * nothing. It shows its own "building" state, and says so if the caret was not on something a
   * hierarchy can be built from.
   */
  async function showHierarchy(kind: 'calls' | 'types') {
    // Java is answered by Bennu's own engine over the reference index, a `.ptn` by the Patina
    // package (who calls — it has no type hierarchy) and everything else by its server; the
    // backend routes between them, so the only files with no hierarchy are the ones none serves.
    if (!activePath || !editorComp) return;
    const patina = /\.ptn$/i.test(activePath);
    if (!isLspFileOf(activePath) && !isJavaFileOf(activePath) && !(patina && kind === 'calls')) return;
    bennuUiStore.showBottom('hierarchy');
    await bennuHierarchyStore.open(
      kind,
      activePath,
      editorComp.getValue(),
      editorComp.caretByteOffset(),
    );
  }

  /** Who calls the function at the caret (and, by direction, what it calls). */
  export function showCallHierarchy() { void showHierarchy('calls'); }
  /** What implements the type at the caret (and, by direction, what it is built on). */
  export function showTypeHierarchy() { void showHierarchy('types'); }

  // ── Go to implementation (Ctrl+Shift+B) ─────────────────────────────────────

  /**
   * What implements the interface / abstract type at the caret, or overrides the method there —
   * and, on a MyBatis mapper method, the XML statement implementing it.
   *
   * One answer jumps straight there; several open the same results popover find-usages uses, since
   * silently picking one of several implementors would be picking the one *we* ranked first.
   */
  export async function goToImplementation() {
    if (!activePath || !editorComp) return;
    const source = editorComp.getValue();
    const offset = editorComp.caretByteOffset();
    const anchor = editorComp.coordsAtCaret();
    const word = editorComp.wordAtCaret() || null;
    const res = await ipcImplementations(activePath, source, offset, libraryOrigin()).catch(() => null);
    if (!res || res.usages.length === 0) {
      toastStore.show('No implementations found', 'info');
      return;
    }
    if (res.usages.length === 1) {
      const only = res.usages[0];
      openDefinitionFile(only.file, only.start);
      return;
    }
    bennuRefactorStore.startUsages(anchor, word);
    bennuRefactorStore.setUsages(res.target_label, res.usages);
  }

  // ── Go to definition (Ctrl+B / Ctrl+Click) ────────────────────────────────────
  //
  // Resolves the JSP form/link **action reference** under the caret/click to its
  // definition via `bennu_definition` (the config fragment the `<action>` is
  // declared in + the class FQCN + the view JSP). We jump to the openable file
  // target — the config fragment, falling back to the view JSP — and surface the
  // class FQCN (a name, not a path) as info when that's all we have. Graceful:
  // an unresolvable ref just toasts, never throws.

  /** Guard against overlapping resolves (a fast double Ctrl+B): only the latest
   *  wins, so a stale result never yanks the editor to the wrong file. */
  let gotoDefSeq = 0;

  /** Open a resolved target file and scroll to the definition site. When a byte `offset` is
   *  known (the `<action>` element in the config fragment) we jump there so go-to lands on
   *  the declaration line, not the top of the file; else we scroll to the top. The goto relay
   *  drives the scroll after the cross-file open settles. */
  function openDefinitionFile(path: string, offset?: number) {
    // A go-to target may be a URL rather than a file: an XML document names its schema by
    // address, and no local copy of it may exist. Download it and open it HERE rather than in a
    // browser — not for convenience, but because the cached copy joins the catalog, so the file
    // that named it stops being answered by a fallback grammar and starts being answered by the
    // real one. The browser is only the consolation prize when the fetch fails.
    if (/^https?:\/\//i.test(path)) {
      void xmlFetchSchema(path)
        .then((local) => projectStore.openFile(local).then(() => extRefresh(projectStore.project?.root ?? '')))
        .catch((e) => {
          toastStore.show(`Could not download the schema — ${String(e)}`, 'error');
          void openUrl(path).catch(() => {});
        });
      return;
    }
    void projectStore.openFile(path).then(() => {
      if (offset && offset > 0) bennuUiStore.requestGotoOffset(offset);
      else bennuUiStore.requestGoto(1);
    });
  }

  /** Try the BE go-to-declaration for the symbol at `offset`. Resolves via `bennu_declaration`
   *  — which the backend answers with whichever engine owns the file, Bennu's Java index or a
   *  language server — and jumps to the declaring file + line. When the click/caret is
   *  **already on the declaration itself** (its name token in this same file — a method
   *  signature, or a variable/class/record decl), go-to-declaration would be a no-op, so we
   *  fall back to **find usages** at that offset (IntelliJ's Ctrl+Click / Ctrl+B behaviour on a
   *  declaration). Returns true when it handled the gesture; false (gracefully) when the BE
   *  isn't attached, the symbol is JDK/dep-jar resident, or the caret isn't on a symbol. */
  async function tryGoToDeclarationBE(offset: number, word: string | null): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp) return false;
    // Only in a buffer some engine can resolve. On a JSP/XML the Java resolver would parse the
    // text as Java and could mis-fire on a coincidental symbol name (the `viewTree` inside
    // `action="viewTree"` matching a Java method), hijacking the gesture before the
    // config-graph resolver (`bennu_definition`) gets its turn — so those keep going through
    // the chain below instead.
    // A Patina script too: the backend answers it through the extension that serves `.ptn`. Leaving it out sent the gesture down the
    // Java chain below, which has nothing to say about a `.ptn` and ended in silence.
    const resolvable = hasDeclarationEngine(path, path.toLowerCase().endsWith('.java'), isLspFileOf(path));
    if (!resolvable) return false;
    const source = editorComp.getValue();
    const target = await timed('go-to: declaration', () => ipcDeclaration(path, source, offset).catch(() => null));
    if (!target) return false;
    // On the declaration's own name span (same file, offset inside [start,end))? → usages.
    if (isSamePath(target.file, path) && offset >= target.start && offset < target.end) {
      // A method of a MyBatis mapper interface has a better answer than its usages: the XML
      // statement that implements it. Anything that is not a mapper method resolves to null here.
      if (isJavaFile && (await tryGoToMapperStatement(source, offset))) return true;
      await runFindUsages(source, offset, editorComp.coordsAtByteOffset(offset), word || null);
      return true;
    }
    // A Patina target that is not this project's to edit — a library view written out by the backend, or a mod this one depends on that
    // sits outside the open folder — opens through the same read-only view a decompiled class does.
    if (isPatinaBuffer && opensReadOnly(target.file, projectStore.project?.root)) {
      decompiledStore.register(target.file, { originFile: path, originSource: '', name: '', canDownload: false });
    }
    await openAt(target.file, target.line, target.col ?? 1);
    return true;
  }

  /** Java→XML: jump from the mapper method at `offset` to its `<select|insert|update|delete>`
   *  statement in the mapper XML. Resolves via `bennu_mapper_statement`; `null` (→ false) when the
   *  caret isn't on a mapper method, so the caller's usual go-to / find-usages gets its turn. */
  async function tryGoToMapperStatement(source: string, offset: number): Promise<boolean> {
    const path = activePath;
    if (!path) return false;
    const dirtyXml = projectStore.dirtyPaths
      .filter((p) => p.toLowerCase().endsWith('.xml'))
      .map((p) => ({ file: p, text: projectStore.sourceOf(p) }));
    const t = await ipcMapperStatement(path, source, offset, dirtyXml).catch(() => null);
    if (!t) return false;
    // By line and column, through the history: a bare byte-offset open is not recorded, and a jump
    // that is not recorded is one Back cannot return from.
    await openAt(t.file, t.line, t.col);
    return true;
  }

  /** Try JSP **page-scoped variable** go-to for the caret at `offset` — a `<c:set var>` /
   *  `<s:set var>` / `<c:forEach var>` declaration or an `${var}` / `%{var}` reference.
   *  Resolves via `bennu_jsp_nav`; everything is in THIS file (JSP variables are
   *  page-scoped), so we just move the caret to the declaration — no cross-file open, no
   *  project index needed. If the caret is already ON the declaration, jumping is a no-op, so
   *  fall back to find-usages (IntelliJ behaviour). Returns true when it handled the gesture. */
  async function tryGoToJspVar(offset: number): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || isJavaFile) return false;
    const source = editorComp.getValue();
    const nav = await ipcJspNav(path, source, offset).catch(() => null);
    if (!nav || !nav.declaration) return false;
    const d = nav.declaration;
    // Already on the declaration's own name span → show usages instead of a no-op jump.
    if (offset >= d.start && offset < d.end) {
      await runFindUsages(source, offset, editorComp.coordsAtByteOffset(offset), null);
      return true;
    }
    noteNavigation(d.line, d.col);
    editorComp.scrollToLineCol(d.line, d.col);
    return true;
  }

  /** Try go-to from a JSP form field / OGNL root (a `<s:textfield name="…">` etc.), or a
   *  `*-validation.xml` `<field name="…">`, under the caret to the **action class's** accessor for
   *  that property. Resolves via `bennu_action_property_target` (the form's action → class → its
   *  `get`/`set`/`is` for the property). Non-`.java` buffers only; `null` (→ false) when the caret
   *  isn't on a resolvable field so the include / action resolvers get their turn. */
  async function tryGoToActionProperty(offset: number): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || isJavaFile) return false;
    const source = editorComp.getValue();
    const t = await ipcActionPropertyTarget(path, source, offset).catch(() => null);
    if (!t) return false;
    openDefinitionFile(t.file, t.start);
    return true;
  }

  /** Try **Struts `<result>`** go-to for the caret in a config XML — a JSP path (`/WEB-INF/x.jsp`)
   *  opens that JSP; an OGNL/EL root (`${prop}`) jumps to the owning action's property accessor.
   *  Resolves via `bennu_struts_result_target`; a non-result token resolves to null → false. */
  async function tryGoToStrutsResult(offset: number): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || !path.toLowerCase().endsWith('.xml')) return false;
    const t = await ipcStrutsResultTarget(path, editorComp.getValue(), offset).catch(() => null);
    if (!t) return false;
    openDefinitionFile(t.file, t.start);
    return true;
  }

  /** Try **Struts `<action>`** go-to in a config XML — `method="…"` opens that method on the action
   *  class, `name="…"` opens the class. Resolves via `bennu_struts_action_target`; a caret on
   *  anything else resolves to null → false. */
  async function tryGoToStrutsAction(offset: number): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || !path.toLowerCase().endsWith('.xml')) return false;
    const t = await ipcStrutsActionTarget(path, editorComp.getValue(), offset).catch(() => null);
    if (!t) return false;
    openDefinitionFile(t.file, t.start);
    return true;
  }

  /** Ctrl+B inside a string that names a type — `@ConditionalOnClass(name = "…")`.
   *
   *  Follows what the backend **coloured**: `classRefSpans` is exactly the set of strings
   *  `spring::class_ref` says holds a class name, so the editor never decides for itself whether a
   *  string looks like an FQCN. That is the same rule the colour draws, which is what keeps the
   *  promise the colour makes — a span that looks followable is one. */
  async function tryGoToNamedClass(offset: number): Promise<boolean> {
    if (!editorComp) return false;
    // The chain speaks bytes and the spans are the editor's code units — the same conversion the
    // marks went through on the way in, run once here rather than kept in a parallel list.
    const pos = makeByteToU16(editorComp.getValue())(offset);
    const hit = classRefSpans.find((s) => pos >= s.from && pos <= s.to);
    if (!hit) return false;
    return await tryGoToDecompiled(hit.fqcn);
  }

  /** Last-resort go-to into a **library/JDK type** — a class/interface with no project source. The
   *  backend generates a signature-only Java stub from the class's bytecode (with a "decompiled"
   *  header) and this opens it. `name` is the type name under the caret (simple or FQCN). */
  async function tryGoToDecompiled(name: string): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || !name) return false;
    const src = editorComp.getValue();
    const loc = await ipcDecompiledSource(path, src, name).catch(() => null);
    if (!loc) return false;
    // Remember the origin (file/buffer/type) so the tab's "Download sources" button can fetch the
    // dependency's real sources against the same imports.
    decompiledStore.register(loc.file, {
      originFile: path,
      originSource: src,
      name,
      canDownload: loc.can_download,
    });
    openDefinitionFile(loc.file, loc.offset);
    return true;
  }

  /** Go-to from a **project file** into a library/JDK **member or type** — `list.add(…)` lands on
   *  `add` in `ArrayList`'s source view, not merely on the class.
   *
   *  The same backend call as {@link tryGoToLibraryNav}; the only difference is which file names
   *  the project. `library_declaration` takes `origin_file` purely to pick the project's classpath
   *  resolver and makes no assumption that the buffer is itself a library view, so a project buffer
   *  works unchanged — the resolution was simply never offered from here. */
  async function tryGoToLibraryMember(offset: number): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || !isJavaFile) return false;
    const loc = await timed('go-to: library member', () => ipcLibraryDeclaration(path, editorComp!.getValue(), offset).catch(() => null));
    if (!loc) return false;
    // Tracked with the same origin project, so the opened view is read-only and itself navigable.
    // No download banner: that needs the TYPE name to re-resolve the artifact, and the word under
    // the caret here is a member (`add`) — offering a button that cannot work is worse than not
    // offering it. Reaching the type by name still gets its banner (`tryGoToDecompiled`).
    decompiledStore.register(loc.file, {
      originFile: path,
      originSource: '',
      name: '',
      canDownload: false,
    });
    openDefinitionFile(loc.file, loc.offset);
    return true;
  }

  /** Go-to WITHIN a library/JDK source view: resolve the caret against the origin project's
   *  classpath resolver and open the target's source view (member-precise). Registers the target
   *  with the SAME origin project so navigation chains library → library. */
  async function tryGoToLibraryNav(offset: number): Promise<boolean> {
    // The registered context is the precise origin, but a library view reached any other way — a
    // tab restored from a previous session, a class opened from Go to Class / the hierarchy / the
    // Dependencies tab — has none. The open project's root picks the same classpath slot (the backend
    // only uses the origin to choose one), so it is a complete answer rather than a degraded one.
    const originFile = decompiledCtx?.originFile ?? projectStore.project?.root;
    if (!originFile || !editorComp) return false;
    const source = editorComp.getValue();
    const loc = await ipcLibraryDeclaration(originFile, source, offset).catch(() => null);
    if (!loc) return false;
    // On the declaration's own name: nowhere to go, so the uses — what the gesture does on the name of
    // a project declaration — rather than a jump to where the caret already is.
    const word = editorComp.wordAtCaret();
    if (
      word &&
      isSamePath(loc.file, activePath ?? '') &&
      offset >= loc.offset &&
      offset <= loc.offset + new TextEncoder().encode(word).length
    ) {
      await runFindUsages(source, offset, editorComp.coordsAtByteOffset(offset), word);
      return true;
    }
    // The target is another library view — track it (same origin project) so it's read-only and
    // itself navigable. A chained target doesn't carry the type name for the download button, so its
    // banner is suppressed (canDownload: false); the initial go-to tab keeps its download banner.
    decompiledStore.register(loc.file, {
      originFile,
      originSource: '',
      name: '',
      canDownload: false,
    });
    openDefinitionFile(loc.file, loc.offset);
    return true;
  }

  /** The current tab's decompiled-view context (present only for a JDK/library source view), and
   *  whether it's a read-only decompiled path (by the data-dir `/decompiled/` segment — robust for
   *  restored tabs too). */
  /** A built-in code template, written out to be read: compiled into Bennu, so nothing typed here could be kept. */
  const isBuiltinTemplate = $derived(isBuiltinTemplatePath(activePath));
  // A decompiled view lives in the data dir (never under a project root → always "foreign"); the
  // `isForeign` guard means a real project package literally named `decompiled` isn't made read-only.

  /** Fetch the dependency's real sources for the current decompiled tab (a tracked backend job). On
   *  success the backend emits `sources-ready`, which reloads the tab with the real source. */
  async function downloadTabSources() {
    const path = activePath;
    const ctx = decompiledCtx;
    if (!path || !ctx || decompiledStore.isDownloading(path)) return;
    decompiledStore.markDownloading(path);
    try {
      // `path` is the open decompiled tab — the backend echoes it back to reload / clear the spinner.
      await ipcDownloadSources(ctx.originFile, ctx.originSource, ctx.name, path);
      toastStore.show('Downloading sources…', 'info');
    } catch (e) {
      decompiledStore.clearDownloading(path);
      toastStore.show(`Couldn't download sources: ${e}`, 'error');
    }
  }

  /** Try JSP **include / view reference** go-to for the token under the caret — a path in a
   *  `<%@ include file>` directive, `<jsp:include page>`, `<s:include value>`, `<c:import url>`,
   *  … pointing at another JSP view/fragment. Resolves via `bennu_jsp_include_target` (absolute
   *  paths against the webapp root, relative against the JSP's own dir) and opens the referenced
   *  file. Only runs for non-`.java` buffers; a computed / external / non-existent path resolves
   *  to `null` and this returns false so the action resolver gets its turn. */
  async function tryGoToJspInclude(ref: string): Promise<boolean> {
    const path = activePath;
    if (!path || isJavaFile || !ref) return false;
    const target = await ipcJspIncludeTarget(path, ref).catch(() => null);
    if (!target) return false;
    await openAt(target, 1);
    return true;
  }

  /** Try to resolve `word` to a project CLASS declaration — an instant, offline fallback
   *  (from the FE class index). Accepts a **simple name** (`FooAction`) or a dotted **FQCN**
   *  (`com.x.FooAction`, as a struts/spring `class="…"` carries): a simple name matches by
   *  `simple` then by an FQCN ending in `.word`; an FQCN matches exactly then by its last
   *  segment. Jumps to the declaring file + line. Returns true when it jumped. */
  async function tryGoToClassDeclaration(word: string): Promise<boolean> {
    const root = projectStore.project?.root;
    if (!root || !word) return false;
    const isFqcn = /^[A-Za-z_$][A-Za-z0-9_$.]*$/.test(word) && word.includes('.');
    const isSimple = /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(word);
    if (!isFqcn && !isSimple) return false;
    const classes = await bennuIndexStore.classesForRoot(root).catch(() => null);
    if (!classes) return false;
    const last = word.split('.').pop() ?? word;
    const hit = isFqcn
      ? (classes.find((c) => c.fqcn === word) ?? classes.find((c) => c.simple === last))
      : (classes.find((c) => c.simple === word) ?? classes.find((c) => c.fqcn.endsWith('.' + word)));
    if (!hit) return false;
    await openAt(hit.file, hit.line);
    return true;
  }

  /** Whether the byte `offset` sits inside the value of a `class="…"` attribute of an XML tag. */
  function onXmlClassAttribute(offset: number): boolean {
    if (!editorComp || !activePath?.toLowerCase().endsWith('.xml')) return false;
    const src = editorComp.getValue();
    const pos = makeByteToU16(src)(offset);
    const tagStart = src.lastIndexOf('<', pos);
    if (tagStart < 0 || src.lastIndexOf('>', pos - 1) > tagStart) return false;
    return /\sclass\s*=\s*(["'])[^"']*$/.test(src.slice(tagStart, pos));
  }

  /** Try go-to on a **config XML** (struts/spring/tiles `.xml`) reference under the caret —
   *  a `class="…"` value that is either an FQCN (handled by {@link tryGoToClassDeclaration})
   *  or a Spring **bean id**. Resolves the bean id to its impl FQCN via `bennu_bean_class`,
   *  then opens that class. Returns true when it jumped. Only meaningful in an `.xml` file. */
  async function tryGoToXmlClass(ref: string): Promise<boolean> {
    const path = activePath;
    if (!path || !ref || !path.toLowerCase().endsWith('.xml')) return false;
    // A dotted FQCN opens directly from the class index.
    if (await tryGoToClassDeclaration(ref)) return true;
    // Otherwise treat it as a Spring bean id → resolve to its impl class, then open it.
    const fqcn = await ipcBeanClass(path, ref).catch(() => null);
    if (fqcn) return tryGoToClassDeclaration(fqcn);
    return false;
  }

  /**
   * Try **framework-extension** navigation for the caret at `offset`.
   *
   * One call covers every framework target because the backend resolves them behind one
   * seam: a `${property}` key, a `@Qualifier` / SpEL `@bean` reference, an injected
   * field's candidate beans, — in a bean XML — `class=`, `ref=` and `<property name=>`, and
   * across the Bevy material seam: a `"shaders/x.wgsl"` inside an `impl Material` → the shader,
   * and a `.wgsl` → the materials that run it. Empty on a caret that is none of those, which is
   * most of a file.
   *
   * With several candidates it **asks**, anchoring the menu at the caret — a bean with six
   * injection points has six real answers, and picking one silently hides that there were
   * others and lands on the one we ranked rather than the one you meant.
   */
  async function tryGoToFrameworkExt(offset: number): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp) return false;
    const targets = await timed('go-to: framework extensions', () => extNavigate(path, editorComp!.getValue(), offset).catch(() => []));
    if (targets.length === 0) return false;
    if (targets.length > 1) {
      const at = editorComp.coordsAtByteOffset(offset);
      if (at) {
        showTargetPicker(targets, at.x, at.y);
        return true;
      }
    }
    openDefinitionFile(targets[0].file, targets[0].offset);
    return true;
  }

  /** Try **MyBatis mapper-XML** navigation for the caret at `offset` — a statement `id` → the
   *  Java interface method (XML→Java), the mapper `namespace` → the interface type, an
   *  `<include refid>` → its `<sql>` fragment, a statement `resultMap="…"` → its `<resultMap>`.
   *  Resolves via `bennu_mybatis_nav`, which classifies purely by offset (no ref token needed).
   *  Intra-file targets move the caret here; a Java target opens the `.java` and jumps to the
   *  method/type line. Only meaningful in a mapper `.xml` (a non-mapper XML resolves to null →
   *  false, so the struts/spring `class=` resolver gets its turn). Returns true when it jumped. */
  async function tryGoToMybatis(offset: number, silent = false): Promise<boolean> {
    const path = activePath;
    if (!path || !editorComp || !path.toLowerCase().endsWith('.xml')) return false;
    const source = editorComp.getValue();
    if (!isMapperSource(source)) return false;

    const t = await ipcMybatisNav(path, source, offset).catch(() => null);
    if (t) {
      // By line and column, through the history, for every target: a byte-offset open is not
      // recorded by it, and a jump that is not recorded is one Ctrl+Alt+← cannot return from.
      await openAt(t.file, t.line, t.col);
      return true;
    }
    // A `<resultMap>` / `<sql>` declaration has nothing to jump to — it is the target — so what the
    // gesture means there is its usages (IntelliJ's behaviour on a declaration).
    const used = await ipcMybatisUsages(path, source, offset).catch(() => null);
    if (used) {
      bennuRefactorStore.startUsages(editorComp.coordsAtByteOffset(offset), editorComp.wordAtCaret() || null);
      bennuRefactorStore.setUsages(used.target_label, used.usages);
      return true;
    }
    // Anywhere else inside the mapper the framework's XML answer — the DTD's declaration of the tag
    // or attribute — is never what was asked for, so it is not given. Before `<mapper>` (the
    // DOCTYPE's own system id) the DTD is still the right place to go.
    if (offset > source.search(/<mapper\b/)) {
      if (!silent) toastStore.show('Nothing to go to here', 'info');
      return true;
    }
    return false;
  }

  /** Whether `source` is a MyBatis mapper (a `<mapper namespace="…">` root). */
  function isMapperSource(source: string): boolean {
    return /<mapper\b[^>]*\bnamespace\s*=/.test(source);
  }

  /** Resolve + navigate to the declaration of the symbol / `action` under the caret/click.
   *  Prefers the config fragment, then the view JSP; if only a class FQCN is known (no
   *  openable path), reports it. `silent` suppresses the "nothing found" feedback — used
   *  for **Ctrl+click**, where a click on any random token shouldn't pop a toast (IntelliJ
   *  stays quiet there); an explicit **Ctrl+B / palette** invocation keeps the feedback. */
  async function resolveDefinition(action: string, offset?: number, silent = false) {
    // The same gesture on the same spot while its chain is still running (a double Ctrl+B, a
    // double Ctrl+Click) is the same question asked twice: running it again opened the target
    // twice and pushed two history stops for one jump.
    const chainKey = `${activePath}\0${offset ?? ''}\0${action}`;
    if (chainKey === resolvingKey) return;
    resolvingKey = chainKey;
    const done = stopwatch('go-to: whole chain');
    // The whole resolution behind one in-progress mark. It is a chain of round trips —
    // and the last of them, a library type, has to be found on the classpath and read
    // out of an archive — so it can run for seconds with nothing on screen changing.
    // A `finally` and not an end-of-function call: the chain returns from a dozen
    // places, and a mark that outlives its navigation is a spinner that never stops.
    const token = bennuUiStore.beginNavigation(action || 'declaration');
    try {
      await resolveDefinitionIn(action, offset, silent);
    } finally {
      if (resolvingKey === chainKey) resolvingKey = null;
      done(action);
      bennuUiStore.endNavigation(token);
    }
  }
  /** The go-to chain currently in flight, so an identical repeat can be dropped. */
  let resolvingKey: string | null = null;

  /** The body of {@link resolveDefinition} — every resolution step, in order. */
  async function resolveDefinitionIn(action: string, offset?: number, silent = false) {
    const path = activePath;
    if (!path) return;
    // 0. Current tab IS a library/JDK source view → resolve the caret against the ORIGIN project's
    //    classpath resolver and open the target's source view (member-precise), chaining library →
    //    library. Runs BEFORE the project engine (a `/decompiled/` path ends in `.java` and would
    //    otherwise route into the project declaration and get nothing).
    //    (Not for a Patina view: its library is not on any classpath, and the Java resolver would answer about the wrong language.)
    if (offset != null && isDecompiledView && !isPatinaBuffer && (await tryGoToLibraryNav(offset))) return;
    // 1. BE go-to-declaration — any Java symbol (class/method/field/local) — when we have
    //    a byte offset to classify at. Authoritative + precise (jumps to the exact line).
    if (offset != null && (await tryGoToDeclarationBE(offset, action))) return;
    // 1-mybatis. MyBatis mapper XML: a statement `id` → the Java interface method, `namespace` →
    //     the interface, an `<include refid>` → its `<sql>`, a `resultMap="…"` → its
    //     `<resultMap>`. Offset-classified (needs no ref token); a non-mapper XML is a no-op.
    //     BEFORE the framework extensions: the XML extension answers any attribute value with the
    //     DTD declaration of the attribute, which won over the mapper's own `<resultMap>`.
    if (offset != null && (await tryGoToMybatis(offset, silent))) return;
    // 1-xml-class. `class="…"` in a config XML (a struts `<action>`, a Spring `<bean>`): the class it names —
    //     an FQCN, or a bean id resolved to its implementation. BEFORE the framework extensions for the same
    //     reason as MyBatis above: the XML extension answers any attribute value with the DTD's declaration of
    //     the attribute, and that is not where a Ctrl+click on a class name is going.
    if (offset != null && action && onXmlClassAttribute(offset) && (await tryGoToXmlClass(action))) return;
    // 1a. Framework extensions, BEFORE the server-backed stop below — because one of them now
    //     has something to say about a Rust file, and about a shader. A `"shaders/x.wgsl"`
    //     inside an `impl Material` is a string literal: rust-analyzer answers nothing about the
    //     inside of one by construction, and this is the only step that can. Same in the other
    //     direction, from a `.wgsl` to the materials that run it.
    //
    //     After the language's own answer, so a real symbol still wins; before the stop, because
    //     the stop is what kept this unreachable on exactly the two file kinds it is for.
    if (offset != null && (await tryGoToFrameworkExt(offset))) return;
    // 1a-bis. A class named as a STRING inside an annotation — `@ConditionalOnClass(name = "…")`.
    //     The step above already answered when the project declares it; this is the other case,
    //     which is the usual one: the class lives in a jar, so there is no file for a framework
    //     target to point at and the decompiled view is where it opens.
    if (offset != null && (await tryGoToNamedClass(offset))) return;
    // 1b. A server-backed buffer stops here. Everything below is a Java-stack resolver — a JSP
    //     page variable, a Struts action, a MyBatis statement, a library class from the
    //     classpath — and none of them has anything to say about a Rust file. Falling through
    //     would spend five round-trips to reach the same "nothing", and the last of them
    //     (`tryGoToDecompiled`) would ask the classpath for a type named after whatever word the
    //     caret happened to be on.
    if (isLspBuffer) {
      if (!silent) {
        const status = bennuLspStore.statusFor(path);
        // The reason matters here: "nothing to go to" and "the server is still indexing" look
        // identical to the user and mean completely different things.
        if (status && status.state === 'starting') {
          toastStore.show(`${status.name} is still starting — try again in a moment`, 'info');
        } else if (status && status.state === 'failed') {
          toastStore.show(status.message || `${status.name} is not running`, 'warning');
        } else {
          toastStore.show('Nothing to go to here', 'info');
        }
      }
      return;
    }
    // 1b-ptn. A Patina script stops here as well. Its engine is the one step above (`tryGoToDeclarationBE`), and everything below is
    //     Java-stack: a JSP variable, a Struts action, a classpath type named after whatever word the caret is on.
    if (isPatinaBuffer) {
      if (!silent) toastStore.show('Nothing to go to here', 'info');
      return;
    }
    // 1b. JSP page-scoped variable (a `<c:set var>`/`${var}` under the caret) — single-file,
    //     resolved off the buffer with no project index (only runs for non-`.java` files).
    if (offset != null && (await tryGoToJspVar(offset))) return;
    // 1b-bis. JSP form field / OGNL root, or a validation `<field name>`, → the action class's
    //     property accessor (its `get`/`set`/`is`). Non-`.java` files; a page var (above) wins first.
    if (offset != null && (await tryGoToActionProperty(offset))) return;
    // 1c. JSP include / view reference (a `<%@ include file>` / `<jsp:include page>` /
    //     `<s:include value>` path under the caret) — a `.jsp`/`.jspf` path is unambiguous, so
    //     resolve it before the Struts-action ref (they're disjoint). Non-`.java` files only.
    if (action && (await tryGoToJspInclude(action))) return;
    // 1c-ter. Struts config XML: a `<result>` body — a JSP path (open it) or an OGNL `${prop}` (jump
    //     to the owning action's property). Offset-classified; a non-result token is a no-op.
    if (offset != null && (await tryGoToStrutsResult(offset))) return;
    // 1c-quater. Struts config XML: `<action method="…">` → that method, `<action name="…">` → the class.
    if (offset != null && (await tryGoToStrutsAction(offset))) return;
    // 1d. Config XML (`struts.xml`/`spring-*.xml`/`tiles.xml`): a `class="…"` value — an FQCN
    //     or a Spring bean id — go to the Java class it names.
    if (action && (await tryGoToXmlClass(action))) return;
    // 2. Instant offline class-index fallback (types) when the BE resolver is cold.
    //    Not yet for a Java buffer: the index is matched by SIMPLE name and reads no imports, so
    //    ahead of the classpath steps below it hijacked every wildcard-imported library type the
    //    project happened to share a simple name with — `@Service` under
    //    `import org.springframework.stereotype.*;` opened the project's own `Service`. Java asks it
    //    last, once the classpath has said the name is not a library type.
    if (action && !isJavaFile && (await tryGoToClassDeclaration(action))) return;
    // 2b. A library/JDK **member** — `list.add(…)`, `LOGGER.info(…)`, `cipher.doFinal(…)`. The
    //     caret's receiver is typed against this project's classpath and the target is served
    //     member-precise, so it lands on the method rather than at the top of the class. Runs
    //     before the name-only fallback below, which can look up a TYPE name and nothing else:
    //     on `list.add` the word under the caret is `add`, which is no type, so without this
    //     step every library member go-to quietly did nothing.
    if (offset != null && (await tryGoToLibraryMember(offset))) return;
    if (action) {
      // A library/JDK type with no project source → its decompiled-from-bytecode stub.
      if (await tryGoToDecompiled(action)) return;
      // The class-index fallback, for Java, now that the classpath has declined the name.
      if (isJavaFile && (await tryGoToClassDeclaration(action))) return;
    } else {
      if (!silent) toastStore.show('Nothing to go to here', 'info');
      return;
    }
    const seq = ++gotoDefSeq;
    let res;
    try {
      // Pass the live JSP buffer + caret so the BE can fold an enclosing `<s:url namespace="…">`
      // onto a relative `action` when the bare name alone is ambiguous.
      const jspSrc = isJspFileOf(path) ? projectStore.sourceOf(path) : undefined;
      res = await ipcDefinition(path, action, jspSrc, offset);
    } catch {
      if (!silent && seq === gotoDefSeq) toastStore.show('Go to declaration unavailable', 'info');
      return;
    }
    if (seq !== gotoDefSeq) return; // superseded by a newer request
    if (!res) {
      if (!silent) toastStore.show(`No declaration for “${action}”`, 'info');
      return;
    }
    // Prefer the config fragment (where the <action> is declared); fall back to the
    // resolved view JSP. Both are file paths we can open. When jumping to the config
    // fragment, land on the `<action>` element (`config_offset`), not the top of the file.
    if (res.config_file) {
      openDefinitionFile(res.config_file, res.config_offset);
      return;
    }
    if (res.view_jsp) {
      openDefinitionFile(res.view_jsp);
      return;
    }
    // Only a class FQCN resolved — try to open that class from the index, then its decompiled stub;
    // else report it.
    if (res.class_fqcn) {
      if (await tryGoToClassDeclaration(res.class_fqcn)) return;
      if (await tryGoToDecompiled(res.class_fqcn)) return;
      if (!silent) toastStore.show(`Maps to ${res.class_fqcn}`, 'info');
      return;
    }
    if (!silent) toastStore.show(`No declaration for “${action}”`, 'info');
  }

  /** Go to declaration of the symbol / action reference under the caret (Ctrl+B / palette).
   *  No-op (with a toast) when nothing reference-like is under the caret. */
  export function goToDefinition() {
    if (!activePath || !editorComp) return;
    const ref = editorComp.refAtCaret() ?? editorComp.wordAtCaret() ?? '';
    void resolveDefinition(ref, editorComp.caretByteOffset());
  }

  /** Ctrl/Cmd+Click seam from the editor: the reference token at the click position (an
   *  identifier, a string-literal's contents, or a path) + the clicked byte offset → go
   *  to declaration/definition. **Silent** on failure — a Ctrl+click that lands on nothing
   *  resolvable just does nothing, rather than popping a toast every time. */
  function onEditorGoto(word: string, _view: EditorView, byteOffset: number) {
    if (!activePath) return;
    void resolveDefinition(word, byteOffset, true);
  }

  // ── Editor context menu (right-click) ─────────────────────────────────────────
  /** Generate (constructors/getters/setters) is Java-only — its source scan is a Java
   *  outline, meaningless (and historically a freeze risk) on a `.jsp`/XML file. */
  const isJavaFile = $derived(isJavaFileOf(activePath));
  const isJspFile = $derived(isJspFileOf(activePath));
  /** A buffer a language server owns. Its navigation goes through the shared handlers (which the
   *  backend routes), so what this gates is the JSP/Struts/XML resolvers that must NOT be asked
   *  about it. */
  const isLspBuffer = $derived(isLspFileOf(activePath));
  /** A Patina script. Its navigation is the backend's (`bennu_declaration` / `bennu_references`, answered by the extension that serves `.ptn`), and the
   *  JSP/Struts/MyBatis resolvers must not be asked about it. */
  const isPatinaBuffer = $derived(isPatinaFileOf(activePath));
  /** Struts is on this project at all. The `*-validation.xml` tooling means nothing without it —
   *  a toolbar button that would create a file no framework reads is a button that teaches the
   *  wrong thing about the project. */
  const hasStruts = $derived(
    projectStore.capabilities?.struts_xml_config === true
      || projectStore.capabilities?.struts_convention === true,
  );
  /** Icon key → glyph, for a contributed toolbar action. An extension names what the action
   *  IS (`column`, `clock`, `search`); the mapping to a picture is the frontend's, and an
   *  unknown key falls back rather than leaving a hole — so an extension can add an action
   *  without waiting for a UI build to learn its icon. */
  const ACTION_ICONS: Record<string, typeof Database> = {
    database: Archive,   // a repository
    columns: Layers,     // a projection
    column: ListPlus,    // an attribute
    clock: Zap,          // a lifecycle callback
    query: Bookmark,     // a named query
    search: Search,      // a query method
    pencil: Pencil,      // a bulk write
  };
  const actionIcon = (kind: string) => ACTION_ICONS[kind] ?? Wand2;
  /** The hue each kind of thing wears, the same on the button and in the dialog it opens, and
   *  matching the gutter mark where there is one (a repository is amber everywhere). Colour
   *  separates "what am I about to write" at a glance; a row of identical grey outlines made
   *  the reader read six tooltips to find one. */
  const ACTION_TINTS: Record<string, string> = {
    database: 'var(--syntax-function, #ffc66d)',
    columns: 'var(--syntax-type, #4ec9b0)',
    column: 'var(--success)',
    clock: 'var(--warning)',
    query: 'var(--info)',
    search: 'var(--info)',
    pencil: 'var(--syntax-keyword, #cc7832)',
  };
  const actionTint = (kind: string) => ACTION_TINTS[kind] ?? 'var(--text-secondary)';
  /** The same idea for the fixed tools of the bar (the ones no extension contributes), so the
   *  whole row reads as colour-coded rather than half coloured and half grey. */
  const TOOL_TINTS = {
    i18n: 'var(--syntax-type, #4ec9b0)',
    reference: 'var(--info)',
    validation: 'var(--success)',
    tag: 'var(--syntax-keyword, #cc7832)',
    preview: 'var(--syntax-type, #4ec9b0)',
    wand: 'var(--accent)',
    goto: 'var(--syntax-number, #6897bb)',
  } as const;

  /** Buttons the loaded plugins put on THIS file's toolbar.
   *
   *  A plugin declares which files it belongs on (`path_pattern`), so the bar keeps meaning
   *  "what kind of file is this" rather than growing a fixed row of plugin icons. Nothing
   *  here knows what any of them do — the host fires the action and the plugin decides. */
  const pluginToolbar = $derived(
    editorToolbarButtons(contributionStore.forPoint(EDITOR_TOOLBAR_POINT), activePath),
  );

  /** A dropdown built from one contributed action's children. */
  function actionMenu(a: ExtAction): DropdownItem[] {
    return a.children.map((c) => ({
      kind: 'item' as const,
      id: c.id,
      label: c.label,
      onclick: () => bennuUiStore.openJpaGenerate(c.id, activePath),
    }));
  }

  // JSP/JSTL/Struts tag snippets for the editor toolbar's "Insert tag" menu. Each inserts at the
  // caret via the shared `insertAtCursor`; `$0`-free plain text keeps it grammar-agnostic (the
  // placeholders are ordinary text the user overtypes). Kept declarative so adding a tag is one line.
  const JSP_SNIPPETS: { id: string; label: string; text: string }[] = [
    { id: 'c-set',     label: '<c:set>',     text: '<c:set var="name" value="${value}" />' },
    { id: 's-set',     label: '<s:set>',     text: '<s:set var="name" value="%{value}" />' },
    { id: 's-property', label: '<s:property>', text: '<s:property value="%{value}" />' },
    { id: 's-iterator', label: '<s:iterator>', text: '<s:iterator value="%{list}" var="item">\n  \n</s:iterator>' },
    { id: 'c-foreach', label: '<c:forEach>', text: '<c:forEach var="item" items="${list}">\n  \n</c:forEach>' },
    { id: 's-if',      label: '<s:if>',      text: '<s:if test="%{condition}">\n  \n</s:if>' },
    { id: 'c-if',      label: '<c:if>',      text: '<c:if test="${condition}">\n  \n</c:if>' },
    { id: 's-url',     label: '<s:url>',     text: '<s:url var="url" action="actionName" />' },
    { id: 's-text',    label: '<s:text>',    text: '<s:text name="key" />' },
    { id: 's-textfield', label: '<s:textfield>', text: '<s:textfield name="field" label="Label" />' },
  ];
  const snippetMenu = $derived<DropdownItem[]>([
    { kind: 'separator', label: 'Insert tag' },
    ...JSP_SNIPPETS.map((s) => ({
      kind: 'item' as const, id: s.id, label: s.label, onclick: () => insertAtCursor(s.text),
    })),
  ]);
  /** Files that support semantic navigation (go-to declaration / find usages / rename).
   *  On anything else (plain text, markdown, properties, …) those actions are hidden from
   *  the context menu AND their shortcuts no-op — not offered where they can't resolve. */
  const supportsNav = $derived(supportsCodeNav(activePath));

  /** What each row of the Refactor submenu does, by id — rebuilt every time the menu opens. */
  const refactorRuns = new Map<string, () => void>();

  /**
   * The rows of the "Refactor" submenu: everything that can reshape the code under the caret or the selection.
   *
   * The Java rows are the backend's own list — extract, inline, move, each with the reason it cannot be done
   * where the caret is, so a refactoring that does not apply is greyed with its reason instead of absent (the
   * same rows Alt+Enter shows, see `openIntentions`). Rename, Add parameter and Convert Case are not in that
   * list, so they are added here. The backend is given a quarter of a second: a menu that waits for a slow
   * answer is worse than one that opens without the extract rows.
   */
  async function refactorMenuChildren(path: string): Promise<MenuItem[]> {
    refactorRuns.clear();
    const rows: MenuItem[] = [];
    const add = (item: MenuItem, run: () => void) => {
      refactorRuns.set(item.id, run);
      rows.push(item);
    };
    if (supportsNav) {
      add({ id: 'rf-rename', label: 'Rename…', icon: PenLine, iconColor: 'var(--accent)', shortcut: 'Shift+F6' }, openRename);
    }
    if (isJavaFileOf(path) && editorComp) {
      const src = editorComp.getValue();
      const sel = editorComp.selectionByteRange();
      const offers = await Promise.race([
        refactorings(path, src, sel.start, sel.end).catch(() => []),
        new Promise<never[]>((resolve) => setTimeout(() => resolve([]), 250)),
      ]);
      for (const offer of offers) {
        add(
          {
            id: `rf:${offer.id}`,
            label: offer.reason ? `${offer.label} — ${offer.reason}` : offer.label,
            icon: Wand2,
            iconColor: 'var(--warning)',
            disabled: !!offer.reason,
          },
          offer.picks_target ? () => void pickMoveTarget(path, offer) : () => void runRefactoring(path, offer.id),
        );
      }
      add({ id: 'rf-add-parameter', label: 'Add parameter…', icon: Wand2, iconColor: 'var(--warning)' }, openAddParameter);
      add({ id: 'rf-extract-interface', label: 'Extract interface…', icon: Wand2, iconColor: 'var(--warning)' }, openExtractInterface);
    }
    if (rows.length) rows.push({ id: 'sep-rf-case', label: '', separator: true });
    rows.push({
      id: 'convert-case', label: 'Convert Case', icon: CaseSensitive, iconColor: 'var(--info)',
      children: [
        { id: 'case-cycle', label: 'Next case', shortcut: 'Ctrl+Shift+W' },
        { id: 'sep-case', label: '', separator: true },
        ...CASE_MENU_STYLES.map((s) => ({ id: `case:${s}`, label: CASE_LABELS[s] }) as MenuItem),
      ],
    });
    return rows;
  }

  async function onEditorContextMenu(e: MouseEvent) {
    if (!activePath) return;
    e.preventDefault();
    // Move the caret to the click position first — the semantic actions below (go to
    // declaration / find usages / rename / generate) all classify at the caret, and a
    // right-click doesn't move it on its own, so without this they'd target wherever the
    // caret happened to be instead of the symbol under the pointer.
    editorComp?.setCaretAtCoords(e.clientX, e.clientY);
    const refactorRows = await refactorMenuChildren(activePath);
    if (!activePath) return;
    // The menu reads as groups — edit · navigate · generate · save · history — each behind a
    // separator, and each icon carries the colour of what it does, the way Corvus's commit menu
    // does. A group with nothing in it contributes no separator, so a plain-text file's menu is
    // just edit + save rather than a column of dividers.
    const sep = (id: string): MenuItem => ({ id, label: '', separator: true });
    // The verbs everyone reaches for sit in the icon bar at the top, as in the file tree's menu: cut, copy, paste,
    // rename (where it can resolve) and Imber, whose icon opens its actions as a menu with submenus.
    const quick: MenuAction[] = [
      { id: 'cut', label: 'Cut', icon: Scissors, iconColor: 'var(--warning)', shortcut: 'Ctrl+X' },
      { id: 'copy', label: 'Copy', icon: Copy, iconColor: 'var(--info)', shortcut: 'Ctrl+C' },
      { id: 'paste', label: 'Paste', icon: ClipboardPaste, iconColor: 'var(--success)', shortcut: 'Ctrl+V' },
      ...(supportsNav ? [{ id: 'rename', label: 'Rename…', icon: PenLine, iconColor: 'var(--accent)', shortcut: 'Shift+F6' } as MenuAction] : []),
      { id: 'imber', label: 'Ask Imber…', icon: Sparkles, iconColor: 'var(--color-tag)' },
    ];
    editorMenuAt = { x: e.clientX, y: e.clientY };
    // Navigation actions (go-to / usages) only where they can resolve.
    const navigate: MenuItem[] = supportsNav
      ? [
          { id: 'gotodef', label: 'Go to declaration', icon: Target, iconColor: 'var(--accent)', shortcut: 'Ctrl+B' },
          { id: 'gotoimpl', label: 'Go to implementation', icon: Target, iconColor: 'var(--accent)', shortcut: 'Ctrl+Shift+B' },
          { id: 'usages', label: 'Find usages', icon: SearchCode, iconColor: 'var(--accent)', shortcut: 'Alt+F7' },
        ]
      : [];
    // On a Spring property file: the one thing you reach for that the file cannot tell you —
    // the environment variable that overrides the line you are pointing at.
    const env: MenuItem[] = isSpringPropertyFile(activePath)
      ? [{ id: 'envvar', label: 'Show as environment variable…', icon: Variable, iconColor: 'var(--info)' }]
      : [];
    // ONE "Generate" submenu with every way to write code: the member dialog, a template, the
    // configuration-properties flows, then each generator of the backend's registry. They used to be five
    // entries and a second submenu, which made "where is it" a question; now it is one place.
    const generateRows: MenuItem[] = [
      ...(isJavaFile
        ? [
            { id: 'generate', label: 'Members…', icon: Wand2, iconColor: 'var(--success)', shortcut: 'Alt+Insert' } as MenuItem,
            { id: 'generate-template', label: 'From a template…', icon: Wand2, iconColor: 'var(--success)' } as MenuItem,
          ]
        : []),
      // Offered on the class that has something to write out: the keys it binds.
      ...(isJavaFile && activePath && projectStore.sourceOf(activePath).includes('@ConfigurationProperties')
        ? [{ id: 'config-properties', label: 'Configuration properties…', icon: Wand2, iconColor: 'var(--success)' } as MenuItem]
        : []),
      // And the other way round, on the file the keys are written in.
      ...(isSpringConfigTab
        ? [{ id: 'config-class', label: '@ConfigurationProperties class…', icon: Wand2, iconColor: 'var(--success)' } as MenuItem]
        : []),
      // The code generators this file can take — one entry per generator in the backend's registry.
      ...generatorRows(),
    ];
    const generate: MenuItem[] = [
      ...(generateRows.length
        ? [{ id: 'generate-menu', label: 'Generate', icon: Wand2, iconColor: 'var(--success)', children: generateRows } as MenuItem]
        : []),
      // A string literal is a pattern worth trying: opened in the tester, edits go back with the literal's own escaping.
      ...(editorComp && literalUnderCaret(regexAccess())
        ? [{ id: 'regex', label: 'Open in Regex Tester…', icon: RegexIcon, iconColor: 'var(--accent)', shortcut: 'Ctrl+Shift+X' } as MenuItem]
        : []),
      // The class under the pointer, tried out — offered where the lab has something to try it with.
      ...(isJavaFile && (projectStore.capabilities?.bean_validation || projectStore.capabilities?.jackson)
        ? [{ id: 'dtolab', label: 'Open in DTO Lab', icon: Beaker, iconColor: 'var(--info)', shortcut: 'Alt+Shift+J' } as MenuItem]
        : []),
    ];
    const save: MenuItem[] = [
      { id: 'save', label: 'Save', icon: Save, iconColor: 'var(--accent)', shortcut: 'Ctrl+S' },
    ];
    const past: MenuItem[] = [
      // Reachable from the buffer as well as from the tree: the moment you want the
      // previous version of a file is while you are looking at the current one, and going
      // to find its row in the tree first is the trip this saves.
      {
        id: 'local-history', label: 'Local History', icon: History, iconColor: 'var(--warning)',
        children: [
          { id: 'history', label: 'Show History', icon: History, iconColor: 'var(--warning)', shortcut: 'Alt+Shift+H' },
          {
            id: 'history-selection', label: 'Show History for Selection', icon: TextSelect,
            iconColor: 'var(--warning)', disabled: editorComp?.selectionLines().empty ?? true,
          },
        ],
      },
      // The three git questions about this file in one place, the way IntelliJ groups them under
      // Git. Corvus answers all of them, by path. "Show History for Selection" needs lines
      // highlighted, so it is greyed out rather than hidden: it is there to be discovered.
      {
        id: 'git', label: 'Git', icon: GitBranch, iconColor: 'var(--color-tag)',
        children: [
          { id: 'git-history', label: 'Show History', icon: GitCommitHorizontal, iconColor: 'var(--accent)' },
          {
            id: 'git-history-selection', label: 'Show History for Selection', icon: TextSelect,
            iconColor: 'var(--accent)', disabled: editorComp?.selectionLines().empty ?? true,
          },
          sep('sep-git'),
          {
            id: 'git-blame',
            label: bennuBlameStore.enabled ? 'Close Annotations' : 'Annotate with Git Blame',
            icon: UserSearch, iconColor: '#20b2aa',
          },
        ],
      },
    ];
    const refactor: MenuItem[] = [{
      id: 'refactor-menu', label: 'Refactor', icon: Wand2, iconColor: 'var(--warning)', children: refactorRows,
    }];
    const items: MenuItem[] = [navigate, env, refactor, generate, save, past]
      .filter((group) => group.length > 0)
      .flatMap((group, i) => (i === 0 ? group : [sep('sep' + i), ...group]));
    bennuContextMenuStore.show(e.clientX, e.clientY, items, onEditorMenuSelect, { actions: quick });
  }
  /** Where the editor's menu was opened: the Imber icon in its bar opens the assistant's menu on the same spot. */
  let editorMenuAt = { x: 0, y: 0 };
  /** Git history of the highlighted lines. The menu greys the entry out without a selection, but
   *  the palette entry can be run anywhere, so the empty case is answered here too. */
  /** Git history of the caret's line — or of the selected lines, when there are some. */
  export function showLineHistory() {
    const lines = editorComp?.selectionLines();
    if (!activePath || !lines) return;
    bennuGitHistoryStore.showSelection(activePath, lines.start, lines.end);
  }

  export function showSelectionHistory() {
    const lines = editorComp?.selectionLines();
    if (!activePath || !lines || lines.empty) {
      toastStore.show('Select the lines whose history you want first', 'info');
      return;
    }
    bennuGitHistoryStore.showSelection(activePath, lines.start, lines.end);
  }

  /** Local History of the highlighted lines — the revisions that changed them. */
  export function showLocalHistoryForSelection() {
    const lines = editorComp?.selectionLines();
    const root = projectStore.project?.root;
    if (!root || !activePath || !lines || lines.empty) {
      toastStore.show('Select the lines whose history you want first', 'info');
      return;
    }
    bennuHistoryStore.showSelection(root, activePath, lines.start, lines.end);
  }

  /** The generators of the backend's registry the open file can take, as rows of the Generate submenu. */
  function generatorRows(): MenuItem[] {
    const kind = isJavaFile ? 'java' : activePath?.toLowerCase().endsWith('.rs') ? 'rust' : 'none';
    const offered = generatorsStore.offeredFor(kind);
    if (offered.length === 0) return [];
    return [
      { id: 'sep-generators', label: '', separator: true },
      ...offered.map((g) => ({ id: `gen:${g.id}`, label: g.title.replace(/^Generate /, ''), icon: paletteIcon(g.icon), iconColor: 'var(--success)' }) as MenuItem),
    ];
  }

  function onEditorMenuSelect(id: string) {
    const refactorRun = refactorRuns.get(id);
    if (refactorRun) {
      refactorRun();
      return;
    }
    if (id.startsWith('case:')) {
      convertCase(id.slice(5) as CaseStyle);
      return;
    }
    if (id.startsWith('gen:')) {
      bennuUiStore.openCodeGenerator(id.slice(4));
      return;
    }
    switch (id) {
      case 'cut': editorComp?.cutSelection(); break;
      case 'case-cycle': convertCase('cycle'); break;
      case 'copy': editorComp?.copySelection(); break;
      case 'paste': void editorComp?.pasteClipboard(); break;
      case 'imber': showAssistantMenu(editorMenuAt.x, editorMenuAt.y); break;
      case 'gotodef': goToDefinition(); break;
      case 'gotoimpl': void goToImplementation(); break;
      case 'history':
        if (projectStore.project && activePath) bennuHistoryStore.show(projectStore.project.root, activePath);
        break;
      case 'git-blame': bennuBlameStore.toggle(activePath); break;
      case 'git-history': if (activePath) bennuGitHistoryStore.showFile(activePath); break;
      case 'git-history-selection': showSelectionHistory(); break;
      case 'history-selection': showLocalHistoryForSelection(); break;
      case 'usages': void findUsages(); break;
      case 'rename': openRename(); break;
      case 'generate':
        if (isJavaFile) bennuUiStore.openGenerate();
        else toastStore.show('Generate works on Java files', 'info');
        break;
      case 'generate-template': bennuUiStore.openTemplateGenerate('class'); break;
      case 'config-properties': bennuUiStore.openTemplateGenerate('config-properties'); break;
      case 'config-class': bennuUiStore.openConfigClass(); break;
      case 'envvar': void showEnvVar(); break;
      case 'dtolab': bennuDtoLabStore.openAtCaret(); break;
      case 'regex': openRegexTester(); break;
      case 'save':
        void projectStore.saveActive().then((ok) => { if (ok) toastStore.show('Saved', 'success'); });
        break;
    }
  }

  /**
   * Show the environment override for the property line under the pointer.
   *
   * The caret was already moved to the click by `onEditorContextMenu`, so the line is the one
   * that was right-clicked. Nothing is written — the modal is a thing to copy from.
   */
  async function showEnvVar() {
    const path = activePath;
    if (!path || !editorComp) return;
    const view = await springEnvVar(path, editorComp.getValue(), editorComp.caretByteOffset())
      .catch(() => null);
    if (!view) {
      toastStore.show('That line declares no property key', 'info');
      return;
    }
    envVarView = view;
  }

  // ── Tab-strip context menu (right-click a tab) ────────────────────────────────
  /** Right-click on a tab: the actions all target `path` (the clicked tab), NOT the
   *  active one — closeOthers/closeToRight are relative to what you clicked. */
  function onTabContextMenu(path: string, _item: TabItem, e: MouseEvent) {
    e.preventDefault();
    const idx = openPaths.indexOf(path);
    const hasOthers = openPaths.length > 1;
    const hasRight = idx >= 0 && idx < openPaths.length - 1;
    const items: MenuItem[] = [
      { id: 'close',        label: 'Close',            icon: X },
      { id: 'close-others', label: 'Close Others',     icon: XCircle, disabled: !hasOthers },
      { id: 'close-all',    label: 'Close All',        icon: XSquare },
      { id: 'close-right',  label: 'Close to the Right', icon: ArrowRightToLine, disabled: !hasRight },
      { id: 's1', label: '', separator: true },
      { id: 'copy-path',    label: 'Copy Path',        icon: Copy },
      { id: 'reveal',       label: 'Reveal in Project', icon: LocateFixed },
    ];
    bennuContextMenuStore.show(e.clientX, e.clientY, items, (id) => onTabMenuSelect(id, path));
  }
  function onTabMenuSelect(id: string, path: string) {
    switch (id) {
      case 'close':        projectStore.closeFile(path); break;
      case 'close-others': projectStore.closeOthers(path); break;
      case 'close-all':    projectStore.closeAll(); break;
      case 'close-right':  projectStore.closeToRight(path); break;
      case 'copy-path':
        void navigator.clipboard?.writeText(path).catch(() => { /* clipboard denied — ignore */ });
        break;
      case 'reveal':
        // Reveal targets the *active* file (the sidebar relay), so make the clicked
        // tab active first, then bump the relay.
        projectStore.setActive(path);
        bennuUiStore.revealActiveInTree();
        break;
    }
  }

  function commitGoto() {
    const m = gotoValue.match(/(\d+)(?:\s*[:,]\s*(\d+))?/);
    if (m) {
      const line = parseInt(m[1], 10);
      const col = m[2] ? parseInt(m[2], 10) : 1;
      if (line > 0) {
        noteNavigation(line, col); // Ctrl+G is a navigation, and Back must come back from it
        editorComp?.scrollToLineCol(line, col);
      }
    }
    gotoOpen = false;
  }
  function onGotoKey(e: KeyboardEvent) {
    if (e.key === 'Enter') { e.preventDefault(); commitGoto(); }
    else if (e.key === 'Escape') { e.preventDefault(); gotoOpen = false; editorComp?.focus(); }
  }
</script>

<!-- The pane is a place a tab can be dropped (`data-tab-drop`), and taking the focus anywhere inside it —
     a click on the strip, a key in the editor — makes it the focused pane. -->
<div
  class="ed"
  class:ed-drop-hot={tabDragStore.hot === String(pane)}
  data-tab-drop={String(pane)}
  data-pane={pane}
  onfocusin={() => projectStore.focusPane(pane)}
  onmousedowncapture={() => projectStore.focusPane(pane)}
  role="presentation"
>
  {#if openPaths.length > 0}
    <div class="ed-tabs">
      <Tabs
        items={tabs}
        value={activePath}
        variant="panel"
        size="sm"
        closable
        overflow
        draggable
        dropZone={String(pane)}
        onReorder={(from, to) => projectStore.reorderTab(pane, from, to)}
        onDropOnZone={(id, zone) => projectStore.moveTab(id, zone === 'new' ? 1 : (Number(zone) as PaneIndex))}
        onSelect={(id) => projectStore.setActive(id)}
        onClose={(id) => projectStore.closeFile(id)}
        onContextMenu={onTabContextMenu}
      />
    </div>

    <!-- The editor toolbar: breadcrumb (left) + file-type-specific actions (right). This is
         THE per-file action bar — new file-type tools slot into `.ed-actions`.
         Skipped for anything that opens as a preview — an image, a Word document — because each
         brings its own bar: every action here is about a document (go to line, reformat, the
         breadcrumb's symbol path) and a second row repeating the file name above a preview is
         just two toolbars. -->
    {#if !isPreviewTab}
    <div class="ed-toolbar">
      {#if markdownLive}
        <!-- One row, not two: in the live preview the file name is already on the tab, so the
             left of the bar carries the formatting strip (the same one Garrulus's notes have —
             toggles that follow the caret, the same commands as the Alt chords) instead of a
             breadcrumb that repeats it, and the right keeps the file's own tools. -->
        <div class="ed-crumbs ed-md">
          <MarkdownToolbar
            state={mdFormat}
            disabled={isDecompiledView || isBuiltinTemplate}
            onCommand={(cmd) => mdComp?.exec(cmd)}
          />
        </div>
      {:else}
        <div class="ed-crumbs">
          {#if isValidationFile}<ShieldCheck size={12} class="crumb-icon" />{/if}
          <span class="crumb last">{activePath ? baseName(activePath) : ''}</span>
        </div>
      {/if}
      <div class="ed-actions">
        <!-- What the frameworks offer to write into THIS file. Every button here was
             contributed by an extension that looked at the buffer, so an entity shows the entity
             authoring tools and a repository shows the query builders — and a class that is
             neither shows nothing at all rather than a row of disabled buttons.
             Not folded into the chain below: a Java file can be a Struts action AND an entity,
             and one of them silently winning is how a toolbar stops being trustworthy. -->
        <!-- Icon-only, throughout. A per-file action bar is glanceable or it is furniture: with
             labels this row was six words wide on an entity and the file name lost its space to
             it. Every icon carries its tooltip, and the tooltip is also the accessible name —
             `IconButton` makes that impossible to forget. -->
        {#if fwActions.length > 0}
          {#each fwActions as a (a.id)}
            {@const Icon = actionIcon(a.icon)}
            {#if a.children.length > 0}
              <!-- A dropdown, not a dialog tab strip: which shape you are writing is a decision
                   you have already made when you reach for this. -->
              <Dropdown items={actionMenu(a)} position="fixed" direction="down" width="230px">
                {#snippet trigger({ open, toggle })}
                  <IconButton swell
                    tooltip={a.detail || a.label}
                    size={26}
                    active={open}
                    ariaHasPopup
                    ariaExpanded={open}
                    onclick={toggle}
                  >
                    <span class="ed-menu-icon" style:color={actionTint(a.icon)}><Icon size={15} /><ChevronDown size={9} /></span>
                  </IconButton>
                {/snippet}
              </Dropdown>
            {:else}
              <IconButton swell
                tooltip={a.detail || a.label}
                size={26}
                onclick={() => bennuUiStore.openJpaGenerate(a.id, activePath)}
              >
                <span class="ed-act-icon" style:color={actionTint(a.icon)}><Icon size={15} /></span>
              </IconButton>
            {/if}
          {/each}
          <span class="ed-tsep"></span>
        {/if}
        {#if pluginToolbar.length}
          <!-- What the loaded plugins put on THIS file's toolbar. First in the row, because a
               plugin's button is the least expected thing here and burying it behind the
               file-type tools is how it stays undiscovered — which is the whole reason it is
               not only a palette entry. -->
          {#each pluginToolbar as b (b.id)}
            <IconButton swell
              tooltip={b.tooltip}
              size={26}
              onclick={() => {
                firePluginAction(b.pluginName, b.action, JSON.stringify({ path: activePath }))
                  .catch((e) => console.error(`plugin '${b.pluginName}': action '${b.action}' failed`, e));
              }}
            >
              <span class="ed-plugin-icon" style:color={b.color ?? undefined}>
                <PluginIcon name={b.icon} size={13} />
              </span>
            </IconButton>
          {/each}
          <span class="ed-tsep"></span>
        {/if}
        {#if isI18nBundle(activePath)}
          <!-- The affordance for a panel with no rail button. A translation bundle is the one file
               where the i18n panel has something to say, so the button exists exactly there — which
               makes the toolbar's contents the answer to "what kind of file is this", the same rule
               the contributed actions above follow. -->
          <IconButton swell
            tooltip="i18n — preview this translation, and write markup into it"
            shortcut="Alt+Shift+I"
            size={26}
            active={bennuUiStore.rightPanel === 'i18n'}
            onclick={() => bennuUiStore.toggleRight('i18n')}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.i18n}><Languages size={15} /></span>
          </IconButton>
          <span class="ed-tsep"></span>
        {/if}
        {#if isValidationFile}
          <!-- Struts validation-file tools. -->
          <IconButton swell tooltip="Validation reference" size={26} onclick={() => bennuUiStore.toggleDocs()}>
            <span class="ed-act-icon" style:color={TOOL_TINTS.reference}><BookOpen size={15} /></span>
          </IconButton>
          <IconButton swell
            tooltip="Add a validator chain to a field"
            size={26}
            variant="accent"
            onclick={() => bennuUiStore.openValidationCreator()}
          >
            <Plus size={13} />
          </IconButton>
          <span class="ed-tsep"></span>
        {:else if isJavaFile && hasStruts}
          <!-- On a Java action class: create (or open) its `<Class>-validation.xml`. Offered only
               where Struts is actually in use — see `hasStruts`. -->
          <IconButton swell
            tooltip="Create or open the Struts validation file for this action class"
            size={26}
            onclick={createValidationFile}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.validation}><ShieldCheck size={15} /></span>
          </IconButton>
          <span class="ed-tsep"></span>
        {:else if isJspFile}
          <!-- On a view JSP mapped from one or more actions: pick which action its OGNL is checked /
               navigated against (drives the "unknown property" lint + go-to for %{…} references).
               The one place a label survives: WHICH action is bound is state, not an action, and
               an icon cannot say `LoginAction`. -->
          {#if jspActionLabel}
            <Dropdown items={jspActionMenu} position="fixed" direction="down" width="240px">
              {#snippet trigger({ open, toggle })}
                <button class="ed-tbtn" class:active={open} onclick={toggle} use:tooltip={'Bind this view to a Struts action (for OGNL property checks / go-to)'} aria-haspopup="menu" aria-expanded={open}>
                  <Target size={12} /> {jspActionLabel} <ChevronDown size={11} />
                </button>
              {/snippet}
            </Dropdown>
            <span class="ed-tsep"></span>
          {/if}
          <!-- Only while a session key is typed by more than one Java write: which class this page means. -->
          {#if activePath}
            <JspSessionTypes path={activePath} />
            <JspVarDecls path={activePath} />
          {/if}
          <!-- On a JSP: an "Insert tag" menu that drops JSTL/Struts snippets at the caret. -->
          <Dropdown items={snippetMenu} position="fixed" direction="down" width="200px">
            {#snippet trigger({ open, toggle })}
              <IconButton swell
                tooltip="Insert a JSTL / Struts tag at the caret"
                size={26}
                active={open}
                ariaHasPopup
                ariaExpanded={open}
                onclick={toggle}
              >
                <span class="ed-menu-icon" style:color={TOOL_TINTS.tag}><Braces size={15} /><ChevronDown size={9} /></span>
              </IconButton>
            {/snippet}
          </Dropdown>
          <span class="ed-tsep"></span>
        {/if}
        {#if isHtmlTab}
          <!-- The page, rendered. Not a mode the editor is in — the source is one press away
               again — and gated the first time, because a page can run its own code. -->
          <IconButton swell
            tooltip={htmlPreviewing ? 'Close the preview' : 'Preview this page beside the source'}
            size={26}
            active={htmlPreviewing}
            onclick={() => {
              if (!activePath) return;
              if (htmlPreviewing) { htmlPreviewOpen.delete(activePath); htmlFullscreen = false; }
              else htmlPreviewOpen.add(activePath);
            }}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.preview}>{#if htmlPreviewing}<FileCode2 size={15} />{:else}<Eye size={15} />{/if}</span>
          </IconButton>
        {/if}
        {#if isDelimitedTab}
          <!-- The rows as a grid, beside the source: the source stays the thing you edit. -->
          <IconButton swell
            tooltip={viewMode === 'source' ? 'Show this file as a table, beside the source' : 'Back to the source alone'}
            size={26}
            active={viewMode !== 'source'}
            onclick={toggleFilePreview}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.preview}>{#if viewMode !== 'source'}<FileCode2 size={15} />{:else}<Table2 size={15} />{/if}</span>
          </IconButton>
        {/if}
        {#if isDictionaryTab}
          <IconButton swell
            tooltip={viewMode === 'source' ? 'Browse and search this dictionary, beside the source' : 'Back to the source alone'}
            size={26}
            active={viewMode !== 'source'}
            onclick={toggleFilePreview}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.preview}>{#if viewMode !== 'source'}<FileCode2 size={15} />{:else}<BookOpen size={15} />{/if}</span>
          </IconButton>
        {/if}
        {#if httpFile}
          <!-- A request from a Spring endpoint of the project, written into this file. On the file's own bar
               because that is where the need comes up; the palette has the same verb. -->
          <IconButton swell
            tooltip="Write a request from a Spring endpoint"
            size={26}
            onclick={() => bennuHttp.openImport()}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.wand}><FilePlus2 size={15} /></span>
          </IconButton>
          <IconButton swell
            tooltip="Run the request at the caret (Ctrl+Enter)"
            size={26}
            onclick={() => runHttpAtCaret()}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.validation}><Play size={15} /></span>
          </IconButton>
        {/if}
        {#if isSpringConfigTab}
          <!-- The keys, as the class that binds them. On the file itself, because that is where the
               question comes up — an entry in the right-click menu alone is one nobody finds. -->
          <IconButton swell
            tooltip="Write a @ConfigurationProperties class from these keys"
            size={26}
            onclick={() => bennuUiStore.openConfigClass()}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.wand}><Wand2 size={15} /></span>
          </IconButton>
        {/if}
        {#if isJinjaTab}
          <!-- What the template writes, beside it. The same toggle as a page's preview: the source
               stays where it is, and one press puts it back to the whole width. -->
          <IconButton swell
            tooltip={templatePreviewing ? 'Close the preview' : 'Preview what this template renders, beside it'}
            size={26}
            active={templatePreviewing}
            onclick={() => {
              if (!activePath) return;
              if (templatePreviewing) templatePreviewOpen.delete(activePath);
              else templatePreviewOpen.add(activePath);
            }}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.preview}>{#if templatePreviewing}<FileCode2 size={15} />{:else}<Eye size={15} />{/if}</span>
          </IconButton>
        {/if}
        {#if isMarkdownTab}
          <!-- Rendered or raw. The rendered side is still an editor — this is not a preview
               pane — so the toggle is about what the markup looks like while you work on it,
               not about whether the file can be changed. -->
          <IconButton swell
            tooltip={markdownLive ? 'Edit the markdown source' : 'Live preview'}
            size={26}
            active={markdownLive}
            onclick={() => bennuSettingsStore.setMarkdownLivePreview(!markdownLive)}
          >
            <span class="ed-act-icon" style:color={TOOL_TINTS.preview}>{#if markdownLive}<FileCode2 size={15} />{:else}<Eye size={15} />{/if}</span>
          </IconButton>
        {/if}
        {#if !markdownLive}
          <!-- Go-to-line belongs to the code editor, and in the live preview there is not one
               mounted to answer it. A button that quietly does nothing is worse than no button. -->
          <IconButton swell tooltip="Go to line" shortcut="Ctrl+G" size={26} onclick={openGoto}>
            <span class="ed-act-icon" style:color={TOOL_TINTS.goto}><Hash size={15} /></span>
          </IconButton>
        {/if}
      </div>
    </div>
    {/if}
  {/if}

  {#if isBuiltinTemplate && activePath}
    <BennuBuiltinTemplateBanner path={activePath} />
  {/if}

  <!-- A file that changed on disk under unsaved edits: autosave is paused, so what is on screen
       exists only in memory (and the compiler sees the old file). Dismissing the modal with
       "Not now"/Esc must never make that invisible — this stays until it is resolved. -->
  {#if activePath && projectStore.isConflicted(activePath)}
    <div class="ed-sources-banner ed-conflict-banner">
      <span class="ed-sources-msg">
        <FileWarning size={13} /> Changed on disk — autosave is paused, your edits are only in memory.
      </span>
      <button class="ed-tbtn primary" onclick={() => externalChangeStore.reopen(activePath)}>
        Resolve…
      </button>
    </div>
  {/if}

  <!-- Decompiled dependency with no attached sources: offer a one-click "Download sources" fetch. -->
  {#if decompiledCtx?.canDownload}
    <div class="ed-sources-banner">
      <span class="ed-sources-msg"><FileDown size={13} /> Decompiled from bytecode — no sources attached.</span>
      <button
        class="ed-tbtn primary"
        onclick={downloadTabSources}
        disabled={decompiledStore.isDownloading(activePath)}
        use:tooltip={'Fetch this dependency’s -sources.jar via Maven'}
      >
        <DownloadCloud size={13} />
        {decompiledStore.isDownloading(activePath) ? 'Downloading…' : 'Download sources'}
      </button>
    </div>
  {/if}

  {#if activePath && isImageTab}
    <!-- An image has no buffer to edit, so it gets its own view rather than an editor with an
         empty document in it. The tab strip, the tree selection and Ctrl+W all behave the same. -->
    <BennuImageView path={activePath} />
  {:else if activePath && isDocxTab}
    <!-- Same bargain as an image: no buffer, its own viewer. A `.docx` is a ZIP of XML, and
         the only useful thing to do with one in a project tree is read it. -->
    <BennuDocxView path={activePath} />
  {:else if activePath && isSheetTab}
    <!-- Same bargain again. A spreadsheet in a source tree is opened to read its values — the
         column mapping, the codes, the translations — so this draws a grid rather than trying to
         be Excel. -->
    <BennuSheetView path={activePath} />
  {:else if activePath && dictFull}
    <!-- The dictionary alone, as a full tab: chosen for the extension, or forced when the file is too
         large for the editor and has no buffer at all. -->
    {#key activePath}
      <BennuDictionaryPreview
        onEdit={editPreviewLines}
        text={previewText}
        loading={previewLoading}
        full
        onToggleFull={viewerOnlyTab ? undefined : () => setPreviewFull(false)}
        onClose={viewerOnlyTab ? undefined : () => activePath && fileViewModeStore.setModeFor(activePath, 'source')}
      />
    {/key}
  {:else if activePath && tableFull}
    {#key activePath}
      <BennuDelimitedPreview
        onEdit={editPreviewLines}
        path={activePath}
        text={previewText}
        loading={previewLoading}
        full
        onToggleFull={viewerOnlyTab ? undefined : () => setPreviewFull(false)}
        onClose={viewerOnlyTab ? undefined : () => activePath && fileViewModeStore.setModeFor(activePath, 'source')}
      />
    {/key}
  {:else if activePath && isFontTab}
    <!-- Same again, and every question about a font is visual: what it looks like, whether it
         has the accents this project needs, how it holds up small. -->
    <BennuFontView path={activePath} />
  {:else if activePath && markdownLive}
    <!-- Markdown, rendered as you type: the same live-preview editor Garrulus's notes and the
         markdown modal use, so a README reads the same everywhere in the app. It edits the real
         buffer — every change goes through `onInput` like the code editor's, so dirty state,
         Ctrl+S and autosave are unchanged. No editor context menu: every entry on it (go to
         declaration, find usages, the refactorings) is about code. -->
    <div class="ed-editor-wrap">
      <MarkdownEditor
        bind:this={mdComp}
        extensions={mdExtensions}
        onFormatState={(s) => (mdFormat = s)}
        docKey={mdDocKey}
        text={projectStore.sourceOf(activePath)}
        docPath={activePath}
        initialView={mdViewStates.get(activePath)}
        onViewState={(s, key) => mdViewStates.set(mdPathOfKey(key), s)}
        readOnly={isDecompiledView || isBuiltinTemplate}
        autofocus={false}
        onChange={onMarkdownInput}
        onCaret={onMarkdownCaret}
        onOpenLink={openMarkdownLink}
        fileIndex={projectFileIndex}
        onFindInFiles={(q) => bennuUiStore.openFind(q)}
        onSelection={(s) => (mdSelection = s)}
      />
      {#if mdSelection}
        <!-- Mouse-down is kept from the editor so pressing the button does not collapse the selection it is about. -->
        <button
          type="button" class="md-ai" style="left: {mdSelection.x + 6}px; top: {mdSelection.y + 4}px"
          title="Ask Imber about this passage"
          onmousedown={(e) => e.preventDefault()}
          onclick={(e) => showWritingMenu(e.clientX, e.clientY + 14)}
        ><Sparkles size={11} /></button>
      {/if}
    </div>
  {:else if activePath}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="ed-editor-wrap" bind:this={editorWrapEl} oncontextmenu={onEditorContextMenu}>
      {#key activePath}
        {#if !historyPending}
        <CodeEditor
          bind:this={editorComp}
          value={projectStore.sourceOf(activePath)}
          language={editorLanguage}
          readOnly={isDecompiledView || isBuiltinTemplate}
          diagnostics={allDiags}
          marks={springMarks}
          lineHighlights={editorLineHighlights}
          gutterMarks={allGutterMarks}
          lineAnnotations={blameAnnotations}
          lineHeat={profilerMarks}
          changeHunks={changeHunks}
          onChangeBlockClick={openChangePopup}
          onGutterClick={onGutterClick}
          onGutterContext={onGutterClick}
          flagMarks={canBreak ? breakpointMarks : undefined}
          canFlag={canFlagLine}
          onFlagClick={onBreakpointClick}
          onFlagContext={onBreakpointContext}
          onFlagsMoved={onBreakpointsMoved}
          rulerColumn={bennuSettingsStore.rightMargin}
          minimap={false}
          scrollbarOverview={bennuSettingsStore.minimap}
          indentGuides={bennuSettingsStore.indentGuides}
          stickyScroll={bennuSettingsStore.stickyScroll}
          emmet={emmetEnabled}
          fontSize={bennuSettingsStore.fontSize}
          wrap={bennuSettingsStore.wordWrap}
          showWhitespace={bennuSettingsStore.showWhitespace}
          lineNumbers={bennuSettingsStore.showLineNumbers}
          problemMarkers={bennuSettingsStore.showProblemMarkers}
          stableGutter
          highlightActiveLine={bennuSettingsStore.highlightCurrentLine}
          caret={bennuSettingsStore.caret}
          folding={bennuSettingsStore.foldingEnabled}
          foldBlockComments={bennuSettingsStore.foldBlockComments}
          foldImports={bennuSettingsStore.foldImports}
          completion={{
            autoPopup: bennuSettingsStore.autoPopup,
            delayMs: bennuSettingsStore.popupDelayMs,
            caseSensitive: bennuSettingsStore.caseSensitive,
            animate: bennuSettingsStore.smart.motion,
          }}
          tabSize={bennuSettingsStore.tabSize}
          indentUnit={bennuSettingsStore.indentStyle === 'tabs' ? '\t' : ' '.repeat(bennuSettingsStore.tabSize)}
          initialState={startState(activePath)}
          stateKey={activePath}
          oninput={onInput}
          ondocchange={onDocChange}
          oncaret={onCaret}
          onViewState={(s, key) => {
            if (!key) return;
            viewStates.set(key, s);
            // Written to the session so a restart reopens the tab where the page was scrolled. Only
            // once the restore has had its turn (`scrollArmed`): a restored tab mounts reporting 0,
            // which would wipe the offset it is about to be given.
            if (scrollArmed.has(key)) projectStore.rememberScroll(key, s.scrollTop);
            // Only a teardown carries the history; that is the moment to keep it on disk.
            if (s.history !== undefined) persistHistory(key, s.history, s.historyHash);
          }}
          onGoto={onEditorGoto}
          onFindInFiles={(q) => bennuUiStore.openFind(q)}
          onLensPress={(key) => void onLensPress(key)}
          keyBindings={editorKeyBindings}
        />
        {/if}
      {/key}
      {#if askChip}
        <!-- Mouse-down is kept from the editor so pressing the chip does not move the caret or drop the selection. -->
        <button
          type="button" class="ask-chip" style="left: {askChip.x + 12}px; top: {askChip.top}px"
          title={chipComment ? 'Improve, check or translate this comment' : 'Ask Imber about this'}
          onmousedown={(e) => e.preventDefault()}
          onclick={onChipClick}
        ><Sparkles size={10} /><span>Imber</span></button>
      {/if}
      {#if htmlPreviewing && !htmlFullscreen}
        <!-- Beside the source, not instead of it: a page is edited and looked at in the same
             breath, and a preview that replaced the buffer would make every fix a round trip
             through a toggle. Resizable, and ⤢ takes it to nearly the whole window when the
             layout is what matters rather than the markup. -->
        <ResizablePanel direction="horizontal" initialSize={520} minSize={220} maxSize={1400} reverse>
          <BennuHtmlPreview
            path={activePath}
            html={projectStore.sourceOf(activePath)}
            scripts={htmlScriptsOn}
            onToggleScripts={toggleHtmlScripts}
            onClose={() => activePath && htmlPreviewOpen.delete(activePath)}
            onToggleFullscreen={() => (htmlFullscreen = true)}
          />
        </ResizablePanel>
      {/if}
      {#if dictPreviewing && activePath}
        <ResizablePanel direction="horizontal" initialSize={680} minSize={320} maxSize={1600} reverse>
          <BennuDictionaryPreview
            onEdit={editPreviewLines}
            text={previewText}
            onToggleFull={() => setPreviewFull(true)}
            onClose={() => activePath && fileViewModeStore.setModeFor(activePath, 'source')}
          />
        </ResizablePanel>
      {/if}
      {#if tablePreviewing && activePath}
        <ResizablePanel direction="horizontal" initialSize={560} minSize={260} maxSize={1600} reverse>
          <BennuDelimitedPreview
            onEdit={editPreviewLines}
            path={activePath}
            text={previewText}
            onToggleFull={() => setPreviewFull(true)}
            onClose={() => activePath && fileViewModeStore.setModeFor(activePath, 'source')}
          />
        </ResizablePanel>
      {/if}
      {#if templatePreviewing && activePath}
        <ResizablePanel direction="horizontal" initialSize={520} minSize={260} maxSize={1400} reverse>
          <BennuTemplatePreview
            path={activePath}
            text={projectStore.sourceOf(activePath)}
            caret={templateCaret}
            onSourceLines={onTemplateSourceLines}
            onClose={() => activePath && templatePreviewOpen.delete(activePath)}
          />
        </ResizablePanel>
      {/if}
      <!-- IntelliJ-style file health badge, pinned top-right over the editor. -->
      {#if isJavaFile}
        <div class="ed-health" class:clean={diagCounts.errors === 0 && diagCounts.warnings === 0}
             use:tooltip={diagCounts.errors === 0 && diagCounts.warnings === 0
               ? 'No problems in this file'
               : `${diagCounts.errors} error${diagCounts.errors === 1 ? '' : 's'}, ${diagCounts.warnings} warning${diagCounts.warnings === 1 ? '' : 's'}`}>
          {#if diagCounts.errors > 0}
            <span class="ed-health-item err"><CircleAlert size={13} /> {diagCounts.errors}</span>
          {/if}
          {#if diagCounts.warnings > 0}
            <span class="ed-health-item warn"><TriangleAlert size={13} /> {diagCounts.warnings}</span>
          {/if}
          {#if diagCounts.errors === 0 && diagCounts.warnings === 0}
            <span class="ed-health-item ok"><Check size={13} /></span>
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <div class="ed-empty">
      <EmptyState message="No file open. Pick a file from the project tree." />
    </div>
  {/if}

  {#if activePath && !isPreviewTab}
    <div class="ed-footer">
      <!-- What the last explicit completion request came back with, when it came back with
           nothing. Left-aligned and transient: it is an answer to a key that was just pressed,
           not a status the footer keeps. -->
      {#if completionNoteStore.note}
        <span class="ed-note">{completionNoteStore.note}</span>
      {/if}
      {#if configCrumbs.length}
        <!-- Where the caret is in a YAML / properties file: every key above it. -->
        <div class="ed-cfg-crumbs">
          <Breadcrumb compact max={8} segments={configCrumbs}
            onSelect={(line) => editorComp?.scrollToLineCol(line as number, 1)} />
        </div>
      {/if}
      <span class="ed-pos"><MapPin size={11} /> Ln {caretLine}, Col {caretCol}</span>
      <span class="ed-foot-sep">·</span>
      <!-- Picking an encoding re-READS the file as it (nothing is written); "Convert…" rewrites it. -->
      <EncodingPill
        compact
        encoding={projectStore.activeEncoding ?? 'UTF-8'}
        overridden={!!(projectStore.activeFilePath && fileEncodingOverride(projectStore.activeFilePath))}
        onChange={(enc) => { const p = projectStore.activeFilePath; if (p) void reinterpretFile(p, enc ?? null); }}
        onConvert={() => bennuUiStore.openEncodingConvert()}
      />
    </div>
  {/if}

  {#if changePopup}
    <BennuChangePopup
      block={changePopup.block}
      newText={changePopupNewText}
      x={changePopup.x}
      y={changePopup.y}
      onRevert={revertChangeBlock}
      onCopyOld={() => void copyToClipboard(changePopup?.block.hunk.old_text ?? '')}
      onPrev={() => gotoChange(-1, changePopup?.block.fromLine)}
      onNext={() => gotoChange(1, changePopup?.block.fromLine)}
      onClose={() => (changePopup = null)}
    />
  {/if}

  {#if gotoOpen}
    <div class="ed-goto" role="dialog" aria-label="Go to line" tabindex="-1"
         in:fly={{ y: -8, duration: overlayMs, easing: cubicOut }}
         out:fly={{ y: -6, duration: overlayMs, easing: cubicOut }}>
      <Hash size={13} />
      <input bind:this={gotoInputEl} bind:value={gotoValue} onkeydown={onGotoKey} onblur={() => (gotoOpen = false)} placeholder="Line or line:col…" inputmode="numeric" />
    </div>
  {/if}

  {#if renameOpen && renameAnchor}
    <div
      class="ed-rename"
      class:invalid={!renameValid && renameName.length > 0}
      role="dialog"
      aria-label="Rename symbol"
      tabindex="-1"
      bind:this={renameBoxEl}
      style="left:{renameAnchor.x}px; top:{renameAnchor.y}px;"
    >
      <PenLine size={13} />
      <input
        bind:this={renameInputEl}
        bind:value={renameName}
        oninput={onRenameInput}
        onkeydown={onRenameKey}
        onblur={onRenameBlur}
        spellcheck="false"
        autocomplete="off"
        aria-label="New name"
      />
      <button
        class="ed-rename-preview"
        type="button"
        onclick={openRenamePreview}
        use:tooltip={{ content: 'Preview all changes', shortcut: 'Shift+Enter' }}
        aria-label="Preview rename"
      >
        <Eye size={13} />
      </button>
    </div>
  {/if}
</div>

{#if envVarView}
  <BennuEnvVarModal view={envVarView} onClose={() => { envVarView = null; editorComp?.focus(); }} />
{/if}

<!-- Mounted here rather than by the window, like the modal above and for the same reason: what it
     shows is about the CARET, and the caret is this component's. -->
{#if macroView}
  <BennuMacroExpandModal
    name={macroView.name}
    expansion={macroView.expansion}
    onReexpand={() => expandMacroAtCaret(true)}
    onClose={() => { macroView = null; editorComp?.focus(); }}
  />
{/if}

<!-- The page, filling the window. The same component as the inline preview — the frame is
     re-created by the move, which is the honest behaviour: a preview that survived being resized
     with its timers running would be a second document nobody asked to keep. -->
{#if activePath && htmlPreviewing && htmlFullscreen}
  <Modal
    onClose={() => (htmlFullscreen = false)}
    width="min(1720px, 97vw)"
    height="min(1000px, 95vh)"
    padBody={false}
    ariaLabel={`Preview of ${activePath}`}
  >
    <!-- ⚠️ The wrapper is load-bearing. `.modal-body` is `flex: 1` inside the modal but is not
         itself a flex container, so a child asking for `flex: 1` gets no flex context: the
         preview collapsed to its content and the iframe fell back to its intrinsic ~150px,
         which is the "the fullscreen preview is not full height" this fixes. -->
    <div class="ed-fs-preview">
      <BennuHtmlPreview
        path={activePath}
        html={projectStore.sourceOf(activePath)}
        scripts={htmlScriptsOn}
        onToggleScripts={toggleHtmlScripts}
        onClose={() => { htmlFullscreen = false; if (activePath) htmlPreviewOpen.delete(activePath); }}
        onToggleFullscreen={() => (htmlFullscreen = false)}
        fullscreen
      />
    </div>
  </Modal>
{/if}

{#if bennuHttp.importOpen && httpFile}
  <BennuEndpointPickerModal onPick={(e) => void insertEndpointRequest(e)} onClose={() => { bennuHttp.closeImport(); editorComp?.focus(); }} />
{/if}

{#if htmlAsk}
  <BennuHtmlScriptsModal
    path={htmlAsk}
    onAllow={allowHtmlScripts}
    onCancel={() => (htmlAsk = null)}
  />
{/if}

<style>
  .ed {
    display: flex; flex-direction: column;
    flex: 1; min-width: 0; min-height: 0;
    background: var(--bg-base);
    position: relative;
  }

  /* A tab being dragged is over this pane: it will land here. Drawn over the content (and ignoring the
     pointer) so the whole pane reads as the target, not only its strip. */
  .ed.ed-drop-hot::after {
    content: ''; position: absolute; inset: 0; z-index: 30; pointer-events: none;
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    box-shadow: inset 0 0 0 2px var(--accent);
    border-radius: var(--radius-sm);
  }

  .ed-tabs {
    display: flex; align-items: stretch;
    height: var(--tab-strip-height); min-height: var(--tab-strip-height);
    background: var(--bg-base);
    border-bottom: 1px solid var(--border-subtle);
  }
  .ed-tabs :global(.tabs) { flex: 1; min-width: 0; }

  /* A contributed icon inherits the IconButton's colour unless the plugin named one. */
  .ed-plugin-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: inherit;
  }

  .ed-toolbar {
    display: flex; align-items: center;
    height: 28px; min-height: 28px;
    padding: 0 8px 0 10px;
    background: var(--bg-base);
    border-bottom: 1px solid var(--border-subtle);
  }
  .ed-crumbs { flex: 1; min-width: 0; display: flex; align-items: center; gap: 2px; overflow: hidden; }
  .crumb { font-size: var(--font-size-xs); color: var(--text-muted); white-space: nowrap; }
  .crumb.last { color: var(--text-secondary); font-weight: 500; }

  .ed-actions { display: flex; align-items: center; gap: 1px; flex-shrink: 0; }
  /* A dropdown trigger in the toolbar: the icon with a small chevron tucked under its right
     edge, so an icon that opens a menu is distinguishable from one that acts immediately
     without costing the row a second glyph's width. */
  .ed-act-icon { display: inline-flex; align-items: center; justify-content: center; }
  .ed-menu-icon {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .ed-menu-icon :global(svg:last-child) {
    position: absolute;
    right: -5px;
    bottom: -4px;
    opacity: 0.75;
  }

  /* The one labelled button left in the toolbar: the JSP action binding, where WHICH action is
     bound is state rather than a verb and an icon cannot say `LoginAction`. */
  .ed-tbtn {
    display: flex; align-items: center; gap: 5px;
    height: 20px; padding: 0 8px;
    background: transparent; border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    color: var(--text-secondary); font-size: var(--font-size-xs); cursor: pointer;
    transition: background var(--transition-fast), color var(--transition-fast), border-color var(--transition-fast);
  }
  .ed-tbtn:hover { background: var(--bg-hover); color: var(--text-primary); }
  .ed-tbtn.primary { background: var(--accent); border-color: var(--accent); color: var(--text-on-accent); }
  .ed-tbtn.primary:hover { filter: brightness(1.08); }
  .ed-tsep { width: 1px; height: 16px; background: var(--border-subtle); margin: 0 3px; }

  /* "Download sources" banner over a decompiled dependency tab (between toolbar and editor). */
  .ed-sources-banner {
    display: flex; align-items: center; gap: 10px;
    padding: 5px 10px;
    background: color-mix(in srgb, var(--accent) 8%, var(--bg-base));
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }
  .ed-sources-msg {
    flex: 1; min-width: 0;
    display: flex; align-items: center; gap: 6px;
    font-size: var(--font-size-xs); color: var(--text-secondary);
  }
  .ed-conflict-banner { background: color-mix(in srgb, var(--warning) 12%, var(--bg-base)); }
  .ed-conflict-banner .ed-sources-msg { color: var(--warning); }
  .ed-sources-banner .ed-tbtn:disabled { opacity: 0.6; cursor: default; }
  .ed-sources-banner .ed-tbtn.primary:disabled:hover { filter: none; }

  /* The formatting strip sits where the breadcrumb is: its heading picker opens a menu, which the
     breadcrumb's `overflow: hidden` would clip. */
  .ed-crumbs.ed-md { overflow: visible; }
  .ed-editor-wrap { flex: 1; display: flex; min-width: 0; min-height: 0; position: relative; }
  /* The modal body is a block box (see the note at the call site): this is the flex context the
     preview needs to fill it. */
  .ed-fs-preview { display: flex; width: 100%; height: 100%; min-height: 0; }
  .ed-editor-wrap > :global(.code-editor) { flex: 1; min-width: 0; min-height: 0; }

  /* IntelliJ-style file-health badge, pinned top-right over the editor (offset past the
     right-edge overview strip). */
  .ed-health {
    position: absolute;
    top: 4px;
    right: 20px;
    z-index: 7;
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 2px 6px;
    border-radius: var(--radius-sm, 4px);
    background: color-mix(in srgb, var(--bg-elevated) 82%, transparent);
    font-size: var(--font-size-xs);
    font-variant-numeric: tabular-nums;
    pointer-events: auto;
  }
  .ed-health-item { display: inline-flex; align-items: center; gap: 3px; }
  .ed-health-item.err { color: var(--error); }
  .ed-health-item.warn { color: var(--warning); }
  .ed-health-item.ok { color: var(--success); }

  .ed-empty { flex: 1; display: flex; align-items: center; justify-content: center; min-height: 0; }

  /* The transient completion answer. `margin-right: auto` pins it to the left while the
     position + encoding stay right, so it never pushes them around as it comes and goes. */
  .ed-note {
    margin-right: auto;
    color: var(--text-secondary);
    font-style: italic;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }

  .ed-footer {
    display: flex; align-items: center; justify-content: flex-end; gap: 8px;
    height: 22px; min-height: 22px; flex-shrink: 0;
    padding: 0 10px;
    background: var(--bg-base);
    border-top: 1px solid var(--border-subtle);
    font-size: var(--font-size-xs); color: var(--text-muted);
    user-select: none;
  }
  .ed-cfg-crumbs { margin-right: auto; min-width: 0; overflow: hidden; display: flex; align-items: center; }
  .ed-pos { display: flex; align-items: center; gap: 4px; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .ed-pos :global(svg) { color: var(--text-disabled); }
  .ed-foot-sep { color: var(--text-disabled); }

  .ed-goto {
    position: absolute; top: 64px; right: 14px;
    display: flex; align-items: center; gap: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--accent);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-popup), 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent);
    padding: 6px 8px; color: var(--text-muted); z-index: 20;
  }
  .ed-goto input {
    background: transparent; border: none; outline: none;
    color: var(--text-primary); font-family: var(--font-ui-sans);
    font-size: var(--font-size-sm); width: 140px;
  }
  .ed-goto input::placeholder { color: var(--text-disabled); }

  /* Inline rename — a small field anchored at the caret (fixed to the viewport). */
  .ed-rename {
    position: fixed;
    display: flex; align-items: center; gap: 6px;
    background: var(--bg-elevated); border: 1px solid var(--border-focus, var(--accent));
    border-radius: var(--radius-md); box-shadow: var(--shadow-popup);
    padding: 4px 5px 4px 8px; color: var(--text-muted); z-index: 30;
    transform: translateY(4px);
  }
  .ed-rename.invalid { border-color: var(--error); }
  .ed-rename input {
    background: transparent; border: none; outline: none;
    color: var(--text-primary); font-family: var(--font-code);
    font-size: var(--font-size-sm); width: 160px;
  }
  .ed-rename.invalid input { color: var(--error); }
  .ed-rename-preview {
    display: flex; align-items: center; justify-content: center;
    width: 22px; height: 20px; flex-shrink: 0;
    background: transparent; border: none; border-radius: var(--radius-sm);
    color: var(--text-muted); cursor: pointer;
    transition: background var(--transition-fast), color var(--transition-fast);
  }
  .ed-rename-preview:hover { background: var(--bg-hover); color: var(--text-primary); }

  /*
   * Framework syntax inside string literals and XML attributes.
   *
   * `:global` is unavoidable and is the documented exception (CLAUDE.md): these classes
   * are attached by CodeMirror to spans it creates inside its own DOM, so Svelte's
   * scoping hash never reaches them. Same arrangement as Picus's SQL abbreviations.
   *
   * Restraint on purpose: the base `.cm-fw` is a faint tint that says "the framework
   * reads this", and only the parts you would actually click — the property key, the bean
   * reference, the path variable — get a real colour. Colouring every token of a SpEL
   * expression would turn one string into a rainbow and make the page harder to read
   * than it was with no highlighting at all.
   */
  /*
   * Two things make these rules look over-specified, and both are load-bearing.
   *
   * `.cm-content` in front: the syntax highlighter colours the enclosing string literal,
   * and a plain single-class rule ties with it on specificity — so which colour won came
   * down to stylesheet order, and the string's won. Inherited properties came through
   * (the default value did render italic), which is exactly the confusing half-working
   * state this avoids.
   *
   * The `span` descendant: where a mark covers only part of a token, CodeMirror nests the
   * two, and a colour set on the outer element loses to one set on the inner regardless
   * of specificity. Colouring the descendants is the only thing that reaches it.
   */
  /*
   * Colours come from the `--syntax-*` palette, not from the UI one (`--info`,
   * `--accent`, …). This is text in a code buffer sitting beside Java tokens, so it
   * belongs to the same family as those tokens; borrowing the app's info blue put a
   * colour that means "badge, chip, status" in the middle of source, and one that is
   * already carrying too many jobs elsewhere.
   *
   * Three colours, one idea each — a framework highlight should read as a small extension
   * of the language's own scheme, not as a second scheme competing with it:
   *   • violet — a NAME the framework resolves for you (a property key, a path variable);
   *   • gold   — something CALLABLE (a bean reference, a SpEL type reference);
   *   • orange — a keyword, the same orange keywords already have everywhere.
   * The default value stays muted italic: it is the fallback, not the subject.
   */
  /* The tint marks the whole expression, so it goes on the OUTER span only — putting it
     on every mark would stack it on the key and the default, which sit inside. */
  :global(.cm-content .cm-fw-spring-placeholder),
  :global(.cm-content .cm-fw-spring-spel) {
    background: color-mix(in srgb, var(--syntax-field, #9876aa) 12%, transparent);
    border-radius: 2px;
  }
  :global(.cm-content .cm-fw-spring-placeholder-key),
  :global(.cm-content .cm-fw-spring-placeholder-key span),
  :global(.cm-content .cm-fw-spring-path-var),
  :global(.cm-content .cm-fw-spring-path-var span) { color: var(--syntax-field, #9876aa); font-weight: 600; }
  :global(.cm-content .cm-fw-spring-spel-variable),
  :global(.cm-content .cm-fw-spring-spel-variable span) {
    color: var(--syntax-field, #9876aa); font-weight: 600; font-style: italic;
  }
  :global(.cm-content .cm-fw-spring-spel-bean),
  :global(.cm-content .cm-fw-spring-spel-bean span),
  :global(.cm-content .cm-fw-spring-spel-type),
  :global(.cm-content .cm-fw-spring-spel-type span) { color: var(--syntax-function, #ffc66d); font-weight: 600; }
  :global(.cm-content .cm-fw-spring-spel-keyword),
  :global(.cm-content .cm-fw-spring-spel-keyword span) { color: var(--syntax-keyword, #cc7832); font-weight: 600; }
  :global(.cm-content .cm-fw-spring-placeholder-default),
  :global(.cm-content .cm-fw-spring-placeholder-default span) { color: var(--text-muted); font-style: italic; }
  /* A type named as a string. Coloured as a TYPE, in the same colour the language gives one it can
     see — because that is what it is, and the only reason it is written as text is that the class
     may be absent at compile time. Underlined faintly rather than tinted like a placeholder: the
     underline is the affordance that says a name can be followed, and a type is not a value. */
  :global(.cm-content .cm-fw-spring-class-name),
  :global(.cm-content .cm-fw-spring-class-name span) {
    color: var(--syntax-type, #4d78cc);
    text-decoration: underline;
    text-decoration-style: dotted;
    text-decoration-color: color-mix(in srgb, var(--syntax-type, #4d78cc) 55%, transparent);
    text-underline-offset: 2px;
  }

  /* The name of a named query that leads somewhere (its definition, or what uses it): the same faint
     dotted underline a class named as a string gets, since both say "this text can be followed". */
  :global(.cm-content .cm-fw-jpa-named-query),
  :global(.cm-content .cm-fw-jpa-named-query span) {
    text-decoration: underline;
    text-decoration-style: dotted;
    text-decoration-color: color-mix(in srgb, var(--syntax-string, #6a8759) 70%, transparent);
    text-underline-offset: 2px;
  }

  /*
   * A MyBatis mapper XML. To the markup grammar the SQL of a statement is one flat run of text, so
   * everything below is painted over it: the SQL in the language's own colours, the bindings in the
   * violet a Spring `${key}` takes (a name something else resolves for you), and `${}` apart in the
   * warning colour — it is spliced into the statement rather than bound, the one that can be an
   * injection. The dynamic tags take the annotation colour: they are not SQL, they decide which SQL
   * exists.
   */
  :global(.cm-content .cm-fw-mybatis-sql-keyword),
  :global(.cm-content .cm-fw-mybatis-sql-keyword span) { color: var(--syntax-keyword, #cc7832); font-weight: 600; }
  :global(.cm-content .cm-fw-mybatis-sql-function),
  :global(.cm-content .cm-fw-mybatis-sql-function span) { color: var(--syntax-function, #ffc66d); }
  :global(.cm-content .cm-fw-mybatis-sql-string),
  :global(.cm-content .cm-fw-mybatis-sql-string span) { color: var(--syntax-string, #6a8759); }
  :global(.cm-content .cm-fw-mybatis-sql-number),
  :global(.cm-content .cm-fw-mybatis-sql-number span) { color: var(--syntax-number, #6897bb); }
  :global(.cm-content .cm-fw-mybatis-sql-comment),
  :global(.cm-content .cm-fw-mybatis-sql-comment span) { color: var(--text-muted); font-style: italic; }
  :global(.cm-content .cm-fw-mybatis-param),
  :global(.cm-content .cm-fw-mybatis-param span) {
    color: var(--syntax-field, #9876aa); font-weight: 600;
  }
  :global(.cm-content .cm-fw-mybatis-param) {
    background: color-mix(in srgb, var(--syntax-field, #9876aa) 12%, transparent);
    border-radius: 2px;
  }
  :global(.cm-content .cm-fw-mybatis-param-raw),
  :global(.cm-content .cm-fw-mybatis-param-raw span) { color: var(--warning); font-weight: 700; }
  :global(.cm-content .cm-fw-mybatis-param-raw) {
    background: color-mix(in srgb, var(--warning) 16%, transparent);
    border-radius: 2px;
  }
  :global(.cm-content .cm-fw-mybatis-dynamic),
  :global(.cm-content .cm-fw-mybatis-dynamic span) {
    color: var(--syntax-annotation, #bbb529); font-weight: 600;
  }
  :global(.cm-content .cm-fw-mybatis-expr),
  :global(.cm-content .cm-fw-mybatis-expr span) { color: var(--info); font-style: italic; }
  :global(.cm-content .cm-fw-mybatis-decl),
  :global(.cm-content .cm-fw-mybatis-decl span) { color: var(--syntax-function, #ffc66d); font-weight: 700; }
  /* A reference is something Ctrl+B follows, so it carries the same faint underline a type named as a
     string does: the affordance that says a name can be followed. */
  :global(.cm-content .cm-fw-mybatis-ref),
  :global(.cm-content .cm-fw-mybatis-ref span) {
    color: var(--syntax-function, #ffc66d);
    text-decoration: underline;
    text-decoration-style: dotted;
    text-decoration-color: color-mix(in srgb, var(--syntax-function, #ffc66d) 55%, transparent);
    text-underline-offset: 2px;
  }
  :global(.cm-content .cm-fw-mybatis-type),
  :global(.cm-content .cm-fw-mybatis-type span) { color: var(--syntax-type, #4d78cc); }
  :global(.cm-content .cm-fw-mybatis-property),
  :global(.cm-content .cm-fw-mybatis-property span) { color: var(--syntax-field, #9876aa); }

  /*
   * The fulcrum i18n markup, inside a TOML string.
   *
   * Same idea as the Spring placeholders above and the same reason: the host language sees one opaque
   * string, so the structure inside it is invisible until something paints it. What is coloured is the
   * **names** — the part you have to get right — plus a tint on each construct so nesting reads as
   * nesting. `$red.bold{@potion{una pozione}}` is two boxes deep and looks it.
   *
   * A name the project does not declare is coloured as a warning rather than as a name. There is a
   * diagnostic saying so too, but the diagnostic arrives with the next scan and this arrives with the
   * keystroke — and the failure it prevents is silent: a style that does not exist renders as the
   * default, so the text appears, unstyled, and nothing complains.
   */
  :global(.cm-content .cm-fw-fulcrum-i18n-span-style),
  :global(.cm-content .cm-fw-fulcrum-i18n-span-glossary),
  :global(.cm-content .cm-fw-fulcrum-i18n-span-control) {
    background: color-mix(in srgb, var(--syntax-string, #6a8759) 10%, transparent);
    border-radius: 2px;
  }
  :global(.cm-content .cm-fw-fulcrum-i18n-placeholder),
  :global(.cm-content .cm-fw-fulcrum-i18n-placeholder span) {
    color: var(--syntax-field, #9876aa); font-weight: 600;
  }
  :global(.cm-content .cm-fw-fulcrum-i18n-style),
  :global(.cm-content .cm-fw-fulcrum-i18n-style span) {
    color: var(--syntax-function, #ffc66d); font-weight: 600;
  }
  :global(.cm-content .cm-fw-fulcrum-i18n-glossary),
  :global(.cm-content .cm-fw-fulcrum-i18n-glossary span) {
    color: var(--syntax-type, #4ec9b0); font-weight: 600;
  }
  :global(.cm-content .cm-fw-fulcrum-i18n-control),
  :global(.cm-content .cm-fw-fulcrum-i18n-control span) {
    color: var(--syntax-keyword, #cc7832); font-weight: 600;
  }
  :global(.cm-content .cm-fw-fulcrum-i18n-namespace),
  :global(.cm-content .cm-fw-fulcrum-i18n-namespace span) {
    color: var(--text-muted); font-weight: 600;
  }
  /* Underlined rather than recoloured: the point is that this name resolves to nothing, and giving it
     a colour of its own would make it look like a kind of name rather than a missing one. */
  :global(.cm-content .cm-fw-fulcrum-i18n-style-unknown),
  :global(.cm-content .cm-fw-fulcrum-i18n-style-unknown span),
  :global(.cm-content .cm-fw-fulcrum-i18n-glossary-unknown),
  :global(.cm-content .cm-fw-fulcrum-i18n-glossary-unknown span) {
    color: var(--warning);
    text-decoration: underline wavy var(--warning);
    text-underline-offset: 2px;
  }

  /*
   * A `@Query` is a second language living inside a Java string, and that is exactly why a
   * mistake in one survives review: the provider parses it, the compiler does not. The tint
   * marks the whole query so it reads as *not Java*; the keywords take the language's own
   * keyword colour; the `:param` placeholders take the same violet a `${key}` takes above,
   * because they are the same idea — a name something else resolves for you.
   *
   * Native SQL gets a warmer tint than JPQL, on purpose. The two are genuinely different
   * risks: JPQL is checked against the entity model, native SQL is sent to the database as
   * written and nothing here can vouch for it.
   */
  /* An inline background only covers the text's own box, not the line's — so a tint over several lines
     showed a stripe of editor background between every two of them. The shadows grow the tint by half the
     leading above and below (line-height is 1.55, the text box about 1.25em), which closes the gap
     without a second layer; the same colour on both sides, so there is no darker overlap band. */
  :global(.cm-content .cm-fw-jpa-query) {
    --tint: color-mix(in srgb, var(--syntax-function, #ffc66d) 9%, transparent);
    background: var(--tint);
    box-shadow: 0 0.14em 0 0 var(--tint), 0 -0.14em 0 0 var(--tint);
  }
  :global(.cm-content .cm-fw-jpa-query-native) {
    --tint: color-mix(in srgb, var(--warning) 12%, transparent);
    background: var(--tint);
    box-shadow: 0 0.14em 0 0 var(--tint), 0 -0.14em 0 0 var(--tint);
  }
  :global(.cm-content .cm-fw-jpa-query-keyword),
  :global(.cm-content .cm-fw-jpa-query-keyword span) {
    color: var(--syntax-keyword, #cc7832); font-weight: 600;
  }
  :global(.cm-content .cm-fw-jpa-query-param),
  :global(.cm-content .cm-fw-jpa-query-param span) {
    color: var(--syntax-field, #9876aa); font-weight: 600;
  }
  :global(.cm-content .cm-fw-jpa-query-string),
  :global(.cm-content .cm-fw-jpa-query-string span) { color: var(--syntax-string, #6a8759); }
  :global(.cm-content .cm-fw-jpa-query-number),
  :global(.cm-content .cm-fw-jpa-query-number span) { color: var(--syntax-number, #6897bb); }
  /* The rest of the shared SQL lexer's vocabulary — same colours the Picus editor paints with. */
  :global(.cm-content .cm-fw-jpa-query-type),
  :global(.cm-content .cm-fw-jpa-query-type span) { color: var(--syntax-type, #4d9be6); }
  :global(.cm-content .cm-fw-jpa-query-function),
  :global(.cm-content .cm-fw-jpa-query-function span) { color: var(--syntax-function, #ffc66d); }
  :global(.cm-content .cm-fw-jpa-query-field),
  :global(.cm-content .cm-fw-jpa-query-field span) { color: var(--syntax-field, #9876aa); }
  :global(.cm-content .cm-fw-jpa-query-constant),
  :global(.cm-content .cm-fw-jpa-query-constant span) { color: var(--syntax-number, #6897bb); }
  :global(.cm-content .cm-fw-jpa-query-operator),
  :global(.cm-content .cm-fw-jpa-query-operator span) { color: var(--text-secondary); }
  :global(.cm-content .cm-fw-jpa-query-comment),
  :global(.cm-content .cm-fw-jpa-query-comment span) { color: var(--syntax-comment, #808080); font-style: italic; }

  /*
   * ── A pom, read rather than parsed ──────────────────────────────────────────────────────────
   *
   * An XML mode has one colour for tag names and none for element text. A pom is almost nothing
   * but element text, so every coordinate, every scope and every version arrives the same grey as
   * the four hundred words around it — which is why looking for `<scope>test</scope>` in a real
   * pom means reading it rather than scanning it.
   *
   * ⚠️ **Add, never subtract.** Every tag keeps the colour the mode gave it; the sections and the
   * repeated blocks get WEIGHT in that same colour and nothing else. An earlier version dimmed the
   * coordinate labels so their values would carry the line — sound on paper, horrible on screen:
   * the eye reads dimmed text as *disabled*, and half a pom looked switched off. Which is also why
   * the two rules below set `font-weight` and no `color` at all: the tag colour then comes from
   * the theme's own `tagName` and the two can never drift apart.
   *
   * The colours go where the mode was silent — on the values:
   *   • gold   — a name you would follow: an artifactId, a module, a goal;
   *   • blue   — a version, which is a literal;
   *   • green  — a word from a closed vocabulary: a scope, a packaging, a lifecycle phase. Its own
   *              hue rather than the keyword one, because the keyword colour IS the tag colour and
   *              `<packaging>pom</packaging>` in it reads as three tags in a row;
   *   • violet — a property, both where it is DECLARED and where it is referenced. One colour on
   *              purpose: the only mistake a `${…}` admits is the two ends not matching;
   *   • plain  — the groupId. It is the qualifier of the name beside it, and plain text is what
   *              says so; marked all the same, so a theme can decide otherwise.
   *
   * (`:global` + the `span` descendant + `.cm-content` in front: the documented arrangement above
   * — CodeMirror owns these elements, and a mark covering part of a token nests inside it.)
   */
  :global(.cm-content .cm-fw-maven-tag-section),
  :global(.cm-content .cm-fw-maven-tag-section span) { font-weight: 700; }
  :global(.cm-content .cm-fw-maven-tag-item),
  :global(.cm-content .cm-fw-maven-tag-item span) { font-weight: 600; }
  :global(.cm-content .cm-fw-maven-property),
  :global(.cm-content .cm-fw-maven-property span) {
    color: var(--syntax-field, #9876aa); font-weight: 600;
  }

  :global(.cm-content .cm-fw-maven-group),
  :global(.cm-content .cm-fw-maven-group span) { color: var(--text-primary); }
  :global(.cm-content .cm-fw-maven-artifact),
  :global(.cm-content .cm-fw-maven-artifact span),
  :global(.cm-content .cm-fw-maven-module),
  :global(.cm-content .cm-fw-maven-module span),
  :global(.cm-content .cm-fw-maven-goal),
  :global(.cm-content .cm-fw-maven-goal span) {
    color: var(--syntax-function, #ffc66d); font-weight: 600;
  }
  :global(.cm-content .cm-fw-maven-version),
  :global(.cm-content .cm-fw-maven-version span) { color: var(--syntax-number, #6897bb); }
  :global(.cm-content .cm-fw-maven-scope),
  :global(.cm-content .cm-fw-maven-scope span),
  :global(.cm-content .cm-fw-maven-packaging),
  :global(.cm-content .cm-fw-maven-packaging span),
  :global(.cm-content .cm-fw-maven-phase),
  :global(.cm-content .cm-fw-maven-phase span) {
    color: var(--syntax-string, #6a8759); font-weight: 600;
  }
  /* The tint marks the whole substitution, the colour marks the name inside it — the same
     arrangement, and the same violet, a Spring `${…}` gets above. It is the same idea. */
  :global(.cm-content .cm-fw-maven-placeholder) {
    background: color-mix(in srgb, var(--syntax-field, #9876aa) 12%, transparent);
    border-radius: 2px;
  }
  :global(.cm-content .cm-fw-maven-placeholder-name),
  :global(.cm-content .cm-fw-maven-placeholder-name span) {
    color: var(--syntax-field, #9876aa); font-weight: 600;
  }

  /* The run arrow. Green and clearly larger than the framework glyphs, because it is the one
     gutter mark that DOES something rather than pointing somewhere — and because a green ▶ is
     what a hand trained on IntelliJ looks for.
     ⚠️ The selector carries `.code-editor .cm-host-gutter-icon` on purpose. The widget's own base
     rule for a gutter icon is `.code-editor :global(.cm-host-gutter-icon)` — two classes — and a
     bare `:global(.cm-run-gutter)` is one, so it LOST: the arrow rendered at the base rule's 10px
     muted grey, which is exactly what it looked like. A host-supplied class has to out-specify
     the default it is meant to replace. */
  :global(.code-editor .cm-host-gutter-icon.cm-run-gutter) {
    color: var(--success);
    font-size: 15px;
    line-height: 1;
    width: 17px;
    transform: translateY(-0.5px);
  }
  :global(.code-editor .cm-host-gutter-icon.cm-run-gutter:hover) {
    color: color-mix(in srgb, var(--success) 70%, #fff);
    transform: translateY(-0.5px) scale(1.12);
  }

  /* Gutter icons: colour by what the mark means, so a glance separates "a bean is
     declared here" from "something is injected here" without reading the tooltip. */
  :global(.cm-fw-gutter-endpoint) { color: var(--warning); }
  /* The entity ⇄ repository jump: a small filled badge, coloured by its DESTINATION — amber `R`
     on an entity (a repository is amber in the toolbar too), purple `E` on a repository. Sized to
     be hit, and filled on hover so it reads as a button. High specificity on purpose: the
     editor's base rule for a gutter icon is two classes and would otherwise win. */
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-entity),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-repository),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-bean),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-inject),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-inject-library),
  :global(.code-editor .cm-host-gutter-icon.cm-doc-gutter) {
    --jump: var(--syntax-function, #ffc66d);
    width: 16px; height: 15px; margin: 2px 1px 0;
    box-sizing: border-box;
    border-radius: 4px;
    font-size: 10px; font-weight: 700; font-family: var(--font-code);
    color: var(--jump);
    background: color-mix(in srgb, var(--jump) 16%, transparent);
    border: 1px solid color-mix(in srgb, var(--jump) 45%, transparent);
  }
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-repository) { --jump: var(--syntax-field, #9876aa); }
  /* The assistant's ✦ on a comment: the accent, quieter than a navigation mark until hovered. */
  :global(.code-editor .cm-host-gutter-icon.cm-doc-gutter) { --jump: var(--accent); opacity: 0.75; }
  :global(.code-editor .cm-host-gutter-icon.cm-doc-gutter:hover) { opacity: 1; }
  /* Spring: a bean is green (as in the Spring tool window), an injection point blue. */
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-bean) { --jump: var(--success); }
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-inject) { --jump: var(--info); }
  /* A library bean: teal and dashed, so "declared in this project" and "a dependency may provide it" read apart. */
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-inject-library) {
    --jump: var(--syntax-type, #4ec9b0);
    border-style: dashed;
  }
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-entity:hover),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-repository:hover),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-bean:hover),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-inject:hover),
  :global(.code-editor .cm-host-gutter-icon.cm-fw-gutter-inject-library:hover),
  :global(.code-editor .cm-host-gutter-icon.cm-doc-gutter:hover) {
    color: var(--bg-base);
    background: var(--jump);
    border-color: var(--jump);
  }
  /* The ECS marks. Data is one family (component / bundle share a hue), a resource is a singleton
     and an event is a signal — so the colour carries the same distinction the glyph does. */
  :global(.cm-fw-gutter-component) { color: var(--syntax-type, #4ec9b0); }
  :global(.cm-fw-gutter-bundle) { color: var(--syntax-type, #4ec9b0); }
  :global(.cm-fw-gutter-resource) { color: var(--info); }
  :global(.cm-fw-gutter-message) { color: var(--warning); }
  :global(.cm-fw-gutter-event) { color: var(--warning); }
  :global(.cm-fw-gutter-states) { color: var(--syntax-keyword, #cc7832); }
  /* The usage count beside a property key: a number, so it reads as one. */
  :global(.cm-fw-gutter-usage) {
    color: var(--text-muted); font-family: var(--font-code); font-weight: 600;
  }
  :global(.cm-fw-gutter-usage:hover) { color: var(--accent); }

  /* Breakpoints. Solid = the VM accepted it. Hollow = it is waiting for the class to load,
     which resolves itself. Muted = disabled. The three read differently at a glance because
     the difference between them is what tells you whether to keep waiting. */
  :global(.cm-flag-icon.cm-bp-pending) {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--error);
  }
  :global(.cm-flag-icon.cm-bp-off) {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--text-muted);
  }
  /* A condition (or a pass count) on it. A ring around the dot rather than another colour:
     colour is already saying whether the VM accepted it, and those two are different questions —
     a conditional breakpoint can be verified, pending or disabled like any other. A breakpoint
     that does not stop is the most expensive thing to misread in a debugger, and this is what
     answers it before you think to right-click. */
  :global(.cm-flag-icon.cm-bp-cond) {
    outline: 1.5px solid var(--warning);
    outline-offset: 1.5px;
  }
  /* Set by the assistant: a four-point sparkle in the accent colour instead of the round dot — the
     same glyph the assistant uses everywhere else. The states keep their meaning through tone and
     weight, since a mask cannot be hollow: pending is fainter, disabled is muted. */
  :global(.cm-flag-icon.cm-bp-ai) {
    width: 12px; height: 12px; border-radius: 0;
    background: var(--accent);
    -webkit-mask: url("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M12 1 14.9 9.1 23 12 14.9 14.9 12 23 9.1 14.9 1 12 9.1 9.1Z'/></svg>") center / contain no-repeat;
            mask: url("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M12 1 14.9 9.1 23 12 14.9 14.9 12 23 9.1 14.9 1 12 9.1 9.1Z'/></svg>") center / contain no-repeat;
    box-shadow: none; outline: none;
  }
  :global(.cm-flag-icon.cm-flag-on.cm-bp-ai.cm-bp-pending) { background: var(--accent); opacity: 0.55; }
  :global(.cm-flag-icon.cm-flag-on.cm-bp-ai.cm-bp-off) { background: var(--text-muted); opacity: 0.5; }

  /* Where the program is stopped, on the frame you are looking at. A full-width band with a
     bar down its left edge — the band says WHICH row and the bar says it is the execution
     point rather than a selection, which is the distinction IntelliJ draws the same way. */
  :global(.cm-paused-line) {
    background: color-mix(in srgb, var(--accent) 30%, transparent);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  /* The assistant's button at the end of a selection in a Markdown document. Fixed to the viewport, at
     the coordinates the editor reports for the end of the selection. */
  .md-ai {
    position: fixed; z-index: 50;
    display: grid; place-items: center; width: 22px; height: 22px; padding: 0;
    color: var(--text-on-accent); background: linear-gradient(140deg, var(--accent), var(--info));
    border: none; border-radius: 7px; cursor: pointer;
    box-shadow: 0 3px 10px color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .md-ai:hover { filter: brightness(1.12); }
  /* The assistant's chip by the caret: it pops in from the caret's side, then settles; the label opens on hover. */
  .ask-chip {
    position: fixed; z-index: 50;
    display: inline-flex; align-items: center; gap: 0; height: 20px; padding: 0 5px;
    color: var(--text-on-accent); background: linear-gradient(140deg, var(--accent), var(--info));
    border: none; border-radius: 10px; cursor: pointer;
    box-shadow: 0 3px 10px color-mix(in srgb, var(--accent) 40%, transparent);
    transform-origin: left bottom;
    /* The bob uses `translate`, which composes with the entrance's `transform` instead of fighting it; slow and small on purpose. */
    animation:
      ask-chip-in calc(var(--anim-dur-slow, 200ms) * 1.2) cubic-bezier(0.34, 1.56, 0.64, 1) both,
      ask-chip-bob 3.2s ease-in-out 0.5s infinite;
  }
  .ask-chip:hover, .ask-chip:focus-visible { animation-play-state: running, paused; }
  @keyframes ask-chip-bob { 0%, 100% { translate: 0 0; } 50% { translate: 0 -3px; } }
  .ask-chip span {
    max-width: 0; overflow: hidden; white-space: nowrap; font-size: var(--font-size-2xs); font-weight: 600;
    transition: max-width var(--anim-dur-base, 160ms) ease, margin var(--anim-dur-base, 160ms) ease;
  }
  .ask-chip:hover span, .ask-chip:focus-visible span { max-width: 70px; margin-left: 5px; }
  .ask-chip:hover { filter: brightness(1.12); }
  @keyframes ask-chip-in { from { opacity: 0; transform: translateY(6px) scale(0.6); } to { opacity: 1; transform: none; } }
  @media (prefers-reduced-motion: reduce) { .ask-chip { animation: none; } }
</style>
