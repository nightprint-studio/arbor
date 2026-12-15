/**
 * How a kind of file opens in the editor: the source alone, the source with its preview beside it,
 * or the preview alone as a full tab.
 *
 * **Per extension, not per file** — how you like to read a dictionary or a table is a property of
 * the kind, so closing `a.tsv` and opening `b.tsv` keeps the choice. It lives in the Bennu config
 * (`file_view_modes`), never in `localStorage`, so it survives a restart and travels with the profile.
 *
 * Only kinds with a preview have anything to choose; for every other file the answer is `source`.
 */

import { bennuConfigStore } from './config.svelte';
import { getBennuConfig } from '$lib/ipc/bennu/config';
import { isDelimitedFile } from '$lib/utils/delimited';
import { isDictionaryFile } from '$lib/utils/dictionary';

export type FileViewMode = 'source' | 'split' | 'preview';

function extOf(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf('.');
  return dot >= 0 ? name.slice(dot + 1).toLowerCase() : '';
}

/** Whether this file has a preview to choose. */
export function hasPreviewMode(path: string | null | undefined): boolean {
  return !!path && (isDelimitedFile(path) || isDictionaryFile(path));
}

function createFileViewModeStore() {
  // What was chosen this session, applied at once: the config write is a round trip, and a toggle
  // that waits for it feels broken. The config is what survives a restart.
  const chosen = $state<Record<string, FileViewMode>>({});
  void bennuConfigStore.load();

  const isMode = (v: unknown): v is FileViewMode => v === 'source' || v === 'split' || v === 'preview';

  return {
    /** The mode this file opens in — `source` unless its extension was set otherwise. */
    modeFor(path: string | null | undefined): FileViewMode {
      if (!path || !hasPreviewMode(path)) return 'source';
      const ext = extOf(path);
      const stored = bennuConfigStore.cfg?.file_view_modes?.[ext];
      return chosen[ext] ?? (isMode(stored) ? stored : 'source');
    },

    /** Set the mode for every file with this file's extension. */
    async setModeFor(path: string, mode: FileViewMode): Promise<void> {
      const ext = extOf(path);
      if (!ext) return;
      chosen[ext] = mode;
      // Read fresh, then patch only this key: another writer may have changed the map since.
      const current = await getBennuConfig().catch(() => null);
      const next = { ...(current?.file_view_modes ?? {}) };
      if (mode === 'source') delete next[ext];
      else next[ext] = mode;
      await bennuConfigStore.patch({ file_view_modes: next });
    },
  };
}

export const fileViewModeStore = createFileViewModeStore();
