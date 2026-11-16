/**
 * The window's tour: a few short steps from typing a command to teaching Bennu, each pointing at the part of the
 * window it talks about. The first three happen in the editor, so they carry a small picture instead of a target.
 */

import type { CommandsTab } from '$lib/stores/bennu/ui.svelte';

export type TourPicture = 'type' | 'ghost' | 'ask';

export interface TourStep {
  title: string;
  body: string;
  /** The section to show while the step is on screen. */
  section?: CommandsTab;
  /** The `data-tour` value of the element the step points at; a step whose target is not on screen is centred. */
  target?: string;
  picture?: TourPicture;
}

export const TOUR_STEPS: readonly TourStep[] = [
  {
    title: 'Say it in a few words',
    body: 'In a Java editor press Alt+Shift+K and type what you want, the way you would say it: «cerca ordini in stato bozza». '
      + 'There is no AI model: Bennu reads the words against your project.',
    picture: 'type',
  },
  {
    title: 'Bennu writes it as ghost text',
    body: 'The code appears at the caret with how sure Bennu is. Tab or Enter accepts it, Esc drops it.',
    picture: 'ghost',
  },
  {
    title: 'When it is not sure, it asks',
    body: 'Pick an option with 1, 2… Tick «Remember» and the same question gets the same answer next time.',
    picture: 'ask',
  },
  {
    title: 'Ask why',
    body: 'Alt+Shift+Y on a command opens this window on Why: the answer on top, the details folded below it.',
    section: 'why', target: 'why-command',
  },
  {
    title: 'Correct how a word was read',
    body: 'Open «Reading» and pick a word: say it is plural, what it means, or that it means nothing. You see the rule before it is saved.',
    section: 'why', target: 'why-reading',
  },
  {
    title: 'Or say why an answer is wrong',
    body: '«Not this one…» turns your reason into the rule that says when that call is used; «It was this one» teaches the ranking.',
    section: 'why', target: 'why-candidates',
  },
  {
    title: 'Everything taught lives here',
    body: 'Words, Rules, Templates and Learned can be read, changed and forgotten. Reasoning and Settings tune the rest.',
    section: 'words', target: 'nav',
  },
];

export interface Rect { left: number; top: number; width: number; height: number }

/**
 * Where the step's card goes: right of the target when it fits, else below, else above — kept inside `bounds` with a
 * margin. Without a target it is centred.
 */
export function placeCard(target: Rect | null, card: { width: number; height: number }, bounds: Rect, gap = 12): { left: number; top: number } {
  const margin = 12;
  const clampX = (x: number) => Math.max(bounds.left + margin, Math.min(x, bounds.left + bounds.width - card.width - margin));
  const clampY = (y: number) => Math.max(bounds.top + margin, Math.min(y, bounds.top + bounds.height - card.height - margin));
  if (!target) {
    return { left: clampX(bounds.left + (bounds.width - card.width) / 2), top: clampY(bounds.top + (bounds.height - card.height) / 2) };
  }
  const right = target.left + target.width + gap;
  if (right + card.width <= bounds.left + bounds.width - margin) return { left: right, top: clampY(target.top) };
  const below = target.top + target.height + gap;
  if (below + card.height <= bounds.top + bounds.height - margin) return { left: clampX(target.left), top: below };
  return { left: clampX(target.left), top: clampY(target.top - card.height - gap) };
}
