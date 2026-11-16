/**
 * The «Short commands» window's sections: their order (which is their `Alt+digit`), the groups the nav shows them in,
 * what each one is for, and the keys its footer names.
 *
 * Grouped by what the user is doing — understanding an answer, teaching Bennu, tuning how it chooses — because that is
 * the order the work goes in: a wrong answer is read in Why, corrected from there or in Teach, and only then, if it
 * keeps happening, tuned.
 */

import type { CommandsTab } from '$lib/stores/bennu/ui.svelte';

export type SectionGroup = 'Understand' | 'Teach' | 'Tune' | 'Help';

export interface SectionInfo {
  id: CommandsTab;
  label: string;
  group: SectionGroup;
  /** One line under the section's title. */
  about: string;
  /** The keys this section answers to, for the footer: `[chord, what it does]`. */
  keys: readonly (readonly [string, string])[];
}

export const SECTIONS: readonly SectionInfo[] = [
  {
    id: 'why', label: 'Why', group: 'Understand',
    about: 'How a command was read where it was typed, which calls it could have been, and why the others were set aside.',
    keys: [['Enter', 'explain'], ['↑↓', 'candidates'], ['Enter', 'on a candidate: it was this one']],
  },
  {
    id: 'inspect', label: 'Inspect', group: 'Understand',
    about: 'Everything Bennu reads about one method — like a debugger for the commands that should reach it.',
    keys: [['Enter', 'inspect'], ['Enter', 'on a probe: its Why']],
  },
  {
    id: 'words', label: 'Words', group: 'Teach',
    about: "What each word of a command means: Bennu's dictionary, your glossaries, and what corrections taught.",
    keys: [['Ctrl+N', 'add a word'], ['Enter', 'edit'], ['Delete', 'forget']],
  },
  {
    id: 'rules', label: 'Rules', group: 'Teach',
    about: 'Sentences, one per line, with what each was read as.',
    keys: [['Ctrl+S', 'save']],
  },
  {
    id: 'templates', label: 'Templates', group: 'Teach',
    about: "The code a command is written from. Yours replace Bennu's of the same id; a family is a set of alternatives.",
    keys: [['Enter', 'open'], ['Ctrl+N', 'new'], ['Ctrl+S', 'save']],
  },
  {
    id: 'learned', label: 'Learned', group: 'Teach',
    about: 'What Bennu took from what you did with its answers. Anything here can be forgotten.',
    keys: [['↑↓', 'rows'], ['Delete', 'forget']],
  },
  {
    id: 'reasoning', label: 'Reasoning', group: 'Tune',
    about: "How candidates are ranked, when Bennu asks instead of choosing, and how well that works on the project's own calls.",
    keys: [['Ctrl+S', 'save']],
  },
  {
    id: 'settings', label: 'Settings', group: 'Tune',
    about: 'What the field opened with Alt+Shift+K does on its own.',
    keys: [['Tab', 'next'], ['Space', 'toggle']],
  },
  {
    id: 'help', label: 'How it works', group: 'Help',
    about: 'The way from a few words to code, and how to teach Bennu when it gets them wrong.',
    keys: [['F1', 'take the tour']],
  },
];

/** The sections `Alt+1…8` pick, in nav order. «How it works» has F1 instead. */
export const DIGIT_SECTIONS: readonly CommandsTab[] = SECTIONS.filter((s) => s.group !== 'Help').map((s) => s.id);

export const SECTION_GROUPS: readonly SectionGroup[] = ['Understand', 'Teach', 'Tune', 'Help'];

export function sectionInfo(id: CommandsTab): SectionInfo {
  return SECTIONS.find((s) => s.id === id) ?? SECTIONS[0];
}

/** `Alt+3`, or `null` for a section without a digit. */
export function sectionShortcut(id: CommandsTab): string | null {
  const at = DIGIT_SECTIONS.indexOf(id);
  return at < 0 ? null : `Alt+${at + 1}`;
}

/** The section an `Alt+digit` key picks, from `KeyboardEvent.code` (layout-independent: `Digit3`). */
export function sectionForDigit(code: string): CommandsTab | null {
  const m = /^(?:Digit|Numpad)([1-9])$/.exec(code);
  if (!m) return null;
  return DIGIT_SECTIONS[Number(m[1]) - 1] ?? null;
}

/** The key that focuses a section's filter: `Ctrl/Cmd+F` anywhere, `/` when not typing. */
export function isFilterKey(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>, typing: boolean): boolean {
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'f') return true;
  return !typing && !e.ctrlKey && !e.metaKey && !e.altKey && e.key === '/';
}
