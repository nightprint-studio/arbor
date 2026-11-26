/**
 * Client-side code folding for the shared code editor.
 *
 * Purely tree-sitter driven: there is NO backend involved. The highlight plugin
 * already owns a live syntax tree per editor; the fold service reads that same
 * tree (via the `getTree` reader threaded in from `createHighlightPlugin`) and
 * asks the {@link LanguageDescriptor.foldNode} hook whether a node at a given
 * line is foldable, returning the range to collapse.
 *
 * A `foldService` in CodeMirror is asked, for a given line, whether that line
 * starts a foldable region and, if so, what range to hide. We map that onto the
 * tree by finding the smallest node whose *start* is on the queried line and
 * whose end is on a later line, then handing it to `foldNode`. This yields the
 * IntelliJ-style behaviour where the head line (`class Foo {`, `/**`, …) stays
 * visible and its body collapses.
 */

import { foldGutter, foldService, codeFolding, foldEffect, unfoldEffect } from '@codemirror/language';
import { StateEffect, type Extension } from '@codemirror/state';
import type { EditorState } from '@codemirror/state';
import { EditorView, ViewPlugin, type ViewUpdate } from '@codemirror/view';

import type { LanguageDescriptor, Tree, Node } from './types';
import { foldAnimation } from './fold-animation';

/** Reader handed in from `createHighlightPlugin` — the live tree for a view. */
type GetTree = (view: EditorView) => Tree | null;

/**
 * Build the folding extension set (gutter + service + fold state) for a language
 * that provides {@link LanguageDescriptor.foldNode}. Returns an empty array when
 * the language doesn't opt into folding, so the caller can spread it
 * unconditionally.
 *
 * The fold service needs the live view to read the tree; CodeMirror's
 * `foldService` callback only gets `(state, lineStart, lineEnd)`, so we read the
 * tree from the state's field-less plugin via a small view lookup cached on the
 * state. To keep it simple and robust, we re-derive the tree from the highlight
 * plugin through the provided `getTree` bound to the *view* — obtained from the
 * `EditorView.findFromDOM`-free path: CodeMirror passes the `EditorState`, and
 * the plugin instance is reachable from the state's `.field`… but plugins aren't
 * state fields. Instead we resolve the view lazily via a WeakMap the plugin
 * populates. Simpler: we accept the `getTree` reader and look the view up from
 * the state using the shared registry below.
 */
export function createFoldingExtension(
  lang: LanguageDescriptor,
  getTree: GetTree,
): Extension {
  if (!lang.foldNode) return [];
  const foldNode = lang.foldNode;

  // The view this extension belongs to — the fold services are handed a state and need a view to read the
  // tree. Held in the closure rather than looked up from the state: the gutter builds its arrows inside its
  // own update, and whether a registry keyed by the *new* state had been filled by then depended on the order
  // two plugins updated in. It did not, so every update that changed the state asked the services before the
  // view was known, got no answer, and the arrows (the imports' above all, which no brace belongs to) were
  // simply not drawn — while a click, made later, found them.
  const holder = viewHolder();
  const service = foldService.of((state: EditorState, lineStart: number, lineEnd: number) => {
    const view = holder.get();
    if (!view) return null;
    const tree = getTree(view);
    if (!tree) return null;

    // Asked again for every line the gutter draws on every scroll, and the answer for a line only
    // changes when the tree does.
    const lines = memoOf(tree, state).lines;
    const known = lines.get(lineStart);
    if (known !== undefined) return known;
    const answer = foldOf(state, tree, lineStart, lineEnd);
    lines.set(lineStart, answer);
    return answer;
  });

  /** The fold that starts on this line, if any. */
  function foldOf(state: EditorState, tree: Tree, lineStart: number, lineEnd: number): { from: number; to: number } | null {
    // Smallest node that *starts* within this line and spans past its end — the
    // fold owner for this line (e.g. the block whose `{` is on this line).
    const node = smallestFoldableOnLine(tree, foldNode, lineStart, lineEnd);
    if (!node) return null;
    const range = foldNode(node);
    if (!range) return null;
    // Clamp to the document + require the fold to actually cross the line end
    // (CodeMirror hides `from`→`to`; a fold that ends on the same line is a no-op).
    const from = Math.max(lineStart, Math.min(range.from, state.doc.length));
    const to = Math.max(from, Math.min(range.to, state.doc.length));
    if (to <= lineEnd) return null;
    return { from, to };
  }

  return [
    codeFolding(),
    holder.extension,
    importsService(getTree, holder),
    service,
    foldGutter({
      // Compact chevrons that inherit the themed fold-gutter colours (theme.ts).
      markerDOM(open) {
        const el = document.createElement('span');
        el.className = open ? 'cm-foldMarker cm-foldMarker-open' : 'cm-foldMarker cm-foldMarker-closed';
        el.textContent = open ? '▾' : '▸'; // ▾ / ▸
        return el;
      },
      // Recomputed when the tree has caught up with the text, or when a fold/unfold action fires —
      // the gutter must redraw in both cases to show the correct ▾/▸ marker after a user toggle.
      foldingChanged: (u) => u.transactions.some((tr) => tr.effects.some((e) => e.is(treeCaughtUp) || e.is(foldEffect) || e.is(unfoldEffect))),
    }),
    treeCatchUp(getTree),
    foldAnimation(),
  ];
}

/** "The syntax tree changed under the fold gutter" — the only thing that makes it ask the fold service again. */
const treeCaughtUp = StateEffect.define<null>();

/**
 * Ask the fold gutter to recompute once the syntax tree is current.
 *
 * The gutter draws its arrows on the update that changed the document, and the tree is re-parsed by a
 * different plugin on that same update — in whichever order the two happen to run. When the gutter goes
 * first it asks the fold service about a tree that is the previous text (or null, before the grammar
 * loads), gets no answer for the blocks that moved or appeared, and never asks again: the arrows of
 * nested blocks just disappear until something else redraws the gutter. So this notices, after the
 * update, that the tree is not the one the arrows were drawn from, and sends one effect that makes the
 * gutter recompute. A microtask, because a view plugin may not dispatch while it is reacting to an update.
 */
function treeCatchUp(getTree: GetTree): Extension {
  return ViewPlugin.fromClass(
    class {
      private seen: Tree | null | undefined;
      private queued = false;
      private destroyed = false;

      constructor(private readonly view: EditorView) {
        // The gutter draws once when the editor is built, possibly before the view is known to the fold
        // services; nothing updates after that until the user types, so ask once, as soon as it can be
        // answered.
        queueMicrotask(() => {
          if (!this.destroyed) this.view.dispatch({ effects: treeCaughtUp.of(null) });
        });
      }

      update(u: ViewUpdate) {
        // Its own effect is the end of the loop, not a reason to look again.
        if (u.transactions.some((tr) => tr.effects.some((e) => e.is(treeCaughtUp)))) return;
        // A fold or an unfold redraws the gutter on this very update, and the fold service answers
        // through a view lookup that may not be ready yet: the arrow of the block that was just opened
        // (the imports, whose range is not a brace) came back missing while a click on the line still
        // worked. Forget what was seen so the gutter is asked once more, after the update has settled.
        if (u.transactions.some((tr) => tr.effects.some((e) => e.is(foldEffect) || e.is(unfoldEffect)))) this.seen = undefined;
        if (this.queued) return;
        this.queued = true;
        queueMicrotask(() => {
          this.queued = false;
          if (this.destroyed) return;
          const tree = getTree(this.view);
          if (tree === this.seen) return;
          this.seen = tree;
          this.view.dispatch({ effects: treeCaughtUp.of(null) });
        });
      }

      destroy() {
        this.destroyed = true;
      }
    },
  );
}

/**
 * Collapse the file's **block comments** once, when it opens.
 *
 * IntelliJ's "fold block comments by default": the licence header and the long `/** … *\/`
 * above every method are the two things you have already read, and on a legacy file they can be
 * most of what is on screen. Folding them on open is different from folding them by hand —
 * afterwards the buffer is yours, and nothing re-folds what you unfold.
 *
 * A comment is recognised from what the descriptor already declares: a foldable node whose text
 * starts with the language's block-comment opener (`commentTokens.block.open`). No new hook, and
 * nothing to keep in sync — a language that has no block comment simply has nothing to fold.
 *
 * Runs on the first update that has a tree (the grammar wasm loads asynchronously, so there is
 * rarely one at mount) and then never again: this is an opening state, not a rule about how the
 * buffer must look. The fold is dispatched from a microtask because a view plugin may not
 * dispatch during the update it is reacting to.
 */
export function foldBlockCommentsOnLoad(lang: LanguageDescriptor, getTree: GetTree): Extension {
  const foldNode = lang.foldNode;
  const opener = lang.commentTokens?.block?.open;
  if (!foldNode || !opener) return [];

  return ViewPlugin.fromClass(
    class {
      /** One shot: set as soon as a tree has been seen, whether or not it held a comment. */
      private done = false;

      constructor(view: EditorView) {
        this.foldOnce(view);
      }

      update(u: ViewUpdate) {
        this.foldOnce(u.view);
      }

      private foldOnce(view: EditorView) {
        if (this.done) return;
        const tree = getTree(view);
        if (!tree) return;
        this.done = true;
        const ranges: { from: number; to: number }[] = [];
        collectCommentFolds(view.state, tree.rootNode, foldNode, opener, ranges);
        if (!ranges.length) return;
        // A view plugin may not dispatch during the update it is reacting to.
        queueMicrotask(() => view.dispatch({ effects: ranges.map((r) => foldEffect.of(r)) }));
      }
    },
  );
}

/** Walk the tree collecting the fold range of every block comment; a comment's subtree is not
 *  entered (a comment inside a comment is the same fold). */
function collectCommentFolds(
  state: EditorState,
  node: Node,
  foldNode: (n: Node) => { from: number; to: number } | null,
  opener: string,
  out: { from: number; to: number }[],
): void {
  const isComment =
    node.endIndex - node.startIndex >= opener.length &&
    state.doc.sliceString(node.startIndex, node.startIndex + opener.length) === opener;
  if (isComment) {
    const range = foldNode(node);
    // A single-line comment has nothing to hide — CodeMirror would draw a placeholder over
    // text that was already one line.
    if (range && state.doc.lineAt(range.from).number < state.doc.lineAt(range.to).number) {
      out.push({ from: range.from, to: Math.min(range.to, state.doc.length) });
    }
    return;
  }
  for (let i = 0; i < node.childCount; i++) {
    const child = node.child(i);
    if (child) collectCommentFolds(state, child, foldNode, opener, out);
  }
}

/** Find the smallest node starting on `[lineStart,lineEnd]` that `foldNode`
 *  accepts and that spans past the line end. Walks from the line-start position
 *  down to the leaf, then back up to the first accepted foldable ancestor. */
function smallestFoldableOnLine(
  tree: Tree,
  foldNode: (n: Node) => { from: number; to: number } | null,
  lineStart: number,
  lineEnd: number,
): Node | null {
  // Descend at the line END: a foldable block's opening marker (`{`) usually sits
  // at the end of the head line, so the node just before the newline is inside
  // the body. Climbing from there finds the body (`class_body`, `block`, …) as an
  // ancestor even though it's a *later child* on the head line — which a descent
  // at lineStart would miss (it lands in the declaration head instead).
  let cur: Node | null = tree.rootNode.descendantForIndex(Math.max(lineStart, lineEnd - 1));
  let best: Node | null = null;
  while (cur) {
    // The fold owner starts on THIS line and its collapsed range escapes it.
    if (cur.startIndex >= lineStart && cur.startIndex <= lineEnd && cur.endIndex > lineEnd) {
      const r = foldNode(cur);
      if (r && r.to > lineEnd) best = cur; // keep climbing → outermost head on this line
    }
    cur = cur.parent;
  }
  return best;
}

// ── The import block ────────────────────────────────────────────────────────

/** Node kinds that are one import / use statement, across the grammars that fold. */
const IMPORT_KINDS = new Set(['import_declaration', 'import_statement', 'use_declaration']);
/** How many top-level nodes may precede the first import: a package line, a licence header, a docstring. */
const LEADING_LIMIT = 200;
/** Kinds that may sit between two imports without ending the block. */
const IN_BETWEEN_KINDS = new Set(['line_comment', 'block_comment', 'comment']);

/**
 * The range of the leading import block: from just after the first import's keyword to the end of the last
 * consecutive one, so a collapsed block reads `import …` on the line of the first import — what IntelliJ
 * shows. `null` when there is no block, or it is a single line (nothing to hide).
 *
 * "Consecutive" means siblings at the top of the file with only comments between them: the first
 * thing that is neither ends the block, so an import further down (Python, a generated file) does not
 * stretch the fold over code.
 */
export function importBlockRange(state: EditorState, tree: Tree): { from: number; to: number } | null {
  const root = tree.rootNode;
  let first: Node | null = null;
  let last: Node | null = null;
  // A cursor, not `root.child(i)` (which finds child *i* by walking from the first), and a limit on how
  // far to look for the first import: imports lead a file, and a language with no imports at all — a
  // JSP's root is one child per tag and text run, tens of thousands of them — would otherwise be read
  // to its end to find out there are none.
  const cursor = root.walk();
  let before = 0;
  if (cursor.gotoFirstChild()) {
    do {
      const child = cursor.currentNode;
      if (IMPORT_KINDS.has(child.type)) {
        first ??= child;
        last = child;
      } else if (first && !IN_BETWEEN_KINDS.has(child.type)) {
        break;
      } else if (!first && ++before > LEADING_LIMIT) {
        break;
      }
    } while (cursor.gotoNextSibling());
  }
  cursor.delete();
  if (!first || !last) return null;
  const keyword = /^\w+/.exec(state.doc.sliceString(first.startIndex, Math.min(first.startIndex + 12, state.doc.length)));
  const from = first.startIndex + (keyword ? keyword[0].length : 0);
  const to = Math.min(last.endIndex, state.doc.length);
  if (state.doc.lineAt(from).number >= state.doc.lineAt(to).number) return null;
  return { from, to };
}

/** Make the import block foldable: the fold belongs to the line of the first import. */
function importsService(getTree: GetTree, holder: ViewHolder): Extension {
  return foldService.of((state, lineStart, lineEnd) => {
    const view = holder.get();
    const tree = view ? getTree(view) : null;
    if (!tree) return null;
    // One answer per tree, not one per line asked: the block is the same for every line of the file,
    // and finding it walks the top of the tree.
    const memo = memoOf(tree, state);
    if (memo.imports === undefined) memo.imports = importBlockRange(state, tree);
    const range = memo.imports;
    return range && range.from >= lineStart && range.from <= lineEnd ? range : null;
  });
}

/**
 * What the fold gutter has already been told about one tree: the fold of each line, and the import
 * block. The tree is the key because every answer is a function of it — a reparse is a new tree and
 * starts empty — and the document's length is checked as well, since the tree can lag the text for a
 * moment and the offsets it was asked about are the text's.
 */
interface FoldMemo {
  length: number;
  lines: Map<number, { from: number; to: number } | null>;
  imports?: { from: number; to: number } | null;
}

const FOLD_MEMO = new WeakMap<Tree, FoldMemo>();

function memoOf(tree: Tree, state: EditorState): FoldMemo {
  let memo = FOLD_MEMO.get(tree);
  if (!memo || memo.length !== state.doc.length) {
    memo = { length: state.doc.length, lines: new Map() };
    FOLD_MEMO.set(tree, memo);
  }
  return memo;
}

/**
 * Collapse the import block once, when the file opens.
 *
 * The same one-shot shape as {@link foldBlockCommentsOnLoad}: an opening state, not a rule — whatever you
 * do with the fold afterwards stays done, and the host carries it from tab to tab (see the editor's view
 * snapshot). It is the host that says a tab already has a remembered state, by not installing this at all.
 */
export function foldImportsOnLoad(getTree: GetTree): Extension {
  return ViewPlugin.fromClass(
    class {
      private done = false;

      constructor(view: EditorView) {
        this.foldOnce(view);
      }

      update(u: ViewUpdate) {
        this.foldOnce(u.view);
      }

      private foldOnce(view: EditorView) {
        if (this.done) return;
        const tree = getTree(view);
        if (!tree) return;
        this.done = true;
        const range = importBlockRange(view.state, tree);
        if (!range) return;
        queueMicrotask(() => view.dispatch({ effects: foldEffect.of(range) }));
      }
    },
  );
}

/**
 * Come {@link foldImportsOnLoad}, ma per un linguaggio senza albero: il range lo calcola `range(state)` dal
 * testo. Una volta sola, al primo aggiornamento in cui il documento non e' vuoto (il file puo' arrivare dopo la vista).
 */
export function foldRangeOnLoad(range: (state: EditorState) => { from: number; to: number } | null): Extension {
  return ViewPlugin.fromClass(
    class {
      private done = false;

      constructor(view: EditorView) {
        this.foldOnce(view);
      }

      update(u: ViewUpdate) {
        this.foldOnce(u.view);
      }

      private foldOnce(view: EditorView) {
        if (this.done || view.state.doc.length === 0) return;
        this.done = true;
        const r = range(view.state);
        if (!r) return;
        queueMicrotask(() => view.dispatch({ effects: foldEffect.of(r) }));
      }
    },
  );
}

// ── The view the fold services read the tree through ───────────────────────
//
// CodeMirror's foldService callback receives only the EditorState, but reading the tree needs the EditorView
// (the highlight plugin is view-scoped). The view does not change for the life of an editor, so it is held
// once, per extension, by a plugin that is built with the view — and not looked up from the state, which was
// tried: a registry keyed by the state the gutter is about to draw from has to be filled by a plugin that
// updates before the gutter's, and nothing guarantees that order.

interface ViewHolder {
  /** The view, once the editor exists; null before that and after it is destroyed. */
  get(): EditorView | null;
  /** Install next to the fold gutter. */
  extension: Extension;
}

function viewHolder(): ViewHolder {
  let current: EditorView | null = null;
  return {
    get: () => current,
    extension: ViewPlugin.fromClass(
      class {
        constructor(view: EditorView) {
          current = view;
        }
        destroy() {
          current = null;
        }
      },
    ),
  };
}
