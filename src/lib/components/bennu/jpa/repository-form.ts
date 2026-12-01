/**
 * The pure half of Generate repository's form: completing a derived method's name as it is typed.
 *
 * A derived name is a subject (`findBy`, `existsBy`…) then properties joined by `And` / `Or`, each
 * optionally followed by a keyword. What is completed is the word being typed: a subject while there
 * is no `By` yet, else the property after the last `By`, `And` or `Or` — the entity's own, so the
 * name the backend checks is one that resolves.
 */

import type { SuggestResult } from '$lib/components/shared/ui/SuggestInput.svelte';

const SUBJECTS = ['findBy', 'existsBy', 'countBy', 'deleteBy', 'findFirstBy', 'findDistinctBy', 'streamBy'];

/** `customerName` → `CustomerName`. */
export function pascal(property: string): string {
  return property ? property[0].toUpperCase() + property.slice(1) : property;
}

/** What to offer for the derived name `text`, at `caret`. */
export function derivedNameSuggest(text: string, caret: number, properties: readonly string[]): SuggestResult | null {
  const before = text.slice(0, caret);
  // The last connector that starts a word: `Or` in `findByOrderDate` is the start of `Order`, not one.
  const connectors = [...before.matchAll(/(?:By|And|Or)(?=[A-Z]|$)/g)];
  const last = connectors.at(-1);
  if (!last || !connectors.some((m) => m[0] === 'By')) {
    const typed = before;
    const items = SUBJECTS.filter((s) => s.toLowerCase().startsWith(typed.toLowerCase()) && s !== typed)
      .map((s) => ({ id: s, label: s }));
    return items.length ? { from: 0, to: caret, items } : null;
  }
  const typed = before.slice((last.index ?? 0) + last[0].length);
  const from = caret - typed.length;
  const items = properties
    .map(pascal)
    .filter((p) => p.toLowerCase().startsWith(typed.toLowerCase()) && p !== typed)
    .map((p) => ({ id: p, label: p }));
  return items.length ? { from, to: caret, items: items.slice(0, 12) } : null;
}
