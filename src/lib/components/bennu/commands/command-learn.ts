/**
 * What the short commands learn from what the user does with their answers, when *Learn from corrections* is on: an answer
 * written is followed like an accepted ghost text (origin `command`, its kind as context — `MessageService.list`,
 * `stream.filter`); one dismissed counts as passed over; a constant the user swaps for another of the same type teaches the
 * project that the word of the command means the other one.
 */

import { commandLearnWord, type CommandCode, type CommandWord } from '$lib/ipc/bennu/commands';
import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
import { flcLearnQueue } from '../flc-feedback';
import { swappedConstant, wordFor } from './command-swap';

/** What rides along with a written answer, to be told what became of it. */
export interface CommandMeta {
  origin: 'command';
  context: string;
  confidence: number;
  words: CommandWord[];
  root: string;
}

export function commandMeta(code: CommandCode, words: CommandWord[], root: string): CommandMeta {
  return { origin: 'command', context: code.learn_key || 'command', confidence: code.confidence, words, root };
}

export function isCommandMeta(meta: unknown): meta is CommandMeta {
  return typeof meta === 'object' && meta !== null && (meta as { origin?: unknown }).origin === 'command';
}

/** An answer written, and what stands in its place now that the user is done with it. */
export function learnFromSettled(meta: CommandMeta, ghost: string, after: string): void {
  if (!bennuSettingsStore.flc.learn) return;
  flcLearnQueue.push({ origin: meta.origin, context: meta.context, ghost, after });
  const swap = swappedConstant(ghost, after);
  if (!swap) return;
  const word = wordFor(meta.words, swap.from);
  const value = swap.to.slice(swap.to.lastIndexOf('.') + 1);
  if (word) void commandLearnWord(meta.root, word, value).catch(() => {});
}

/** An answer shown and dismissed without being written. */
export function learnDismissed(code: CommandCode): void {
  if (!bennuSettingsStore.flc.learn) return;
  flcLearnQueue.push({ origin: 'command', context: code.learn_key || 'command', ghost: '', after: null });
}
