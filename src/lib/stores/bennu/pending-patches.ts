/**
 * The index patches a bulk edit started, collected so its end can wait for all of them.
 *
 * A bulk edit (a rename, *Add parameter*, a quick fix that writes several files) re-indexes each
 * file it writes, fire-and-forget. The files that are OPEN were validated against the index as it
 * was — the call that passed one argument too many still says so after the declaration grew the
 * parameter, because nothing tells its editor the declaration changed. Announcing the change is
 * only right once every patch has landed: announced after half of them, the open files re-check
 * against an index that still has the old signature and keep the stale error.
 */
export interface PendingPatches {
  /** Remember a patch in flight. It must settle — a failed patch is the caller's to swallow. */
  track(patch: Promise<unknown>): void;
  /** Wait for every tracked patch, forget them, and say whether there were any. */
  drain(): Promise<boolean>;
}

export function createPendingPatches(): PendingPatches {
  let pending: Promise<unknown>[] = [];
  return {
    track(patch) {
      pending.push(patch);
    },
    async drain() {
      const these = pending;
      pending = [];
      if (!these.length) return false;
      await Promise.allSettled(these);
      return true;
    },
  };
}
