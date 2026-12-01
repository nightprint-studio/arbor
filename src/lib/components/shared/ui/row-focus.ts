/**
 * `focusRow` — where the focus goes after a list of editable rows changed under it.
 *
 * A row added is where the user types next; a row removed with its own × takes that button with it,
 * and the focus falls to the page — the next Tab then walks out of a dialog into whatever is behind it.
 * So after either, the focus goes to the first field of row `index` (clamped to the last row), or to
 * `fallback` (typically the add button) when no row is left.
 *
 * Waits for the DOM to settle (`tick`), so it is called right after the state change. Deliberately
 * generic: a container, a row selector, nothing about what a row holds.
 */

import { tick } from 'svelte';

const FIELD = 'input:not([type=checkbox]):not([type=radio]):not([disabled]), textarea:not([disabled]), button:not([disabled]), [tabindex="0"]';

export async function focusRow(
  container: HTMLElement | null | undefined,
  rowSelector: string,
  index: number,
  fallback?: string,
): Promise<void> {
  await tick();
  if (!container) return;
  const rows = container.querySelectorAll<HTMLElement>(rowSelector);
  if (rows.length === 0) {
    if (fallback) container.querySelector<HTMLElement>(fallback)?.focus();
    return;
  }
  rows[Math.max(0, Math.min(index, rows.length - 1))].querySelector<HTMLElement>(FIELD)?.focus();
}
