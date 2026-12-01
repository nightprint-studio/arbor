/**
 * Watches ("avvisami quando finisce la clean install"), as any window shows them: the list, kept in step with
 * the shell through `arbor://watches-changed`, whether the list is open, and the verbs (add, cancel).
 *
 * Product-neutral: the shell owns the list and what fires it; a window only asks.
 */

import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { addWatch, listWatches, removeWatch, WATCHES_CHANGED, type Watch, type WatchPlan } from '$lib/ipc/watches';

function createWatchesStore() {
  let watches = $state<Watch[]>([]);
  let open = $state(false);
  let unlisten: UnlistenFn | null = null;

  async function load() {
    try {
      watches = await listWatches();
    } catch {
      watches = [];
    }
  }

  return {
    get watches() { return watches; },
    get open() { return open; },
    /** Load the list and follow its changes — once per window. */
    async start() {
      if (unlisten) return;
      unlisten = await listen<Watch[]>(WATCHES_CHANGED, (e) => { watches = e.payload; });
      await load();
    },
    stop() { unlisten?.(); unlisten = null; },
    show() { open = true; void load(); },
    hide() { open = false; },
    add(plan: WatchPlan, origin: string, root: string) { return addWatch(plan, origin, root); },
    async cancel(id: string) { await removeWatch(id); },
  };
}

export const watchesStore = createWatchesStore();
