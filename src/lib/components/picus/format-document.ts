/**
 * Format the document in front — the one implementation behind the shortcut, the palette verbs, the
 * context menu and format-on-save, so they all mean exactly the same thing and say the same words.
 *
 * The formatter answers with **byte-range edits**, never a replacement text, and they are applied
 * through the editor in one transaction: the caret keeps its place, the whole format is one undo
 * step, and a statement the formatter left alone is not touched at all.
 */
import { makeU16ToByte } from '$lib/components/shared/ui/code-editor';
import { toastStore } from '$lib/feedback/stores/toasts.svelte';
import { formatDocument } from '$lib/ipc/picus/format';
import { picusEditorStore } from '$lib/stores/picus/editor.svelte';
import { picusFormatStyleStore } from '$lib/stores/picus/format-style.svelte';
import { picusProjectStore } from '$lib/stores/picus/project.svelte';
import type { FormatReport } from '$lib/types/picus-format';

/** What to format: the whole buffer, what is selected, or the statement the caret is in. */
export type FormatTarget = 'document' | 'selection' | 'statement';

/** The sentence for statements that were left exactly as written, or `''` when there were none. */
function skippedSentence(report: FormatReport): string {
  if (!report.skipped.length) return '';
  const count = (reason: string) => report.skipped.filter((s) => s.reason === reason).length;
  const parts: string[] = [];
  if (count('syntax_error')) parts.push(`${count('syntax_error')} with a syntax error`);
  if (count('verbatim')) parts.push(`${count('verbatim')} abbreviation${count('verbatim') > 1 ? 's' : ''}`);
  if (count('unverified')) parts.push(`${count('unverified')} the formatter could not verify`);
  return `Left as written: ${parts.join(', ')}.`;
}

/**
 * Format `target` of the active editor.
 *
 * `quiet` is for format-on-save: it says nothing when there was nothing to do, and a failure is
 * swallowed — formatting must never stand between the user and their save.
 *
 * Returns whether the buffer changed.
 */
export async function formatActiveDocument(target: FormatTarget, quiet = false): Promise<boolean> {
  const editor = picusEditorStore.active;
  if (!editor) {
    if (!quiet) toastStore.show('Open a script or a query tab to format it.', 'info');
    return false;
  }
  const source = editor.getValue();
  const toByte = makeU16ToByte(source);
  const sel = editor.selectionRange();

  if (target === 'selection' && sel.empty) {
    if (!quiet) toastStore.show('Select the statements to format first.', 'info');
    return false;
  }
  const selection = target === 'document'
    ? undefined
    : { start: toByte(sel.from), end: toByte(sel.to) };

  let report: FormatReport;
  try {
    report = await formatDocument(source, picusProjectStore.root ?? undefined, selection);
  } catch (err) {
    if (!quiet) toastStore.show(`Could not format: ${err}`, 'error');
    return false;
  }
  // Typed in the meantime: the edits were computed for text that is gone.
  if (editor.getValue() !== source) return false;

  if (!report.edits.length) {
    if (!quiet) {
      const left = skippedSentence(report);
      toastStore.show(left ? `Nothing to change. ${left}` : 'Already formatted', 'info');
    }
    return false;
  }
  const applied = editor.replaceByteRanges(
    report.edits.map((e) => ({ startByte: e.start, endByte: e.end, text: e.text })),
  );
  if (!applied) {
    if (!quiet) toastStore.show('This document is read-only.', 'info');
    return false;
  }
  const left = skippedSentence(report);
  if (!quiet && left) toastStore.show(left, 'info');
  return true;
}

/** Format the whole buffer ahead of a save, when the project's style asks for it. */
export async function formatBeforeSave(): Promise<void> {
  if (!picusFormatStyleStore.formatOnSave) return;
  await formatActiveDocument('document', true).catch(() => false);
}

/**
 * The verb the shortcut and the context menu share: what is selected, or — with nothing selected —
 * the whole buffer. The same convention as every IDE's "Reformat".
 */
export function formatSelectionOrDocument(): Promise<boolean> {
  const selected = picusEditorStore.active?.selectionRange().empty === false;
  return formatActiveDocument(selected ? 'selection' : 'document');
}
