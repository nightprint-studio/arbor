/**
 * Hover in a `.http` file: on a `{{variable}}` where it comes from and what it is; on a pipe filter, a dynamic
 * variable, a `:type` or an operator inside `{{ … }}` what it does and what it takes; on an `@directive` what it
 * is for. An environment's values are not read by the editor, so for those the card names the environment.
 */
import { makeByteToU16 } from '$lib/components/shared/ui/code-editor';
import { bennuHttp } from '$lib/stores/bennu/http.svelte';
import { makeHoverSource } from '../bennu-hover';
import { fileVariables } from './http-curl';
import { fileFunctions, filterInfo } from './http-completion';

const DYNAMIC: Record<string, { signature: string; doc: string }> = {
  $uuid: { signature: '$uuid', doc: 'A random UUID. One value per send: used twice in a request it is the same; keep one across passes with @let.' },
  $timestamp: { signature: '$timestamp', doc: 'Seconds since the epoch, taken when the request is sent.' },
  $isoTimestamp: { signature: '$isoTimestamp', doc: 'The current time, ISO 8601 (2026-01-31T10:00:00Z).' },
  $date: { signature: '$date', doc: 'Today, yyyy-mm-dd.' },
  $time: { signature: '$time', doc: 'The time now, hh:mm:ss (UTC).' },
  $epochMs: { signature: '$epochMs', doc: 'Milliseconds since the epoch.' },
  $randomInt: { signature: '$randomInt', doc: 'A random integer from 0 to 999.' },
  '$random.uuid': { signature: '$random.uuid', doc: 'A random UUID.' },
  '$random.integer': { signature: '$random.integer(min, max)', doc: 'A random integer between min and max, both included.' },
  '$random.hex': { signature: '$random.hex(length)', doc: 'Random hexadecimal digits, `length` of them (1 to 256).' },
  '$random.string': { signature: '$random.string(length)', doc: 'Random letters and digits, `length` of them (1 to 256).' },
};

const DIRECTIVES: Record<string, { signature: string; doc: string }> = {
  name: { signature: '@name request-name', doc: 'Names the request. Later requests read its answer as {{request-name.response.body.field}}.' },
  doc: { signature: '@doc text', doc: 'A line of notes about the request.' },
  if: { signature: '@if condition', doc: 'Above a request: send it only when the condition holds. Above a query or header line: that line only counts when it holds. Compare with == != < <= > >=, contains, startswith, endswith; combine with and, or, not.' },
  unless: { signature: '@unless condition', doc: 'The opposite of @if: send only when the condition does not hold.' },
  for: { signature: '@for name in values', doc: 'Send the request once per value. Values: 1,2,3 · a range 1..5 · @file.csv (one per line, beside the .http file) · {{list}}. Several @for lines multiply. At most 500 passes.' },
  let: { signature: '@let name = expression', doc: 'A value computed once per pass and available as {{name}}. A map or list may be written over several lines.' },
  expect: { signature: '@expect assertion', doc: 'An assertion on the answer: status == 201, header.x contains y, body.id exists, time < 500ms. `status 201` is short for `status == 201`.' },
  timeout: { signature: '@timeout duration', doc: 'How long the request may take: 5s, 500ms, 2m.' },
  retry: { signature: '@retry times [on status,…] [backoff duration]', doc: 'Try again up to `times` more times when the answer has one of those statuses (any 5xx or a failed connection when none is given), waiting backoff, then twice that, and so on.' },
  'no-redirect': { signature: '@no-redirect', doc: 'Do not follow redirects: the 3xx answer is the answer.' },
  insecure: { signature: '@insecure', doc: 'Accept any TLS certificate for this request.' },
  env: { signature: '@env name', doc: 'Run in that environment whatever the HTTP panel has selected.' },
  fragment: { signature: '@fragment name', doc: 'The header lines of this block are defined once under that name; add them to a request with @use.' },
  use: { signature: '@use name', doc: 'Add the lines and directives of the fragment with that name here.' },
  fn: { signature: '@fn name(value, other) = expression', doc: 'A function of your own, called after a pipe: {{ x | name(y) }} runs the expression with value = x and other = y. Define it anywhere in the file.' },
};

const OPERATORS: Record<string, { signature: string; doc: string }> = {
  '|': { signature: 'value | filter(args)', doc: 'Pipe: the value so far goes through the filter, like a shell pipe. Filters chain.' },
  '~': { signature: 'a ~ b', doc: 'Joins values and text: host ~ "/api/" ~ version.' },
  '??': { signature: 'x ?? default', doc: 'The default to use when x has no value or is empty.' },
  '?': { signature: 'x?', doc: 'Optional: when x has no value, the whole query parameter, header or JSON property holding it is left out.' },
};

const TYPES: Record<string, string> = {
  string: 'Any text.',
  text: 'Any text.',
  int: 'A whole number.',
  integer: 'A whole number.',
  number: 'A number, decimals allowed.',
  float: 'A number, decimals allowed.',
  bool: 'true or false.',
  boolean: 'true or false.',
  date: 'A date, yyyy-mm-dd.',
  datetime: 'A timestamp, yyyy-mm-ddThh:mm:ssZ.',
  uuid: 'A UUID.',
};

const SECRET = /token|secret|password|passwd|api[-_]?key|authorization/i;

export interface VariableInfo {
  signature: string;
  kind: string;
  doc: string | null;
}

/** What is under `pos` (a character offset): a directive, or something inside a `{{ … }}`; `null` for anything else. */
export function describeVariable(text: string, pos: number, envNames: string[], env: string | null): VariableInfo | null {
  const lineStart = text.lastIndexOf('\n', pos - 1) + 1;
  const lineEnd = text.indexOf('\n', pos) < 0 ? text.length : text.indexOf('\n', pos);
  const line = text.slice(lineStart, lineEnd);
  const at = pos - lineStart;

  const directive = /^(\s*)@([\w-]+)/.exec(line);
  if (directive && at >= directive[1].length && at <= directive[1].length + 1 + directive[2].length) {
    const found = DIRECTIVES[directive[2]];
    if (found) return { signature: found.signature, kind: 'directive', doc: found.doc };
  }

  for (const m of line.matchAll(/\{\{(.*?)\}\}/g)) {
    if (at < m.index + 2 || at > m.index + m[0].length - 2) continue;
    return describeInExpression(text, m[1], at - (m.index + 2), envNames, env);
  }
  return null;
}

const TOKEN = /[$\w][\w$.\-]*(?:\[\d+\][\w$.\-]*)*|\?\?|[|~?]/g;

/** The word or operator of `expression` at `offset`, and what stands before it. */
function describeInExpression(text: string, expression: string, offset: number, envNames: string[], env: string | null): VariableInfo | null {
  const tokens = [...expression.matchAll(TOKEN)];
  const hit = tokens.find((t) => t.index <= offset && offset < t.index + t[0].length) ?? tokens.find((t) => t.index + t[0].length === offset);
  if (!hit) return null;
  const word = hit[0];

  const operator = OPERATORS[word];
  if (operator) return { signature: operator.signature, kind: 'operator', doc: operator.doc };
  if (/^-?\d/.test(word)) return null;

  const before = expression.slice(0, hit.index).trimEnd();
  if (before.endsWith('|')) return describeFilter(text, word);
  if (before.endsWith(':') && TYPES[word]) return { signature: `:${word}`, kind: 'type', doc: `${TYPES[word]} A value of another shape is reported, instead of failing on the server.` };
  return describeName(text, word, envNames, env);
}

function describeFilter(text: string, name: string): VariableInfo {
  const found = filterInfo(name);
  const own = found ? undefined : fileFunctions(text).find((f) => f.name === name);
  if (own) {
    return { signature: `${own.name}(${own.params.slice(1).join(', ')})`, kind: 'file function', doc: `The value on the left of the pipe is ${own.params[0]}. Runs: ${own.body}` };
  }
  if (!found) return { signature: name, kind: 'unknown filter', doc: 'Not a filter: completion after the `|` lists them all.' };
  return { signature: `${found.name}${found.args ? `(${found.args})` : ''}`, kind: `filter · ${found.group}`, doc: found.summary };
}

function describeName(text: string, written: string, envNames: string[], env: string | null): VariableInfo {
  const name = written.split('.')[0];
  const dynamic = DYNAMIC[written] ?? DYNAMIC[name] ?? DYNAMIC[written.replace(/\(.*$/, '')];
  if (dynamic) return { signature: dynamic.signature, kind: 'dynamic variable', doc: dynamic.doc };
  const lines = text.split(/\r?\n/);
  const value = fileVariables(lines).get(name);
  if (value !== undefined) {
    return { signature: `${name} = ${SECRET.test(name) ? '••••••' : value}`, kind: 'file variable', doc: null };
  }
  const escaped = name.replace(/[$]/g, '\\$&');
  if (lines.some((l) => new RegExp(`^\\s*(?:(?:#|//)\\s*)?@name\\s+${escaped}\\s*$`).test(l))) {
    return { signature: `{{${written}}}`, kind: 'response of a request', doc: `Read from the answer of the request named «${name}», which must have run first.` };
  }
  if (lines.some((l) => new RegExp(`^\\s*@(?:let\\s+${escaped}\\s*=|for\\s+${escaped}\\s+in\\s)`).test(l))) {
    return { signature: name, kind: 'run variable', doc: 'Set by an @let or @for of the request.' };
  }
  if (envNames.includes(name)) {
    return { signature: name, kind: 'environment variable', doc: env ? `Defined by the environment «${env}».` : 'Defined by the selected environment.' };
  }
  return { signature: name, kind: 'undefined variable', doc: 'Not defined in this file nor in the selected environment: the request cannot be sent, unless it is written as optional (name?) or with a default (name ?? value).' };
}

export const httpHoverSource = makeHoverSource(async (_file, src, byteOffset) => {
  const pos = makeByteToU16(src)(byteOffset);
  const env = bennuHttp.env;
  const names = bennuHttp.envs.find((e) => e.name === env)?.vars ?? [];
  const info = describeVariable(src, pos, names, env);
  return info ? { signature: info.signature, kind: info.kind, container: null, doc: info.doc } : null;
});
