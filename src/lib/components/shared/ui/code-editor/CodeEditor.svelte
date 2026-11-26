<script lang="ts">
  /**
   * CodeEditor — the generic, app-agnostic CodeMirror 6 host for one buffer.
   *
   * Generalised from merula's `MerulaEditor`, but with NO product/engine imports:
   * it is parametrised by a {@link LanguageDescriptor} (syntax highlight, go-to-decl)
   * and driven entirely through props. Controlled `value`: external writes (tab
   * switch, cross-file open) flow in via the prop; internal edits flow out via
   * `oninput`. Imperative API (focus / getValue / scrollToLineCol / scrollToOffset /
   * openSearch / setDiagnostics) is exposed via `bind:this`.
   *
   * Diagnostics arrive as {@link EditorDiagnostic}[] in **UTF-8 byte offsets**; they
   * are mapped onto CodeMirror's UTF-16 lint spans against the live buffer.
   */
  import { onDestroy } from 'svelte';
  import {
    EditorState, Compartment, StateEffect, StateField, Transaction, type Extension,
  } from '@codemirror/state';
  // The undo/redo history as a serialisable field — see `emitViewState`.
  import { historyField } from '@codemirror/commands';
  import { docHash } from './doc-hash';
  import { minimalChange } from './minimal-change';
  // The explicit "ask for completions here" command — see `requestCompletion`.
  import { startCompletion } from '@codemirror/autocomplete';
  import {
    Decoration,
    EditorView,
    GutterMarker,
    gutter,
    placeholder as cmPlaceholder,
    type DecorationSet,
    type KeyBinding,
    type ViewUpdate,
  } from '@codemirror/view';
  import { RangeSet, type ChangeSet, type Text } from '@codemirror/state';
  import { indentUnit as cmIndentUnit, foldAll, foldCode, foldEffect, foldedRanges, unfoldAll, unfoldCode, unfoldEffect } from '@codemirror/language';
  import { setDiagnostics as cmSetDiagnostics, type Diagnostic as CmDiagnostic } from '@codemirror/lint';
  import { tooltip } from '$lib/actions/tooltip';
  import { openSearchPanel, searchPanelOpen, setSearchQuery, SearchQuery } from '@codemirror/search';

  import type { LanguageDescriptor, EditorDiagnostic, EditorViewSnapshot } from './types';
  import { convertCaseInView } from './case-command';
  import type { CaseStyle } from '$lib/utils/case-convert';
  import {
    createCodeEditorExtensions, historyReset, refTextAt,
    preferencesCompartment, type CodeEditorPreferences, type CompletionPreferences,
  } from './extensions';
  import type { CaretPreferences } from './caret';
  import { minimapExtension } from './minimap';
  import { lineAnnotationExtension, pushLineAnnotations, type LineAnnotation } from './line-annotations';
  import { lineHeatExtension, pushLineHeat, type LineHeat } from './line-heat';
  import { renderDiagnosticMessage } from './diagnostic-message';
  import { changeGutterExtension, pushChangeHunks, changeBlocks as readChangeBlocks, type ChangeBlock, type ChangeHunk } from './change-gutter';
  import { makeByteToU16 } from './highlight';
  import { insertWithStops } from './snippet-stops';
  import {
    setDocumentHighlights as cmSetDocumentHighlights,
    setFoldRanges as cmSetFoldRanges,
    setUnusedRanges as cmSetUnusedRanges,
  } from './server-layers';
  import {
    setSemanticTokens as cmSetSemanticTokens,
    type SemanticToken,
  } from './semantic-tokens';
  import { setCodeLenses as cmSetCodeLenses } from './code-lens';
  import { setInlayHints as cmSetInlayHints } from './inlay-hints';
  import { setSignature as cmSetSignature, clearSignature as cmClearSignature } from './signature-hint';

  let {
    value,
    language,
    readOnly = false,
    diagnostics = [],
    rulerColumn,
    minimap = false,
    emmet = false,
    indentGuides = false,
    stickyScroll = false,
    scrollbarOverview = false,
    tabSize,
    indentUnit,
    fontSize,
    initialState,
    stateKey,
    placeholder,
    wrap = false,
    lineNumbers = true,
    problemMarkers = true,
    stableGutter = false,
    highlightActiveLine = true,
    showWhitespace = false,
    folding = true,
    foldBlockComments = false,
    foldImports = false,
    completion,
    caret,
    keyBindings,
    marks = [],
    singleLine = false,
    lineHighlights = [],
    gutterMarks = [],
    lineAnnotations = [],
    lineHeat = [],
    changeHunks = [],
    onChangeBlockClick,
    onGutterClick,
    onGutterContext,
    flagMarks,
    canFlag,
    onFlagClick,
    onFlagContext,
    onFlagsMoved,
    oninput,
    ondocchange,
    oncaret,
    onViewState,
    onfocus,
    onGoto,
    onFindInFiles,
    onLensPress,
    onReady,
  }: {
    value: string;
    language: LanguageDescriptor;
    readOnly?: boolean;
    /** Diagnostics in UTF-8 byte offsets — mapped to CM lint spans against the buffer. */
    diagnostics?: EditorDiagnostic[];
    /** Draw a vertical margin guide at this 1-based column (IntelliJ-style). Omit for none. */
    rulerColumn?: number;
    /** Show the right-gutter minimap overview. Toggled live via a compartment. */
    minimap?: boolean;
    /** Enable Emmet abbreviation expansion on Tab (markup buffers). Static at mount. */
    emmet?: boolean;
    /** Draw indentation guides (active block brightened). Static at mount. */
    indentGuides?: boolean;
    /** Pin enclosing declaration lines to the top (sticky scroll). Static at mount. */
    stickyScroll?: boolean;
    /** Replace the native scrollbar with the IntelliJ overview strip (diagnostic marks + hover
     *  preview). A host uses this INSTEAD of `minimap`. Static at mount. */
    scrollbarOverview?: boolean;
    /** Tab width in columns. Omit to keep CodeMirror's default (an editor that never sets
     *  indentation is unchanged). Applied live via a compartment. */
    tabSize?: number;
    /** The whitespace inserted for one indent level — `'\t'` for tabs, `'    '` for N
     *  spaces. Omit to keep CodeMirror's default. Applied live via a compartment. */
    indentUnit?: string;
    /**
     * Font size of the editing surface, in pixels. Omit to inherit the app's code size
     * (`--font-size-sm`), which is what every editor that is a *field* rather than a
     * document wants.
     *
     * Applied as a CSS variable on the host node rather than through a theme compartment:
     * a CodeMirror theme is a generated stylesheet, so a second one setting the same
     * property on `&` wins or loses by mount order rather than by intent. The variable
     * cascades into the gutters, the tooltips and the folded placeholders for free, and
     * changes live without touching the editor's state.
     */
    fontSize?: number;
    /** Cursor + scroll to restore at mount (e.g. the tab's last-known position). */
    initialState?: EditorViewSnapshot;
    /**
     * An opaque token naming the document this editor holds — echoed back with every
     * {@link onViewState}.
     *
     * It exists for one moment: the snapshot emitted on **teardown**. A host that keys tabs off
     * its own "active file" reads that variable inside the callback, and by teardown time the
     * active file is already the NEXT one — so the outgoing tab's cursor, scroll and undo history
     * were filed under the incoming tab's name. Every returning tab then restored a stale entry
     * (usually the one from when it was first opened, at the top of the file) and every arriving
     * one had a foreign scroll offset applied a frame after it landed.
     *
     * Captured when the view is created, not read when it is destroyed — which is the whole
     * difference, since a prop is a live read into the parent's scope.
     */
    stateKey?: string;
    /**
     * Grey text shown while the buffer is empty.
     *
     * For the editors that are a *field* rather than a document — a pattern box, a
     * snippet — where an example is the shortest explanation of the syntax there
     * is. Static at mount, like the rest of the extension set.
     */
    placeholder?: string;
    /**
     * Wrap long lines instead of scrolling sideways.
     *
     * Off for a document — a script has a column budget and horizontal scrolling
     * is how you notice you blew it. On for the editors that are a *field* in a
     * narrow box: a structural pattern is one long statement, and in a 300px
     * panel it scrolled out of its own left edge, so you could not see the start
     * of the thing you were typing. Applied live (see `preferencesCompartment`).
     */
    wrap?: boolean;
    /**
     * Show the line-number gutter. `true` by default, because a buffer is navigated by line.
     *
     * Turn it off for a **short input** that wants an editor for the highlighting and the
     * completion rather than for the chrome — a structural query is two or three lines, and a
     * gutter numbering them is a column of noise beside a field. Applied live.
     */
    lineNumbers?: boolean;
    /** A marker in the gutter beside each line with a diagnostic. `true` by default; the underline and the hover are
     *  always there. Off keeps the gutter from growing a column when the first problem appears. Applied live. */
    problemMarkers?: boolean;
    /** Reserve room for four digits in the line-number gutter, so it does not widen when the file crosses 99 or 999
     *  lines. Off by default (a small field wants the narrow gutter). Applied live. */
    stableGutter?: boolean;
    /** Tint the line the caret is on (and its gutter number). `true` by default. Applied live. */
    highlightActiveLine?: boolean;
    /** Render spaces and tabs as visible glyphs. Off by default. Applied live. */
    showWhitespace?: boolean;
    /** Install folding — the gutter arrows and the fold commands. `true` by default, and only
     *  ever visible for a language that folds at all. Applied live; turning it off drops the
     *  folds with it, which is what "no folding" means. */
    folding?: boolean;
    /** Collapse the block comments of a file when it opens (needs `folding`). An opening state,
     *  not a rule: nothing re-folds what you unfold. */
    foldBlockComments?: boolean;
    /** Collapse the import block when the file opens — an opening state like {@link foldBlockComments}, and like
     *  it dropped for a tab whose folds the host already holds (`initialState.folds`). */
    foldImports?: boolean;
    /** How the completion popup behaves — auto-popup, its delay, case sensitivity. Ignored by an
     *  editor whose language brings no completion source. Applied live. */
    completion?: CompletionPreferences;
    /** The caret's shape, thickness, blink and colour (`caret.ts`). Applied live; omit for a 2px line in the theme's caret colour. */
    caret?: CaretPreferences;
    /**
     * Keys this host claims back from CodeMirror, e.g. `Mod-Enter` to run a
     * statement. Installed above every built-in binding — see the option of the
     * same name in `extensions.ts` for why that is not optional. Static at mount:
     * bind stable functions that read live state rather than swapping the array.
     */
    keyBindings?: readonly KeyBinding[];
    /**
     * Ranges to give a class to — a highlight the *host* decides, on top of
     * whatever the language highlights.
     *
     * For text that is not the buffer's language and should not be read as though
     * it were: Picus's SQL abbreviations are the case this exists for, since
     * `s#ordini(id)[stato='EV']` is a shorthand the backend expands and colouring
     * it as SQL makes correct input look like a mistake.
     *
     * Offsets are **UTF-16**, like everything else a host computes from the string
     * it passed in; the byte-offset API is the `diagnostics` prop, which comes from
     * a backend. Applied live, so a host can recompute them freely.
     */
    marks?: readonly { from: number; to: number; className: string }[];
    /**
     * A one-line field: the document never holds a line break (Enter does nothing, a multi-line paste is
     * refused), so the editor can sit in a form row — a URL, a path — with the full highlighting and mark
     * machinery. Static at mount, like `readOnly`. Pair it with `lineNumbers={false}`.
     */
    singleLine?: boolean;
    /**
     * Whole-line highlights — a class applied to the ROW, so the band spans the full width
     * however short the line is. For "execution is here", "this is the hunk", and anything
     * else whose subject is the line rather than the text on it.
     *
     * Distinct from {@link marks} on purpose: a mark paints the glyphs it covers and stops at
     * the last character, which reads as a patch rather than as a band.
     */
    lineHighlights?: readonly { line: number; className: string }[];
    /**
     * Icons for the left gutter, one per line — the affordance that makes a relationship
     * visible without being asked for it.
     *
     * The host owns what a mark means and what clicking it does; this only draws a glyph
     * with a tooltip and reports the click. `glyph` is rendered as text, so an emoji, an
     * arrow or a single letter all work and no icon set has to be agreed on across
     * products. Applied live, and empty by default — an editor that passes nothing gets
     * no gutter at all, not an empty column.
     */
    gutterMarks?: readonly { line: number; glyph: string; tooltip: string; className?: string }[];
    /**
     * Per-line annotations — `git blame` as a slim coloured bar in the left margin plus the
     * caret line's author and age after the code. Empty by default, and an empty set takes no
     * width. See `line-annotations.ts`.
     */
    lineAnnotations?: readonly LineAnnotation[];
    /** Measurements drawn on their line — a gutter bar plus an optional label after the code (the
     *  profiler's per-method numbers). Empty by default; an empty set takes no width. See `line-heat.ts`. */
    lineHeat?: readonly LineHeat[];
    /** Lines that differ from the committed file, drawn as a bar beside the line numbers. Empty by
     *  default and an empty set takes no width. See `change-gutter.ts`. */
    changeHunks?: readonly ChangeHunk[];
    /** A change bar was clicked. */
    onChangeBlockClick?: (block: ChangeBlock, event: MouseEvent) => void;
    /** A gutter icon was clicked: its 1-based line, plus the event — so a host that has more
     *  than one thing to offer can anchor a menu where the pointer is instead of guessing. */
    onGutterClick?: (line: number, event: MouseEvent) => void;
    /** Right-click on a gutter icon. A host that opens a menu on the press wants the same menu
     *  here — the two gestures mean the same thing on a control that offers a choice, and a
     *  right-click that fell through to the browser's own menu would look like a dead icon. */
    onGutterContext?: (line: number, event: MouseEvent) => void;
    /**
     * A second gutter, for a per-line **toggle** the host owns: breakpoints, bookmarks.
     *
     * Separate from {@link gutterMarks} because the two answer different clicks. A mark opens
     * what it points at, and only lines that have one are clickable; a flag is *set and unset*,
     * so every line is a target and an unset line has to show that it is one. Sharing a column
     * would make one click mean two things on the lines that have both.
     *
     * Present but empty is meaningful: pass `[]` for a gutter with nothing in it yet (the column
     * still reserves its width and offers the hover affordance), and leave it undefined for no
     * second gutter at all.
     */
    flagMarks?: readonly { line: number; className?: string; tooltip?: string }[];
    /**
     * Which lines may carry a flag. Omit for "any of them".
     *
     * A host that knows some lines cannot hold one — a breakpoint needs a line that compiles to
     * bytecode — says so here, and those lines get no affordance and ignore the click. The
     * absence of the dot is the explanation: there is nothing to press, rather than a press
     * that quietly does something else.
     *
     * A line that already carries a flag is always offered, whatever this answers, or an edit
     * that invalidated the line underneath would leave a flag nobody can remove.
     */
    canFlag?: (line: number) => boolean;
    /** A line of the flag gutter was clicked — toggle it. */
    onFlagClick?: (line: number, event: MouseEvent) => void;
    /** Right-click on the flag gutter, for a host that offers more than on/off. */
    onFlagContext?: (line: number, event: MouseEvent) => void;
    /**
     * Editing moved some flagged lines.
     *
     * A flag is remembered by line number, and a line number is only true until someone types
     * above it: insert a line at the top of a file and every breakpoint in it is off by one.
     * CodeMirror knows where each position went, so the mapping is done here and reported once
     * per change — the host updates its own model and the new numbers come back through
     * {@link flagMarks}.
     */
    onFlagsMoved?: (moves: readonly { from: number; to: number }[]) => void;
    oninput?: (text: string) => void;
    /**
     * Every document change, with the state before and after — for a host that remembers
     * positions of its own and has to map them (CodeMirror's `ChangeSet.mapPos`, or lines).
     * `external` is true for a change the host pushed through `value` rather than one made in the
     * editor. `key` is the {@link stateKey} this view was mounted with.
     */
    ondocchange?: (change: { changes: ChangeSet; before: Text; after: Text; external: boolean }, key?: string) => void;
    /**
     * Live caret position (1-based line/col) — drives a host footer Ln/Col.
     *
     * `info.key` is the {@link stateKey} this view was MOUNTED with, so a caret is filed under the
     * document it belongs to even while the host has already switched to another one. `info.user`
     * is true when the move came from the user (a click, a cursor key, typing) rather than from a
     * programmatic selection.
     */
    oncaret?: (line: number, col: number, info?: { key?: string; user: boolean }) => void;
    /** Cursor + scroll changed — the host can persist it for a later {@link initialState}.
     *  `key` is the {@link stateKey} this view was MOUNTED with: file the snapshot under that, never
     *  under whatever the host currently considers active. */
    onViewState?: (s: EditorViewSnapshot, key?: string) => void;
    onfocus?: () => void;
    /** Ctrl/Cmd+Click on an identifier the descriptor didn't resolve locally — the word
     *  plus the clicked position as a UTF-8 byte offset (for a BE go-to-declaration). */
    onGoto?: (word: string, view: EditorView, byteOffset: number) => void;
    /** The find bar's "Find in files" button — receives the current query. Absent = no button. */
    onFindInFiles?: (query: string) => void;
    /** A code lens was pressed, identified by the `key` the host pushed with it.
     *
     *  Supplying this is what installs the lens layer: a lens is a control, and a host with nothing
     *  to do with a press should not draw something that invites one. */
    onLensPress?: (key: number) => void;
    /**
     * The CodeMirror view was created. For a host that layers its own extensions through the
     * descriptor's `editing` and needs to dispatch their effects (live highlights, markers) or read
     * the view directly. Called once per mount; the view lives until the component is destroyed.
     */
    onReady?: (view: EditorView) => void;
  } = $props();

  let hostEl: HTMLDivElement | undefined = $state();
  let view: EditorView | undefined;
  // Indentation lives in its own compartment so a footer change (tab size / tabs-vs-spaces)
  // reconfigures the OPEN buffer live, without a remount.
  const indentCompartment = new Compartment();
  // Minimap in its own compartment so the setting toggle reconfigures the OPEN buffer live.
  const minimapCompartment = new Compartment();
  /** Builds the contents of `preferencesCompartment` for this editor's language — handed back by
   *  `createCodeEditorExtensions` at mount, so a settings change reconfigures the open buffer. */
  let buildPreferences: ((prefs: CodeEditorPreferences) => Extension) | null = null;
  /** The preferences the view is currently configured with, serialised. The reconfigure effect
   *  re-runs whenever a prop is re-read — including at mount, and whenever the host rebuilds the
   *  `completion` object literal — and reconfiguring completion mid-typing would close the popup. */
  let appliedPrefs = '';
  let suppressEmit = false;

  /** The `EditorState.tabSize` + `indentUnit` facets for the current props — empty when the
   *  host sets neither (so non-indent-aware editors keep CodeMirror's defaults untouched). */
  function indentExtensions(): Extension[] {
    const e: Extension[] = [];
    if (tabSize !== undefined) e.push(EditorState.tabSize.of(tabSize));
    if (indentUnit !== undefined) e.push(cmIndentUnit.of(indentUnit));
    return e;
  }
  /** The user-facing preferences as one object — read in both places that need them (the mount
   *  and the live reconfigure) so the two can never drift. */
  function currentPreferences(): CodeEditorPreferences {
    return { lineNumbers, problemMarkers, stableGutter, highlightActiveLine, showWhitespace, wrap, folding, foldBlockComments, foldImports, skipFoldDefaults, completion, caret };
  }

  let lastEmitted: string | null = null;
  // Scroll-listener teardown (emits `onViewState` so the host can persist scroll too).
  let detachScroll: (() => void) | null = null;
  let scrollRaf = 0;
  /** A remembered scroll offset not yet applied (layout pending); reported in its place meanwhile. */
  let pendingScrollTop: number | null = null;
  let detachRestore: (() => void) | null = null;
  /** The {@link stateKey} this view was created with. Captured, never re-read — see the prop. */
  let heldKey: string | undefined;

  /** Last scroll offset read while the scroller was attached and laid out. */
  let lastLiveScrollTop = 0;

  /**
   * The scroll offset to remember. On teardown Svelte has already pulled the editor's DOM out of
   * the document (the `{#key}` that remounts per tab), and a detached scroller reads
   * `scrollTop === 0` — which overwrote the real offset with the top of the file on every tab
   * switch. A detached or unlaid-out scroller therefore reports the last offset seen live.
   */
  function liveScrollTop(): number {
    const el = view?.scrollDOM;
    if (el && el.isConnected && el.clientHeight > 0) lastLiveScrollTop = el.scrollTop;
    return lastLiveScrollTop;
  }

  /**
   * Report cursor + scroll to the host, which remembers them per tab.
   *
   * `withHistory` serialises the undo/redo history alongside them. Only true on teardown: the
   * history is a growing structure and this runs on every cursor move, so paying to serialise it
   * there would be paying thousands of times for something read once.
   */
  /** The host handed this mount folds to restore, so the opening folds do not run. Set before the extensions are built. */
  let skipFoldDefaults = false;
  /** A fold or an unfold has happened in this document, by the user or by an opening fold. Until then the folds
   *  are not worth recording: a tab left before its tree arrived would otherwise say "nothing is folded" and
   *  keep the imports expanded for good. */
  let foldsTouched = false;

  /** Folds were restored at mount, before a provider's ranges (and the placeholders they carry) arrived: the
   *  first answer closes them again so they read as the provider says, not as a bare `…`. */
  let redrawFoldPlaceholders = false;

  /** The folded regions of the live document. */
  function foldedNow(): { from: number; to: number }[] {
    if (!view) return [];
    const out: { from: number; to: number }[] = [];
    foldedRanges(view.state).between(0, view.state.doc.length, (from, to) => { out.push({ from, to }); });
    return out;
  }

  function emitViewState(withHistory = false) {
    if (!view || !onViewState) return;
    // A view torn down before its text arrived describes an empty document: its caret and scroll are the top
    // by construction, and filing them would replace the real position the host already holds for this tab.
    if (view.state.doc.length === 0 && value.length > 0) return;
    const sel = view.state.selection.main;
    onViewState(
      {
        anchor: sel.anchor,
        head: sel.head,
        scrollTop: pendingScrollTop ?? liveScrollTop(),
        history: withHistory
          ? (view.state.toJSON({ history: historyField }) as { history?: unknown }).history
          : undefined,
        historyHash: withHistory ? docHash(view.state.doc.toString()) : undefined,
        folds: foldsTouched ? foldedNow() : undefined,
        foldsLength: foldsTouched ? view.state.doc.length : undefined,
      },
      heldKey,
    );
  }

  /**
   * The undo history of the live document with the hash of the text it applies to, for a host that keeps it
   * on disk. Asked for now and then while the tab is edited, because teardown — the other time it is
   * emitted — does not run when the window is closed under a tab.
   */
  export function historySnapshot(): { history: unknown; hash: number } | null {
    if (!view) return null;
    const history = (view.state.toJSON({ history: historyField }) as { history?: unknown }).history;
    return history === undefined ? null : { history, hash: docHash(view.state.doc.toString()) };
  }

  // ── Byte-span diagnostics → CM lint markers ───────────────────────────────────

  /**
   * A diagnostic message is meant to be a sentence, and every backend here writes
   * one — but nothing in the contract enforces it, and the way it breaks is that a
   * message quotes the text it is complaining about. Rendered whole that is a wall
   * over the editor that reads as a crash, which is a bad way to learn a line is
   * wrong. Clamped, a long message stays readable and a pathological one stays a
   * message. The tooltip also scrolls (see `theme.ts`); this keeps the DOM node
   * itself from being the size of the file.
   */
  const MAX_DIAGNOSTIC_CHARS = 2000;
  function clampMessage(message: string): string {
    return message.length <= MAX_DIAGNOSTIC_CHARS
      ? message
      : message.slice(0, MAX_DIAGNOSTIC_CHARS) + ' […]';
  }

  /** `code` spans in a message become chips; a message without any keeps the plugin's own rendering. */
  function renderDiagnosticMessageOf(message: string): (() => Node) | undefined {
    const clamped = clampMessage(message);
    return clamped.includes('`') ? () => renderDiagnosticMessage(clamped) ?? document.createTextNode(clamped) : undefined;
  }

  function toCmDiagnostics(errors: EditorDiagnostic[], src: string): CmDiagnostic[] {
    const b2u = makeByteToU16(src);
    const len = src.length;
    const out: CmDiagnostic[] = [];
    for (const e of errors) {
      let from = b2u(e.from);
      let to = b2u(e.to);
      from = Math.max(0, Math.min(from, len));
      to = Math.max(from, Math.min(to, len));
      if (to === from) to = Math.min(len, from + 1); // give the marker some width
      out.push({
        from, to, severity: e.severity, message: clampMessage(e.message), actions: e.actions,
        renderMessage: renderDiagnosticMessageOf(e.message),
        // The lint plugin draws the squiggle from the severity class; the theme cancels it for
        // this one and recolours the text instead (see `theme.ts`).
        markClass: e.emphasis === 'text' ? `cm-lint-text cm-lint-text-${e.severity}` : undefined,
      });
    }
    return out;
  }

  function pushDiagnostics() {
    if (!view) return;
    const src = view.state.doc.toString();
    view.dispatch(cmSetDiagnostics(view.state, toCmDiagnostics(diagnostics, src)));
  }
  // Re-push whenever the diagnostics prop changes.
  $effect(() => { void diagnostics; pushDiagnostics(); });

  // ── Host-supplied marks ───────────────────────────────────────────────────────
  //
  // A `StateField` rather than a `ViewPlugin`, because the ranges come from outside
  // CodeMirror: the host recomputes them from its own state, and the field's job is
  // only to hold the last set handed in. `map`ping them through document changes is
  // what keeps a highlight in place for the frame between a keystroke and the
  // host's recomputation, instead of flickering off and back on.
  const setMarks = StateEffect.define<DecorationSet>();
  const markField = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update(current, tr) {
      for (const effect of tr.effects) if (effect.is(setMarks)) return effect.value;
      return current.map(tr.changes);
    },
    provide: (field) => EditorView.decorations.from(field),
  });

  function pushMarks() {
    if (!view) return;
    const len = view.state.doc.length;
    const ranges = marks
      .map((m) => ({
        from: Math.max(0, Math.min(m.from, len)),
        to: Math.max(0, Math.min(m.to, len)),
        className: m.className,
      }))
      .filter((m) => m.to > m.from)
      .sort((a, b) => a.from - b.from)
      .map((m) => Decoration.mark({ class: m.className }).range(m.from, m.to));
    view.dispatch({ effects: setMarks.of(Decoration.set(ranges, true)) });
  }
  $effect(() => { void marks; pushMarks(); });

  // ── Whole-line highlights ─────────────────────────────────────────────────────
  //
  // A LINE decoration, not a mark: a mark paints the glyphs it covers, so a "current line"
  // drawn that way ends at the last character and leaves the rest of the row bare — which
  // reads as a patch of colour rather than as a band, and is exactly wrong for the one thing
  // it is meant to say (*this* row). A line decoration puts the class on the row itself.
  const setLineMarks = StateEffect.define<DecorationSet>();
  const lineMarkField = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update(current, tr) {
      for (const effect of tr.effects) if (effect.is(setLineMarks)) return effect.value;
      return current.map(tr.changes);
    },
    provide: (field) => EditorView.decorations.from(field),
  });

  function pushLineHighlights() {
    if (!view) return;
    const lines = view.state.doc.lines;
    const ranges = lineHighlights
      .filter((h) => h.line >= 1 && h.line <= lines)
      .sort((a, b) => a.line - b.line)
      .map((h) => Decoration.line({ class: h.className }).range(view!.state.doc.line(h.line).from));
    view.dispatch({ effects: setLineMarks.of(Decoration.set(ranges, true)) });
  }
  $effect(() => { void lineHighlights; pushLineHighlights(); });

  // ── Host-supplied gutter icons ────────────────────────────────────────────────
  //
  // Same shape as the marks above and for the same reason: the host recomputes them from
  // its own state and this field holds the last set. The gutter extension is installed
  // only when the host actually passes marks — an editor that doesn't use them gets no
  // extra column, which matters because an empty gutter still costs horizontal space in
  // every editor in the app.
  // Plain fields, not constructor parameter properties: Svelte's compiler parses this
  // script without a TypeScript transform, so `constructor(private x: string)` is a
  // syntax error here however valid it is in a `.ts` file.
  class HostGutterMarker extends GutterMarker {
    glyph: string;
    tooltip: string;
    markerClass: string;

    constructor(glyph: string, tooltip: string, markerClass: string) {
      super();
      this.glyph = glyph;
      this.tooltip = tooltip;
      this.markerClass = markerClass;
    }

    // No `override` modifier for the same reason as above — another TypeScript-only
    // keyword this script is not preprocessed for.
    toDOM() {
      const el = document.createElement('span');
      el.className = `cm-host-gutter-icon ${this.markerClass}`.trim();
      el.textContent = this.glyph;
      // The app's tooltip, not the browser's `title`: the native one is slow, unstyled and ignores the theme.
      tooltip(el, this.tooltip);
      return el;
    }
  }

  const setGutter = StateEffect.define<RangeSet<GutterMarker>>();
  const gutterField = StateField.define<RangeSet<GutterMarker>>({
    create: () => RangeSet.empty,
    update(current, tr) {
      for (const effect of tr.effects) if (effect.is(setGutter)) return effect.value;
      return current.map(tr.changes);
    },
  });

  function pushGutter() {
    if (!view) return;
    const lines = view.state.doc.lines;
    const ranges = gutterMarks
      .filter((m) => m.line >= 1 && m.line <= lines)
      // One icon per line: two marks on the same line would be two ranges at the same
      // position, and the gutter draws only the first anyway.
      .filter((m, i, all) => all.findIndex((o) => o.line === m.line) === i)
      .sort((a, b) => a.line - b.line)
      .map((m) =>
        new HostGutterMarker(m.glyph, m.tooltip, m.className ?? '').range(
          view!.state.doc.line(m.line).from,
        ),
      );
    view.dispatch({ effects: setGutter.of(RangeSet.of(ranges, true)) });
  }
  $effect(() => { void gutterMarks; pushGutter(); });
  $effect(() => { const set = lineAnnotations; if (view) pushLineAnnotations(view, set); });
  $effect(() => { const set = lineHeat; if (view) pushLineHeat(view, set); });
  $effect(() => { const set = changeHunks; if (view) pushChangeHunks(view, set); });

  /**
   * The gutter extension. Always installed, never conditional on the current marks: they
   * arrive asynchronously (a host fetches them from a backend), so deciding at mount
   * whether to have a gutter would mean never having one. With no marks the field is
   * empty and the column collapses to nothing — no spacer, so an editor that never uses
   * this pays no horizontal space.
   */
  const hostGutter = [
    gutterField,
    gutter({
      class: 'cm-host-gutter',
      markers: (v) => v.state.field(gutterField, false) ?? RangeSet.empty,
      domEventHandlers: {
        contextmenu(v, line, event) {
          if (!onGutterContext) return false;
          const e = event as MouseEvent;
          e.preventDefault();
          onGutterContext(v.state.doc.lineAt(line.from).number, e);
          return true;
        },
        mousedown(v, line, event) {
          // The right button is the context menu's; letting it through here would fire the press
          // and the menu for one gesture.
          if ((event as MouseEvent).button !== 0) return false;
          onGutterClick?.(v.state.doc.lineAt(line.from).number, event as MouseEvent);
          return true;
        },
      },
    }),
  ];

  // ── The flag gutter (a per-line toggle: breakpoints, bookmarks) ───────────────
  //
  // Rendered with `lineMarker` rather than from a RangeSet, because unlike the icon gutter
  // EVERY line is a target here: a line with no flag still has to say it can have one, which
  // it does by showing a faint dot under the pointer. So each rendered line gets a marker —
  // set or empty — and the CSS decides which of the two you can see.
  class FlagMarker extends GutterMarker {
    on: boolean;
    tooltip: string;
    markerClass: string;

    constructor(on: boolean, tooltip: string, markerClass: string) {
      super();
      this.on = on;
      this.tooltip = tooltip;
      this.markerClass = markerClass;
    }

    eq(other: FlagMarker) {
      return (
        this.on === other.on
        && this.tooltip === other.tooltip
        && this.markerClass === other.markerClass
      );
    }

    toDOM() {
      const el = document.createElement('span');
      el.className = `cm-flag-icon ${this.on ? 'cm-flag-on' : ''} ${this.markerClass}`.trim();
      if (this.tooltip) tooltip(el, this.tooltip);
      return el;
    }
  }

  /** Bump this and the gutter re-renders its line markers — the effect a host's new
   *  {@link flagMarks} rides in on, since `lineMarker` reads them out of the closure. */
  const flagsChanged = StateEffect.define<null>();

  function flagAt(line: number) {
    return flagMarks?.find((f) => f.line === line);
  }

  /** Whether this line is a target at all. A line that already carries one always is — see
   *  {@link canFlag} — so an edit can never strand a flag on a line that has stopped
   *  qualifying. */
  function flaggable(line: number): boolean {
    return !!flagAt(line) || !canFlag || canFlag(line);
  }

  /**
   * The gutter extension. **Always installed**, never conditional on the props as they stand at
   * mount — the same rule the icon gutter above states, and for a sharper reason here: a host's
   * flags are typically hydrated from a backend *after* the editor exists, so deciding at mount
   * whether to have this column would mean never having it.
   *
   * What decides whether the column is *visible* is `flagMarks` being defined at all. Undefined
   * → no marker on any line → the column has no content and collapses to nothing, so an editor
   * that does not use flags pays no horizontal space. Defined (even empty) → every line gets a
   * marker, visible or not, which is what gives a line with no flag something to hover.
   */
  const flagGutter = gutter({
    class: 'cm-flag-gutter',
    lineMarker: (v, block) => {
      if (!flagMarks) return null;
      const line = v.state.doc.lineAt(block.from).number;
      // No marker at all on a line that cannot take one — not an invisible one. The gutter
      // then has nothing to hover there, which is the whole of how the rule is communicated.
      if (!flaggable(line)) return null;
      const found = flagAt(line);
      return new FlagMarker(!!found, found?.tooltip ?? '', found?.className ?? '');
    },
    lineMarkerChange: (u) =>
      u.docChanged || u.transactions.some((tr) => tr.effects.some((e) => e.is(flagsChanged))),
    domEventHandlers: {
      mousedown(v, block, event) {
        const e = event as MouseEvent;
        // Left button only: a right-click is the context menu below, and a middle-click
        // pasting a breakpoint in is nobody's intent.
        if (e.button !== 0 || !onFlagClick) return false;
        const line = v.state.doc.lineAt(block.from).number;
        if (!flaggable(line)) return true; // swallowed: the line showed no affordance
        onFlagClick(line, e);
        return true;
      },
      contextmenu(v, block, event) {
        if (!onFlagContext) return false;
        const e = event as MouseEvent;
        const line = v.state.doc.lineAt(block.from).number;
        if (!flaggable(line)) return true;
        e.preventDefault();
        onFlagContext(line, e);
        return true;
      },
    },
  });

  // Both are read out of the closure by `lineMarker`, so a new set of either has to be
  // announced to the gutter — a host recomputing which lines qualify (a re-parse of the buffer)
  // changes what the column offers just as much as a new flag does.
  $effect(() => {
    void flagMarks;
    void canFlag;
    view?.dispatch({ effects: flagsChanged.of(null) });
  });

  /** Where each flagged line ended up after an edit. Empty when nothing moved, which is the
   *  overwhelming majority of keystrokes — typing inside a line moves no line at all. */
  function movedFlags(u: ViewUpdate): { from: number; to: number }[] {
    const moves: { from: number; to: number }[] = [];
    for (const flag of flagMarks ?? []) {
      if (flag.line < 1 || flag.line > u.startState.doc.lines) continue;
      const at = u.startState.doc.line(flag.line).from;
      const to = u.state.doc.lineAt(u.changes.mapPos(at, 1)).number;
      if (to !== flag.line) moves.push({ from: flag.line, to });
    }
    return moves;
  }

  const isUserCaretMove = (tr: Transaction) =>
    ['select', 'input', 'delete', 'move', 'undo', 'redo'].some((ev) => tr.isUserEvent(ev));

  /** The mouse button is down inside the editor: a selection is being dragged. */
  let dragging = false;
  /** A caret report was held back during the drag and is owed on release. */
  let caretHeld = false;

  function reportCaret(state: EditorState, user: boolean) {
    if (oncaret) {
      const head = state.selection.main.head;
      const line = state.doc.lineAt(head);
      oncaret(line.number, head - line.from + 1, { key: heldKey, user });
    }
    emitViewState();
  }

  function onPointerDown(e: MouseEvent) {
    if (e.button === 0) dragging = true;
  }

  function onPointerUp() {
    if (!dragging) return;
    dragging = false;
    if (caretHeld && view) {
      caretHeld = false;
      reportCaret(view.state, true);
    }
  }

  function mount(target: HTMLDivElement) {
    // The folds this tab was left with, when the host remembered them for the same text. Decided before the
    // extensions are built because it switches the opening folds off (they would re-fold what was unfolded).
    const savedFolds =
      initialState?.folds !== undefined && initialState.foldsLength === value.replace(/\r\n?/g, '\n').length
        ? initialState.folds
        : null;
    skipFoldDefaults = savedFolds !== null;
    foldsTouched = savedFolds !== null;
    const { extensions, preferences } = createCodeEditorExtensions(language, {
      readOnly, onGoto, onFindInFiles, onLensPress, rulerColumn, emmet, indentGuides, stickyScroll,
      scrollbarOverview, keyBindings, ...currentPreferences(),
    });
    buildPreferences = preferences;
    appliedPrefs = JSON.stringify(currentPreferences());

    const updateListener = EditorView.updateListener.of((u) => {
      if (!foldsTouched && u.transactions.some((tr) => tr.effects.some((e) => e.is(foldEffect) || e.is(unfoldEffect)))) {
        foldsTouched = true;
      }
      if (u.docChanged && !suppressEmit) {
        const text = u.state.doc.toString();
        lastEmitted = text;
        oninput?.(text);
      }
      if (u.docChanged && ondocchange) {
        ondocchange(
          { changes: u.changes, before: u.startState.doc, after: u.state.doc, external: suppressEmit },
          heldKey,
        );
      }
      if (u.docChanged && onFlagsMoved) {
        const moves = movedFlags(u);
        if (moves.length) onFlagsMoved(moves);
      }
      if (u.focusChanged && u.view.hasFocus) onfocus?.();
      if (u.selectionSet || u.docChanged) {
        // While the button is down a drag moves the selection on every mouse move, and the host's
        // caret handler is heavy (status bar, occurrence highlight, navigation history). Hold the
        // report back and send the final one on release, so the drag itself only pays for drawing.
        if (dragging && !u.docChanged) caretHeld = true;
        else reportCaret(u.state, u.transactions.some(isUserCaretMove));
      }
    });

    // The extension set is the same either way; only where the initial state comes FROM differs.
    const stateConfig = {
      doc: value,
      extensions: [
        // First, so the toggle column sits OUTSIDE the line numbers — furthest from the text
        // and hardest to hit by accident, which is where every IDE puts breakpoints. Gutter
        // order follows extension precedence, and earlier is further left.
        flagGutter,
        // Right of the toggles and left of the line numbers, where an IDE draws blame.
        lineAnnotationExtension,
        lineHeatExtension,
        changeGutterExtension((block, event) => onChangeBlockClick?.(block, event)),
        extensions,
        markField,
        lineMarkField,
        hostGutter,
        indentCompartment.of(indentExtensions()),
        minimapCompartment.of(minimap ? minimapExtension() : []),
        placeholder ? cmPlaceholder(placeholder) : [],
        singleLine ? EditorState.transactionFilter.of((tr) => (tr.docChanged && tr.newDoc.lines > 1 ? [] : tr)) : [],
        updateListener,
      ],
    };
    // A returning tab gets its undo history back. `fromJSON` is the only way to seed a field's
    // value into a fresh state, and it wants the doc and selection in the same object — so the
    // doc is passed through it rather than through `create`. A stored history that no longer
    // fits the document (the file changed on disk while the tab was away) would apply changes at
    // positions that belonged to text no longer there, so it is dropped rather than trusted.
    // Nor is one recorded against a different text: same positions, other characters.
    const fits =
      initialState?.historyHash === undefined || initialState.historyHash === docHash(value.replace(/\r\n?/g, '\n'));
    const storedHistory = fits ? initialState?.history : undefined;
    let state: EditorState;
    if (storedHistory !== undefined) {
      try {
        state = EditorState.fromJSON(
          { doc: value, selection: { main: 0, ranges: [{ anchor: 0, head: 0 }] }, history: storedHistory },
          stateConfig,
          { history: historyField },
        );
      } catch {
        state = EditorState.create(stateConfig);
      }
    } else {
      state = EditorState.create(stateConfig);
    }
    view = new EditorView({ state, parent: target });
    onReady?.(view);
    view.dom.addEventListener('mousedown', onPointerDown);
    window.addEventListener('mouseup', onPointerUp);
    window.addEventListener('blur', onPointerUp);
    // The document this view holds, fixed for its lifetime. Read once here so the teardown
    // snapshot cannot be filed under whatever the host switched to.
    heldKey = stateKey;
    if (savedFolds && savedFolds.length) {
      const len = view.state.doc.length;
      redrawFoldPlaceholders = true;
      try {
        view.dispatch({ effects: savedFolds.filter((r) => r.to <= len && r.from < r.to).map((r) => foldEffect.of(r)) });
      } catch { /* a stale range is not worth a broken tab */ }
    }
    pushDiagnostics();
    pushMarks();
    pushLineHighlights();
    pushGutter();

    // Restore the host-provided cursor + scroll (per-tab position). The scroll is set
    // after a frame so the layout the offset refers to exists.
    const restored = (() => {
      if (!initialState) return null;
      const len = view.state.doc.length;
      const anchor = Math.min(Math.max(0, initialState.anchor), len);
      const head = Math.min(Math.max(0, initialState.head), len);
      // Before the dispatch: it emits a view state, and that one must not record the fresh view's 0.
      pendingScrollTop = initialState.scrollTop > 0 ? initialState.scrollTop : null;
      view.dispatch({ selection: { anchor, head } });
      return { anchor, head, top: initialState.scrollTop };
    })();
    {
      // ⚠️ The remembered scroll is a DEFAULT, and it must lose to anything that asked for a
      // specific line. It is applied a frame late (the layout the offset refers to has to exist
      // first), while a host's go-to relay runs on a microtask — so the restore always arrives
      // last and used to win: the caret sat on the line Back had asked for and the viewport was
      // dragged back to where the tab had been left. On a Back into a file whose remembered
      // scroll was the top, that reads as "Back put me at line 1 of the class".
      //
      // The caret is the tell. If it is still exactly where this mount put it, nobody has
      // navigated and the remembered scroll is the right answer. If it has moved, somebody
      // named a destination and this must not undo it.
      //
      // The restore is retried across frames until the offset sticks: a view mounted into a
      // container that has not been laid out yet has `clientHeight === 0`, and a `scrollTop`
      // written then is clamped to 0 — which the teardown snapshot then recorded as the tab's
      // scroll, losing it for good ("back on the tab and I'm at the top"). While it is pending,
      // `emitViewState` reports the wanted offset, never the clamped one.
      pendingScrollTop = restored && restored.top > 0 ? restored.top : null;
      const takeOver = () => { pendingScrollTop = null; };
      const takeOverEvents = ['wheel', 'pointerdown', 'keydown'] as const;
      for (const ev of takeOverEvents) view.scrollDOM.addEventListener(ev, takeOver, { passive: true });
      const scroller = view.scrollDOM;
      detachRestore = () => { for (const ev of takeOverEvents) scroller.removeEventListener(ev, takeOver); };
      let restoreFrames = 0;
      const step = () => {
        if (!view) return;
        const sel = view.state.selection.main;
        if (restored && sel.anchor === restored.anchor && sel.head === restored.head) {
          const want = pendingScrollTop;
          if (want == null) return; // nothing to restore, or the reader took over
          if (view.scrollDOM.clientHeight > 0) {
            view.scrollDOM.scrollTop = want;
            if (Math.abs(view.scrollDOM.scrollTop - want) <= 1) { pendingScrollTop = null; return; }
          }
          if (++restoreFrames > 60) { pendingScrollTop = null; return; }
          requestAnimationFrame(step);
          return;
        }
        pendingScrollTop = null;
        // Somebody named a destination between the mount and this frame. Their own
        // `scrollIntoView` ran against a view that had not been laid out yet, so it scrolled
        // nothing — which is why the caret could sit on the right line with the viewport still at
        // the top of the file. Reveal where the caret actually ended up; that is the whole of what
        // they asked for, and it is the only thing here that knows the layout exists.
        if (sel.head > 0) {
          view.dispatch({ effects: EditorView.scrollIntoView(sel.head, { y: 'center' }) });
        }
      };
      requestAnimationFrame(step);
    }

    // Persist scroll changes too (selection changes come through the update listener).
    const onScroll = () => {
      liveScrollTop(); // synchronous: the throttled emit below can lose the last frame to a teardown
      if (scrollRaf) return;
      scrollRaf = requestAnimationFrame(() => { scrollRaf = 0; emitViewState(); });
    };
    view.scrollDOM.addEventListener('scroll', onScroll, { passive: true });
    detachScroll = () => view?.scrollDOM.removeEventListener('scroll', onScroll);

    // WebView2/Windows: a freshly-created EditorView in a just-shown container (the editor
    // remounts via `{#key activePath}` on every tab switch / go-to navigation) can paint BLANK
    // until an event forces a re-measure — the reported "black tab until you click it". Force a
    // measure once layout exists. Double rAF: one frame for the container to lay out, one to
    // paint. `requestMeasure` is idempotent, so this is harmless if the view already painted.
    requestAnimationFrame(() => {
      view?.requestMeasure();
      requestAnimationFrame(() => view?.requestMeasure());
    });
  }

  $effect(() => { if (hostEl && !view) mount(hostEl); });

  // Live indentation reconfigure — a footer change to tab size / tabs-vs-spaces applies to
  // the already-open buffer without a remount. Reads the props so it re-runs on change.
  $effect(() => {
    const ts = tabSize, iu = indentUnit; // tracked deps
    void ts; void iu;
    view?.dispatch({ effects: indentCompartment.reconfigure(indentExtensions()) });
  });

  // Live minimap toggle — reconfigure the open buffer when the setting flips (no remount).
  $effect(() => {
    const on = minimap; // tracked dep
    view?.dispatch({ effects: minimapCompartment.reconfigure(on ? minimapExtension() : []) });
  });

  // Live preferences — line numbers, active line, whitespace glyphs, wrap, folding, completion
  // behaviour. Same builder the mount used, so the surface a setting produces is identical
  // whether it was set before the file opened or while you were looking at it.
  $effect(() => {
    const prefs = currentPreferences(); // reads every prop → tracked deps
    const key = JSON.stringify(prefs);
    if (!view || !buildPreferences || key === appliedPrefs) return;
    appliedPrefs = key;
    view.dispatch({ effects: preferencesCompartment.reconfigure(buildPreferences(prefs)) });
  });

  onDestroy(() => {
    if (scrollRaf) cancelAnimationFrame(scrollRaf);
    detachScroll?.();
    detachRestore?.();
    window.removeEventListener('mouseup', onPointerUp);
    window.removeEventListener('blur', onPointerUp);
    // Last chance to hand the host this tab's undo history — the view is about to go.
    emitViewState(true);
    view?.destroy();
    view = undefined;
  });

  // ── value (controlled) → editor ───────────────────────────────────────────────
  //
  // This is a document SWAP — a tab switch, a cross-file open, a reload from disk — not an edit
  // somebody made. Two things follow, and both were missing:
  //
  //   * it must not join the undo history. It did, so pressing Ctrl+Z past your own edits walked
  //     backwards through the swaps and put the *previous* file's text in front of you — and at
  //     the oldest one, the empty document the view was created with. That is the "undo too many
  //     times and the file empties".
  //   * the history must be EMPTIED. Whatever you typed in the file that was here a moment ago is
  //     still undoable otherwise, and undoing it applies changes at positions that belonged to a
  //     document no longer present — silent corruption rather than a visible refusal.
  //   * and it must LEAVE THE READER WHERE THEY WERE. A swap replaces the whole document, so
  //     CodeMirror has nothing to map the selection onto and the caret lands at the top with the
  //     viewport behind it. That is not a tab switch — a tab switch remounts — it is *this same
  //     file's text arriving or changing*: a reload from disk, a format, or the very common one,
  //     a file opened by a jump whose text is fetched a beat after the tab becomes active. In that
  //     last case the jump had already scrolled, against an empty document, where every line
  //     clamps to line 1. Which is exactly "sometimes the navigation does not scroll".
  $effect(() => {
    const next = value;
    if (!view) return;
    if (next === lastEmitted) return;
    const current = view.state.doc.toString();
    if (current === next) return;
    // Only worth preserving when there was something to be positioned IN. Coming from an empty
    // document every offset is 0, and restoring that would pin the view to the top and fight
    // whoever is about to reveal the line that was asked for.
    const was = current.length > 0
      ? { anchor: view.state.selection.main.anchor, head: view.state.selection.main.head,
          top: view.scrollDOM.scrollTop }
      : null;
    suppressEmit = true;
    try {
      // Only the part that actually differs is replaced. A whole-document replace maps every
      // decoration (diagnostics, lenses, inlay hints, folds, usage marks) onto nothing, so a reload
      // that changed one line — or a stub swapped for the real source with the same header — made
      // all of them vanish for a beat and then pop back. The common head and tail keep their
      // positions, and with them the selection and the scroll anchor.
      const change = minimalChange(current, next);
      view.dispatch({
        changes: change,
        annotations: Transaction.addToHistory.of(false),
        effects: historyReset(),
      });
      if (was) {
        // A narrow change already mapped the selection onto the text that stayed; only a rewrite of
        // the whole document leaves it with nothing to map onto and needs the old offsets back.
        if (change.from === 0 && change.to === current.length) {
          const len = view.state.doc.length;
          view.dispatch({
            selection: {
              anchor: Math.min(was.anchor, len),
              head: Math.min(was.head, len),
            },
          });
        }
        view.scrollDOM.scrollTop = was.top;
      }
    } finally { suppressEmit = false; }
  });

  // ── Imperative API ────────────────────────────────────────────────────────────
  export function focus() { view?.focus(); }

  /**
   * Fold or unfold from a command rather than from a key or the gutter — the palette's "Fold all" /
   * "Unfold all" / "Fold this block" / "Unfold this block". `fold`/`unfold` act on the block at the caret.
   * A no-op when folding is off or the language has nothing to fold.
   */
  export function runFold(action: 'fold' | 'unfold' | 'foldAll' | 'unfoldAll') {
    if (!view) return;
    const command = { fold: foldCode, unfold: unfoldCode, foldAll, unfoldAll }[action];
    command(view);
    view.focus();
  }

  /**
   * Ask for completions here, as an explicit request.
   *
   * Exported rather than left to the keymap alone: the host binds the shortcut through its own
   * window handler, which is the one mechanism in this app that is known to fire on every layout
   * and platform. A keymap entry that quietly never matches is indistinguishable from a backend
   * with nothing to say, and that is the confusion this exists to remove.
   */
  export function requestCompletion(): boolean {
    if (!view) return false;
    view.focus();
    return startCompletion(view);
  }

  export function getValue(): string {
    return view?.state.doc.toString() ?? value;
  }

  /** The caret head as a **UTF-8 byte offset** (what byte-offset backends want, e.g.
   *  a rename / find-usages query). CodeMirror positions are UTF-16 code units, so we
   *  measure the encoded length of the text before the head. 0 when unmounted. */
  export function caretByteOffset(): number {
    if (!view) return 0;
    const head = view.state.selection.main.head;
    return new TextEncoder().encode(view.state.doc.sliceString(0, head)).length;
  }

  /** Open CodeMirror's search panel + focus its query field (routed here from the
   *  host's Ctrl+F when the editor pane has focus). With `query`, the panel opens on it. */
  export function openSearch(query?: string) {
    if (!view) return;
    if (query) view.dispatch({ effects: setSearchQuery.of(new SearchQuery({ search: query })) });
    // Already open: CodeMirror's command would re-focus a `[main-field]` it cannot find in our
    // widget and do nothing, leaving the caret in the code. Focus the Find field ourselves.
    if (searchPanelOpen(view.state)) {
      const field = view.dom.querySelector<HTMLInputElement>('.arbor-find-host input');
      if (field) {
        field.focus();
        field.select();
        return;
      }
    }
    openSearchPanel(view);
  }

  export function scrollToOffset(offset: number, select = false) {
    if (!view) return;
    const len = view.state.doc.length;
    const pos = Math.max(0, Math.min(offset, len));
    view.dispatch({
      selection: select ? { anchor: pos, head: pos } : { anchor: pos },
      effects: EditorView.scrollIntoView(pos, { y: 'center' }),
    });
    view.focus();
  }

  /**
   * Where a **UTF-8 byte offset** lands, as a 1-based line and column — `null` when unmounted.
   *
   * The read-only half of {@link scrollToByteOffset}, and it exists so a caller can find out
   * *where* a backend offset is without moving anything: a navigation has to know the line before
   * it commits to going there, and mapping the offset itself would mean mapping it against a
   * document the caller cannot see.
   */
  export function lineColOfByteOffset(byteOffset: number): { line: number; col: number } | null {
    if (!view) return null;
    const doc = view.state.doc;
    const b2u = makeByteToU16(doc.toString());
    const pos = Math.max(0, Math.min(b2u(byteOffset), doc.length));
    const line = doc.lineAt(pos);
    return { line: line.number, col: pos - line.from + 1 };
  }

  /** Move the caret to a **UTF-8 byte offset** and reveal it (centred). Backend spans
   *  (diagnostics, form/field ranges) are byte offsets, so we map through
   *  `makeByteToU16` against the live buffer before dispatching — the byte-aware sibling
   *  of {@link scrollToOffset}. No-op when unmounted. */
  export function scrollToByteOffset(byteOffset: number) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    scrollToOffset(b2u(byteOffset));
  }

  /** Replace the buffer range `[startByte, endByte)` (UTF-8 byte offsets, as backend edits report
   *  them) with `text`, then place the caret at the end of the insertion and focus. Byte offsets
   *  are mapped through `makeByteToU16` against the live buffer. The dispatch emits a normal doc
   *  change, so the host's controlled-value sync + live re-index pick it up. No-op when unmounted. */
  export function replaceByteRange(startByte: number, endByte: number, text: string) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    const len = view.state.doc.length;
    const from = Math.max(0, Math.min(b2u(startByte), len));
    const to = Math.max(from, Math.min(b2u(endByte), len));
    // An edit wholly BEFORE the caret (the `import …;` an Import-class hint adds at the top of the file)
    // is not where the user is working: the caret just rides along with the text it shifts, and nothing
    // scrolls. Anything else puts the caret after what was written, as before.
    const { from: selFrom, to: selTo } = view.state.selection.main;
    const wasCollapsed = collapsedImportBlock() !== null;
    if (to < selFrom && to < selTo) {
      view.dispatch({ changes: { from, to, insert: text }, scrollIntoView: false });
    } else {
      view.dispatch({
        changes: { from, to, insert: text },
        selection: { anchor: from + text.length },
      });
    }
    if (wasCollapsed && from === to) joinCollapsedImports(from, text);
    view.focus();
  }

  /** The import block when it is collapsed right now: the fold whose first line is an `import`/`use`. */
  function collapsedImportBlock(): { from: number; to: number } | null {
    if (!view) return null;
    const doc = view.state.doc;
    let found: { from: number; to: number } | null = null;
    foldedRanges(view.state).between(0, doc.length, (from, to) => {
      if (!found && /^\s*(import|use)\b/.test(doc.lineAt(from).text)) found = { from, to };
    });
    return found;
  }

  /**
   * A new `import` written next to a collapsed import block belongs to it. The fold covers the
   * first import's keyword to the last import's end, so a line added just before or just after
   * falls outside it and sits there, visible, above or below a block that was meant to be one line.
   * (An import added in the middle is inside the fold and is carried by the fold's own mapping.)
   */
  function joinCollapsedImports(at: number, text: string) {
    if (!view || !/^\s*(import|use)\b/.test(text)) return;
    // The fold as the insertion left it: CodeMirror carried it through the change, so this is its real range.
    const old = collapsedImportBlock();
    if (!old) return;
    const lead = text.length - text.trimStart().length;
    let { from, to } = old;
    if (at <= view.state.doc.lineAt(old.from).from) {
      // Above the first import: the block now starts on the new line, at the end of its keyword.
      const keyword = /^\w+/.exec(view.state.doc.sliceString(at + lead, at + lead + 12));
      from = at + lead + (keyword ? keyword[0].length : 0);
    } else if (at >= old.to) {
      // Below the last import: the block now ends where the new statement does.
      to = at + text.trimEnd().length;
    } else {
      return;
    }
    view.dispatch({ effects: [unfoldEffect.of(old), foldEffect.of({ from, to })] });
  }

  /**
   * Insert `text` at a byte offset **as a snippet**: re-indented to the line it lands on, with its
   * tab stops armed so Tab walks them and stops sharing a group update together.
   *
   * The same machinery a completion's snippet goes through — which is the point: generated members
   * and an accepted abbreviation should behave identically once they are in the buffer, and two
   * implementations of "insert a template" would eventually disagree about indentation.
   */
  export function insertSnippetAtByte(
    startByte: number,
    endByte: number,
    text: string,
    stops: readonly { start: number; end: number; group?: number }[],
  ) {
    if (!view) return;
    const doc = view.state.doc.toString();
    const b2u = makeByteToU16(doc);
    const len = view.state.doc.length;
    const from = Math.max(0, Math.min(b2u(startByte), len));
    const to = Math.max(from, Math.min(b2u(endByte), len));
    // The stops are byte offsets into `text`, so they convert against `text` and not the document.
    insertWithStops(view, from, to, text, stops, makeByteToU16(text));
    view.focus();
  }

  /**
   * Replace several byte ranges at once, as **one** edit.
   *
   * Not a loop over {@link replaceByteRange}, and the difference is the whole
   * reason this exists: applied one at a time, each replacement shifts the offsets
   * of the ones after it (so they would all have to be applied backwards to be
   * correct at all), and each becomes its own undo step — so taking back a
   * forty-match structural replace would mean forty presses of Ctrl+Z.
   *
   * CodeMirror reads an array of changes against the *starting* document, which is
   * exactly how the ranges are expressed, so they are dispatched together and
   * undone together. Ranges are sorted and any that overlap a previous one is
   * dropped: a change set with overlapping edits throws, and a caller sending one
   * should get the edit it could have, not an exception. Returns how many landed.
   */
  export function replaceByteRanges(
    edits: readonly { startByte: number; endByte: number; text: string }[],
  ): number {
    if (!view || !edits.length) return 0;
    const b2u = makeByteToU16(view.state.doc.toString());
    const len = view.state.doc.length;

    const mapped = edits
      .map((e) => {
        const from = Math.max(0, Math.min(b2u(e.startByte), len));
        return { from, to: Math.max(from, Math.min(b2u(e.endByte), len)), insert: e.text };
      })
      .sort((a, b) => a.from - b.from);

    const changes: typeof mapped = [];
    let consumed = -1;
    for (const change of mapped) {
      if (change.from < consumed) continue;
      changes.push(change);
      consumed = change.to;
    }
    if (!changes.length) return 0;

    view.dispatch({ changes });
    view.focus();
    return changes.length;
  }

  /**
   * The {@link stateKey} the mounted view was created with — which document is actually on screen.
   *
   * Not the same question as "which file does the host consider active": a tab switch changes the
   * second immediately and the first only after the view is rebuilt, and in that gap a caller that
   * scrolls is scrolling the outgoing file's editor.
   */
  export function documentKey(): string | undefined {
    return heldKey;
  }

  /**
   * Whether `line` is **visible right now** — not merely requested.
   *
   * A scroll request is not a scroll. A view that has just been created has not been measured, so
   * its scroll container has no height and `scrollIntoView` computes against a viewport that does
   * not exist: the caret moves, being a document position, and nothing scrolls. That is the whole
   * of "the cursor is in the right place and the view did not move", and it is invisible to
   * anything that asks about the caret.
   *
   * `false` while there is no layout at all (`clientHeight === 0`), deliberately: unknown is the
   * state a caller is waiting out, and answering `true` there would end the wait on a guess.
   */
  export function isLineVisible(line: number): boolean {
    if (!view) return false;
    const height = view.scrollDOM.clientHeight;
    if (height <= 0) return false;
    const doc = view.state.doc;
    const ln = Math.max(1, Math.min(line, doc.lines));
    const block = view.lineBlockAt(doc.line(ln).from);
    const top = view.scrollDOM.scrollTop;
    return block.top >= top && block.bottom <= top + height;
  }

  /**
   * Where `line` sits **in the viewport**, in pixels from its top edge. `null` when there is
   * nothing measured to answer from.
   *
   * The question `isLineVisible` cannot answer: a line dragged a third of a screen is still
   * visible. What moves it is everything the editor draws *above* the caret after a file opens —
   * the usage count over each member, an inlay hint, a fold resolving — and each of those changes
   * the height of the content above without anybody scrolling.
   *
   * Deliberately relative to the **viewport** and not to the document: the document offset of a
   * line moves for exactly the reasons this exists to detect, so measuring it there would report
   * every drift as no drift at all.
   */
  export function lineOffset(line: number): number | null {
    if (!view) return null;
    const height = view.scrollDOM.clientHeight;
    if (height <= 0) return null;
    const doc = view.state.doc;
    const ln = Math.max(1, Math.min(line, doc.lines));
    const block = view.lineBlockAt(doc.line(ln).from);
    return block.top - view.scrollDOM.scrollTop;
  }

  /**
   * Scroll to a remembered pixel offset, retrying across frames until it sticks.
   *
   * For a restored session: the offset refers to a layout that exists only once the text has been
   * measured, and a value written earlier is clamped to 0. While pending, the view state reports the
   * wanted offset instead of the clamped one, and any wheel / pointer / key takes over.
   */
  export function restoreScrollTop(top: number) {
    const v = view;
    if (!v || !(top > 0)) return;
    pendingScrollTop = top;
    let frames = 0;
    const step = () => {
      if (view !== v || pendingScrollTop !== top) return; // superseded, or the reader took over
      if (v.scrollDOM.clientHeight > 0) {
        v.scrollDOM.scrollTop = top;
        if (Math.abs(v.scrollDOM.scrollTop - top) <= 1) { pendingScrollTop = null; return; }
      }
      if (++frames > 60) { pendingScrollTop = null; return; }
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }

  export function scrollToLineCol(line: number, col = 1) {
    if (!view) return;
    const doc = view.state.doc;
    const ln = Math.max(1, Math.min(line, doc.lines));
    const lineInfo = doc.line(ln);
    const pos = Math.min(lineInfo.from + Math.max(0, col - 1), lineInfo.to);
    view.dispatch({
      selection: { anchor: pos },
      effects: EditorView.scrollIntoView(pos, { y: 'center' }),
    });
    view.focus();
  }

  /**
   * Bring a line into view **without taking the focus**, and without moving the caret.
   *
   * The counterpart of {@link scrollToLineCol}, which exists to *go* somewhere and therefore
   * ends by focusing. This one is for an editor the user is **looking at rather than working
   * in** — a preview beside a search field. There, focusing is not a detail: every arrow key
   * would pull the caret out of the field being typed into, and the field is the whole point.
   *
   * No selection change either: a selection the user did not make is a selection they then have
   * to undo if they do click in.
   */
  export function revealLine(line: number) {
    if (!view) return;
    const doc = view.state.doc;
    const ln = Math.max(1, Math.min(line, doc.lines));
    view.dispatch({ effects: EditorView.scrollIntoView(doc.line(ln).from, { y: 'center' }) });
  }

  /**
   * Where to anchor the view while something changes the height of the document.
   *
   * The caret's line when it is on screen — that is the line the reader is looking at, and after a
   * go-to it is the whole point of where they are. Otherwise the first line in the viewport, which
   * is what somebody scrolling through a file is reading from.
   */
  function anchorLinePos(v: EditorView): number {
    const doc = v.state.doc;
    const caret = doc.lineAt(v.state.selection.main.head).from;
    const block = v.lineBlockAt(caret);
    const top = v.scrollDOM.scrollTop;
    if (block.top >= top && block.bottom <= top + v.scrollDOM.clientHeight) return caret;
    // Client coordinates rather than a height lookup: this has to agree with the scroll container,
    // and asking the browser where the top edge lands is the one way that cannot disagree with it.
    const rect = v.scrollDOM.getBoundingClientRect();
    return doc.lineAt(v.posAtCoords({ x: rect.left + 1, y: rect.top + 1 }, false)).from;
  }

  /**
   * Change a decoration layer **without moving the reader**.
   *
   * The defect this exists for is the one nobody reports as a scroll, because nothing scrolled: the
   * usage count over each member is a block row drawn ABOVE its line, and the counts arrive from
   * the index a second or two after the file opens. Every member above where you are gains a row,
   * the content below it slides down by the sum of them — a class with thirty members is some five
   * hundred pixels — and the line you jumped to leaves the screen. The caret does not move, being a
   * document position, so nothing about the caret can see it happen. It reads as "the editor
   * scrolled off on its own a moment after the go-to".
   *
   * The cure is an anchor, not a watchdog. A watchdog that puts the view back for a while turns
   * "wrong immediately" into "wrong a couple of seconds later", which is strictly harder to
   * diagnose: `nav-flow.ts`'s hold is the backstop for a viewport that does not exist yet, and the
   * drift it used to chase is fixed here, at the dispatch that causes it.
   *
   * ⚠️ Only for changes that leave the DOCUMENT alone. The anchor is a document position held
   * across the mutation, so a `mutate` that edits the text would put the view back against a
   * position that has moved.
   */
  function keepingPlace(mutate: () => void) {
    const v = view;
    if (!v) return;
    // No layout to preserve — and no layout is also the state in which every measurement below is
    // a guess, so the honest thing is to do the change and let the first real measure place it.
    if (v.scrollDOM.clientHeight <= 0) {
      mutate();
      return;
    }
    const pos = anchorLinePos(v);
    const before = v.lineBlockAt(pos).top - v.scrollDOM.scrollTop;
    mutate();
    // Read and write in CodeMirror's own measure cycle: the new heights are not known until it has
    // measured, and reading them ourselves a frame later would both thrash layout and let one
    // painted frame through with the reader already somewhere else.
    v.requestMeasure({
      read: (measured) => measured.lineBlockAt(pos).top - measured.scrollDOM.scrollTop,
      write: (after, measured) => {
        const delta = after - before;
        // Sub-pixel differences are not movement anybody perceives, and correcting them every time
        // a layer is pushed would make the view twitch.
        if (Math.abs(delta) < 1) return;
        measured.scrollDOM.scrollTop += delta;
      },
    });
  }

  /** Imperatively replace the diagnostics (byte spans → lint), e.g. after a fresh
   *  async lint run when the host isn't binding the `diagnostics` prop. */
  export function setDiagnostics(errors: EditorDiagnostic[]) {
    if (!view) return;
    const src = view.state.doc.toString();
    view.dispatch(cmSetDiagnostics(view.state, toCmDiagnostics(errors, src)));
  }

  /**
   * Imperatively replace the **semantic** highlight layer (byte spans → token marks).
   *
   * The counterpart of {@link setDiagnostics}, and pushed the same way for the same reason: the
   * answer comes from a backend on its own schedule, so the host fetches it and hands it over
   * rather than the editor pulling. An empty array clears the layer, which is what a host does
   * when it switches to a language that has no server.
   *
   * Layered over the base highlight, never instead of it — see `semantic-tokens.ts`.
   */
  export function setSemanticTokens(tokens: SemanticToken[]) {
    if (!view) return;
    view.dispatch({ effects: cmSetSemanticTokens.of(tokens) });
  }

  /**
   * Replace the **occurrence-highlight** layer — where else the symbol under the caret appears.
   *
   * Byte ranges, converted here against the live buffer for the same reason the semantic tokens are:
   * only this component knows which text the offsets have to agree with. An empty array clears it,
   * which is what the host does when the caret moves off a symbol.
   */
  export function setDocumentHighlights(
    spans: readonly { start: number; end: number; kind: string }[],
  ) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    view.dispatch({
      effects: cmSetDocumentHighlights.of(
        spans.map((s) => ({ from: b2u(s.start), to: b2u(s.end), kind: s.kind })),
      ),
    });
  }

  /**
   * Replace the **fold ranges** a provider supplied.
   *
   * Only does anything for a descriptor with `serverFold` — the extension that reads them is
   * installed by that flag. An empty array leaves the file unfoldable rather than folded.
   */
  export function setFoldRanges(
    ranges: readonly { start: number; end: number; placeholder?: string }[],
  ) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    view.dispatch({
      effects: cmSetFoldRanges.of(
        ranges.map((r) => ({ from: b2u(r.start), to: b2u(r.end), placeholder: r.placeholder })),
      ),
    });
    if (redrawFoldPlaceholders && ranges.length) {
      redrawFoldPlaceholders = false;
      // Unfold + fold in one transaction: the placeholder is read when a fold is made, so a restored
      // fold has to be made again once the provider's text exists. Same range, so nothing moves.
      const again = foldedNow();
      if (again.length) {
        view.dispatch({ effects: again.flatMap((r) => [unfoldEffect.of(r), foldEffect.of(r)]) });
      }
    }
  }

  /**
   * Replace the **unused-declaration** layer — the names of members nothing in the project reaches.
   *
   * Byte ranges, converted here for the same reason the two above are: only this component knows
   * which text the offsets have to agree with. An empty array clears it, which is what the host
   * does when it leaves a language that can answer the question.
   */
  export function setUnusedRanges(spans: readonly { start: number; end: number }[]) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    view.dispatch({
      effects: cmSetUnusedRanges.of(spans.map((s) => ({ from: b2u(s.start), to: b2u(s.end) }))),
    });
  }

  /**
   * Replace the **code lenses** — the counts a provider draws above an item.
   *
   * Only does anything when the host passed `onLensPress`, which is what installs the layer. Each
   * entry's `key` comes back to that callback on a press, so the host can identify which lens it
   * was without the editor having to understand what any of them mean.
   */
  export function setCodeLenses(
    lenses: readonly {
      start: number;
      title: string;
      actionable: boolean;
      key: number;
      tone?: 'muted' | 'accent';
    }[],
  ) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    // Anchored: every lens is a block row above its item, so a set arriving from the index adds a
    // row's height for each member ABOVE the reader and slides them off the line they are on.
    keepingPlace(() =>
      view?.dispatch({
        effects: cmSetCodeLenses.of(
          lenses.map((l) => ({
            pos: b2u(l.start),
            title: l.title,
            actionable: l.actionable,
            tone: l.tone,
            key: l.key,
          })),
        ),
      }),
    );
  }

  /**
   * Replace the **inlay hints** — the text a provider draws between the code.
   *
   * Byte offsets in, like everything else a provider reports. An empty array clears them, which is
   * the whole of "turn them off": there is no separate teardown, so a host can push and clear on a
   * setting without reconfiguring the view.
   */
  export function setInlayHints(
    hints: readonly { offset: number; label: string; before?: boolean; tooltip?: string }[],
  ) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    // Anchored for the same reason as the lenses, in a smaller way: a hint is inline, but with
    // wrapping on it can push a long line onto another row, and enough of those above the reader
    // move them just as surely.
    keepingPlace(() =>
      view?.dispatch({
        effects: cmSetInlayHints.of(
          hints.map((h) => ({
            pos: b2u(h.offset),
            label: h.label,
            side: h.before === false ? ('after' as const) : ('before' as const),
            tooltip: h.tooltip,
          })),
        ),
      }),
    );
  }

  /**
   * Show the **parameter hint** — the signature of the call the caret is inside — or clear it
   * with `null`.
   *
   * The `params` spans are offsets into `label`, in the units the provider counted them in: Bennu's
   * own resolver counts bytes and a language server counts UTF-16, so the caller converts. They are
   * not document offsets and are not mapped here.
   */
  export function setSignatureHint(
    info: {
      label: string;
      params: readonly { start: number; end: number }[];
      active: number;
      anchor: number;
      doc?: string | null;
      overload?: { index: number; count: number } | null;
    } | null,
  ) {
    if (!view) return;
    if (!info) {
      view.dispatch({ effects: cmClearSignature.of(null) });
      return;
    }
    const b2u = makeByteToU16(view.state.doc.toString());
    view.dispatch({
      effects: cmSetSignature.of({
        label: info.label,
        params: info.params,
        active: info.active,
        doc: info.doc ?? null,
        overload: info.overload ?? null,
        pos: b2u(info.anchor),
      }),
    });
  }

  /**
   * Select `[startByte, endByte)` — the byte-offset sibling of the selection commands.
   *
   * Separate from {@link selectByteRange} in intent: that one scrolls to the range because it is
   * answering a jump. This one does not, because expand-selection grows a range the caret is already
   * inside and scrolling would move the text out from under the reader.
   */
  export function setSelectionBytes(startByte: number, endByte: number) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    const anchor = b2u(startByte);
    const head = b2u(endByte);
    view.dispatch({ selection: { anchor, head } });
  }

  /** The caret's viewport coordinates (bottom-left of the primary selection head),
   *  for anchoring a caret-attached popup (intentions / usages). Null when the
   *  editor isn't mounted or the position is off-screen. Mirrors merula's
   *  `anchorAt`. */
  export function coordsAtCaret(): { x: number; y: number; top: number } | null {
    if (!view) return null;
    const c = view.coordsAtPos(view.state.selection.main.head);
    return c ? { x: c.left, y: c.bottom, top: c.top } : null;
  }

  /** The viewport box of the first character of a 1-based `line`: `x` is its left edge, `top` and `bottom` its
   *  row. For anchoring something to a whole block (a comment's first line) rather than to the caret or the
   *  pointer. Null when unmounted, the line does not exist, or it is scrolled out of view. */
  export function coordsAtLine(line: number): { x: number; top: number; bottom: number } | null {
    if (!view) return null;
    const doc = view.state.doc;
    if (line < 1 || line > doc.lines) return null;
    const c = view.coordsAtPos(doc.line(line).from);
    return c ? { x: c.left, top: c.top, bottom: c.bottom } : null;
  }

  /** Move the caret to the document position under viewport coords (`x`, `y`) — used to
   *  position the caret on a right-click before a context-menu action runs (a right-click
   *  doesn't move the caret on its own, so caret-based actions like go-to-declaration /
   *  rename / find-usages would otherwise target the OLD caret, not what was clicked).
   *  Returns true when a position was found under the point. */
  export function setCaretAtCoords(x: number, y: number): boolean {
    if (!view) return false;
    const pos = view.posAtCoords({ x, y });
    if (pos == null) return false;
    // Don't collapse a non-empty selection when the click lands INSIDE it — so a
    // right-click-then-Copy/Cut still operates on the selection. Only move the caret when
    // clicking outside any selection (IntelliJ / browser behaviour).
    const sel = view.state.selection.main;
    if (!sel.empty && pos >= sel.from && pos <= sel.to) return true;
    view.dispatch({ selection: { anchor: pos } });
    return true;
  }

  /** Viewport coords (bottom-left) for a **UTF-8 byte offset** rather than the caret — for
   *  anchoring a popup at a position the host knows: a Ctrl+Click that falls back to
   *  find-usages, or a keyboard go-to that resolved to several places and has to ask which,
   *  with no pointer to anchor to. Null when unmounted or the position is off-screen. */
  export function coordsAtByteOffset(byteOffset: number): { x: number; y: number } | null {
    if (!view) return null;
    const b2u = makeByteToU16(view.state.doc.toString());
    const pos = Math.max(0, Math.min(b2u(byteOffset), view.state.doc.length));
    const c = view.coordsAtPos(pos);
    return c ? { x: c.left, y: c.bottom } : null;
  }

  /** The identifier under (or just before) the caret, or null. Boundary-tolerant:
   *  the caret often sits at a word's right edge, so we scan both directions from
   *  the head. Used to label context actions (e.g. "Add import for <word>"). */
  export function wordAtCaret(): string | null {
    if (!view) return null;
    const doc = view.state.doc;
    const head = view.state.selection.main.head;
    const line = doc.lineAt(head);
    const text = line.text;
    const rel = head - line.from;
    const isWord = (ch: string) => /[A-Za-z0-9_$]/.test(ch);
    // Expand left/right from the caret (checking the char before too, so `foo|`
    // resolves to `foo`).
    let start = rel;
    let end = rel;
    while (start > 0 && isWord(text[start - 1])) start--;
    while (end < text.length && isWord(text[end])) end++;
    const word = text.slice(start, end);
    return word.length ? word : null;
  }

  /** The reference-like token at the caret — a string-literal's contents (a JSP
   *  `action="…"` value) or a path/identifier run (`/do/Category/viewTree`), or null.
   *  Powers a host go-to-definition triggered by keyboard (vs the Ctrl+Click seam,
   *  which resolves the same token at the click position via `onGoto`). */
  export function refAtCaret(): string | null {
    if (!view) return null;
    return refTextAt(view.state.doc, view.state.selection.main.head);
  }

  /** The current selection's text, or '' when nothing is selected — to seed a search /
   *  navigator field from what the user highlighted (IntelliJ / VS Code). */
  export function getSelectionText(): string {
    if (!view) return '';
    const s = view.state.selection.main;
    return view.state.sliceDoc(s.from, s.to);
  }

  /** Where the caret is and what, if anything, is selected — in CodeMirror positions
   *  (UTF-16 code units). `empty` distinguishes "the user highlighted a range" from
   *  "the caret happens to sit somewhere", which is a different instruction for any
   *  command that acts on a region. Zeroes when unmounted. */
  export function selectionRange(): { from: number; to: number; head: number; empty: boolean } {
    if (!view) return { from: 0, to: 0, head: 0, empty: true };
    const s = view.state.selection.main;
    return { from: s.from, to: s.to, head: s.head, empty: s.empty };
  }

  /** The 1-based line span the selection covers. A selection that ends at the very start of a line
   *  does not include that line — the way every editor reports "the lines I highlighted". */
  export function selectionLines(): { start: number; end: number; empty: boolean } {
    if (!view) return { start: 1, end: 1, empty: true };
    const s = view.state.selection.main;
    const doc = view.state.doc;
    const start = doc.lineAt(s.from).number;
    const endLine = doc.lineAt(s.to);
    const end = !s.empty && s.to === endLine.from && endLine.number > start ? endLine.number - 1 : endLine.number;
    return { start, end, empty: s.empty };
  }

  /** The primary selection as **UTF-8 byte offsets** — the byte-aware sibling of
   *  {@link selectionRange}, and the read direction of {@link selectByteRange}.
   *
   *  Needed by anything that computes an edit *around* the selection from backend spans: those spans
   *  are bytes, and comparing them against CodeMirror's UTF-16 offsets is wrong by the number of
   *  non-ASCII characters before them — which, in a file of translations, is most lines. */
  export function selectionByteRange(): { start: number; end: number; empty: boolean } {
    if (!view) return { start: 0, end: 0, empty: true };
    const s = view.state.selection.main;
    const doc = view.state.doc;
    const enc = new TextEncoder();
    const start = enc.encode(doc.sliceString(0, s.from)).length;
    // Measured as a delta from `from` rather than re-encoding the whole prefix twice.
    const end = start + enc.encode(doc.sliceString(s.from, s.to)).length;
    return { start, end, empty: s.empty };
  }

  /** Highlight `[from, to)` and scroll it into view — how a command shows *which*
   *  region it is about to act on, in the buffer rather than in a message. */
  export function selectRange(from: number, to: number) {
    if (!view) return;
    const len = view.state.doc.length;
    const anchor = Math.max(0, Math.min(from, len));
    const head = Math.max(anchor, Math.min(to, len));
    view.dispatch({
      selection: { anchor, head },
      effects: EditorView.scrollIntoView(anchor, { y: 'nearest' }),
    });
  }

  /** Select `[startByte, endByte)` — the byte-aware sibling of {@link selectRange}.
   *
   *  Everything a backend hands back is in UTF-8 bytes (a syntax node's range, a
   *  structural match), and every one of those offsets is wrong by the number of
   *  non-ASCII characters before it if it reaches CodeMirror unconverted. Which is
   *  every accented comment in the files this is pointed at, so the conversion is
   *  not an edge case and does not belong at the call site. */
  export function selectByteRange(startByte: number, endByte: number) {
    if (!view) return;
    const b2u = makeByteToU16(view.state.doc.toString());
    selectRange(b2u(startByte), b2u(endByte));
  }

  /** Convert the selection — or the identifier at the caret, per cursor — to a naming style, or one step
   *  round the cycle with `'cycle'`. One undo step. `false` when there was nothing to convert. */
  export function convertCase(style: CaseStyle | 'cycle'): boolean {
    if (!view || readOnly) return false;
    return convertCaseInView(view, style);
  }

  /** Copy the current selection to the clipboard (no-op when nothing is selected). */
  export function copySelection() {
    if (!view) return;
    const s = view.state.selection.main;
    const text = view.state.sliceDoc(s.from, s.to);
    if (text) void navigator.clipboard.writeText(text).catch(() => {});
  }

  /** Cut the current selection to the clipboard (no-op when nothing is selected). */
  export function cutSelection() {
    if (!view) return;
    const s = view.state.selection.main;
    const text = view.state.sliceDoc(s.from, s.to);
    if (!text) return;
    void navigator.clipboard.writeText(text).catch(() => {});
    view.dispatch({ changes: { from: s.from, to: s.to, insert: '' } });
    view.focus();
  }

  /** Paste clipboard text at the caret (replacing any selection). Best-effort — a
   *  blocked clipboard read is swallowed. */
  export async function pasteClipboard() {
    if (!view) return;
    let text = '';
    try { text = await navigator.clipboard.readText(); } catch { return; }
    if (!text) return;
    const s = view.state.selection.main;
    view.dispatch({
      changes: { from: s.from, to: s.to, insert: text },
      selection: { anchor: s.from + text.length },
    });
    view.focus();
  }

  /** Insert `text` at the caret (replacing any selection), leaving the caret right
   *  after the inserted text. Used by generator flows (Alt+Insert → Generate).
   *  Mirrors merula's `insertAtCursor`. */
  export function insertAtCursor(text: string) {
    if (!view || !text) return;
    const sel = view.state.selection.main;
    view.dispatch({
      changes: { from: sel.from, to: sel.to, insert: text },
      selection: { anchor: sel.from + text.length },
    });
    view.focus();
  }

  /** Replace whole lines `fromLine..toLine` (1-based, inclusive) with `text`. With `toLine`
   *  below `fromLine` nothing is removed and `text` is inserted before `fromLine` — which is how
   *  a block that was deleted comes back. `text` is newline-terminated per line, as HEAD has it. */
  export function replaceLines(fromLine: number, toLine: number, text: string) {
    if (!view) return;
    const doc = view.state.doc;
    const first = Math.min(Math.max(fromLine, 1), doc.lines);
    const from = doc.line(first).from;
    const to = toLine >= fromLine ? Math.min(doc.line(Math.min(toLine, doc.lines)).to + 1, doc.length) : from;
    view.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from } });
    view.focus();
  }

  /** The change blocks currently marked, in document order. */
  export function changeBlocks(): ChangeBlock[] {
    return view ? readChangeBlocks(view.state) : [];
  }
</script>

<!-- CodeMirror mount host: the editable surface and all keyboard interaction live in
     CM inside this node. -->
<div
  class="code-editor"
  bind:this={hostEl}
  style={fontSize ? `--cm-font-size: ${fontSize}px` : undefined}
></div>

<style>
  .code-editor {
    flex: 1;
    min-width: 0; min-height: 0;
    background: var(--bg-base);
    overflow: hidden;
  }
  .code-editor :global(.cm-editor) { height: 100%; }

  /* Host gutter icons. Scoped under `.code-editor` so this stays a component rule
     despite `:global` — the classes are on nodes CodeMirror creates, which Svelte's
     scoping hash never reaches. No padding on the empty column: an editor whose host
     passes no marks must not pay horizontal space for a gutter it never uses. */
  .code-editor :global(.cm-host-gutter) { min-width: 0; }
  .code-editor :global(.cm-host-gutter .cm-gutterElement) { padding: 0; }
  .code-editor :global(.cm-host-gutter-icon) {
    display: inline-flex; align-items: center; justify-content: center;
    width: 15px; height: 100%;
    font-size: 10px; line-height: 1;
    color: var(--text-muted); cursor: pointer;
    transition: color var(--transition-fast);
  }
  .code-editor :global(.cm-host-gutter-icon:hover) { color: var(--accent); }

  /* The flag gutter (breakpoints). Every line carries a marker, set or not, because an
     unset line still has to say it can be clicked — which it does by showing a faint dot
     under the pointer and nothing at all otherwise. */
  .code-editor :global(.cm-flag-gutter) { min-width: 0; cursor: pointer; }
  .code-editor :global(.cm-flag-gutter .cm-gutterElement) {
    padding: 0 3px;
    display: flex; align-items: center; justify-content: center;
  }
  /* `display: block` explicitly: a `<span>` is inline, and an inline box ignores width and
     height — which would leave a correctly-classed marker rendering nothing at all. */
  .code-editor :global(.cm-flag-icon) {
    display: block;
    width: 10px; height: 10px; border-radius: 50%;
    background: var(--error);
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .code-editor :global(.cm-flag-gutter .cm-gutterElement:hover .cm-flag-icon) { opacity: 0.35; }
  .code-editor :global(.cm-flag-icon.cm-flag-on) { opacity: 1; }
  .code-editor :global(.cm-flag-gutter .cm-gutterElement:hover .cm-flag-icon.cm-flag-on) {
    opacity: 0.7;
  }
</style>
