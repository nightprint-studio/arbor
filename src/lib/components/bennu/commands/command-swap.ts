/**
 * A correction read from an answer of a short command: which constant the user swapped for another, and which word of the
 * command had given it. Pure, so it can be tested.
 */

import type { CommandWord } from '$lib/ipc/bennu/commands';

const CONSTANT = /\b([A-Z][A-Za-z0-9_]*)\.([A-Z][A-Z0-9_]*)\b/g;

function constants(text: string): string[] {
  return [...text.matchAll(CONSTANT)].map((m) => `${m[1]}.${m[2]}`);
}

/** The one constant the user swapped for another of the same owner (`MessageStatus.DRAFT` → `MessageStatus.SENT`), else `null`. */
export function swappedConstant(ghost: string, after: string): { from: string; to: string } | null {
  const before = constants(ghost);
  const now = constants(after);
  const gone = before.filter((c) => !now.includes(c));
  const came = now.filter((c) => !before.includes(c));
  if (gone.length !== 1 || came.length !== 1) return null;
  const owner = (c: string) => c.slice(0, c.lastIndexOf('.'));
  return owner(gone[0]) === owner(came[0]) ? { from: gone[0], to: came[0] } : null;
}

/** The word of the command that gave `constant` (the reading notes each value word with the constant it became). */
export function wordFor(words: CommandWord[], constant: string): string | null {
  return words.find((w) => w.role === 'value' && w.note === constant)?.text ?? null;
}
