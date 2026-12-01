/**
 * The git operation a short command asked for, waiting for its confirmation — and running once given.
 */

import { toastStore } from '$lib/feedback/stores/toasts.svelte';
import { runGitWord, type GitWordOp } from '$lib/components/bennu/commands/git-words';
import { projectStore } from './project.svelte';

function createGitWordsStore() {
  let pending = $state<GitWordOp | null>(null);
  let busy = $state(false);

  return {
    get pending() { return pending; },
    get busy() { return busy; },
    ask(op: GitWordOp) { pending = op; },
    cancel() { if (!busy) pending = null; },
    async confirm() {
      const op = pending;
      const root = projectStore.project?.root;
      if (!op || !root || busy) return;
      busy = true;
      try {
        toastStore.show(await runGitWord(op, root), 'success');
      } catch (e) {
        toastStore.show(`Git: ${e instanceof Error ? e.message : String(e)}`, 'error');
      } finally {
        busy = false;
        pending = null;
      }
    },
  };
}

export const bennuGitWordsStore = createGitWordsStore();
