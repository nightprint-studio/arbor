/**
 * A request of a `.http` file as a `curl` command, and the Spring endpoint that answers it. Pure text work:
 * the file's own `@name = value` variables are filled in, anything else (an environment's, a dynamic one) is
 * left as `{{name}}` for the reader to see what is still missing.
 */
import type { DetectedEndpoint } from '$lib/types/hirundo';
import { parseHttpBlocks, type HttpBlock } from './http-structure';

const FILE_VARIABLE = /^\s*@([^\s=]+)\s*=\s*(.*?)\s*$/;

/** The `@name = value` definitions of the text. */
export function fileVariables(lines: string[]): Map<string, string> {
  const out = new Map<string, string>();
  for (const l of lines) {
    const m = FILE_VARIABLE.exec(l);
    if (m) out.set(m[1], m[2]);
  }
  return out;
}

const fill = (s: string, vars: Map<string, string>) =>
  s.replace(/\{\{\s*([^}\s]+)\s*\}\}/g, (whole, name: string) => vars.get(name) ?? whole);

/**
 * `s` with the file's variables filled in — through other variables too (`@api = {{host}}/v1`), a few levels deep.
 * `complete` is false while a `{{…}}` is left that the file does not define.
 */
export function resolveVariables(s: string, vars: Map<string, string>): { text: string; complete: boolean } {
  let text = s;
  for (let i = 0; i < 5 && /\{\{/.test(text); i++) {
    const next = fill(text, vars);
    if (next === text) break;
    text = next;
  }
  return { text, complete: !/\{\{/.test(text) };
}

const quote = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`;

/** The URL a block sends to: the request line without its method and version, with its `?`/`&` continuation lines. */
export function requestUrl(lines: string[], block: HttpBlock): string {
  const first = lines[block.request - 1].trim().replace(/^[A-Z]+\s+/, '').replace(/\s+HTTP\/\d(\.\d)?$/, '');
  return first + block.continuation.map((n) => lines[n - 1].trim()).join('');
}

export function toCurl(text: string, block: HttpBlock): string {
  const lines = text.split(/\r?\n/);
  const vars = fileVariables(lines);
  const parts = ['curl', '-X', block.method, quote(resolveVariables(requestUrl(lines, block), vars).text)];
  if (block.headers) {
    for (let n = block.headers.from; n <= block.headers.to; n++) {
      const header = lines[n - 1].trim();
      if (header && !/^(#|\/\/)/.test(header)) parts.push('-H', quote(fill(header, vars)));
    }
  }
  if (block.body) {
    const body: string[] = [];
    for (let n = block.body.from; n <= block.body.to; n++) {
      const line = lines[n - 1];
      const fromFile = /^\s*<\s+(\S.*)$/.exec(line);
      if (fromFile) parts.push('--data-binary', quote(`@${fromFile[1].trim()}`));
      else if (!/^\s*>/.test(line)) body.push(line);
    }
    if (body.join('').trim()) parts.push('--data', quote(fill(body.join('\n'), vars)));
  }
  return parts.join(' ');
}

/** The path of a URL as written: scheme and host (or a leading `{{host}}` variable) and the query removed. */
function pathOf(url: string): string[] {
  const noQuery = url.split('?')[0];
  const noHost = noQuery.replace(/^[a-z][a-z0-9+.-]*:\/\/[^/]*/i, '').replace(/^\{\{[^}]*\}\}/, '');
  return noHost.split('/').filter(Boolean);
}

const isVariable = (segment: string) => /^\{\{.*\}\}$|^\{[^}]*\}$/.test(segment);

/** The endpoint whose method and path the request matches — a `{variable}` on either side matches any one segment. */
export function matchEndpoint(method: string, url: string, endpoints: DetectedEndpoint[]): DetectedEndpoint | null {
  const wanted = pathOf(url);
  return (
    endpoints.find((e) => {
      if (e.methods.length && !e.methods.some((m) => m.toUpperCase() === method)) return false;
      const own = e.path.split('/').filter(Boolean);
      return own.length === wanted.length && own.every((s, i) => s === wanted[i] || isVariable(s) || isVariable(wanted[i]));
    }) ?? null
  );
}

/** The block under a 1-based line, if any. */
export function blockAt(text: string, line: number): HttpBlock | null {
  return parseHttpBlocks(text).find((b) => line >= b.first && line <= b.last) ?? null;
}
