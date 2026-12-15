/**
 * `.df` dictionary files — reading the entries out of the text, and drawing a definition safely.
 *
 * An entry is a block (see `bennu/dictionary-lang.ts` for the format): `@ headword`, an optional
 * `: pronunciation`, any number of `& form` lines, an `<html>` body, and a blank line. A real
 * dictionary has ~65k of them in ~27 MB, so the reader is **asynchronous**: it works through the
 * lines in slices and yields between them, and the caller can abandon a read that a newer edit has
 * outdated. Nothing here is Arbor-specific.
 */

export interface DictEntry {
  head: string;
  pron: string;
  /** Inflected forms (`&` lines). */
  forms: string[];
  /** The definition as written — untrusted markup, to be passed through {@link renderDefinition}. */
  html: string;
  /** 1-based line of the `@` line, so a host can jump to the source. */
  line: number;
  /** Lower-cased headword and forms: what a headword search reads. */
  key: string;
  /** Lower-cased headword, forms and definition *text*: what a full-text search reads. */
  hay: string;
}

export function isDictionaryFile(path: string | null | undefined): boolean {
  return !!path && /\.df$/i.test(path);
}

const LINES_PER_SLICE = 30_000;
const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

const TAGS = /<[^>]*>/g;

function finish(entry: Omit<DictEntry, 'key' | 'hay'>): DictEntry {
  const key = [entry.head, ...entry.forms].join('\n').toLowerCase();
  const text = entry.html.replace(TAGS, ' ').toLowerCase();
  return { ...entry, key, hay: `${key}\n${text}` };
}

/**
 * Parse `text`. Resolves with the entries read so far if `isStale()` turns true, so a superseded
 * read stops costing anything at the next slice boundary.
 */
export async function parseDictionary(
  text: string,
  opts: { isStale?: () => boolean; onProgress?: (entries: number) => void } = {},
): Promise<DictEntry[]> {
  const entries: DictEntry[] = [];
  let cur: Omit<DictEntry, 'key' | 'hay'> | null = null;
  const flush = () => { if (cur) { entries.push(finish(cur)); cur = null; } };

  let pos = 0;
  let lineNo = 0;
  while (pos <= text.length) {
    let sliceLines = 0;
    while (pos <= text.length && sliceLines < LINES_PER_SLICE) {
      let end = text.indexOf('\n', pos);
      if (end < 0) end = text.length;
      let line = text.slice(pos, end);
      if (line.endsWith('\r')) line = line.slice(0, -1);
      pos = end + 1;
      lineNo++;
      sliceLines++;

      if (line.startsWith('@ ') || line === '@') {
        flush();
        cur = { head: line.slice(1).trim(), pron: '', forms: [], html: '', line: lineNo };
      } else if (!cur) {
        continue;
      } else if (line.startsWith(':')) {
        cur.pron = line.slice(1).trim();
      } else if (line.startsWith('&')) {
        cur.forms.push(line.slice(1).trim());
      } else if (line.trim() === '') {
        flush();
      } else if (line.startsWith('<')) {
        cur.html += line;
      }
    }
    opts.onProgress?.(entries.length);
    if (opts.isStale?.()) return entries;
    if (pos > text.length) break;
    await tick();
  }
  flush();
  return entries;
}

// ── Rendering a definition ───────────────────────────────────────────────

/** What a definition may contain. Everything else is unwrapped to its text; attributes are never kept. */
const ALLOWED = new Set(['p', 'b', 'i', 'u', 'em', 'strong', 'small', 'sup', 'sub', 'ol', 'ul', 'li', 'br', 'span']);
/** Elements whose content is not text a reader should ever see. */
const DROPPED = new Set(['script', 'style', 'iframe', 'object', 'embed', 'template']);

const escapeHtml = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const escapeRegex = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/**
 * Turn an untrusted definition into markup that is safe for `{@html}`: parsed by the browser's own
 * parser (no scripts run in a `DOMParser` document), rebuilt from an allow-list of text-level tags
 * with **no attributes at all** — so no `href`, no `style`, no event handler can survive — and
 * with every match of `highlight` wrapped in `<mark>`.
 */
export function renderDefinition(html: string, highlight = ''): string {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const needle = highlight.trim();
  const re = needle ? new RegExp(`(${escapeRegex(needle)})`, 'gi') : null;

  const text = (s: string): string => {
    if (!re) return escapeHtml(s);
    return s.split(re).map((part, i) => (i % 2 ? `<mark>${escapeHtml(part)}</mark>` : escapeHtml(part))).join('');
  };
  const walk = (node: Node): string => {
    if (node.nodeType === Node.TEXT_NODE) return text(node.textContent ?? '');
    if (node.nodeType !== Node.ELEMENT_NODE) return '';
    const tag = (node as Element).tagName.toLowerCase();
    if (DROPPED.has(tag)) return '';
    const inner = Array.from(node.childNodes).map(walk).join('');
    if (tag === 'br') return '<br>';
    return ALLOWED.has(tag) ? `<${tag}>${inner}</${tag}>` : inner;
  };
  return Array.from(doc.body.childNodes).map(walk).join('');
}
