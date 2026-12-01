/**
 * Bennu as the host of a short command's sequence: its palette runs a step, and a step "started a process" when a
 * run tab appeared or a build began after it — the step is then waited for, and its exit code or build result is how
 * it went.
 */

import { doWatchAction } from '$lib/ipc/watches';
import { bennuCommandsStore } from '$lib/stores/bennu/commands.svelte';
import { bennuRunStore } from '$lib/stores/bennu/run.svelte';
import { projectStore } from '$lib/stores/bennu/project.svelte';
import type { SequenceHost } from '$lib/utils/command-sequence';

interface Snapshot {
  tabs: Set<string>;
  building: boolean;
}

/** How long a step has to show it started something before it counts as one that did not. */
const START_GRACE_MS = 1500;
const POLL_MS = 200;

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

export const bennuSequenceHost: SequenceHost<Snapshot> = {
  runWindowAction: (id, arg) => bennuCommandsStore.run(id, arg),
  doAction: (action) => doWatchAction(action, 'bennu', projectStore.project?.root ?? ''),
  snapshot: () => ({ tabs: new Set(bennuRunStore.tabs.map((t) => t.id)), building: bennuRunStore.building }),
  async settle(before) {
    for (let waited = 0; waited < START_GRACE_MS; waited += POLL_MS) {
      const tab = bennuRunStore.tabs.find((t) => !before.tabs.has(t.id));
      if (tab) {
        while (!tab.finished) await pause(POLL_MS);
        return tab.exitCode === 0;
      }
      if (!before.building && bennuRunStore.building) {
        while (bennuRunStore.building) await pause(POLL_MS);
        return bennuRunStore.ok !== false;
      }
      await pause(POLL_MS);
    }
    return null;
  },
};
