/**
 * Three layers a **provider** supplies and the buffer cannot: where the symbol under the caret
 * occurs, where the file folds, and which of its declarations nothing reaches.
 *
 * Both are here rather than in a language descriptor because both are *pushed*. The host makes the
 * backend call — it owns the debounce, the caret, and the knowledge that the answer is still for the
 * file on screen — and hands the result to the editor. The editor's job is to hold it and map it
 * through edits, which is what a `StateField` is for.
 *
 * ## Offsets and staleness
 *
 * Both arrive in **UTF-8 byte offsets** (the provider's coordinate) and are converted by the caller,
 * for the same reason the semantic-token layer does it: only the caller knows which buffer the
 * request was made against. And both are one beat behind the document — the user keeps typing while
 * the request is in flight — so each field maps its ranges through every change rather than dropping
 * them. A fold that follows its text is better than a gutter that empties on each keystroke.
 */

import { Decoration, EditorView, type DecorationSet, type ViewUpdate } from '@codemirror/view';
import { StateEffect, StateField, type Extension, type Range } from '@codemirror/state';
import { codeFolding, foldService } from '@codemirror/language';

// ── document highlight ───────────────────────────────────────────────────────

/** One occurrence of the symbol under the caret, in document (UTF-16) positions. */
export interface HighlightRange {
  from: number;
  to: number;
  /** `read` · `write` · `text`. `text` is what a provider that did not distinguish gives, and it is
   *  the majority — so it must not be styled as a lesser kind of occurrence. */
  kind: string;
}

/** Replace the highlight layer. An empty array clears it. */
export const setDocumentHighlights = StateEffect.define<HighlightRange[]>();

const highlightMarks: Record<string, Decoration> = {
  read: Decoration.mark({ class: 'cm-occurrence cm-occurrence-read' }),
  write: Decoration.mark({ class: 'cm-occurrence cm-occurrence-write' }),
  text: Decoration.mark({ class: 'cm-occurrence' }),
};

function highlightSet(ranges: HighlightRange[], docLength: number): DecorationSet {
  const out: Range<Decoration>[] = [];
  for (const r of ranges) {
    if (r.to > r.from && r.from >= 0 && r.to <= docLength) {
      out.push((highlightMarks[r.kind] ?? highlightMarks.text).range(r.from, r.to));
    }
  }
  out.sort((a, b) => a.from - b.from || a.to - b.to);
  return Decoration.set(out, true);
}

const highlightField = StateField.define<DecorationSet>({
  create() {
    return Decoration.none;
  },
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setDocumentHighlights)) {
        return highlightSet(effect.value, tr.state.doc.length);
      }
    }
    // Mapped rather than cleared on an edit: the occurrences of the symbol you are typing are still
    // its occurrences, and clearing them would make the layer flicker on every keystroke.
    return tr.docChanged ? value.map(tr.changes) : value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/**
 * The occurrence-highlight layer.
 *
 * A write is tinted differently from a read, because "where is this assigned" is a different question
 * from "where is this used" and it is the one a mutation bug is found with. A provider that does not
 * distinguish them gets the neutral style — not the read style, which would be a claim it never made.
 */
export function documentHighlights(): Extension {
  return [
    highlightField,
    EditorView.baseTheme({
      '.cm-occurrence': {
        backgroundColor: 'color-mix(in srgb, var(--text-muted, #888) 18%, transparent)',
        borderRadius: '2px',
      },
      '.cm-occurrence-write': {
        backgroundColor: 'color-mix(in srgb, var(--warning, #d6a640) 22%, transparent)',
      },
    }),
  ];
}

// ── folding ──────────────────────────────────────────────────────────────────

/** A foldable region, in document (UTF-16) positions. */
export interface FoldRange {
  /** Where the fold begins — the end of the header line, so what names the region stays visible. */
  from: number;
  to: number;
  /** What to show in place of the folded text; empty for the editor's default. */
  placeholder?: string;
}

/** Replace the fold ranges. An empty array leaves the file unfoldable. */
export const setFoldRanges = StateEffect.define<FoldRange[]>();

/**
 * The ranges, sorted by start.
 *
 * A plain array and not a `RangeSet`: `foldService` asks "what folds on the line starting here", and
 * answering that is a scan for the range whose start is on that line. A hundred items is a hundred
 * entries, so a linear scan per queried line is cheaper than the machinery to avoid it.
 */
const foldField = StateField.define<FoldRange[]>({
  create() {
    return [];
  },
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setFoldRanges)) {
        return [...effect.value].sort((a, b) => a.from - b.from);
      }
    }
    if (!tr.docChanged) return value;
    // Mapped, and a range the edit collapsed is dropped: a fold arrow on a region that no longer
    // spans anything folds nothing.
    const mapped: FoldRange[] = [];
    for (const r of value) {
      const from = tr.changes.mapPos(r.from, -1);
      const to = tr.changes.mapPos(r.to, 1);
      if (to > from) mapped.push({ ...r, from, to });
    }
    return mapped;
  },
});

/**
 * Folding driven by a provider's ranges.
 *
 * Worth having over the local alternatives: a legacy stream mode carries no fold information at all
 * (so a `.rs` file had no fold gutter), and brace matching would find the function bodies and nothing
 * else — where a server folds by *item*: a `use` block, a doc comment, a `#[cfg]`-gated module, a
 * match arm.
 *
 * The caller must also install `codeFolding()` and a fold gutter; this only supplies the ranges.
 */
/** Whether the provider's fold ranges changed in this update — what the fold gutter needs to know to redraw its
 *  arrows when ranges arrive after the text did (they are pushed, not computed from the buffer). */
export function foldRangesChanged(u: ViewUpdate): boolean {
  return u.startState.field(foldField, false) !== u.state.field(foldField, false);
}

export function serverFolding(): Extension {
  return [
    foldField,
    foldService.of((state, lineStart, lineEnd) => {
      for (const range of state.field(foldField)) {
        // The fold belongs to the line its start is on. `>= lineStart` and not `> lineStart` because
        // a fold may legitimately begin at the very start of a line (a region marker on its own
        // line), and `<= lineEnd` because it begins at the END of the header line — which IS
        // `lineEnd`.
        if (range.from >= lineStart && range.from <= lineEnd) {
          return range.to > range.from ? { from: range.from, to: range.to } : null;
        }
      }
      return null;
    }),
  ];
}

/**
 * `codeFolding()` options that draw the placeholder a provider gave a range (`FoldRange.placeholder`)
 * in place of the bare `…`, so a collapsed block can say what it holds. A range without one keeps the
 * default look. The text is read when the fold is made and kept with it, so a fold already closed does
 * not change under a later answer.
 */
export const serverFoldPlaceholder: NonNullable<Parameters<typeof codeFolding>[0]> = {
  preparePlaceholder(state, range) {
    return state.field(foldField, false)?.find((r) => r.from === range.from)?.placeholder ?? '';
  },
  placeholderDOM(_view, onclick, prepared) {
    const el = document.createElement('span');
    el.className = 'cm-foldPlaceholder';
    el.textContent = typeof prepared === 'string' && prepared ? prepared : '…';
    el.title = 'Unfold';
    el.setAttribute('aria-label', 'folded code');
    el.onclick = onclick;
    return el;
  },
};

// ── unused declarations ──────────────────────────────────────────────────────

/** One declaration nothing reaches, in document (UTF-16) positions — its NAME, not its body. */
export interface UnusedRange {
  from: number;
  to: number;
}

/** Replace the unused-declaration layer. An empty array clears it. */
export const setUnusedRanges = StateEffect.define<UnusedRange[]>();

/**
 * A dimmed name.
 *
 * A `mark` and not a `line`: what is being said is *this name is not used*, and dimming the whole
 * declaration would dim the code inside it, which is used by the thing that is not.
 */
const unusedMark = Decoration.mark({ class: 'cm-unused-decl' });

function unusedSet(ranges: UnusedRange[], docLength: number): DecorationSet {
  const out: Range<Decoration>[] = [];
  for (const r of ranges) {
    if (r.to > r.from && r.from >= 0 && r.to <= docLength) out.push(unusedMark.range(r.from, r.to));
  }
  out.sort((a, b) => a.from - b.from || a.to - b.to);
  return Decoration.set(out, true);
}

const unusedField = StateField.define<DecorationSet>({
  create() {
    return Decoration.none;
  },
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setUnusedRanges)) return unusedSet(effect.value, tr.state.doc.length);
    }
    // Mapped, not cleared, like the other two: the answer is a beat behind the buffer, and a name
    // that stops being grey on every keystroke and comes back a moment later is a flicker.
    return tr.docChanged ? value.map(tr.changes) : value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/**
 * The unused-declaration layer — the name of a member nothing in the project reaches, drawn faint.
 *
 * **Drained and faded, not recoloured.** A `color` here would lose: the syntax highlighting puts
 * its own colour on a span *inside* this one, so the outer rule never lands — which is why setting
 * one looks like the layer is not installed at all. `filter` and `opacity` compose instead of
 * competing: the grayscale pulls the token's colour out whatever it was, and the fade says the
 * rest. A field, a method and a type are three different colours and all three end up the same
 * unmistakable grey.
 *
 * Deliberately **not** a strikethrough: nothing here is deprecated, and the claim is weaker than
 * "do not use this". It is "nothing does".
 */
export function unusedDeclarations(): Extension {
  return [
    unusedField,
    EditorView.baseTheme({
      '.cm-unused-decl': { filter: 'grayscale(1)', opacity: '0.55' },
    }),
  ];
}
