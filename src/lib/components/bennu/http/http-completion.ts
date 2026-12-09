/**
 * Completion for `.http` files: methods on the first line of a request, the common header names on a header line
 * (inserted with their colon), `@` directives at the start of a line, variables after `{{` — the dynamic ones, the
 * file's own `@name = …`, the `@for` / `@let` names and the selected environment's — and the pipe filters after
 * a `|` inside `{{ … }}`.
 */
import type { CompletionContext, CompletionResult, CompletionSource } from '@codemirror/autocomplete';
import type { HttpFilterInfo } from '$lib/ipc/hirundo';

const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS', 'TRACE'];
const HEADERS = [
  'Accept', 'Accept-Encoding', 'Accept-Language', 'Authorization', 'Cache-Control', 'Content-Type', 'Content-Length', 'Cookie', 'If-Match', 'If-None-Match',
  'Origin', 'Referer', 'SOAPAction', 'User-Agent', 'X-Api-Key', 'X-Correlation-Id', 'X-Requested-With',
];
export const DYNAMIC_VARIABLES = [
  '$uuid', '$timestamp', '$isoTimestamp', '$date', '$time', '$epochMs', '$randomInt',
  '$random.integer(1, 100)', '$random.hex(8)', '$random.string(12)',
];

/** The directives (`@word`), with what each one takes. */
export const DIRECTIVES: { name: string; detail: string; apply: string }[] = [
  { name: 'name', detail: 'the request\'s name', apply: 'name ' },
  { name: 'doc', detail: 'a line of notes', apply: 'doc ' },
  { name: 'if', detail: 'only when the condition holds', apply: 'if ' },
  { name: 'unless', detail: 'only when it does not', apply: 'unless ' },
  { name: 'for', detail: 'once per value: 1,2,3 · 1..5 · @file.csv', apply: 'for x in ' },
  { name: 'let', detail: 'a value kept for the run: @let id = $uuid', apply: 'let x = ' },
  { name: 'expect', detail: 'an assertion: status == 200', apply: 'expect ' },
  { name: 'timeout', detail: '5s · 500ms', apply: 'timeout ' },
  { name: 'retry', detail: '3 on 502,503 backoff 500ms', apply: 'retry 3 on 502,503 backoff 500ms' },
  { name: 'no-redirect', detail: 'do not follow redirects', apply: 'no-redirect' },
  { name: 'insecure', detail: 'accept any TLS certificate', apply: 'insecure' },
  { name: 'env', detail: 'run in this environment', apply: 'env ' },
  { name: 'fragment', detail: 'a named block of header lines', apply: 'fragment ' },
  { name: 'use', detail: 'add a fragment here', apply: 'use ' },
  { name: 'fn', detail: 'a function, used after a pipe: @fn name(value, other) = …', apply: 'fn ' },
];

/** The names an environment contributes; set by the HTTP store when the selection changes. */
let environmentVariables: string[] = [];
export function setEnvironmentVariables(names: string[]) {
  environmentVariables = names;
}

/** The pipe filters the engine knows; set once the engine is up. */
let filters: HttpFilterInfo[] = [];
export function setFilters(list: HttpFilterInfo[]) {
  filters = list;
}

/** What the engine says about one filter — for the hover. `undefined` until the list has arrived, or for no such filter. */
export function filterInfo(name: string): HttpFilterInfo | undefined {
  return filters.find((f) => f.name === name);
}

/** A `@fn name(a, b) = body` of the file: used as `{{ x | name(y) }}`, `a` takes `x` and `b` takes `y`. */
export interface FileFunction {
  name: string;
  params: string[];
  body: string;
}

export function fileFunctions(text: string): FileFunction[] {
  return [...text.matchAll(/^\s*@fn\s+(\w+)\(([^)]*)\)\s*=\s*(.*)$/gm)].map((m) => ({
    name: m[1],
    params: m[2].split(',').map((p) => p.trim()).filter(Boolean),
    body: m[3].trim(),
  }));
}

/** What the file defines for itself: `@x = 1`, the variable of each `@for`, the name of each `@let`. */
function definedNames(text: string): string[] {
  const own = [...text.matchAll(/^\s*@([^\s=]+)\s*=/gm)].map((m) => m[1]);
  const loops = [...text.matchAll(/^\s*@for\s+(\S+)\s+in\s/gm)].map((m) => m[1]);
  const lets = [...text.matchAll(/^\s*@let\s+(\S+)\s*=/gm)].map((m) => m[1]);
  return [...own, ...loops, ...lets];
}

export const httpCompletion: CompletionSource = (ctx: CompletionContext): CompletionResult | null => {
  const line = ctx.state.doc.lineAt(ctx.pos);
  const before = line.text.slice(0, ctx.pos - line.from);

  // A filter: `{{ name | up`
  const filter = /\{\{[^}]*\|\s*([\w]*)$/.exec(before);
  if (filter) {
    return {
      from: ctx.pos - filter[1].length,
      options: [
        ...fileFunctions(ctx.state.doc.toString()).map((f) => ({
          label: f.name,
          type: 'function',
          detail: `file function${f.params.length > 1 ? ` · ${f.params.slice(1).join(', ')}` : ''}`,
          info: `@fn ${f.name}(${f.params.join(', ')}) = ${f.body}`,
          apply: f.params.length > 1 ? `${f.name}(` : f.name,
        })),
        ...filters.map((f) => ({
          label: f.name,
          type: 'function',
          detail: `${f.group}${f.args ? ` · ${f.args}` : ''}`,
          info: f.summary,
          apply: f.args ? `${f.name}(` : f.name,
        })),
      ],
      validFor: /^\w*$/,
    };
  }

  const variable = /\{\{\s*([\w.$-]*)$/.exec(before);
  if (variable) {
    const own = definedNames(ctx.state.doc.toString());
    const names = [...new Set([...own, ...environmentVariables])];
    return {
      from: ctx.pos - variable[1].length,
      options: [
        ...names.map((label) => ({ label, type: 'variable', detail: own.includes(label) ? 'file' : 'environment', apply: `${label}}}` })),
        ...DYNAMIC_VARIABLES.map((label) => ({ label, type: 'constant', detail: 'dynamic', apply: `${label}}}` })),
      ],
      validFor: /^[\w.$()\-, ]*$/,
    };
  }

  // A directive: `@fo` at the start of a line
  const directive = /^\s*@([\w-]*)$/.exec(before);
  if (directive) {
    return {
      from: ctx.pos - directive[1].length,
      options: DIRECTIVES.map((d) => ({ label: d.name, type: 'keyword', detail: d.detail, apply: d.apply })),
      validFor: /^[\w-]*$/,
    };
  }

  const word = /^[A-Za-z-]*$/.exec(before);
  if (!word || line.number === 0) return null;
  let at = line.number - 1;
  while (at >= 1 && ctx.state.doc.line(at).text.trim() === '' && at === line.number - 1) at--;
  const previous = at >= 1 ? ctx.state.doc.line(at).text : '';
  const from = ctx.pos - before.length;
  if (line.number === 1 || /^\s*###/.test(previous)) {
    return { from, options: METHODS.map((label) => ({ label, type: 'keyword', apply: `${label} ` })), validFor: /^[A-Za-z]*$/ };
  }
  if (previous.trim() && /^(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS|TRACE|CONNECT)\s|^[A-Za-z0-9-]+\s*:/.test(previous)) {
    return { from, options: HEADERS.map((label) => ({ label, type: 'property', apply: `${label}: ` })), validFor: /^[A-Za-z-]*$/ };
  }
  return null;
};
