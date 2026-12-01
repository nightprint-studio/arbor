/**
 * The command field outside an editor — opened in any window (Ctrl+Shift+8): watches, sequences, questions about the
 * project and its history, git in words, the manual, and the window's own actions. The window it is opened in is its
 * host: it says which project (or repository) a question is about and which actions a command can name, and it runs
 * them. A window that binds no host still has the watches, the questions and the manual.
 *
 * Rune store — private `$state`, returned getters + methods (CLAUDE.md).
 */
import type { CommandActionItem } from '$lib/ipc/bennu/commands';

export interface CommandBarHost {
  /** Who started what it starts (a watch's origin): `corvus`, `bennu`, … */
  product: string;
  /** The project or repository a question is about; empty for none. */
  root(): string;
  /** The window's actions a command can name — its palette. */
  actions(): CommandActionItem[];
  /** Runs one of them; `false` when the window has none such now. */
  run(id: string, arg?: string): boolean;
  /** Opens a file at a line, for what a question found; absent where the window cannot. */
  openFile?(file: string, line: number | null): void;
}

function createCommandBarStore() {
  let open = $state(false);
  let host = $state.raw<CommandBarHost | null>(null);
  /** The commands sent, newest first, for `ancora` and ↑ in the empty field. */
  let history = $state.raw<string[]>([]);

  return {
    get open() { return open; },
    get host() { return host; },
    get history() { return history; },
    /** The window this one is: bound once by its shell. */
    bindHost(next: CommandBarHost | null) { host = next; },
    show() { open = true; },
    close() { open = false; },
    remember(text: string) {
      const t = text.trim();
      if (t) history = [t, ...history.filter((h) => h !== t)].slice(0, 30);
    },
  };
}

export const commandBarStore = createCommandBarStore();
