import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import { projectStore } from './project.svelte';

/** The context needed to fetch a decompiled tab's real sources: the ORIGIN file/buffer/type the
 *  go-to was issued from (so the backend resolves the same imports), plus whether a download is
 *  offered (a stub for a third-party dependency). Keyed by the decompiled view's on-disk path. */
interface DecompiledCtx {
  originFile: string;
  originSource: string;
  name: string;
  canDownload: boolean;
}

/** Tracks the open decompiled-stub tabs and drives the "Download sources" banner: it remembers the
 *  origin context per decompiled path, reflects an in-flight download, and — on the backend's
 *  `arbor://bennu/sources-ready` — reloads the tab (stub → real source) and hides the banner. */
function createDecompiledStore() {
  const tabs = new SvelteMap<string, DecompiledCtx>();
  const downloading = new SvelteSet<string>();
  let sourcesRevision = $state(0);
  let attached = false;
  let unlisten: UnlistenFn | null = null;

  return {
    /** Record that `decompiledPath` is a decompiled view produced from `ctx`'s origin file. */
    register(decompiledPath: string, ctx: DecompiledCtx) {
      // A go-to can resolve a class to a source the project itself owns (a sibling module, a class the
      // index did not know yet). Registering it would make the editor treat it as a library view — read-only
      // for as long as the window lives — so only paths outside the project, or the backend's own
      // `/decompiled/` output, are tracked.
      const p = decompiledPath.replace(/\\/g, '/');
      if (!p.includes('/decompiled/') && !projectStore.isForeign(p)) {
        tabs.delete(decompiledPath);
        return;
      }
      tabs.set(decompiledPath, ctx);
    },
    /** The download context for the tab at `path`, if it's a tracked decompiled view. */
    ctx(path: string | null): DecompiledCtx | undefined {
      return path ? tabs.get(path) : undefined;
    },
    /** Whether a "Download sources" fetch is in flight for `path`. */
    isDownloading(path: string | null): boolean {
      return path ? downloading.has(path) : false;
    },
    /** Mark a download started for `path` (optimistic UI: disables the button). */
    markDownloading(path: string) {
      downloading.add(path);
    },
    /** Bumped whenever a `-sources.jar` lands. Anything computed FROM library source — today the
     *  parameter-name hints — reads this so it recomputes when the source appears. */
    get sourcesRevision() { return sourcesRevision; },
    /** Clear the in-flight flag for `path` (on an immediate request failure). */
    clearDownloading(path: string) {
      downloading.delete(path);
    },

    async attach(): Promise<UnlistenFn> {
      if (attached) return () => {};
      attached = true;
      unlisten = await listen<{ path: string; ok: boolean }>(
        'arbor://bennu/sources-ready',
        (e) => {
          const { path, ok } = e.payload;
          if (!path) return;
          downloading.delete(path); // spinner off either way
          if (!ok) return; // failure — a toast already explained; keep the banner for a retry
          const ctx = tabs.get(path);
          if (ctx) tabs.set(path, { ...ctx, canDownload: false }); // banner gone
          void projectStore.reload(path); // stub → real source
          // Not only this tab. A library's parameter names are read from its source, so until this
          // moment every call into that artifact — in files all over the project — had no names to
          // show. Bumping this is what makes the open editor ask again instead of waiting for the
          // next keystroke to notice.
          sourcesRevision += 1;
        },
      );
      return () => {
        unlisten?.();
        attached = false;
      };
    },
  };
}

export const decompiledStore = createDecompiledStore();
