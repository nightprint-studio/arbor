/**
 * The «From your project» templates' pure part: the call's name, its text with the slots named, the filter over it, and
 * the command a Try starts from.
 *
 * A call becomes a template when the project makes it on a field, with values as arguments (constants, texts, a builder
 * of them); the backend mines them, most written first. In the text `⦃r⦄` is the receiver and each `⦃n⦄` (or `⦃0⦄`,
 * `⦃1⦄`…) a slot, in the order of `slots`.
 */

import type { CommandProjectTemplate } from '$lib/ipc/bennu/commands';

/** What the explanation of the group says, wherever it is shown. */
export const MINED_ABOUT = 'A call becomes a template when the project makes it on a field, with values as arguments '
  + '(constants, texts, a builder of them). Calls with variables as arguments are not templates.';

/** How many rows are drawn before «Show more»: a big project gives thousands. */
export const MINED_PAGE = 200;

const simple = (name: string) => name.split('.').pop() || name;

/** `OrderService.search`. */
export function minedLabel(t: Pick<CommandProjectTemplate, 'receiver' | 'method'>): string {
  return `${simple(t.receiver)}.${t.method}`;
}

/** The field a receiver is usually held in: `OrderService` → `orderService`. */
export function receiverField(receiver: string): string {
  const s = simple(receiver);
  return s.charAt(0).toLowerCase() + s.slice(1);
}

export type TextPart = { kind: 'text'; text: string } | { kind: 'slot'; name: string; type: string };

/** The text in pieces: plain text, and each slot by its name — `⦃r⦄` becomes the receiver's field. */
export function textParts(t: Pick<CommandProjectTemplate, 'text' | 'slots' | 'receiver'>): TextPart[] {
  const out: TextPart[] = [];
  let next = 0;
  const push = (text: string) => {
    if (!text) return;
    const last = out[out.length - 1];
    if (last?.kind === 'text') last.text += text;
    else out.push({ kind: 'text', text });
  };
  for (const piece of t.text.split(/(⦃[^⦄]*⦄)/)) {
    const m = /^⦃([^⦄]*)⦄$/.exec(piece);
    if (!m) { push(piece); continue; }
    if (m[1] === 'r') { push(receiverField(t.receiver)); continue; }
    const at = /^\d+$/.test(m[1]) ? Number(m[1]) : next++;
    const [name, type] = t.slots[at] ?? [`#${at + 1}`, ''];
    out.push({ kind: 'slot', name, type });
  }
  return out;
}

/** Whether the row holds the query in its receiver, method, text or any value seen (code or tests). */
export function minedMatches(t: CommandProjectTemplate, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  const fields = [t.receiver, t.method, t.text, ...t.seen.flat(), ...t.seen_in_tests.flat()];
  return fields.some((f) => f.toLowerCase().includes(q));
}

/** `findByState` → `find by state`. */
export function methodWords(method: string): string {
  return method.replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/_/g, ' ').toLowerCase().trim();
}

/** A command to try the template with: the method's words and the first value the project passes, if any. */
export function tryCommandFor(t: Pick<CommandProjectTemplate, 'method' | 'seen' | 'seen_in_tests'>): string {
  const value = t.seen.flat().find(Boolean) ?? t.seen_in_tests.flat().find(Boolean);
  const words = methodWords(t.method);
  if (!value) return words;
  const bare = value.replace(/^["']|["']$/g, '').split('.').pop() ?? value;
  return `${words} ${bare}`;
}

/** `18× in 7 files`. */
export function usageLabel(t: Pick<CommandProjectTemplate, 'count' | 'file_count'>): string {
  return `${t.count}× in ${t.file_count} file${t.file_count === 1 ? '' : 's'}`;
}
