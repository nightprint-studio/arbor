/**
 * The shape of a `.http` file, read line by line: which lines belong to which request, where its headers and
 * body are, and how a request line breaks down into scheme / host / path / query. Pure text in, ranges out — the
 * editor's decorations, folds and lenses all read from here, so "what is a request" is decided in one place.
 */

export const HTTP_METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS', 'TRACE', 'CONNECT'] as const;
export type HttpMethod = (typeof HTTP_METHODS)[number];

const METHOD = /^\s*(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS|TRACE|CONNECT)(?=\s|$)/;
const SEPARATOR = /^\s*###/;
const COMMENT = /^\s*(#|\/\/)/;
const VARIABLE_DEF = /^\s*@[^\s=]+\s*=/;

/** One request with everything around it up to the next `###`. Lines are 1-based and inclusive. */
export interface HttpBlock {
  /** The `###` line that opens the block; `null` for the first request when the file starts without one. */
  separator: number | null;
  /** Title after the `###`. */
  title: string;
  /** First and last line of the block, the last being its last non-blank line. */
  first: number;
  last: number;
  method: HttpMethod;
  /** The `METHOD url` line. */
  request: number;
  /** Lines of the request that carry more query (`  ?a=1`, `  &b=2`) after the request line. */
  continuation: number[];
  /** Header lines; `null` when there are none. */
  headers: { from: number; to: number } | null;
  /** The body, from its first line to its last; `null` when there is none. */
  body: { from: number; to: number } | null;
}

/** The requests of a file, in order. Anything before the first request line (comments, `@vars`) belongs to no block. */
export function parseHttpBlocks(text: string): HttpBlock[] {
  const lines = text.split(/\r?\n/);
  const blocks: HttpBlock[] = [];
  let separator: number | null = null;
  let title = '';
  let blockStart = 1;
  let current: HttpBlock | null = null;
  let phase: 'pre' | 'headers' | 'body' = 'pre';
  let lastContent = 0;

  const close = () => {
    if (current) {
      current.last = Math.max(lastContent, current.request);
      blocks.push(current);
    }
    current = null;
  };

  for (let i = 0; i < lines.length; i++) {
    const no = i + 1;
    const line = lines[i];
    if (SEPARATOR.test(line)) {
      close();
      separator = no;
      title = line.replace(SEPARATOR, '').trim();
      blockStart = no;
      phase = 'pre';
      lastContent = no;
      continue;
    }
    const blank = line.trim() === '';
    if (phase === 'pre') {
      const method = METHOD.exec(line)?.[1] as HttpMethod | undefined;
      if (!method || COMMENT.test(line) || VARIABLE_DEF.test(line)) {
        if (!blank) lastContent = no;
        continue;
      }
      current = { separator, title, first: blockStart, last: no, method, request: no, continuation: [], headers: null, body: null };
      phase = 'headers';
      lastContent = no;
      continue;
    }
    if (!current) continue;
    if (phase === 'headers') {
      if (blank) {
        phase = 'body';
        continue;
      }
      if (/^\s+[?&]/.test(line) && !current.headers) current.continuation.push(no);
      else if (!COMMENT.test(line)) current.headers = { from: current.headers?.from ?? no, to: no };
      lastContent = no;
      continue;
    }
    // body
    if (blank) continue;
    current.body = { from: current.body?.from ?? no, to: no };
    lastContent = no;
  }
  close();
  return blocks;
}

/** What a span of a request line is, for colouring. */
export type UrlKind = 'scheme' | 'host' | 'sep' | 'segment' | 'var' | 'query-mark' | 'query-key' | 'query-value';

export interface UrlSpan {
  from: number;
  to: number;
  kind: UrlKind;
}

/**
 * Break the URL part of a request line (or a `?a=1` / `&b=2` continuation) into coloured spans. `from` is where
 * the URL starts in `line`; `inQuery` starts in the query part, for a continuation. `{{var}}` and `{pathVar}` are
 * `var` wherever they stand.
 */
export function urlSpans(line: string, from: number, inQuery = false): UrlSpan[] {
  const spans: UrlSpan[] = [];
  let i = from;
  let part: 'host' | 'path' | 'query' = inQuery ? 'query' : 'path';
  let queryRole: 'key' | 'value' = 'key';
  const push = (start: number, end: number, kind: UrlKind) => {
    if (end > start) spans.push({ from: start, to: end, kind });
  };

  const scheme = /^[a-z][a-z0-9+.-]*:\/\//i.exec(line.slice(i));
  if (scheme) {
    push(i, i + scheme[0].length, 'scheme');
    i += scheme[0].length;
    part = 'host';
  } else if (!inQuery && line[i] !== '/' && line[i] !== '{' && /\S/.test(line[i] ?? '')) {
    part = 'host';
  }

  while (i < line.length && !/\s/.test(line[i])) {
    const rest = line.slice(i);
    const variable = /^(\{\{[^}]*\}\}|\{[^}/\s]*\})/.exec(rest);
    if (variable) {
      push(i, i + variable[0].length, 'var');
      i += variable[0].length;
      continue;
    }
    const c = line[i];
    if (c === '?' && part !== 'query') {
      push(i, i + 1, 'query-mark');
      part = 'query';
      queryRole = 'key';
      i++;
      continue;
    }
    if (part === 'query') {
      if (c === '&' || c === '?') {
        push(i, i + 1, 'query-mark');
        queryRole = 'key';
        i++;
        continue;
      }
      if (c === '=' && queryRole === 'key') {
        push(i, i + 1, 'query-mark');
        queryRole = 'value';
        i++;
        continue;
      }
      const end = nextBreak(line, i, queryRole === 'key' ? /[&=?]/ : /[&?]/);
      push(i, end, queryRole === 'key' ? 'query-key' : 'query-value');
      i = end;
      continue;
    }
    if (c === '/') {
      push(i, i + 1, 'sep');
      part = 'path';
      i++;
      continue;
    }
    const end = nextBreak(line, i, /[/?]/);
    push(i, end, part === 'host' ? 'host' : 'segment');
    i = end;
  }
  return spans;
}

/** Index of the first char at or after `from` that is whitespace, opens a `{`-variable, or matches `stop`. */
function nextBreak(line: string, from: number, stop: RegExp): number {
  let i = from + 1;
  while (i < line.length && !/\s/.test(line[i]) && !stop.test(line[i]) && line[i] !== '{') i++;
  return i;
}

/** Where the URL starts in a `METHOD url` line (after the method and its spaces). */
export function urlStart(line: string): number {
  const m = METHOD.exec(line);
  if (!m) return 0;
  let i = m[0].length;
  while (i < line.length && /\s/.test(line[i])) i++;
  return i;
}
