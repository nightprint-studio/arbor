/**
 * Which disk-conflicts the user chose "Not now" for.
 *
 * The conflict itself lives in the project store (it is a fact about the file, and clearing
 * it would re-arm autosave into an overwrite). *Deferring* the modal is presentation state,
 * but two places need it: the modal (to stop re-offering) and the editor banner (to bring the
 * modal back). Hence one tiny shared store instead of component-local state.
 */
function createExternalChangeStore() {
  let deferred = $state<Set<string>>(new Set());

  return {
    isDeferred(path: string): boolean { return deferred.has(path); },
    defer(path: string) { deferred = new Set([...deferred, path]); },
    /** Offer the modal again for `path` — the banner's "Resolve…". */
    reopen(path: string) {
      if (!deferred.has(path)) return;
      deferred = new Set([...deferred].filter((p) => p !== path));
    },
    /** Drop deferrals for paths that are no longer conflicted. */
    retainOnly(live: Set<string>) {
      if ([...deferred].every((p) => live.has(p))) return;
      deferred = new Set([...deferred].filter((p) => live.has(p)));
    },
  };
}

export const externalChangeStore = createExternalChangeStore();
