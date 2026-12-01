/**
 * The short commands' link to the window: the actions a command can name (published to the backend) and the hand that
 * runs one. The window owns both — the palette's entries live there — and binds them once; the editor's command field
 * only asks to run an id.
 */

import { commandActions, type CommandActionItem } from '$lib/ipc/bennu/commands';

function createBennuCommandsStore() {
  let runner: ((id: string, arg?: string) => boolean) | null = null;
  let items: CommandActionItem[] = [];
  let sent = '';
  /** Opens the command field in the focused editor; bound by the editor extension's live views. */
  let opener: ((text?: string) => boolean) | null = null;

  return {
    /** The window's way of running an action by id, with what it acts on when the command said it: `false` when it has
     *  no such action now. */
    bindRunner(fn: (id: string, arg?: string) => boolean) { runner = fn; },
    run(id: string, arg?: string): boolean { return runner?.(id, arg) ?? false; },
    /** The actions a command can name. Kept, and sent to the backend when they change. */
    setActions(next: CommandActionItem[]) {
      items = next;
      void this.publish(false);
    },
    /** Sends the actions; `force` again even if unchanged (a backend that restarted has forgotten them). */
    async publish(force: boolean) {
      const key = JSON.stringify(items);
      if (!force && key === sent) return;
      sent = key;
      try { await commandActions(items); } catch { sent = ''; }
    },
    bindOpener(fn: ((text?: string) => boolean) | null) { opener = fn; },
    /** The palette's entry: open the field at the caret of the editor last focused — with `text` already typed in it
     *  when given (a dictated command, the last data question turned into a repository method). */
    open(text?: string): boolean { return opener?.(text) ?? false; },
  };
}

export const bennuCommandsStore = createBennuCommandsStore();
