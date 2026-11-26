<script lang="ts">
  /**
   * The markdown editor, as a mount.
   *
   * The editor itself is `$lib/utils/markdown-editor` — CodeMirror 6 + Lezer with the
   * Obsidian-style live preview, where the markup characters are concealed on every line
   * except the one holding the caret. This component is the ten lines around it that three
   * places were each writing for themselves: the CodeMirror view, the rebuild-on-a-new-document
   * rule, the read-only compartment, and the teardown.
   *
   * **What is a document is the caller's business.** `docKey` identifies it; when that string
   * changes the view is rebuilt from `text`, and `text` is read at that moment only. Keying on
   * the text instead would rebuild the editor on every keystroke and fight the caret — which is
   * why the callers that have a revision counter pass `path#revision` rather than the bytes.
   *
   * Every callback carries the key of the document that produced it, **frozen at mount**. A view
   * outlives a prop change by exactly one teardown, and that teardown is a blur: without the
   * frozen key, "the caret left" would name the document that has just replaced it, and the
   * caller would write one file's bytes over another's.
   *
   * **The bytes are the record.** `onChange` reports the document verbatim; nothing here trims,
   * re-indents or re-wraps. A save that tidied the file would rewrite lines nobody touched.
   *
   * Product-agnostic on purpose (`docs/garrulus-design.md` §7.0): no vault, no project, no
   * store. What a product knows arrives as props and leaves as callbacks. The next step of that
   * decision is moving the util under `shared/ui/markdown-editor/`; this is the mount half of it.
   */
  import { onMount, untrack } from 'svelte';
  import { EditorState } from '@codemirror/state';
  import { EditorView } from '@codemirror/view';
  import type { Extension } from '@codemirror/state';
  import type { CompletionSource } from '@codemirror/autocomplete';
  import { markdownFormatState, sameFormat, type FormatState } from '$lib/utils/markdown-format';
  import {
    createMarkdownExtensions,
    goToHeading,
    makeMarkdownCompartments,
  } from '$lib/utils/markdown-editor';

  interface Props {
    /** Identity of the document. A change rebuilds the view from `text`. */
    docKey: string;
    /** The document's bytes. Read when `docKey` changes, never after. */
    text: string;
    /** Absolute path of the file, so `![](./img.png)` and friends resolve. */
    docPath?: string | null;
    /** Reading mode. Flipped through a compartment, so the scroll position and the undo
     *  history survive the toggle. */
    readOnly?: boolean;
    /** Put the caret in the document as soon as it mounts. On for an editor you opened to
     *  type in; off for one that appears beside something else you were already using. */
    autofocus?: boolean;
    onChange?: (text: string, docKey: string) => void;
    /** The caret left the editor — for a caller whose save is "when you look away". */
    onBlur?: (docKey: string) => void;
    /** 1-based caret position, for a host that shows it in a status bar. */
    onCaret?: (line: number, col: number) => void;
    /**
     * A link pointed at a file — open it.
     *
     * The editor resolves the path (relative ones against `docPath`) and hands it over; what
     * opening means is the host's: a tab, a note, a window. Omitted → the operating system does
     * it, which is the right answer for the `.pdf` beside the document and the wrong one for the
     * `.md` next to it.
     */
    onOpenLink?: (path: string, anchor: string | null) => void;
    /**
     * The files `[…](` completes to — absolute paths, offered relative to this document.
     *
     * A function, called when the list is built, so a host with a live project tree does not
     * have to push a new array at this component every time the tree moves. Omitted → the
     * completion still offers this file's own headings, which needs nobody's help.
     */
    fileIndex?: () => string[];
    /** Hand the find widget's query to a project-wide search. Omitted → no "Find in files" button. */
    onFindInFiles?: (query: string) => void;
    /**
     * The selection changed. `null` when it is empty; otherwise the selected text and where its end is on
     * screen (viewport pixels), for a host that floats something beside it. Text longer than 20 000
     * characters is cut — this is for acting on a passage, not for copying a document.
     */
    onSelection?: (selection: { text: string; x: number; y: number } | null) => void;
    /**
     * What the caret is in — bold, a list item, a heading, a code block — whenever that changes.
     * For a host's formatting toolbar to show its toggles pressed. Called only when the state
     * differs from the last one reported, so a caret moving through plain text costs nothing.
     */
    onFormatState?: (state: FormatState) => void;
    /** Extra extensions, read when the document is (re)built — a vault's wikilinks, the
     *  formatting keymap. Build them once per document, not per render. */
    extensions?: Extension[];
    /** Extra completion sources, alongside the built-in link completion. */
    completionSources?: CompletionSource[];
    /** Where to put the caret and the scroll when a document is (re)built — what `onViewState` handed
     *  out when the same document was last shown. Read at mount, never after. */
    initialView?: MarkdownViewSnapshot;
    /** The view is being torn down (another document, or the editor going away): where the caret and
     *  the scroll were, filed under the `docKey` that was showing. For a host that keeps a tab's place. */
    onViewState?: (snapshot: MarkdownViewSnapshot, docKey: string) => void;
  }

  /** Where a markdown document was left: selection (document offsets) and scroll offset. */
  interface MarkdownViewSnapshot {
    anchor: number;
    head: number;
    scrollTop: number;
  }

  let {
    docKey,
    text,
    docPath = null,
    readOnly = false,
    autofocus = true,
    onChange,
    onBlur,
    onCaret,
    onOpenLink,
    fileIndex,
    onFindInFiles,
    onSelection,
    extensions,
    completionSources,
    onFormatState,
    initialView,
    onViewState,
  }: Props = $props();

  let hostEl = $state<HTMLDivElement | undefined>(undefined);
  let view: EditorView | null = null;
  const compartments = makeMarkdownCompartments();

  /** Focus the document — a host calls this when its tab comes forward. */
  export function focus() {
    view?.focus();
  }

  /**
   * Run an editor command (bold, insert table…) on the live view — what a toolbar calls.
   * `false` when there is no view yet or the command declined.
   */
  export function exec(command: (view: EditorView) => boolean): boolean {
    return view ? command(view) : false;
  }

  /**
   * Put the caret on the heading a `#slug` names, GitHub-style ids from the heading's own text.
   *
   * For the host that has just opened this file because a `guida.md#uso` link asked it to: the
   * jump belongs to the document that arrives, not to the one that was clicked, so it cannot
   * happen inside the editor that saw the click. `false` when there is no such heading — or when
   * the view has not mounted yet, which is the caller's cue to try again on the next frame.
   */
  export function goToAnchor(slug: string): boolean {
    return view ? goToHeading(view, slug) : false;
  }

  function mount(host: HTMLElement, doc: string) {
    // The document this view belongs to, for as long as it lives — see the note above.
    const key = docKey;
    let lastFormat: FormatState | null = null;
    const reportFormat = (state: EditorState) => {
      if (!onFormatState) return;
      const next = markdownFormatState(state);
      if (lastFormat && sameFormat(lastFormat, next)) return;
      lastFormat = next;
      onFormatState(next);
    };
    mountedKey = key;
    const restore = initialView;
    const clamp = (n: number) => Math.max(0, Math.min(n, doc.length));
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc,
        selection: restore ? { anchor: clamp(restore.anchor), head: clamp(restore.head) } : undefined,
        extensions: [
          createMarkdownExtensions(
            {
              readOnly, docPath,
              onOpenLink: onOpenLink ?? null,
              fileIndex: fileIndex ?? null,
              onFindInFiles: onFindInFiles ?? null,
              extensions: extensions ?? [],
              completionSources: completionSources ?? [],
            },
            compartments,
          ),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) onChange?.(u.state.doc.toString(), key);
            if (u.docChanged || u.selectionSet) reportFormat(u.state);
            if (u.selectionSet && onSelection) {
              const range = u.state.selection.main;
              if (range.empty) {
                onSelection(null);
              } else {
                const selected = u.state.doc.sliceString(range.from, Math.min(range.to, range.from + 20_000));
                // Layout is read after the update, not during it.
                u.view.requestMeasure({
                  read: (v) => v.coordsAtPos(range.to),
                  write: (at) => onSelection(at ? { text: selected, x: at.right, y: at.bottom } : null),
                });
              }
            }
            if ((u.docChanged || u.selectionSet) && onCaret) {
              const head = u.state.selection.main.head;
              const line = u.state.doc.lineAt(head);
              onCaret(line.number, head - line.from + 1);
            }
          }),
          EditorView.domEventHandlers({
            blur: () => {
              onBlur?.(key);
              return false;
            },
          }),
        ],
      }),
    });
    if (view) reportFormat(view.state);
    if (restore && restore.scrollTop > 0) {
      // The live preview lays out lazily (estimated heights first), so the offset is applied once the
      // first frames have measured it — and again a frame later, which is what makes it stick.
      const v = view;
      const apply = () => { if (view === v) v.scrollDOM.scrollTop = restore.scrollTop; };
      requestAnimationFrame(() => { apply(); requestAnimationFrame(apply); });
    }
  }

  /** The key of the document the live view belongs to — the one `onViewState` files its snapshot under. */
  let mountedKey = '';

  /** Hand the host where the live view was left, just before it goes away. */
  function reportViewState() {
    if (!view || !onViewState) return;
    const sel = view.state.selection.main;
    onViewState({ anchor: sel.anchor, head: sel.head, scrollTop: view.scrollDOM.scrollTop }, mountedKey);
  }

  // Rebuild on a new document, and only then. `text` and `readOnly` are read untracked: the
  // first is the document's initial content (tracking it would re-enter on every keystroke),
  // the second is reconfigured below without a rebuild.
  $effect(() => {
    const key = docKey;
    const host = hostEl;
    if (!host) return;
    void key;
    untrack(() => {
      reportViewState();
      view?.destroy();
      view = null;
      mount(host, text);
    });
    // Deferred a microtask so the mount has settled before the caret lands in it.
    if (autofocus) queueMicrotask(() => view?.focus());
  });

  $effect(() => {
    const ro = readOnly;
    if (!view) return;
    view.dispatch({
      effects: compartments.readOnly.reconfigure(EditorState.readOnly.of(ro)),
    });
  });

  onMount(() => () => {
    reportViewState();
    view?.destroy();
    view = null;
  });
</script>

<div class="mde" bind:this={hostEl}></div>

<style>
  .mde {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .mde :global(.cm-editor) {
    height: 100%;
    background: var(--bg-base);
  }
</style>
