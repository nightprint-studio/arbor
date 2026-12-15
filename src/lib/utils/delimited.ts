/**
 * Delimited text (`.tsv`, `.csv`) — what a file is, which character splits it, and the cells.
 *
 * App-agnostic and synchronous on purpose: Bennu's table preview, Bennu's column colouring and
 * Corvus's table diff all need the same answer to "where does one cell end", and three copies of
 * a quote-aware splitter is how they start disagreeing about a field with a comma in it.
 *
 * ## Quoting
 *
 * A quote opens a quoted field **only at the start of a field** (`"a,b"`), and `""` inside one is
 * a literal quote. Anywhere else a `"` is plain text. That is looser than RFC 4180 on purpose:
 * a TSV has no quoting at all in its spec, and a cell such as `5" pipe` must not swallow the rest
 * of the file just because a spreadsheet exporter never expected one.
 */

export type Delimiter = '\t' | ',' | ';' | '|';

/** Candidates in tie-break order — a tab first, because a tab in a header is never an accident. */
const CANDIDATES: readonly Delimiter[] = ['\t', ';', ',', '|'];

/** Cells per row and rows per file a viewer draws. Past them the result says it was cut. */
export const DEFAULT_MAX_ROWS = 5000;
export const DEFAULT_MAX_COLS = 200;

function extOf(path: string | null | undefined): string {
  if (!path) return '';
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf('.');
  return dot >= 0 ? name.slice(dot + 1).toLowerCase() : '';
}

/** A tab-separated file. The delimiter is known from the extension — no sniffing needed. */
export function isTsvFile(path: string | null | undefined): boolean {
  return ['tsv', 'tab'].includes(extOf(path));
}

/** A comma/semicolon/pipe-separated file. Which one is a property of the content, not the name. */
export function isCsvFile(path: string | null | undefined): boolean {
  return extOf(path) === 'csv';
}

/** Any file whose text is rows of delimited cells. */
export function isDelimitedFile(path: string | null | undefined): boolean {
  return isTsvFile(path) || isCsvFile(path);
}

/** The delimiter the extension fixes, or `null` when the content has to say. */
export function delimiterForPath(path: string | null | undefined): Delimiter | null {
  return isTsvFile(path) ? '\t' : null;
}

/** Human name of a delimiter, for badges and tooltips. */
export function delimiterName(delimiter: Delimiter): string {
  switch (delimiter) {
    case '\t': return 'tab';
    case ';': return 'semicolon';
    case '|': return 'pipe';
    default: return 'comma';
  }
}

/**
 * Guess the delimiter from the first non-empty line: the candidate that occurs most **outside
 * quotes**. A header is the right line to read — it has no free text in it — and falls back to a
 * comma when nothing occurs at all (a single-column file).
 */
export function sniffDelimiter(text: string): Delimiter {
  const start = text.charCodeAt(0) === 0xfeff ? 1 : 0;
  let end = start;
  while (end < text.length && text[end] !== '\n' && text[end] !== '\r') end++;
  const line = text.slice(start, end);
  // A blank first line carries no information; look at the next one rather than answer "comma".
  if (!line.trim() && end < text.length) return sniffDelimiter(text.slice(end + 1));

  const counts = new Map<Delimiter, number>();
  let quoted = false;
  let fieldStart = true;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quoted) {
      if (ch === '"') quoted = false;
      continue;
    }
    if (ch === '"' && fieldStart) { quoted = true; fieldStart = false; continue; }
    const hit = CANDIDATES.find((d) => d === ch);
    if (hit) { counts.set(hit, (counts.get(hit) ?? 0) + 1); fieldStart = true; continue; }
    fieldStart = false;
  }
  let best: Delimiter = ',';
  let bestCount = 0;
  for (const d of CANDIDATES) {
    const n = counts.get(d) ?? 0;
    if (n > bestCount) { best = d; bestCount = n; }
  }
  return best;
}

/** The physical lines a row occupies, 1-based and inclusive — several when a quoted cell holds a newline. */
export interface LineSpan { from: number; to: number }

export interface ParsedDelimited {
  /** Rows of cells; ragged — a short row is as long as it was written. */
  rows: string[][];
  /** Where each row sits in the text, aligned with `rows` — what an inline edit splices over. */
  spans: LineSpan[];
  /** The widest row (after the column cap). */
  width: number;
  /** The file had more rows than `maxRows`; what is here is the beginning. */
  truncatedRows: boolean;
  /** Some row had more cells than `maxCols`; the excess was dropped. */
  truncatedCols: boolean;
}

export interface ParseLimits {
  maxRows?: number;
  maxCols?: number;
}

/**
 * Split `text` into rows of cells. Blank lines are skipped; `\r\n`, `\n` and `\r` all end a row;
 * a leading BOM is ignored. Stops early at `maxRows`, so the cost is bounded by what is drawn and
 * not by the size of the file.
 */
export function parseDelimited(
  text: string,
  delimiter: Delimiter,
  { maxRows = DEFAULT_MAX_ROWS, maxCols = DEFAULT_MAX_COLS }: ParseLimits = {},
): ParsedDelimited {
  const rows: string[][] = [];
  const spans: LineSpan[] = [];
  // Lines are counted by `\n`, the way the splice that edits them counts them.
  let line = 1;
  let rowStart = 1;
  let row: string[] = [];
  let field = '';
  let width = 0;
  let truncatedRows = false;
  let truncatedCols = false;
  let quoted = false;
  let fieldStart = true;

  const endField = () => {
    if (row.length < maxCols) row.push(field);
    else truncatedCols = true;
    field = '';
  };
  const endRow = (lastLine: number) => {
    rows.push(row);
    spans.push({ from: rowStart, to: lastLine });
    if (row.length > width) width = row.length;
    row = [];
  };

  let i = text.charCodeAt(0) === 0xfeff ? 1 : 0;
  for (; i < text.length; i++) {
    const ch = text[i];
    if (quoted) {
      if (ch === '"') {
        if (text[i + 1] === '"') { field += '"'; i++; } else quoted = false;
      } else {
        if (ch === '\n') line++;
        field += ch;
      }
      continue;
    }
    if (ch === '"' && fieldStart) { quoted = true; fieldStart = false; continue; }
    if (ch === delimiter) { endField(); fieldStart = true; continue; }
    if (ch === '\n' || ch === '\r') {
      if (ch === '\r' && text[i + 1] === '\n') i++;
      const blank = row.length === 0 && field === '';
      if (!blank) { endField(); endRow(line); }
      if (ch === '\n' || text[i - 1] === '\r') line++;
      rowStart = line;
      fieldStart = true;
      if (rows.length >= maxRows && i + 1 < text.length) { truncatedRows = true; break; }
      continue;
    }
    field += ch;
    fieldStart = false;
  }
  // The last line, when the file does not end with a newline.
  if (!truncatedRows && (field !== '' || row.length > 0)) { endField(); endRow(line); }

  return { rows, spans, width, truncatedRows, truncatedCols };
}

/**
 * The cells of ONE line — what a diff hunk line is. A `\r`/`\n` at the end is not part of the
 * last cell, and an unterminated quote simply runs to the end of the line.
 */
export function splitDelimitedLine(line: string, delimiter: Delimiter): string[] {
  const { rows } = parseDelimited(line.replace(/[\r\n]+$/, ''), delimiter, { maxRows: 1 });
  return rows[0] ?? [''];
}

/**
 * One row as text: cells joined by the delimiter, a cell quoted only when it has to be — it holds the
 * delimiter, a quote or a line break. The inverse of what {@link parseDelimited} reads, for the row an
 * edit rewrites (the rest of the file is never re-serialised).
 */
export function serializeRow(cells: readonly string[], delimiter: Delimiter): string {
  const quote = (cell: string): string =>
    cell.includes(delimiter) || /["\r\n]/.test(cell) ? `"${cell.replace(/"/g, '""')}"` : cell;
  return cells.map(quote).join(delimiter);
}
