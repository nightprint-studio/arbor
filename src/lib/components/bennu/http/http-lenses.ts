/**
 * The grey rows above things in a `.http` file, in the editor's own lens vocabulary: `▶ Run` over a request,
 * what it answered the last time, and "N usages" over a `@variable` or a named request (`# @name login`).
 * Pure text in, lenses out — the editor decides what a press does.
 */
import type { UsageHit } from '$lib/ipc/bennu/nav';
import type { DetectedEndpoint } from '$lib/types/hirundo';
import { matchEndpoint, requestUrl } from './http-curl';
import { parseHttpBlocks } from './http-structure';

export type HttpLensPress =
  | { kind: 'run'; line: number }
  | { kind: 'curl'; line: number }
  | { kind: 'endpoint'; file: string; line: number }
  | { kind: 'usages'; name: string; hits: UsageHit[]; at: number };

export interface HttpLens {
  /** Byte offset of the line the row is drawn above. */
  start: number;
  title: string;
  tone?: 'muted' | 'accent';
  press: HttpLensPress | null;
}

const encoder = new TextEncoder();
const VARIABLE_DEF = /^\s*@([^\s=]+)\s*=/;
const NAME_DEF = /^\s*(?:(?:#|\/\/)\s*)?@name\s+(\S+)/;

/** Byte offset of the start of every line (index 0 is line 1). */
export function lineByteOffsets(lines: string[]): number[] {
  const out: number[] = [];
  let at = 0;
  for (const l of lines) {
    out.push(at);
    at += encoder.encode(l).length + 1;
  }
  return out;
}

const escapeRegex = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Every `{{name}}` / `{{name.…}}` in the text, other than on the line that defines it. */
export function usagesOf(lines: string[], offsets: number[], file: string, name: string, definedAt: number): UsageHit[] {
  const pattern = new RegExp(`\\{\\{\\s*${escapeRegex(name)}(?=[\\s.}])`, 'g');
  const hits: UsageHit[] = [];
  lines.forEach((line, i) => {
    if (i + 1 === definedAt) return;
    for (const m of line.matchAll(pattern)) {
      const nameFrom = m.index + m[0].length - name.length;
      const start = offsets[i] + encoder.encode(line.slice(0, nameFrom)).length;
      hits.push({ file, start, end: start + encoder.encode(name).length, line: i + 1, col: nameFrom + 1, preview: line.trim() });
    }
  });
  return hits;
}

/** What the last run of a request answered, as the muted row says it; `null` when it was never run. */
export type LastAnswer = (title: string) => string | null;

/** Which rows are drawn — the user's choice, all on by default. */
export interface HttpLensOptions {
  run: boolean;
  curl: boolean;
  controller: boolean;
  usages: boolean;
  answer: boolean;
}

const ALL_LENSES: HttpLensOptions = { run: true, curl: true, controller: true, usages: true, answer: true };

export function httpLenses(
  text: string,
  file: string,
  lastAnswer: LastAnswer,
  endpoints: DetectedEndpoint[] = [],
  show: HttpLensOptions = ALL_LENSES,
): HttpLens[] {
  const lines = text.split(/\r?\n/);
  const offsets = lineByteOffsets(lines);
  const out: HttpLens[] = [];

  lines.forEach((line, i) => {
    const name = VARIABLE_DEF.exec(line)?.[1] ?? NAME_DEF.exec(line)?.[1];
    if (!name || !show.usages) return;
    const hits = usagesOf(lines, offsets, file, name, i + 1);
    out.push({
      start: offsets[i],
      title: hits.length === 0 ? 'no usages' : `${hits.length} usage${hits.length === 1 ? '' : 's'}`,
      press: hits.length ? { kind: 'usages', name, hits, at: offsets[i] } : null,
    });
  });

  for (const b of parseHttpBlocks(text)) {
    const start = offsets[(b.separator ?? b.request) - 1];
    if (show.run) out.push({ start, title: '▶ Run', tone: 'accent', press: { kind: 'run', line: b.request } });
    if (show.curl) out.push({ start, title: 'cURL', tone: 'muted', press: { kind: 'curl', line: b.request } });
    const target = show.controller && endpoints.length ? matchEndpoint(b.method, requestUrl(lines, b), endpoints) : null;
    if (target) {
      out.push({ start, title: `⇢ ${target.controller}.${target.handler}`, tone: 'muted', press: { kind: 'endpoint', file: target.file, line: target.line } });
    }
    const answer = show.answer ? lastAnswer(b.title || lines[b.request - 1].trim()) : null;
    if (answer) out.push({ start, title: answer, tone: 'muted', press: null });
  }
  return out.sort((a, b) => a.start - b.start);
}
