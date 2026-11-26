/**
 * Find highlights inside the rendered tables of the markdown editor.
 *
 * A table is drawn as a block widget that REPLACES its source lines, so the editor's own match
 * decorations (`.cm-searchMatch`) have nothing to sit on there: a word found in a cell was found
 * and selected, and still looked unmarked. The widget's DOM is rebuilt on every edit and its cells
 * are editable, so it must not be split into `<mark>` nodes; the CSS Custom Highlight API paints
 * ranges over the existing text nodes without touching them.
 */

import { getSearchQuery } from '@codemirror/search';
import { ViewPlugin, type EditorView, type ViewUpdate } from '@codemirror/view';

const NAME = 'arbor-find-table';
const STYLE_ID = 'arbor-find-table-style';

/** What each live editor currently highlights; the registry entry is their union. */
const perView = new Map<EditorView, Range[]>();

function supported(): boolean {
  return typeof CSS !== 'undefined' && 'highlights' in CSS && typeof Highlight !== 'undefined';
}

function ensureStyle() {
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement('style');
  style.id = STYLE_ID;
  style.textContent =
    `::highlight(${NAME}) { background-color: color-mix(in srgb, var(--warning) 45%, transparent); color: inherit; }`;
  document.head.appendChild(style);
}

function publish() {
  const all = [...perView.values()].flat();
  if (all.length === 0) CSS.highlights.delete(NAME);
  else CSS.highlights.set(NAME, new Highlight(...all));
}

/** The pattern the find widget is looking for, or null while it is empty or invalid. */
function patternOf(view: EditorView): RegExp | null {
  const q = getSearchQuery(view.state);
  if (!q.valid || !q.search) return null;
  let source = q.regexp ? q.search : q.search.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  if (q.wholeWord) source = `\\b(?:${source})\\b`;
  try {
    return new RegExp(source, q.caseSensitive ? 'g' : 'gi');
  } catch {
    return null;
  }
}

function rangesIn(view: EditorView, pattern: RegExp): Range[] {
  const out: Range[] = [];
  for (const wrap of view.dom.querySelectorAll('.cm-md-rendered-table-box')) {
    const walker = document.createTreeWalker(wrap, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const text = node.textContent ?? '';
      pattern.lastIndex = 0;
      for (let m = pattern.exec(text); m; m = pattern.exec(text)) {
        if (m[0].length === 0) { pattern.lastIndex++; continue; }
        const r = new Range();
        r.setStart(node, m.index);
        r.setEnd(node, m.index + m[0].length);
        out.push(r);
      }
    }
  }
  return out;
}

export function tableFindHighlight() {
  if (!supported()) return [];
  return ViewPlugin.fromClass(
    class {
      constructor(private readonly view: EditorView) {
        ensureStyle();
        this.schedule();
      }
      update(_u: ViewUpdate) {
        // Every update: the query arrives as an effect, the cells repaint on any edit, and the
        // widget DOM only exists once the update has been applied — hence the measure phase.
        this.schedule();
      }
      schedule() {
        this.view.requestMeasure({ read: () => null, write: () => this.paint() });
      }
      paint() {
        const pattern = patternOf(this.view);
        if (pattern) perView.set(this.view, rangesIn(this.view, pattern));
        else perView.delete(this.view);
        publish();
      }
      destroy() {
        perView.delete(this.view);
        publish();
      }
    },
  );
}
