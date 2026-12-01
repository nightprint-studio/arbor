/**
 * The project's Java packages, for every package field — read from the backend each time a field
 * appears (folders change under the dialog's feet: a file written a minute ago made one), and the
 * packages chosen in the chooser that are not on disk yet, which exist from then on until the
 * project closes or a file is written into them.
 *
 * Rune store — private `$state`, returned getters + methods (CLAUDE.md).
 */

import { projectPackages, type ProjectPackages, type SourceRootInfo } from '$lib/ipc/bennu/packages';
import type { PackageEntry } from '$lib/components/bennu/packages/package-picker';

function createPackagesStore() {
  let loaded = $state<ProjectPackages | null>(null);
  let loadedRoot = '';
  /** Chosen in the chooser, not on disk yet — by source root, `''` for "whichever". */
  let created = $state<{ root: string; name: string }[]>([]);
  let pending: Promise<void> | null = null;

  return {
    /** The source roots; empty until loaded. */
    get roots(): SourceRootInfo[] { return loaded?.roots ?? []; },

    /** Read the packages of the project at `root` again. Concurrent calls share one request. */
    refresh(root: string): Promise<void> {
      if (!root) return Promise.resolve();
      if (root !== loadedRoot) created = [];
      if (pending) return pending;
      pending = projectPackages(root)
        .then((p) => { loaded = p; loadedRoot = root; })
        .catch(() => {})
        .finally(() => { pending = null; });
      return pending;
    },

    /**
     * The packages to offer: those under `sourceRoot` when given, else under every main source root
     * — one entry per name, its types summed across the roots that have it.
     */
    entries(sourceRoot?: string): PackageEntry[] {
      const norm = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '');
      const wanted = sourceRoot ? norm(sourceRoot) : null;
      const mainRoots = new Set((loaded?.roots ?? []).filter((r) => !r.test).map((r) => r.path));
      const byName = new Map<string, PackageEntry>();
      for (const p of loaded?.packages ?? []) {
        if (wanted ? norm(p.root) !== wanted : !mainRoots.has(p.root)) continue;
        const known = byName.get(p.name);
        byName.set(p.name, { name: p.name, classes: (known?.classes ?? 0) + p.classes });
      }
      for (const c of created) {
        if (wanted && c.root && norm(c.root) !== wanted) continue;
        if (!byName.has(c.name)) byName.set(c.name, { name: c.name, classes: 0, created: true });
      }
      return [...byName.values()].sort((a, b) => a.name.localeCompare(b.name));
    },

    /** A package chosen in the chooser that is not on disk: offered from now on. */
    addCreated(name: string, sourceRoot = '') {
      if (!created.some((c) => c.name === name && c.root === sourceRoot)) created = [...created, { root: sourceRoot, name }];
    },
  };
}

export const packagesStore = createPackagesStore();
