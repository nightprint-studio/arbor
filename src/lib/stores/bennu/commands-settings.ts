/**
 * The short commands' settings — what the field opened with `Alt+Shift+K` does on its own. Kept apart from the settings
 * store like the other groups: read, written and reset together, and the mapping to and from the config is pure.
 */

import type { BennuConfig } from '$lib/ipc/bennu/config';

export interface CommandsSettings {
  /** The field opens in a Java editor. */
  enabled: boolean;
  /** Words that finish the one typed, under the field. */
  hints: boolean;
  /** With nothing typed, commands that fit the caret. */
  suggest: boolean;
  /** A `//` comment under the caret is the command, and the code takes its place. */
  comment: boolean;
  /** The code written is laid out by the formatter, in the project's style. */
  format: boolean;
  /** The pause after the last key before the command is read, in milliseconds. */
  debounceMs: number;
  /** The window's tour was seen or skipped: it no longer opens by itself. */
  tourSeen: boolean;
}

export const COMMANDS_DEFAULTS: Readonly<CommandsSettings> = { enabled: true, hints: true, suggest: true, comment: true, format: true, debounceMs: 200, tourSeen: false };

export type CommandsConfigFields = Pick<BennuConfig, 'cmd_enabled' | 'cmd_hints' | 'cmd_suggest' | 'cmd_comment' | 'cmd_format' | 'cmd_debounce_ms' | 'cmd_tour_seen'>;

/** A pause the field can live with: not every keystroke, not a second. */
export function clampDebounce(ms: number): number {
  return Number.isFinite(ms) ? Math.min(1000, Math.max(80, Math.round(ms))) : COMMANDS_DEFAULTS.debounceMs;
}

export function commandsFromConfig(cfg: Partial<CommandsConfigFields>): CommandsSettings {
  return {
    enabled: cfg.cmd_enabled ?? COMMANDS_DEFAULTS.enabled,
    hints: cfg.cmd_hints ?? COMMANDS_DEFAULTS.hints,
    suggest: cfg.cmd_suggest ?? COMMANDS_DEFAULTS.suggest,
    comment: cfg.cmd_comment ?? COMMANDS_DEFAULTS.comment,
    format: cfg.cmd_format ?? COMMANDS_DEFAULTS.format,
    debounceMs: clampDebounce(cfg.cmd_debounce_ms ?? COMMANDS_DEFAULTS.debounceMs),
    tourSeen: cfg.cmd_tour_seen ?? COMMANDS_DEFAULTS.tourSeen,
  };
}

export function commandsToConfig(s: CommandsSettings): CommandsConfigFields {
  return { cmd_enabled: s.enabled, cmd_hints: s.hints, cmd_suggest: s.suggest, cmd_comment: s.comment, cmd_format: s.format, cmd_debounce_ms: clampDebounce(s.debounceMs), cmd_tour_seen: s.tourSeen };
}
