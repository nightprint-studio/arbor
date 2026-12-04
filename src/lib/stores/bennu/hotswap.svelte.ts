/**
 * The hot-swap state of the debug session in front: what is recompiled and what the VM would take.
 *
 * Polled while a session is live, because the thing that changes it is a build that finished somewhere
 * else — there is no event for "a class file was written". Three seconds is quick enough to feel live
 * and slow enough that the scan (a stat per class file) is never the busiest thing the backend does.
 */
import { hotswapApply, hotswapStatus } from '$lib/ipc/bennu/debug';
import type { HotswapResultDto, HotswapStatusDto } from '$lib/types/bennu/debug';

const POLL_MS = 3000;

function createBennuHotswapStore() {
  let status = $state<HotswapStatusDto | null>(null);
  let busy = $state(false);
  let timer: ReturnType<typeof setInterval> | null = null;
  let tracked: string | null = null;

  /** Follow this session (or none). Idempotent for the id already followed. */
  function follow(sessionId: string | null): void {
    if (sessionId === tracked) return;
    tracked = sessionId;
    status = null;
    if (timer) clearInterval(timer);
    timer = null;
    if (!sessionId) return;
    void refresh();
    timer = setInterval(() => void refresh(), POLL_MS);
  }

  async function refresh(): Promise<void> {
    const id = tracked;
    if (!id || busy) return;
    try {
      const next = await hotswapStatus(id);
      if (tracked === id) status = next;
    } catch {
      // The session ended under us: stop asking rather than error every few seconds.
      if (tracked === id) follow(null);
    }
  }

  return {
    get status() { return status; },
    get busy() { return busy; },
    /** Changes the VM would take now. */
    get ready() { return status?.changes.filter((c) => c.state === 'ready').length ?? 0; },
    /** Changes the VM will refuse, and why. */
    get blocked() { return status?.changes.filter((c) => c.state === 'blocked').length ?? 0; },

    track: follow,

    refresh,

    /** Swap what can be swapped. Resolves with what happened, or `null` when nothing is followed. */
    async apply(): Promise<HotswapResultDto | null> {
      const id = tracked;
      if (!id || busy) return null;
      busy = true;
      try {
        const result = await hotswapApply(id);
        if (tracked === id) status = result.status;
        return result;
      } finally {
        busy = false;
      }
    },
  };
}

export const bennuHotswapStore = createBennuHotswapStore();
