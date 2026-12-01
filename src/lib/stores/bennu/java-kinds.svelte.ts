/**
 * What kind of type each `.java` file declares — class / interface / enum / record /
 * annotation — for the icon that marks it.
 *
 * A store and not a component-local map because two places need the same answer: the project
 * tree and the editor's tab strip. They were about to hold one fetch of the class index each,
 * of the same data, refreshed on the same signal — and two copies of a cache drift the moment
 * one of them forgets to invalidate.
 *
 * Rune store — private `$state`, returned getters + methods (CLAUDE.md).
 */

import { SvelteMap } from 'svelte/reactivity';
import { bennuIndexStore } from './index.svelte';

function createJavaKindStore() {
  // Forward-slashed absolute path → kind.
  const kinds = new SvelteMap<string, string>();
  let loadedRoot: string | null = null;
  /** The read in flight, so a burst of callers costs one round-trip. */
  let inFlight: Promise<void> | null = null;
  /** Kinds announced by whoever just wrote the file (the New dialog), ahead of the index.
   *  The index only reloads when it settles, so a brand-new interface would wear a class's
   *  icon until then — and a reload that does not know the file yet must not wipe the answer. */
  const announced = new Map<string, string>();
  /** Kinds read off a file's own text when it is saved. Unlike `announced` these are NOT retired when
   *  the index knows the file: the index's class list is cached until the next full reindex, so a
   *  file created or turned into an `@interface` after that would wear a stale (or default) class
   *  icon for as long as the project stays open. */
  const observed = new Map<string, string>();

  /** The kind of the type NAMED like the file, read from its source — null when not found. */
  function declaredKind(text: string, stem: string): string | null {
    if (!stem) return null;
    const escaped = stem.replace(/[$]/g, '\\$');
    const m = new RegExp(`(?:^|[\\s;{}])(@interface|interface|enum|record|class)\\s+${escaped}(?![\\w$])`).exec(text);
    if (!m) return null;
    return m[1] === '@interface' ? 'annotation' : m[1];
  }

  return {
    /** A file is being written: when it is a `.java`, take its kind from the text, ahead of (and
     *  over) the index. Call it BEFORE the write — the file watcher can show the new row first.
     *  Anything else is ignored, so a writer need not check the extension. */
    observe(path: string, text: string): void {
      const key = path.replace(/\\/g, '/');
      if (!key.toLowerCase().endsWith('.java')) return;
      const stem = key.split('/').pop()?.replace(/\.java$/, '') ?? '';
      const kind = declaredKind(text, stem);
      if (!kind || observed.get(key) === kind) return;
      observed.set(key, kind);
      kinds.set(key, kind);
    },

    /** A file (or a folder, and every file under it) moved from `from` to `to`: what is known about
     *  it moves too. The map is keyed by path, so without this a moved `@interface` — or any
     *  non-class — wore the default class icon at its new place until the next reindex. */
    moved(from: string, to: string): void {
      const src = from.replace(/\\/g, '/');
      const dst = to.replace(/\\/g, '/');
      if (src === dst) return;
      for (const table of [kinds, announced, observed] as Map<string, string>[]) {
        for (const [key, kind] of [...table]) {
          const inside = key === src ? '' : key.startsWith(`${src}/`) ? key.slice(src.length) : null;
          if (inside === null) continue;
          table.delete(key);
          table.set(dst + inside, kind);
        }
      }
    },

    /** Record the kind of a file that was just created, before the index has seen it. */
    announce(path: string, kind: string): void {
      const key = path.replace(/\\/g, '/');
      announced.set(key, kind);
      kinds.set(key, kind);
    },

    /** The kind `path` declares. `class` when unknown — the overwhelmingly common answer,
     *  and what an un-indexed file settles to the moment the index lands. A caller wanting
     *  to distinguish "not known yet" from "a class" should ask {@link isKnown}. */
    kindOf(path: string): string {
      return kinds.get(path.replace(/\\/g, '/')) ?? 'class';
    },

    isKnown(path: string): boolean {
      return kinds.has(path.replace(/\\/g, '/'));
    },

    /** Load (or reload) the map for `root`. Repeats for the same project are a no-op unless
     *  `force` — the callers pass `force` when the index has rebuilt. */
    async load(root: string, force = false): Promise<void> {
      if (!force && loadedRoot === root && kinds.size > 0) return;
      if (inFlight) return inFlight;
      inFlight = (async () => {
        let classes;
        try {
          classes = await bennuIndexStore.classesForRoot(root);
        } catch {
          return; // index not ready — keep whatever we had rather than blanking every icon
        }
        kinds.clear();
        for (const c of classes) {
          const key = c.file.replace(/\\/g, '/');
          const stem = key.split('/').pop()?.replace(/\.java$/, '') ?? '';
          // A file may declare several types; the one NAMED like the file is the one its
          // icon should show. Otherwise keep the first seen.
          if (!kinds.has(key) || c.simple === stem) kinds.set(key, c.kind);
        }
        // The index answers for every file it knows; an announced one it does not know yet keeps
        // its announcement, and one it does know is retired.
        for (const [key, kind] of announced) {
          if (kinds.has(key)) announced.delete(key);
          else kinds.set(key, kind);
        }
        for (const [key, kind] of observed) kinds.set(key, kind);
        loadedRoot = root;
      })();
      try {
        await inFlight;
      } finally {
        inFlight = null;
      }
    },

    reset() {
      kinds.clear();
      announced.clear();
      observed.clear();
      loadedRoot = null;
      inFlight = null;
    },
  };
}

export const javaKindStore = createJavaKindStore();
