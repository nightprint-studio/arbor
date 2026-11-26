/**
 * Bennu navigation history — the reactive face of {@link NavHistory}.
 *
 * All the rules (what is a stop, merging, truncation, mapping through edits, forgetting files that
 * are gone) live in the pure, unit-tested `nav-ring.ts`. This file only makes them observable: a
 * `version` rune bumped after every mutation, which the getters read so the palette entries and the
 * Recent Locations popup update.
 *
 * One history PER PROJECT: Back and Forward never leave the project in front. Each project keeps its
 * own while another is active, so a fast switch away and back finds it as it was — a stop of project A
 * is never a destination in project B.
 *
 * Rune store (CLAUDE.md): private `$state`, exposed via getters + methods. Back / Forward are
 * saved with the project's session in `workspace.toml` (the project store folds {@link snapshot} into
 * its debounced write and {@link seed}s from it when the project is opened), so they outlive the
 * window and a project dropped from memory. Recent Locations and the edit history are not saved.
 *
 * Mutators bump `version` inside `untrack`: some callers run inside an `$effect` (a programmatic
 * scroll fires CodeMirror's update listener synchronously), and a tracked read-modify-write there
 * re-runs the effect for ever (`effect_update_depth_exceeded`).
 */

import { untrack } from 'svelte';
import {
  NavHistory, type LineEdit, type NavPlace, type PersistedNav, type RecentPlace,
} from '$lib/components/bennu/nav-ring';
import { isSamePath } from '$lib/utils/paths';

export type { LineEdit, NavPlace, RecentPlace };

function createBennuNavStore() {
  const sameFile = (a: string, b: string) => isSamePath(a, b);
  /** The history of every project that has had one, by root. `''` is the window with no project. */
  const histories = new Map<string, NavHistory>();
  let activeRoot = '';
  let version = $state(0);

  /** The history of the project in front, made on first use. */
  function current(): NavHistory {
    let h = histories.get(activeRoot);
    if (!h) {
      h = new NavHistory(sameFile);
      histories.set(activeRoot, h);
    }
    return h;
  }
  /** Reads go through here so a getter never creates anything. */
  const peek = () => histories.get(activeRoot) ?? EMPTY;

  const listeners = new Set<() => void>();

  /** `stops`: the change touched Back / Forward — what a session saves — as opposed to Recent
   *  Locations, which are not saved and must not cost a write per keystroke. */
  function mutate<T>(change: () => T, stops = true): T {
    return untrack(() => {
      const result = change();
      version += 1;
      if (stops) for (const listener of listeners) listener();
      return result;
    });
  }

  return {
    /** Be told after a change to any project's Back / Forward stops (not after {@link seed}). */
    onChange(listener: () => void): () => void {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    /** `root`'s Back / Forward stops in the form a session stores. */
    snapshot(root: string): PersistedNav {
      return (histories.get(root) ?? EMPTY).persisted();
    },
    /** Give `root` the history its session remembered. Silent (this IS the saved state), and only
     *  when none is in memory: a live history is newer than a stored one. */
    seed(root: string, saved: Partial<PersistedNav> | null | undefined) {
      if (histories.has(root)) return;
      const h = new NavHistory(sameFile);
      h.restore(saved);
      mutate(() => { histories.set(root, h); }, false);
    },

    get canBack() { void version; return peek().canBack; },
    get canForward() { void version; return peek().canForward; },
    get hasEdits() { void version; return peek().hasEdits; },
    get recent(): RecentPlace[] { void version; return [...peek().recent]; },

    /** The project in front changed: its own history takes over, the others wait as they are. */
    activate(root: string | null) {
      const next = root ?? '';
      if (next === activeRoot) return;
      mutate(() => { activeRoot = next; }, false);
    },
    /** The workspace now holds exactly `roots`: the history of a project that is gone is dropped. */
    prune(roots: readonly string[]) {
      mutate(() => {
        for (const key of [...histories.keys()]) {
          if (key !== activeRoot && !roots.includes(key)) histories.delete(key);
        }
      }, false);
    },

    /** A navigation is leaving `origin` — record it as a stop, truncating Forward. */
    leave(origin: NavPlace) { mutate(() => current().leave(origin)); },
    /** A navigation landed at `place` — a visit for Recent Locations, not a stop. */
    arrive(place: NavPlace) { mutate(() => current().arrive(place), false); },
    /** Step back from `current`; records nothing. */
    back(current: NavPlace | null): NavPlace | null { return mutate(() => histories.get(activeRoot)?.back(current) ?? null); },
    /** Step forward from `current`; records nothing. */
    forward(current: NavPlace | null): NavPlace | null { return mutate(() => histories.get(activeRoot)?.forward(current) ?? null); },

    /** The document was edited at `place` (merged by region). */
    noteEdit(place: NavPlace) { mutate(() => current().noteEdit(place), false); },
    /** The next place back through the edit history. */
    stepEdit(): NavPlace | null { return mutate(() => histories.get(activeRoot)?.stepEdit() ?? null, false); },

    /** `file` changed — move every remembered line in it with the text. */
    applyEdits(file: string, edits: readonly LineEdit[]) {
      if (edits.length === 0) return;
      // every project's own: a file can be open in two of them, and each remembers its own lines
      mutate(() => { for (const h of histories.values()) h.applyEdits(file, edits); });
    },
    /** `file` cannot be opened any more — drop its stops. */
    forget(file: string) { mutate(() => { for (const h of histories.values()) h.forget(file); }); },

    /** Drop everything, every project's. */
    reset() { mutate(() => { histories.clear(); }); },
  };
}

const EMPTY = new NavHistory();

export const bennuNavStore = createBennuNavStore();
