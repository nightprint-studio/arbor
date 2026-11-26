/**
 * Folding for SQL buffers — Picus' query/script/DDL editors and the `.sql` files Bennu opens.
 *
 * WHERE a buffer folds is decided by `picus-parse` (the real syntax tree, so an `END` inside a
 * string, a comment or a `$$` body never closes a block, and half-typed text folds nothing). This
 * file only asks, debounced, and turns the answer into what the shared editor takes
 * (`CodeEditor.setFoldRanges`): byte ranges plus the placeholder to draw over the hidden text.
 *
 * The editor side needs the descriptor to say `serverFold: true` ({@link SQL_FOLDING}).
 */

import { sqlFolds, type SqlFoldRegion } from '$lib/ipc/picus/db';

/** Spread into a SQL `LanguageDescriptor` so the editor installs the provider-driven fold gutter. */
export const SQL_FOLDING = { serverFold: true } as const;

/** What the editor takes for one fold. */
export interface EditorFoldRange {
  start: number;
  end: number;
  placeholder: string;
}

/** `select a, b from t ⋯ (42 lines)` — the label (when there is one), the mark, the size. */
export function foldPlaceholder(region: Pick<SqlFoldRegion, 'label' | 'lines'>): string {
  const size = `(${region.lines} ${region.lines === 1 ? 'line' : 'lines'})`;
  return region.label ? `${region.label} ⋯ ${size}` : `⋯ ${size}`;
}

export function toEditorFolds(regions: readonly SqlFoldRegion[]): EditorFoldRange[] {
  return regions.map((r) => ({ start: r.start, end: r.end, placeholder: foldPlaceholder(r) }));
}

/** The text exactly as the editor's document holds it: CodeMirror normalises every line break to `\n`,
 *  and the byte offsets that come back are measured against that. */
export function editorText(text: string): string {
  return text.replace(/\r\n?/g, '\n');
}

/** How long the buffer must sit still before it is parsed again. */
const DEBOUNCE_MS = 400;

export interface SqlFoldFeed {
  /** Ask for the folds of `text`. Cheap to call on every change: debounced, and a no-op while the
   *  text and the setting are what the last answer was about. */
  request(text: string, nested: boolean): void;
  /** Drop the folds and forget what was asked — for a document that is not SQL (any more). */
  clear(): void;
  /** Stop everything pending. */
  dispose(): void;
}

/**
 * Keeps one editor's fold ranges current.
 *
 * `isCurrent(text)` is asked before an answer is applied: the ranges are offsets into the text that
 * was sent, so one that arrives after the document has moved on would hide the wrong lines. The
 * editor maps the ranges it holds through later edits, so the next answer corrects what drifted.
 * A failed ask (backend down, parse refused) leaves the file unfoldable rather than wrongly folded.
 */
export function createSqlFoldFeed(
  apply: (ranges: EditorFoldRange[]) => void,
  isCurrent: (sentText: string) => boolean,
): SqlFoldFeed {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let seq = 0;
  let askedKey: string | null = null;

  function stop() {
    if (timer) clearTimeout(timer);
    timer = null;
    seq++;
  }

  return {
    request(text, nested) {
      const sent = editorText(text);
      const key = `${nested ? 1 : 0}|${sent}`;
      if (key === askedKey) return;
      askedKey = key;
      stop();
      const mine = seq;
      timer = setTimeout(async () => {
        timer = null;
        try {
          const regions = await sqlFolds(sent, nested);
          if (mine !== seq || !isCurrent(sent)) return;
          apply(toEditorFolds(regions));
        } catch {
          if (mine !== seq) return;
          askedKey = null; // asked again on the next change, not wedged on a failure
          apply([]);
        }
      }, DEBOUNCE_MS);
    },
    clear() {
      stop();
      askedKey = null;
      apply([]);
    },
    dispose() {
      stop();
    },
  };
}
