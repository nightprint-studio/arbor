/**
 * What makes a `.http` buffer read as a list of requests rather than as plain text: each request is a tinted
 * block with a coloured edge by verb, the URL is coloured part by part (host, path segments, query key and
 * value, variables), the address a request resolves to is written after its line, and a request, its headers
 * and its body fold from the gutter.
 *
 * Everything derives from {@link parseHttpBlocks}; the stream parser only colours what is not a URL. What is
 * drawn follows {@link setHttpViewOptions}, which the editor sets from the settings.
 */
import { foldService } from '@codemirror/language';
import { StateField, type EditorState, type Extension, type Range } from '@codemirror/state';
import { Decoration, EditorView, WidgetType, type DecorationSet } from '@codemirror/view';
import { fileVariables, requestUrl, resolveVariables } from './http-curl';
import { parseHttpBlocks, urlSpans, urlStart, type HttpBlock } from './http-structure';

/** Past this a file is left plain: the field rebuilds on every edit. */
const MAX_LINES = 5000;

export interface HttpViewOptions {
  tint: boolean;
  urlColors: boolean;
  resolvedUrl: boolean;
}

let options: HttpViewOptions = { tint: true, urlColors: true, resolvedUrl: true };
/** Bumped when the options change, so the next transaction of any open buffer redraws. */
let optionsVersion = 0;

export function setHttpViewOptions(next: HttpViewOptions) {
  if (next.tint === options.tint && next.urlColors === options.urlColors && next.resolvedUrl === options.resolvedUrl) return;
  options = next;
  optionsVersion += 1;
}

interface Model {
  blocks: HttpBlock[];
  decorations: DecorationSet;
  version: number;
}

class ResolvedUrl extends WidgetType {
  constructor(readonly url: string) {
    super();
  }
  eq(other: ResolvedUrl) {
    return other.url === this.url;
  }
  toDOM() {
    // The gap to the URL is the pill's margin, which sits INSIDE this wrapper: a margin on the widget's own
    // box is outside the rectangle the editor measures, so a caret at the end of the line was drawn after it.
    const wrap = document.createElement('span');
    const pill = document.createElement('span');
    pill.className = 'cm-http-resolved';
    pill.textContent = `→ ${this.url}`;
    wrap.append(pill);
    return wrap;
  }
  ignoreEvent() {
    return true;
  }
}

const lineDeco = (cls: string) => Decoration.line({ class: cls });
const markDeco = (cls: string) => Decoration.mark({ class: cls });

const VARIABLE = /\{\{\s*[^}\s]+\s*\}\}/g;

function build(text: string, lineCount: number, lineStartOf: (n: number) => number, lineTextOf: (n: number) => string): Model {
  const version = optionsVersion;
  if (lineCount > MAX_LINES) return { blocks: [], decorations: Decoration.none, version };
  const blocks = parseHttpBlocks(text);
  const ranges: Range<Decoration>[] = [];
  const requestLines = new Set<number>();
  const vars = options.resolvedUrl ? fileVariables(text.split(/\r?\n/)) : new Map<string, string>();
  const lines = options.resolvedUrl ? text.split(/\r?\n/) : [];

  for (const b of blocks) {
    const verb = b.method.toLowerCase();
    requestLines.add(b.request);
    b.continuation.forEach((n) => requestLines.add(n));
    if (options.tint) {
      for (let n = b.first; n <= b.last; n++) {
        const cls = `cm-http-blk cm-http-m-${verb}${n === b.separator ? ' cm-http-sep' : ''}${n === b.first ? ' cm-http-first' : ''}`;
        ranges.push(lineDeco(cls).range(lineStartOf(n)));
      }
    }
    const requestText = lineTextOf(b.request);
    const requestAt = lineStartOf(b.request);
    if (options.urlColors) {
      const verbEnd = requestText.search(/\s/) < 0 ? requestText.length : requestText.search(/\s/);
      const verbFrom = requestText.length - requestText.trimStart().length;
      if (verbEnd > verbFrom) ranges.push(markDeco(`cm-http-verb cm-http-v-${verb}`).range(requestAt + verbFrom, requestAt + verbEnd));
      for (const s of urlSpans(requestText, urlStart(requestText))) ranges.push(markDeco(`cm-http-u-${s.kind}`).range(requestAt + s.from, requestAt + s.to));
      for (const n of b.continuation) {
        const text = lineTextOf(n);
        const at = lineStartOf(n);
        const from = text.length - text.trimStart().length;
        for (const s of urlSpans(text, from, true)) ranges.push(markDeco(`cm-http-u-${s.kind}`).range(at + s.from, at + s.to));
      }
    }
    if (options.resolvedUrl) {
      const written = requestUrl(lines, b);
      const resolved = resolveVariables(written, vars);
      if (resolved.complete && resolved.text !== written) {
        const lastLine = b.continuation.at(-1) ?? b.request;
        ranges.push(Decoration.widget({ widget: new ResolvedUrl(resolved.text), side: 1 }).range(lineStartOf(lastLine) + lineTextOf(lastLine).length));
      }
    }
  }

  if (options.urlColors) {
    // Variables outside a request line — headers, bodies, and the value of another variable's definition.
    for (let n = 1; n <= lineCount; n++) {
      if (requestLines.has(n)) continue;
      const line = lineTextOf(n);
      if (!line.includes('{{') && !/^\s*@/.test(line)) continue;
      const at = lineStartOf(n);
      const def = /^(\s*)(@[^\s=]+)/.exec(line);
      if (def) ranges.push(markDeco('cm-http-def').range(at + def[1].length, at + def[1].length + def[2].length));
      for (const m of line.matchAll(VARIABLE)) ranges.push(markDeco('cm-http-u-var').range(at + m.index, at + m.index + m[0].length));
    }
  }
  return { blocks, decorations: Decoration.set(ranges, true), version };
}

const buildFrom = (state: EditorState) => build(state.doc.toString(), state.doc.lines, (n) => state.doc.line(n).from, (n) => state.doc.line(n).text);

const field = StateField.define<Model>({
  create: buildFrom,
  update: (value, tr) => (tr.docChanged || value.version !== optionsVersion ? buildFrom(tr.state) : value),
  provide: (f) => EditorView.decorations.from(f, (m) => m.decorations),
});


/** The range a line folds, if it opens one: a request (from its `###`), the headers (from the request line), a body. */
export function foldFor(blocks: HttpBlock[], line: number): { from: number; to: number } | null {
  for (const b of blocks) {
    if (b.separator === line && b.last > line) return { from: line, to: b.last };
    if (b.request === line && b.headers) return { from: b.continuation.at(-1) ?? line, to: b.headers.to };
    if (b.body && b.body.from === line && b.body.to > line) return { from: line, to: b.body.to };
  }
  return null;
}

const folds = foldService.of((state, lineStart) => {
  const model = state.field(field, false);
  if (!model) return null;
  const line = state.doc.lineAt(lineStart);
  const range = foldFor(model.blocks, line.number);
  if (!range) return null;
  return { from: state.doc.line(range.from).to, to: state.doc.line(range.to).to };
});

const theme = EditorView.baseTheme({
  '.cm-http-blk': { '--cm-http-rail': 'var(--text-disabled, #888)', background: 'color-mix(in srgb, var(--cm-http-rail) 5.5%, transparent)', boxShadow: 'inset 3px 0 0 var(--cm-http-rail)' },
  '.cm-http-sep': {
    background: 'linear-gradient(90deg, color-mix(in srgb, var(--cm-http-rail) 16%, transparent), color-mix(in srgb, var(--cm-http-rail) 4%, transparent) 75%)',
  },
  '.cm-http-m-get': { '--cm-http-rail': 'var(--success, #3fb950)' },
  '.cm-http-m-post': { '--cm-http-rail': 'var(--info, #2f81f7)' },
  '.cm-http-m-put': { '--cm-http-rail': 'var(--warning, #d29922)' },
  '.cm-http-m-patch': { '--cm-http-rail': 'var(--accent, #a371f7)' },
  '.cm-http-m-delete': { '--cm-http-rail': 'var(--danger, #f85149)' },
  '.cm-http-m-head, .cm-http-m-options, .cm-http-m-trace, .cm-http-m-connect': { '--cm-http-rail': 'var(--text-secondary, #8b949e)' },
  '.cm-http-verb, .cm-http-verb span': { fontWeight: '700', color: 'var(--cm-http-rail)' },
  '.cm-http-u-scheme, .cm-http-u-scheme span': { color: 'var(--text-disabled, #8b949e)' },
  '.cm-http-u-host, .cm-http-u-host span': { color: 'var(--syntax-type, #4d9be6)' },
  '.cm-http-u-sep, .cm-http-u-sep span': { color: 'var(--text-disabled, #8b949e)' },
  '.cm-http-u-segment, .cm-http-u-segment span': { color: 'var(--syntax-string, #6a8759)' },
  '.cm-http-u-var, .cm-http-u-var span': { color: 'var(--syntax-field, #9876aa)', fontWeight: '600' },
  '.cm-http-u-query-mark, .cm-http-u-query-mark span': { color: 'var(--syntax-keyword, #cc7832)' },
  '.cm-http-u-query-key, .cm-http-u-query-key span': { color: 'var(--syntax-function, #ffc66d)' },
  '.cm-http-u-query-value, .cm-http-u-query-value span': { color: 'var(--syntax-number, #6897bb)' },
  '.cm-http-def, .cm-http-def span': { color: 'var(--syntax-field, #9876aa)', fontWeight: '600' },
  '.cm-http-resolved': {
    marginLeft: '14px',
    padding: '0 8px',
    borderRadius: '99px',
    color: 'var(--text-muted, #8b949e)',
    background: 'color-mix(in srgb, var(--text-muted, #8b949e) 12%, transparent)',
    fontSize: '0.88em',
    userSelect: 'none',
  },
});

/** The extension: blocks, URL colours and folds for a `.http` buffer. */
export const httpEditing: Extension = [field, folds, theme];

/** The blocks the buffer currently has — for features (lenses, outline) that need the same reading the colours use. */
export function httpBlocksOf(state: EditorState): HttpBlock[] {
  return state.field(field, false)?.blocks ?? [];
}
