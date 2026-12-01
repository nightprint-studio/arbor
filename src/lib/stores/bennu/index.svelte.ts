/**
 * Bennu index store — real indexing status for the footer, the Go-to-Class cache,
 * and a progressive "Indexing…" job card in the feedback overlay.
 *
 * The backend builds the project index on a background thread when a project opens
 * and emits `arbor://bennu/index-progress` events (`{ root, phase, state }`, with a
 * terminal `phase:"ready"`). This store:
 *   • tracks `indexing` / current `phase` so the footer shows the truth (not a
 *     hard-coded "Indexed"),
 *   • drives a multi-step Operation card (project → references → config) routed to
 *     the Bennu window,
 *   • caches the class list per root so Go-to-Class is instant (invalidated when the
 *     index rebuilds),
 *   • polls `bennu_index_stats` as a safety net (in case a start/ready event is
 *     missed on a cold-start race) and to surface the live type count.
 *
 * Rune-store pattern: private `$state`, returned getters + methods (CLAUDE.md).
 */

import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { SvelteMap } from 'svelte/reactivity';
import { coalesceLatest } from '$lib/utils/coalesce';
import { operationsStore } from '$lib/feedback/stores/operations.svelte';
import { toastStore } from '$lib/feedback/stores/toasts.svelte';
import { jobsStore } from '$lib/feedback/stores/jobs.svelte';
import { indexStats as ipcIndexStats, classIndex as ipcClassIndex, cancelBennuJob } from '$lib/ipc/bennu';
import { reindex as ipcReindex } from '$lib/ipc/bennu/nav';
import type { ClassEntry } from '$lib/types/bennu';

// Cancelling the project analysis in the Jobs panel must stop the analysis, not only mark its row: the sweep holds
// the project, and every build and validation of it queues behind that.
jobsStore.onCancel('bennu', (jobId) => cancelBennuJob(jobId));

const OP_ID = 'bennu-index';
const PHASES: { key: string; label: string }[] = [
  { key: 'project', label: 'Project sources' },
  { key: 'dependencies', label: 'Dependencies' },
  { key: 'references', label: 'References index' },
  { key: 'config', label: 'Config graph' },
  { key: 'validation', label: 'Validation warm-up' },
];
function phaseLabel(key: string): string {
  return PHASES.find((p) => p.key === key)?.label ?? key;
}
/** Backend roots and the frontend's can differ in separators/trailing slash on Windows. */
function sameRoot(a: string | null, b: string | null): boolean {
  const norm = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
  return !!a && !!b && norm(a) === norm(b);
}
function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function createBennuIndexStore() {
  let indexing = $state(false);
  let phase = $state<string | null>(null);
  let typeCount = $state(0);
  // Bumped on EVERY index-progress event — including phase-end events that arrive AFTER
  // the (poll-driven) `indexing` flag has already flipped false. The config graph
  // (beans/actions/relations) finishes after the provider's `ready`, so a view keyed only
  // on `indexing` would miss it; the Index inspector re-fetches on this instead.
  let buildRevision = $state(0);
  // Live reference-walk progress (files done / total) — drives the operation card's detail
  // and a footer/status hint so a long walk on a big project visibly moves. Null when not
  // in a counted phase.
  let refProgress = $state<{ phase: string; done: number; total: number } | null>(null);
  // The last build ended without installing any resolver (`provider_stage: "failed"`): the footer
  // must not read "Indexed" over a project where only syntax checks run.
  let failed = $state(false);
  let currentRoot: string | null = null;
  // Latched true once the current index cycle finishes (event `ready` or poll fallback).
  // Guards against a late/duplicate non-`ready` progress event — or an in-flight poll
  // response landing after `ready` — re-arming the spinner and sticking the footer on
  // "Indexing". Cleared by the next `onProjectOpen` / `reset`.
  let done = false;

  // Per-root class cache (Go-to-Class). Invalidated when the index rebuilds.
  const classCache = new SvelteMap<string, ClassEntry[]>();
  /** See `onIndexPatched`. */
  const patchListeners = new Set<() => void>();

  let attached = false;
  let unlisten: UnlistenFn | null = null;
  let unlistenClasspath: UnlistenFn | null = null;
  // The active safety-net poll timer + a token so a new project open cancels the old.
  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let pollToken = 0;
  // Which `onProjectOpen` is current, so a slow answer about a project we have already left is dropped.
  let openToken = 0;
  // Hard-cap counter for the poll's last-resort finish: `ready` (event or `index_stats.ready`) is
  // the primary signal; the cap only rescues a BE that emits NOTHING at all (see `sawEvent`).
  let pollCount = 0;
  // Set once ANY index-progress event has arrived. The poll's hard-cap fallback is only for a BE
  // that emits no events — with a live event stream it must NOT fire, or a legitimately long
  // references phase (the O(N) reference walk, minutes on a big project) gets cut short and its step
  // never shows. When events flow, only a real `ready` (the terminal event, or `index_stats.ready` =
  // fully built) finishes the card.
  let sawEvent = false;

  /** The card is put up only if the build is still running after a moment: switching between two projects
   *  flips the status twice in a few hundred milliseconds, and a card that flashes for work that ends (or
   *  never starts) before it can be read is noise. The footer state is immediate; the card is not. */
  const JOB_DELAY_MS = 700;
  let jobTimer: ReturnType<typeof setTimeout> | undefined;
  function cancelJobTimer() {
    if (jobTimer) { clearTimeout(jobTimer); jobTimer = undefined; }
  }

  function startJob(root: string) {
    cancelJobTimer();
    // The previous project's card goes now; this one's comes only if the build is still going.
    operationsStore.dismiss(OP_ID);
    jobTimer = setTimeout(() => {
      jobTimer = undefined;
      if (!done && indexing && sameRoot(root, currentRoot)) showJob(root);
    }, JOB_DELAY_MS);
  }

  function showJob(root: string) {
    operationsStore.start({
      id: OP_ID,
      title: 'Indexing project',
      subtitle: baseName(root),
      steps: PHASES.map((p) => ({ key: p.key, label: p.label })),
      // Where the build is by now: the card may come up after the first phases have passed.
      current: phase ?? 'project',
      target: 'bennu',
    });
  }

  function finishJob(ok: boolean) {
    // Done before the card was ever shown: nothing to close, and no "Index ready" to flash either.
    if (jobTimer) { cancelJobTimer(); return; }
    operationsStore.finish(OP_ID, ok ? { summary: 'Index ready' } : { error: 'Indexing failed' });
  }

  /** Mark the index ready (from a `ready` event or the poll): stop the spinner, close
   *  the job, invalidate the class cache so Go-to fetches the fresh set. Latches `done`
   *  so late signals can't reopen it, and bumps `pollToken` so an in-flight poll can't
   *  reschedule itself past the finish. Idempotent. */
  function markReady(root: string | null) {
    if (done) return;
    done = true;
    indexing = false;
    phase = null;
    refProgress = null;
    pollToken += 1; // invalidate any in-flight poll response (it can't reschedule now)
    if (root) classCache.delete(root);
    finishJob(true);
    stopPoll();
    // A `ready` event can land before any poll returned a count → grab the final type
    // count once so the footer reads "Indexed · N". Best-effort, no token gate.
    if (root) {
      void ipcIndexStats(root)
        .then((s) => { typeCount = s.types; failed = s.provider_stage === 'failed'; })
        .catch(() => {});
    }
  }

  function stopPoll() {
    if (pollTimer) { clearTimeout(pollTimer); pollTimer = undefined; }
  }

  /**
   * The reactive half of an index-progress event, applied at most once per animation frame.
   *
   * The backend emits one event per file during the reference walk — thousands on a real project —
   * and each of them used to write four pieces of state and update the operation card. That is
   * merely wasteful while you are watching it; it is the freeze you feel when you come BACK to a
   * window left in the background, because the webview is power-throttled while unfocused and the
   * backend feeding it is not, so the entire backlog is delivered in one go.
   *
   * Latest-wins, not batched: progress is a position, and every intermediate one is superseded by
   * the one behind it. What survives coalescing is exactly what the screen was going to end up
   * showing.
   */
  const applyProgress = coalesceLatest<{
    phase: string;
    detail: string | null;
    ref: { phase: string; done: number; total: number } | null;
  }>(({ phase: ph, detail, ref }) => {
    // Bumped BEFORE the `done` guard — a config/references phase can still land after the poll
    // flipped `indexing` false, and the inspector keys its refresh on this so beans/actions/
    // relations show up once their phase completes.
    //
    // ⚠ Still a "something moved" signal, not a "there is a new answer" one — coalescing bounds it
    // to one tick per frame, it does not make it meaningful. Anything reading it must be debounced:
    // an effect that fires an un-debounced request per tick sends a request per frame of a
    // minutes-long walk, each on its own backend thread, and the backend stops answering
    // *everything* — which shows up as unrelated domains timing out and is miserable to attribute.
    // Use `indexing` going false when what you want is "the build settled".
    buildRevision += 1;
    // A non-`ready` event after the cycle finished must not reopen the spinner.
    if (done) return;
    indexing = true;
    phase = ph;
    refProgress = ref;
    operationsStore.update(OP_ID, { current: ph, activeDetail: detail });
  });

  /** Arm a fresh indexing cycle for `root`: drop the class cache, show the job, reset
   *  the poll bookkeeping, and start the safety-net poll. Shared by `onProjectOpen`
   *  (project open) and `rebuild` (manual re-index) so both re-arm identically. */
  function beginCycle(root: string) {
    // Land anything still queued from the previous cycle first, so it cannot arrive a frame later
    // and describe this one with the old project's phase.
    applyProgress.flush();
    currentRoot = root;
    classCache.delete(root);
    done = false;
    failed = false;
    indexing = true;
    phase = 'project';
    typeCount = 0;
    refProgress = null;
    startJob(root);
    pollToken += 1;
    pollCount = 0;
    sawEvent = false;
    stopPoll();
    // DELAY the first poll (don't fire it synchronously): re-opening an already-indexed project
    // leaves the BE's previous slot with `ready = true` until its fresh `open` resets it, and an
    // immediate poll could read that STALE `ready` and finish the card within milliseconds — the
    // "the step completes the moment I open it" bug. A short delay lets the fresh build reset
    // `ready = false` (and start emitting events) before we trust the stats.
    const token = pollToken;
    pollTimer = setTimeout(() => pollOnce(root, token), 1500);
  }

  /** `root` is already built: show the footer as indexed, with no job card and no poll. */
  function settleReady(root: string, types: number) {
    applyProgress.flush();
    stopPoll();
    pollToken += 1;
    currentRoot = root;
    done = true;
    failed = false;
    indexing = false;
    phase = null;
    refProgress = null;
    typeCount = types;
    cancelJobTimer();
    operationsStore.dismiss(OP_ID);
  }

  function pollOnce(root: string, token: number) {
    void ipcIndexStats(root)
      .then((s) => {
        if (token !== pollToken) return;
        typeCount = s.types;
        // A build that failed before its first resolver never becomes ready, and polling it for
        // ever kept the footer on "Indexing…". The backend has already said why.
        if (s.ready || s.provider_stage === 'failed') {
          markReady(root);
          return;
        }
        pollCount += 1;
        // `s.ready` (checked above) is the AUTHORITATIVE completion — the BE sets it only at the
        // very end (after the reference walk + config graph), and we read it every poll, so a missed
        // `ready` EVENT still finishes the card correctly. We deliberately do NOT finish on a "type
        // count stopped growing" heuristic: the count is fixed at the end of the PROJECT phase, long
        // before the (minutes-long) reference walk, so that heuristic flipped every step to "done"
        // prematurely whenever the event stream was missed. The only remaining fallback is a hard cap
        // for a BE that emits NOTHING at all (the listener never attached) — never reached once any
        // event has arrived, so a legitimately long walk is safe.
        if (!sawEvent && pollCount >= 40) {
          markReady(root);
          return;
        }
        pollTimer = setTimeout(() => pollOnce(root, token), 1500);
      })
      .catch(() => {
        if (token !== pollToken) return;
        // BE absent / demo — stop showing an indefinite job.
        indexing = false;
        phase = null;
        cancelJobTimer();
        operationsStore.dismiss(OP_ID);
      });
  }

  return {
    get indexing() { return indexing; },
    get phase() { return phase; },
    get phaseLabel() { return phase ? phaseLabel(phase) : null; },
    get typeCount() { return typeCount; },
    /** The last build installed no resolver — only syntax checks run until a rebuild succeeds. */
    get failed() { return failed; },
    get buildRevision() { return buildRevision; },
    /** The index changed under the open files without a build — a file created, renamed, moved,
     *  deleted or restored. Open editors re-validate against it (their usage counts and squiggles read
     *  this revision); the class list (Go-to-Class, the icons, Ctrl+click's fallback) is read again
     *  rather than served from before the change, and whoever registered for it hears it too. */
    noteIndexPatched() {
      buildRevision += 1;
      classCache.clear();
      for (const listener of patchListeners) listener();
    },
    /** Be told when the index changed without a build — for a cache of something derived from the
     *  project's types (the run targets). Returns the unsubscribe. */
    onIndexPatched(listener: () => void): () => void {
      patchListeners.add(listener);
      return () => patchListeners.delete(listener);
    },
    /** Live reference-walk progress (`{ phase, done, total }`) or null — for a footer/status
     *  hint showing the walk moving on a big project. */
    get refProgress() { return refProgress; },

    /** Subscribe to index-progress events (once, from BennuWindow.onMount). Returns a
     *  detach fn. */
    async attach(): Promise<UnlistenFn> {
      if (attached) return () => {};
      attached = true;

      // A dependency jar (or a pom) changed on disk while the window was open — the backend
      // has already started re-indexing. The toast says WHY; the "Indexing project" job
      // (armed by the `project` start event below, or here if that event was missed) shows
      // the progress and the "Index ready" outcome.
      unlistenClasspath = await listen<{ root: string }>(
        'arbor://bennu/classpath-changed',
        (e) => {
          toastStore.show('Dependencies changed on disk — re-indexing', 'info');
          const { root } = e.payload;
          if (sameRoot(root, currentRoot) && (done || !indexing)) beginCycle(currentRoot!);
        },
      ).catch(() => null);
      unlisten = await listen<{
        root: string; phase: string; state: string; done?: number; total?: number;
      }>(
        'arbor://bennu/index-progress',
        (e) => {
          const { root, phase: ph, state, done: doneN, total } = e.payload;
          // A build the frontend did not ask for — the dependency/pom watcher, a compile's
          // refresh — announces itself with the first phase's `start` after the previous cycle
          // settled. Without arming a cycle here those rebuilds ran invisibly: no job, no
          // footer state, no way to tell whether it had re-indexed. An event while a cycle is
          // already open (our own open / rebuild) is part of it and must not re-arm.
          if (ph === 'project' && state === 'start' && (done || !indexing) && sameRoot(root, currentRoot)) {
            beginCycle(currentRoot!);
          }
          // Events are live → disable the poll's no-event stop heuristics (see `sawEvent`),
          // so a long references phase isn't cut short by the type-count plateau / poll cap.
          sawEvent = true;
          // `ready` is terminal and rare: applied on the spot, ahead of any progress still
          // queued in the coalescer, whose `done` guard then keeps it from reopening the
          // spinner. It bumps the revision itself, since the coalesced half is skipped.
          if (ph === 'ready') { buildRevision += 1; markReady(root); return; }
          // A `progress` event (the reference walk's files-done / total) refines the active
          // step's detail so the operation card shows real movement instead of a static
          // "References index"; other events just show the phase label.
          const hasCount = state === 'progress' && typeof doneN === 'number' && typeof total === 'number' && total > 0;
          applyProgress({
            phase: ph,
            // The step's own label already names the phase — so the detail is JUST the count
            // (avoids "References index — References index · N/M"); a plain phase event has no
            // extra detail.
            detail: hasCount ? `${doneN!.toLocaleString()} / ${total!.toLocaleString()} files` : null,
            ref: hasCount ? { phase: ph, done: doneN!, total: total! } : null,
          });
        },
      );
      return () => { unlisten?.(); unlistenClasspath?.(); attached = false; };
    },

    /** Called when a (non-demo) project opens: show the indexing job + start the
     *  safety-net poll. Events refine the phase; the poll finishes it if a `ready`
     *  event is missed. */
    onProjectOpen(root: string) {
      // `currentRoot` first, so a build that starts while we ask is attributed to this project.
      currentRoot = root;
      const token = ++openToken;
      // A project switched TO may already be loaded and ready — its index is in the backend's memory
      // and activating it started nothing. Arming the card for that put up "Indexing project" over
      // work that was not happening, and held it until the first poll (a second and a half) found
      // out; every swap between loaded projects flashed it. So ask first, and arm only for a real
      // build. A stale `ready` from a project being re-opened from scratch is not a risk here: the
      // backend replaces the slot (not ready) at open, before the window shows the project.
      void ipcIndexStats(root)
        .then((s) => {
          if (token !== openToken) return;
          if (s.ready && s.provider_stage !== 'failed') settleReady(root, s.types);
          else beginCycle(root);
        })
        .catch(() => {
          if (token === openToken) beginCycle(root);
        });
    },

    /** Manually invalidate + rebuild the whole project index (BE `bennu_reindex`) — the
     *  Index Inspector's "Rebuild" button + the "Rebuild index" palette verb. Drops the
     *  class cache immediately (so a stale/empty Go-to-Class set can't linger), fires the
     *  rebuild, then re-arms the indexing job + poll once the BE has swapped in the fresh
     *  (empty, not-ready) slot — so the poll never reads the OLD slot's stale `ready`
     *  stats and finishes early. The BE emits index-progress like an open; `ready`
     *  refreshes everything. A refusal (no open project at `root`) is shown, not swallowed,
     *  and leaves the footer as it was. */
    async rebuild(root: string): Promise<void> {
      const before = { indexing, phase, done };
      // Instant feedback before the round-trip; `beginCycle` re-arms the real cycle after.
      indexing = true;
      phase = 'project';
      done = false;
      classCache.delete(root);
      try {
        await ipcReindex(root);
      } catch (err) {
        ({ indexing, phase, done } = before);
        toastStore.show(`Couldn't rebuild the index: ${err}`, 'error');
        return;
      }
      beginCycle(root);
    },

    /** Project closed / window teardown — clear the job + poll. */
    reset() {
      // Drain before clearing: a progress event still in the coalescer would otherwise land a frame
      // later and reopen the spinner for a project that is no longer open.
      applyProgress.flush();
      stopPoll();
      pollToken += 1;
      openToken += 1;
      done = false;
      indexing = false;
      phase = null;
      currentRoot = null;
      cancelJobTimer();
      operationsStore.dismiss(OP_ID);
    },

    /** The class list for Go-to-Class — cached per root (fetched once, refreshed when
     *  the index rebuilds). Only a NON-EMPTY result is cached / served: an empty array
     *  is truthy, so caching one (e.g. a transient empty scan right at open) would stick
     *  Go-to-Class on "no classes" forever while the inspector's un-cached fetch still
     *  shows them — so we re-fetch until classes actually come back. */
    async classesForRoot(root: string): Promise<ClassEntry[]> {
      const cached = classCache.get(root);
      if (cached && cached.length) return cached;
      const list = await ipcClassIndex(root);
      if (list.length) classCache.set(root, list);
      return list;
    },
  };
}

export const bennuIndexStore = createBennuIndexStore();
