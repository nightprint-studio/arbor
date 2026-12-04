/**
 * Hover on a `{{variable}}` of a `.http` file: where it comes from and, when the file defines it, what it is.
 * An environment's values are not read by the editor, so for those the card names the environment instead.
 */
import { makeByteToU16 } from '$lib/components/shared/ui/code-editor';
import { bennuHttp } from '$lib/stores/bennu/http.svelte';
import { makeHoverSource } from '../bennu-hover';
import { fileVariables } from './http-curl';

const DYNAMIC: Record<string, string> = {
  $uuid: 'A new random UUID on each send.',
  $timestamp: 'Seconds since the epoch, on each send.',
  $isoTimestamp: 'The current time, ISO 8601, on each send.',
  $randomInt: 'A random integer, on each send.',
};

const SECRET = /token|secret|password|passwd|api[-_]?key|authorization/i;

export interface VariableInfo {
  signature: string;
  kind: string;
  doc: string | null;
}

/** What the `{{…}}` around `pos` (a character offset) means, or `null` when `pos` is not inside one. */
export function describeVariable(text: string, pos: number, envNames: string[], env: string | null): VariableInfo | null {
  const lineStart = text.lastIndexOf('\n', pos - 1) + 1;
  const lineEnd = text.indexOf('\n', pos) < 0 ? text.length : text.indexOf('\n', pos);
  const line = text.slice(lineStart, lineEnd);
  const at = pos - lineStart;
  for (const m of line.matchAll(/\{\{\s*([^}\s]+)\s*\}\}/g)) {
    if (at < m.index || at > m.index + m[0].length) continue;
    return describe(text, m[1], envNames, env);
  }
  return null;
}

function describe(text: string, written: string, envNames: string[], env: string | null): VariableInfo {
  const name = written.split('.')[0];
  const dynamic = DYNAMIC[name] ?? (name.startsWith('$random') ? 'A random value, on each send.' : undefined);
  if (dynamic) return { signature: `{{${written}}}`, kind: 'dynamic variable', doc: dynamic };
  const lines = text.split(/\r?\n/);
  const value = fileVariables(lines).get(name);
  if (value !== undefined) {
    return { signature: `${name} = ${SECRET.test(name) ? '••••••' : value}`, kind: 'file variable', doc: null };
  }
  if (lines.some((l) => new RegExp(`^\\s*(?:#|//)\\s*@name\\s+${name.replace(/[$]/g, '\\$&')}\\s*$`).test(l))) {
    return { signature: `{{${written}}}`, kind: 'response of a request', doc: `Read from the answer of the request named «${name}», which must have run first.` };
  }
  if (envNames.includes(name)) {
    return { signature: name, kind: 'environment variable', doc: env ? `Defined by the environment «${env}».` : 'Defined by the selected environment.' };
  }
  return { signature: name, kind: 'undefined variable', doc: 'Not defined in this file nor in the selected environment: the request cannot be sent.' };
}

export const httpHoverSource = makeHoverSource(async (_file, src, byteOffset) => {
  const pos = makeByteToU16(src)(byteOffset);
  const env = bennuHttp.env;
  const names = bennuHttp.envs.find((e) => e.name === env)?.vars ?? [];
  const info = describeVariable(src, pos, names, env);
  return info ? { signature: info.signature, kind: info.kind, container: null, doc: info.doc } : null;
});
