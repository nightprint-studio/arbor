/**
 * What the window's commands may ask of an editor, built from the editor itself.
 *
 * Every view that shows a document registers one with `picusEditorStore` — a query tab, a script file,
 * a table's DDL — so that find and replace, go to a table's structure and replace-a-match reach the
 * document in front. The same nine delegations were written out in each of them; this is the one place
 * they are, so a method added to the handle is added once.
 *
 * `readOnly` is for a document that is shown and not edited (the DDL): find, selection and copying
 * work, and the two replace methods change nothing instead of rewriting text the user cannot type in.
 */

import type { PicusEditorHandle } from '$lib/stores/picus/editor.svelte';

export function editorHandleOf(held: PicusEditorHandle, options: { readOnly?: boolean } = {}): PicusEditorHandle {
  const writable = !options.readOnly;
  return {
    focus: () => held.focus(),
    openSearch: () => held.openSearch(),
    getValue: () => held.getValue(),
    selectionRange: () => held.selectionRange(),
    selectRange: (from, to) => held.selectRange(from, to),
    selectByteRange: (a, b) => held.selectByteRange(a, b),
    replaceByteRange: (a, b, text) => { if (writable) held.replaceByteRange(a, b, text); },
    replaceByteRanges: (edits) => (writable ? held.replaceByteRanges(edits) : 0),
    wordAtCaret: () => held.wordAtCaret(),
    fold: (action) => held.fold(action),
  };
}
