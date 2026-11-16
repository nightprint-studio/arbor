/**
 * The Inspect tab's pure part: a declaration as a signature, what the name's verb reads as, the values seen paired with
 * their slots, files relative to the project, and the probes' verdicts as tones.
 */

import type { CommandInspection } from '$lib/ipc/bennu/commands';

type Slot = CommandInspection['slots'][number];
type Probe = CommandInspection['probes'][number];

/** `(String stato, int page) → List<Message>`. */
export function signature([params, ret]: readonly [string, string]): string {
  return `(${params}) → ${ret || 'void'}`;
}

const ACTIONS: Record<string, string> = {
  find: 'finds', count: 'counts', exists: 'checks it exists', delete: 'deletes', save: 'saves', convert: 'converts',
};

/** What the method's name says it does, or why a command must say its words. */
export function actionLabel(action: string | null): string {
  if (!action) return 'no verb: its words must be said';
  return ACTIONS[action] ?? action;
}

export const SLOT_TONE: Record<Slot['kind'], 'accent' | 'info' | 'success' | 'warning' | 'neutral'> = {
  value: 'accent', text: 'info', flag: 'success', builder: 'warning', page: 'neutral', other: 'neutral',
};

export const PROBE_TONE: Record<Probe['result'], 'success' | 'info' | 'neutral' | 'error'> = {
  right: 'success', asked: 'info', silent: 'neutral', wrong: 'error',
};

/** The values seen for each slot, by position, leaving out the slots nothing was seen for. */
export function valuesBySlot(slots: readonly Pick<Slot, 'name'>[], seen: readonly (readonly string[])[]): { slot: string; values: string[] }[] {
  return seen
    .map((values, i) => ({ slot: slots[i]?.name ?? `#${i + 1}`, values: [...new Set(values)] }))
    .filter((s) => s.values.length > 0);
}

/** A path as the project knows it: relative to the root when it is under it, with forward slashes. */
export function relativeFile(root: string, path: string): string {
  const p = path.replace(/\\/g, '/');
  const r = root.replace(/\\/g, '/').replace(/\/+$/, '');
  return r && p.startsWith(`${r}/`) ? p.slice(r.length + 1) : p;
}

/** The share of answers kept, or that too few were seen to say. */
export function keptLabel(kept: number | null): string {
  return kept === null ? 'not enough seen' : `${Math.round(kept * 100)}%`;
}

/** `Type.method` → the part a chip shows first; the whole name stays in the tooltip. */
export function splitName(name: string): { type: string; method: string } {
  const at = name.lastIndexOf('.');
  return at < 0 ? { type: '', method: name } : { type: name.slice(0, at), method: name.slice(at + 1) };
}

/** A construct of the catalog recognised in a method's body, in words: `absent.throw` → «fails when missing». */
const DOES: Record<string, string> = {
  'absent.throw': 'fails when missing', 'absent.throw.plain': 'fails when missing',
  'guard.null': 'checks for null', 'guard.empty': 'checks for empty', 'guard.blank': 'checks for blank',
  'flow.throw': 'throws', 'flow.throw.plain': 'throws', 'flow.pages': 'goes through pages', 'flow.batch': 'works in batches',
  'flow.retry.call': 'retries', 'list.count': 'counts', 'list.map': 'maps',
  'stream.close.list': 'collects to a list', 'stream.close.collect': 'collects to a list',
  'stream.filter': 'filters', 'stream.group': 'groups', 'stream.countby': 'counts by', 'stream.index': 'indexes',
  'stream.sum': 'sums', 'stream.sum.decimal': 'sums', 'stream.average': 'averages', 'stream.first': 'takes the first',
  'stream.max': 'takes the max', 'stream.min': 'takes the min', 'stream.distinct': 'removes duplicates', 'stream.top': 'takes the top',
  'stream.sorted': 'sorts', 'sort.in_place': 'sorts', 'sort.stream': 'sorts',
};

/** What a method does, in words, each said once. */
export function doesLabels(ids: readonly string[]): string[] {
  const out: string[] = [];
  for (const id of ids) {
    const label = DOES[id] ?? id;
    if (!out.includes(label)) out.push(label);
  }
  return out;
}
