/**
 * Bennu run/build store — drives the titlebar Run/Build controls, the Build tool
 * window and the Run console.
 *
 * The backend (`bennu-be`, `build.rs`) does the real work:
 *   • `bennu_build`  → `mvn -q -o compile` (offline, project JDK) with a `javac`
 *     fallback; the raw log streams as `arbor://bennu/build-output`, the resolved
 *     promise carries the parsed {@link BuildResult} (tool · ok · diagnostics). A
 *     clean build re-indexes `target/classes` on the BE.
 *   • `bennu_run`    → `java <vm…> -cp target/classes:deps <mainClass> <args…>`;
 *     stdout/stderr stream as `arbor://bennu/run-output`, ending with
 *     `arbor://bennu/run-exit`.
 *   • `bennu_run_input`  → a line to the program's stdin.
 *   • `bennu_cancel_run` → kill a live run's process tree.
 *
 * ## The build log, and one tab per run
 *
 * A compile log and a program's output are different things that happen to arrive
 * the same way, and they used to share one array: running an app appended the JVM's
 * output under Maven's, and the next build wiped both. So the build log ({@link lines})
 * is its own, and every launch gets a {@link RunTab} — its transcript plus what it was,
 * when it started and how it ended.
 *
 * Tabs rather than one buffer because a run is something that HAPPENED: comparing this
 * run against the previous one is most of what a console is for, and a single buffer
 * threw the previous one away the moment you pressed ▷ again.
 *
 * ## Several at once
 *
 * Any number of programs can be running, each in its own tab: a server and the client that
 * talks to it, or the same project's two entry points side by side. The backend was always
 * built for it — every launch gets its own process and its own run id, and the output and exit
 * events carry that id — so what the tabs show is the shape the backend already had.
 *
 * Two things follow. Stop and stdin act on the tab **in front**, not on "the live one", since
 * there may be several (see `targetTab`); and a compile is still exclusive, because
 * `bennu_build` takes the backend's build guard, so a launch is refused only while one is
 * compiling.
 *
 * Rune store — private `$state`, returned getters + methods (CLAUDE.md).
 */

import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { openUrl } from '@tauri-apps/plugin-opener';
import { runTomcat as ipcRunTomcat } from '$lib/ipc/bennu/tomcat';
import { coalesceBatch, coalesceLatest } from '$lib/utils/coalesce';
import { appendLogLines, MAX_LOG_LINES } from './log-buffer';
import {
  build as ipcBuild, patinaBuild as ipcPatinaBuild, validateProject as ipcValidateProject, run as ipcRun,
  cancelRun as ipcCancelRun, cancelValidation as ipcCancelValidation,
  runInput as ipcRunInput,
  runScript as ipcRunScript, loadEnvFile as ipcLoadEnvFile,
} from '$lib/ipc/bennu';
import { getBennuConfig, setBennuConfig } from '$lib/ipc/bennu/config';
import type {
  BuildResult, BuildDiagnostic, PatinaBuildReport, ProjectValidationResult,
} from '$lib/types/bennu';
import { isPatinaPath, toBuildDiagnostics, patinaHeadline } from './patina-build';
import type { LogLevel, LogPiece } from '$lib/types/log';
import { bennuUiStore } from './ui.svelte';
import { bennuDiagnosticsStore } from './diagnostics.svelte';
// One-way edge (the debugger knows nothing about console tabs): a run and its debug session share
// an id, so the console is what says which session the Debug panel is looking at.
import { bennuDebugStore } from './debug.svelte';
import { debugAttach } from '$lib/ipc/bennu/debug';
import { toastStore } from '$lib/feedback/stores/toasts.svelte';
import {
  bennuRunConfigStore, splitArgs, envRecord, isRunKind, cargoInvocationOf, attachPortOf, runConfigToDto,
  type RunConfig,
} from './run-config.svelte';
import {
  cargoDebug as ipcCargoDebug, cargoRun as ipcCargoRun, cargoWorkspace, type CargoInvocation,
} from '$lib/ipc/bennu/cargo';
// The Maven tool window's press. It lands in this console for the same reason a cargo command
// does: what a build prints is the whole of what it produced, and there is one place to read it.
import { mavenGoal as ipcMavenGoal } from '$lib/ipc/bennu/maven-build';
import { gradleTask as ipcGradleTask } from '$lib/ipc/bennu/gradle';
import { refreshIndex } from '$lib/ipc/bennu/nav';
// A `junit` configuration is launched by the TEST runner, not by this one — see `runConfig`.
// (`tests` imports only a TYPE from here, so the edge is erased at build and there is no
// runtime cycle.)
import { bennuTestStore } from './tests.svelte';
// The project's entry points, read once and shared with the run-config editor — this path
// used to scan the sources on every press of ▷.
import { bennuMainClassStore } from './main-classes.svelte';
import type { TestScope } from '$lib/types/bennu';
// One-way edge (the project store knows nothing about runs): `runPreferred` needs the
// active project's KIND, because "Validate (no compile)" is a Java-only build.
import { projectStore } from './project.svelte';
import { createRootLocks, rootKey } from './build-locks';

/** The two build kinds the split-button offers. */
export type BuildType = 'mvn' | 'validate';

/** One streamed log line + which channel it came from (drives colouring). */
export interface RunLogLine {
  text: string;
  /** `out` = stdout / mvn log · `err` = stderr · `meta` = our own status lines ·
   *  `in` = a line YOU typed, echoed back the way a terminal echoes it. */
  stream: 'out' | 'err' | 'meta' | 'in';
  /** The interpreted severity (`arbor-logscan`, backend), when the line said so or
   *  inherited it from the one above. Absent on lines this store wrote itself. */
  level?: LogLevel | null;
  /** The line already cut into what its parts ARE — levels, timestamps, paths, stack
   *  frames. Absent means "render the text": a line nobody interpreted still shows. */
  pieces?: LogPiece[];
}

/** What the backend adds to an output event beyond the text — see {@link RunLogLine}. */
interface LogAnnotation {
  level?: LogLevel | null;
  pieces?: LogPiece[];
}

/** One streamed output event, as the coalesced flush replays it. `exit` rides the same queue as
 *  the lines so a "Process finished" can never overtake the last thing the program printed. */
type RunEvent =
  | { kind: 'out'; runId: string; line: RunLogLine }
  | { kind: 'exit'; runId: string; code: number | null };

/** Render a millisecond duration compactly (`340ms` / `1.2s` / `1m 05s`). */
export function formatMs(ms: number): string {
  if (ms < 1000) return `${ms}ms`;
  const s = ms / 1000;
  if (s < 60) return `${s.toFixed(1)}s`;
  const m = Math.floor(s / 60);
  return `${m}m ${String(Math.round(s % 60)).padStart(2, '0')}s`;
}

/**
 * What a launch consists of — kept so Rerun can repeat it exactly.
 *
 * A union because the two launchers have almost nothing in common: a JVM run needs a classpath
 * built for it and is preceded by a compile, while a cargo command *is* the build and takes a
 * command line. Keeping one flat shape with half its fields unused would mean every reader had to
 * know which half applied, and `rerun` would have to guess.
 */
/** A shell script launch — `.sh`, `.cmd`/`.bat`, `.ps1`. */
interface ScriptRunSpec {
  kind: 'script';
  root: string;
  /** Absolute path of the script. The backend picks the interpreter from its extension. */
  file: string;
  /** The shell the configuration asked for; empty = from the extension. */
  shell: string;
  args: string[];
  workingDir: string;
  env: Record<string, string>;
  label: string;
}

/** A `mvn <goals>` launch, from the Maven tool window. */
interface MavenRunSpec {
  kind: 'maven';
  root: string;
  /** The module directory it runs in, relative to the root. Empty = the root, i.e. the reactor. */
  module: string;
  /** Phases and plugin goals, in order, exactly as they go on the command line. */
  goals: string[];
  /** The profiles that were ticked when it was pressed. Held on the spec rather than re-read from
   *  the panel, so ⟳ repeats the build that ran and not the one the panel is set up for now. */
  profiles: string[];
  skipTests: boolean;
  offline: boolean;
  /** The console tab's label. */
  label: string;
}

/** A `gradle <tasks>` launch, from the Gradle tool window. */
interface GradleRunSpec {
  kind: 'gradle';
  root: string;
  /** The project it runs in, as a Gradle path (`:api`). Empty = the root, i.e. the whole build. */
  module: string;
  /** Task names, in order, exactly as they go on the command line. */
  tasks: string[];
  /** Held on the spec rather than re-read from the panel, so ⟳ repeats the build that ran. */
  skipTests: boolean;
  offline: boolean;
  /** The console tab's label. */
  label: string;
}

type RunSpec =
  | JvmRunSpec | CargoRunSpec | ScriptRunSpec | MavenRunSpec | GradleRunSpec | AttachRunSpec | TomcatRunSpec
  | ExternalRunSpec;

/**
 * A run owned by another store — Merula playing a `.merula` file. The console only hosts its
 * transcript; what Stop and ⟳ mean is the {@link ExternalRunner} registered under `runner`.
 */
interface ExternalRunSpec {
  kind: 'external';
  runner: string;
  /** What the runner needs to repeat the run (a file path). */
  payload: string;
}

/** The verbs of a run this store does not own. */
export interface ExternalRunner {
  rerun(payload: string): Promise<void>;
  /** Stop the run; the runner then reports the end through `endExternal`. */
  stop(): Promise<void>;
}

/** A web module run on Tomcat. The whole configuration is kept: the backend regenerates the
 *  server's base from it at every launch, so a rerun repeats exactly what was configured. */
interface TomcatRunSpec {
  kind: 'tomcat';
  root: string;
  cfg: RunConfig;
  env: Record<string, string>;
  label: string;
  debug: boolean;
}

/** A debugger attached to a JVM that is already running. Not a launch: there is no process of
 *  ours, so the tab's "run" is the debug session and its Stop is a detach. */
interface AttachRunSpec {
  kind: 'attach';
  root: string;
  /** The JDWP port on this machine's loopback. */
  port: number;
  label: string;
}

/** A `java` launch. */
interface JvmRunSpec {
  kind: 'jvm';
  root: string;
  /** The Maven module, relative to the root. Empty = the root module. */
  module: string;
  mainClass: string;
  args: string[];
  vmArgs: string[];
  workingDir: string;
  env: Record<string, string>;
  /** The run configuration's name, for the console header. Empty for an ad-hoc launch. */
  label: string;
  /** Launch under the debugger. Part of the spec, so a tab's ⟳ repeats the run it *was* —
   *  re-running a debug session as a plain run would be a different thing wearing the same
   *  label. */
  debug: boolean;
  /** Hold the VM before `main`. The configuration's choice; see `RunConfig.debugSuspend`. */
  debugSuspend: boolean;
  /** Which Maven scopes the run classpath is resolved at. Part of the spec so a tab's ⟳
   *  repeats the classpath it *ran with*; see `RunConfig.classpathScope`. */
  classpathScope: string;
}

/** `arbor://bennu/assistant-run`: the assistant launched a program under the debugger. */
interface AssistantRunEvent {
  run_id: string;
  root: string;
  label: string;
  main_class: string;
  module: string;
  args: string[];
  vm_args: string[];
  command?: string | null;
  working_dir?: string | null;
  suspend: boolean;
  classpath_scope: string;
}

/** A `cargo <subcommand>` launch. */
interface CargoRunSpec {
  kind: 'cargo';
  root: string;
  /** The whole command line, as the backend's `Invocation`. Held verbatim so ⟳ repeats the flags
   *  the run actually had rather than re-deriving them from a configuration that may have been
   *  edited since. */
  invocation: CargoInvocation;
  workingDir: string;
  env: Record<string, string>;
  /** The console tab's label. */
  label: string;
  /**
   * Whether to launch it under a debugger.
   *
   * Not a separate kind of spec, because it is not a separate configuration: debugging is the run you
   * already set up with a debugger attached. What differs is only which verb the backend is asked for,
   * and that the build happens before the process exists — see `cargoDebug`.
   */
  debug?: boolean;
}

/**
 * One run, with its own transcript — what the console shows as a tab.
 *
 * A run is a thing that happened, not a slot that gets overwritten: comparing this run's
 * output against the previous one is most of what a console is for, and the version that
 * kept a single buffer threw the previous one away the moment you pressed ▷ again.
 */
export interface RunTab {
  /** Frontend id, stable for the tab's life. Not the backend's run id. */
  id: string;
  /** The run configuration's name — the tab's label. */
  label: string;
  /** What was launched: a main class, or the cargo command. Shown when the backend has not yet
   *  answered with the real command line. */
  subject: string;
  /** The command the backend actually spawned; empty until it answers. */
  command: string;
  workingDir: string;
  lines: RunLogLine[];
  /** The backend's correlation id while live, `null` before it answers and after it exits. */
  runId: string | null;
  live: boolean;
  /** Between pressing Stop and the exit event — the console says "stopping" rather than
   *  looking like nothing happened while the tree is being killed. */
  stopping: boolean;
  finished: boolean;
  /** The exit code, or null when the process was killed / died without one — which is why
   *  `finished` is its own flag and not `exitCode !== null`. */
  exitCode: number | null;
  durationMs: number | null;
  startedAt: number;
  /** What produced it, so this tab's ⟳ repeats THIS run rather than the most recent one. */
  spec: RunSpec;
}

/** How many finished runs are kept. Beyond this the oldest closes itself: a console is a
 *  recent history, and thirty tabs is a filing cabinet nobody opens. */
const MAX_TABS = 8;

let tabSeq = 0;

function createBennuRunStore() {
  // The projects with a build (or a validation) running or waiting. One lane per project: two
  // projects build side by side, and two builds of one project line up instead of the second being
  // dropped. See `build-locks.ts` for why.
  let busyRoots = $state<string[]>([]);
  const locks = createRootLocks(() => {
    busyRoots = locks.busyKeys();
  });
  /** The lane of the project the window is showing — what the buttons and the panels reflect. */
  const currentKey = () => rootKey(projectStore.project?.root ?? '');
  const building = $derived(busyRoots.includes(currentKey()));
  // The tool the last build ran with (`mvn` | `javac`) + whether it succeeded.
  let tool = $state('');
  let ok = $state<boolean | null>(null);
  let diagnostics = $state<BuildDiagnostic[]>([]);
  // When those diagnostics were produced (epoch ms). A compiler diagnostic is a statement about the
  // text the compiler read; the moment a file's buffer moves past this, its marks are describing
  // something that is no longer there — and they DRIFT, because their line/column are re-mapped
  // against the current buffer. One stale `cannot find symbol` rode an edit onto an unrelated
  // method and read as a false positive on code that compiles.
  let diagnosticsAt = $state(0);
  let lines = $state<RunLogLine[]>([]);

  // ── the Run console: one tab per run ────────────────────────────────────────
  let tabs = $state<RunTab[]>([]);
  let activeTabId = $state<string | null>(null);
  /** Events that named a run id no tab carried yet, by run id. See {@link stash}. */
  const orphans = new Map<string, ((tabId: string) => void)[]>();

  const activeTab = $derived(tabs.find((t) => t.id === activeTabId) ?? null);
  /** Every run in flight. A list, not a find: several programs can be running at once, each
   *  with its own tab, its own stdin and its own Stop. */
  const liveTabs = $derived(tabs.filter((t) => t.live));
  const running = $derived(liveTabs.length > 0);

  // Whole-project validation (the split-button's `validate` build type).
  let validating = $state(false);
  // The root of the in-flight validation, so `cancelValidation()` needs no argument.
  let validatingRoot = '';
  let validationResult = $state<ProjectValidationResult | null>(null);
  let validateProgress = $state<{ done: number; total: number } | null>(null);
  // Which build the split-button runs by default (and Ctrl+F9). Loaded from bennu config on attach.
  let preferredBuildType = $state<BuildType>('mvn');

  let attached = false;
  let unlisteners: UnlistenFn[] = [];

  /** Append to the BUILD log (mvn/javac/validation). `log` is the backend's interpretation
   *  of the line, absent on the status lines this store writes itself. */
  function push(text: string, stream: RunLogLine['stream'] = 'out', log?: LogAnnotation) {
    // Anything the stream already produced goes in first. A status line written straight to the
    // array while output sits in the coalescer would print above the lines it is commenting on.
    flushBuildOutput.flush();
    pushMany([{ text, stream, ...log }]);
  }

  /** Append a whole batch to the BUILD log in one array rebuild — what the coalesced
   *  `build-output` flush uses. Does NOT flush: it is what the flush calls. */
  function pushMany(entries: RunLogLine[]) {
    lines = appendLogLines(lines, entries);
  }

  /** Empty the BUILD log, dropping whatever the previous run still had queued — so the
   *  tail of the last build cannot bleed into the top of this one. */
  function clearLog() {
    flushBuildOutput.flush();
    lines = [];
  }

  /**
   * Replace `id`'s tab with a patched copy.
   *
   * A copy, not a mutation: the panel reads a tab through a `$derived` that ends in
   * `tabs.find(…)`, and a derived whose value is `===` its previous one propagates nothing —
   * so an in-place edit reaches the state and never the screen.
   */
  function patchTab(id: string, patch: Partial<RunTab>) {
    const i = tabs.findIndex((t) => t.id === id);
    if (i === -1) return;
    const next = tabs.slice();
    next[i] = { ...next[i], ...patch };
    tabs = next;
  }

  /** Move the tab at `from` to position `to` — the strip's drag-to-reorder. Positions are in the run tabs' own order. */
  function moveTab(from: number, to: number) {
    if (from === to || from < 0 || to < 0 || from >= tabs.length || to >= tabs.length) return;
    const next = tabs.slice();
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved);
    tabs = next;
  }

  /** Append a line to a tab's transcript, capped. */
  function pushTo(
    id: string,
    text: string,
    stream: RunLogLine['stream'] = 'out',
    log?: LogAnnotation,
  ) {
    // Same reason as {@link push}: the program's own output goes in before our narration of it.
    // Re-entrant-safe — the flush empties its queue before delivering, so the `exited()` call it
    // makes finds nothing left to flush.
    flushRunEvents.flush();
    pushToMany(id, [{ text, stream, ...log }]);
  }

  /** Append a whole batch to a tab's transcript in one array rebuild — what the coalesced
   *  `run-output` flush uses. Does NOT flush: it is what the flush calls. */
  function pushToMany(id: string, entries: RunLogLine[]) {
    if (entries.length === 0) return;
    const i = tabs.findIndex((t) => t.id === id);
    if (i === -1) return;
    patchTab(id, { lines: appendLogLines(tabs[i].lines, entries) });
  }

  /** Append to the ACTIVE tab — what the launch narration and the errors use. */
  function pushRun(text: string, stream: RunLogLine['stream'] = 'out') {
    if (activeTabId) pushTo(activeTabId, text, stream);
  }

  /** The tab holding that backend run id, or null while the launch that will claim it is still
   *  in flight — see {@link stash}. */
  function tabForRun(backendId: string): RunTab | null {
    return tabs.find((t) => t.runId === backendId) ?? null;
  }

  /**
   * Hold an event that arrived before its tab knew its run id, to be replayed by {@link claimRun}.
   *
   * A program can print (or exit) between the backend spawning it and `bennu_run` returning the id
   * to us. With one run at a time that window could be papered over by sending the stray output to
   * "the tab we just opened"; with several launches in flight that guess picks the wrong console,
   * so the id is waited for instead. Keyed by run id, so nothing has to be guessed at all.
   */
  function stash(runId: string, replay: (tabId: string) => void) {
    const queue = orphans.get(runId) ?? [];
    queue.push(replay);
    orphans.set(runId, queue);
  }

  /**
   * Bring a tab to the front, and with it its debug session.
   *
   * The console tab and the debug session are the same id, so "which run am I reading" and "which
   * session does the Debug panel show" are one question — asked here, in the one place that knows
   * the answer changed. The edge is one-way: the debugger knows nothing about tabs.
   */
  function focusTab(id: string | null) {
    activeTabId = id;
    bennuDebugStore.view(tabs.find((t) => t.id === id)?.runId ?? null);
  }

  /** Bind a tab to its backend run id and replay whatever arrived before it was known. */
  function claimRun(tabId: string, runId: string, patch: Partial<RunTab> = {}) {
    patchTab(tabId, { ...patch, runId });
    // The tab was opened before the id existed, so its session could not be pointed at then.
    if (tabId === activeTabId) bennuDebugStore.view(runId);
    const queue = orphans.get(runId);
    if (!queue) return;
    orphans.delete(runId);
    for (const replay of queue) replay(tabId);
  }

  /** Lifecycle phases (and the ones before them) that run the compiler, and so the annotation processors. */
  const WRITES_SOURCES = new Set([
    'generate-sources', 'process-sources', 'generate-resources', 'process-resources', 'compile', 'process-classes',
    'generate-test-sources', 'process-test-sources', 'test-compile', 'test', 'package', 'verify', 'install', 'deploy',
  ]);

  /** The program in `tabId` ended — close the tab's record of it and say how it went. */
  function exited(tabId: string, code: number | null) {
    const tab = tabs.find((t) => t.id === tabId);
    if (!tab) return;
    // A Maven build that went well may have generated sources (the JPA metamodel `Order_`, MapStruct's
    // implementations): the index reads files when the project opens, so it is told to read them again.
    if (tab.spec.kind === 'maven' && code === 0 && !tab.stopping && tab.spec.goals.some((g) => WRITES_SOURCES.has(g))) {
      void refreshIndex(tab.spec.root).catch(() => {});
    }
    const durationMs = tab.startedAt ? Date.now() - tab.startedAt : null;
    patchTab(tabId, {
      live: false,
      runId: null,
      finished: true,
      durationMs,
      // A process we killed reports whatever the kill produced (`taskkill /F` gives 1),
      // which is not the program's verdict on itself — so a stopped run has no code, and
      // the console says "Stopped" instead of inventing a failure.
      exitCode: tab.stopping ? null : code,
      stopping: false,
    });
    // A killed process has no exit code of its own to report; saying "terminated" is
    // both true and the answer to "did my Stop work".
    pushTo(
      tabId,
      tab.stopping
        ? `Process terminated${durationMs === null ? '' : ` after ${formatMs(durationMs)}`}.`
        : `Process finished with exit code ${code ?? '?'}` +
          `${durationMs === null ? '' : ` in ${formatMs(durationMs)}`}`,
      tab.stopping || code !== 0 ? 'err' : 'meta',
    );
  }

  /** The debug session of an Attach tab ended. Said differently from a process exit, because the
   *  difference is the point: after Stop the program is still there. */
  function detached(tabId: string) {
    const tab = tabs.find((t) => t.id === tabId);
    if (!tab || !tab.live) return;
    const durationMs = tab.startedAt ? Date.now() - tab.startedAt : null;
    const port = tab.spec.kind === 'attach' ? tab.spec.port : 0;
    patchTab(tabId, { live: false, runId: null, finished: true, durationMs, stopping: false });
    pushTo(
      tabId,
      tab.stopping
        ? `Detached from 127.0.0.1:${port} — the program keeps running.`
        : `The connection to 127.0.0.1:${port} ended (the program exited, or the debugger was detached).`,
      'meta',
    );
    if (tab.id === activeTabId) bennuDebugStore.view(null);
  }

  // ── Coalesced output ──────────────────────────────────────────────────────────────────────────
  //
  // A build or a running program emits one event per line — a Spring Boot startup is thousands in a
  // few seconds — and every one of them used to rebuild the line array and re-run the console's
  // reactivity. That is merely wasteful while you are watching; it is the freeze you feel when you
  // come BACK to a window that was in the background, because the webview is power-throttled while
  // unfocused and the backend that feeds it is not, so the whole backlog is delivered at once.
  //
  // Batched, not latest-wins: every line of a log matters. One flush per animation frame, one array
  // rebuild per flush.

  /** The build log (mvn / javac / validation). */
  const flushBuildOutput = coalesceBatch<RunLogLine>((batch) => pushMany(batch), { max: MAX_LOG_LINES });

  /**
   * A program's stdout/stderr **and** its exit, on one queue.
   *
   * They share the queue on purpose. Coalescing the output while letting the exit through
   * immediately would let "Process finished with exit code 0" print above the last thing the
   * program said — the ordering bug that buffering introduces if you only buffer half the stream.
   *
   * Consecutive lines for the same run collapse into one append; a run whose tab does not exist yet
   * still goes to {@link stash}, because a program can print before `bennu_run` has returned its id.
   */
  const flushRunEvents = coalesceBatch<RunEvent>((batch) => {
    let i = 0;
    while (i < batch.length) {
      const head = batch[i];
      if (head.kind === 'exit') {
        const tab = tabForRun(head.runId);
        const code = head.code;
        if (tab) exited(tab.id, code);
        else stash(head.runId, (tabId) => exited(tabId, code));
        i += 1;
        continue;
      }
      const runId = head.runId;
      const batched: RunLogLine[] = [];
      while (i < batch.length) {
        const e = batch[i];
        if (e.kind !== 'out' || e.runId !== runId) break;
        batched.push(e.line);
        i += 1;
      }
      const tab = tabForRun(runId);
      if (tab) pushToMany(tab.id, batched);
      else stash(runId, (tabId) => pushToMany(tabId, batched));
    }
  }, { max: MAX_LOG_LINES, keep: (e) => e.kind === 'exit' });

  /** Whole-project validation progress — a counter, so only the last one of a frame is worth
   *  applying. */
  const flushValidateProgress = coalesceLatest<{ done: number; total: number }>((p) => {
    validateProgress = p;
  });

  /** Attach the build/run event listeners. Called once from BennuWindow.onMount;
   *  returns a detach fn for cleanup. Idempotent. */
  async function attach(): Promise<UnlistenFn> {
    if (attached) return detach;
    attached = true;
    // Load the preferred build type once (filesystem config, per rule 11 — not localStorage).
    getBennuConfig()
      .then((cfg) => {
        preferredBuildType = cfg.preferred_build_type === 'validate' ? 'validate' : 'mvn';
      })
      .catch(() => {
        /* missing/corrupt config → keep the default */
      });
    const add = (f: UnlistenFn) => unlisteners.push(f);
    // Lines normally arrive in batches (`arbor://bennu/output-batch`, one event for many lines — see the
    // backend's `event_batch`); the per-line topics below are the same payloads one at a time, and
    // stay for a backend that does not batch.
    const onBuildLine = (p: { text: string } & LogAnnotation) =>
      flushBuildOutput({ text: p.text, stream: 'out', level: p.level, pieces: p.pieces });
    const onRunLine = (p: { run_id: string; stream: string; text: string } & LogAnnotation) => {
      noteTomcatOutput(p.run_id, p.text);
      flushRunEvents({
        kind: 'out',
        runId: p.run_id,
        line: { text: p.text, stream: p.stream === 'stderr' ? 'err' : 'out', level: p.level, pieces: p.pieces },
      });
    };
    add(
      await listen<{ events: { topic: string; payload: unknown }[] }>('arbor://bennu/output-batch', (e) => {
        for (const { topic, payload } of e.payload.events ?? []) {
          if (topic === 'arbor://bennu/run-output') onRunLine(payload as Parameters<typeof onRunLine>[0]);
          else if (topic === 'arbor://bennu/build-output') onBuildLine(payload as Parameters<typeof onBuildLine>[0]);
        }
      }),
    );
    add(await listen<{ text: string } & LogAnnotation>('arbor://bennu/build-output', (e) => onBuildLine(e.payload)));
    add(
      await listen<{ done: number; total: number }>('arbor://bennu/validate-progress', (e) => {
        flushValidateProgress({ done: e.payload.done, total: e.payload.total });
      }),
    );
    add(
      await listen<{ run_id: string; stream: string; text: string } & LogAnnotation>('arbor://bennu/run-output', (e) =>
        onRunLine(e.payload),
      ),
    );
    add(
      await listen<{ run_id: string; code: number | null }>('arbor://bennu/run-exit', (e) =>
        flushRunEvents({ kind: 'exit', runId: e.payload.run_id, code: e.payload.code }),
      ),
    );
    add(
      // A breakpoint firing in a program you were not reading pulls the console to it, the way it
      // pulls the whole window forward (`surface`). The session id IS the run id, so the tab is a
      // lookup — and the Debug panel follows the tab, which keeps the two agreeing about which
      // program is being looked at.
      await listen<{ session_id: string }>('arbor://bennu/debug-paused', (e) => {
        const tab = tabForRun(e.payload.session_id);
        if (tab && tab.id !== activeTabId) focusTab(tab.id);
      }),
    );
    add(
      // An Attach tab has no process whose exit would end it: its run is the debug session, so the
      // session ending — a detach, or the JVM going away — is what finishes the tab.
      await listen<{ session_id: string; status: string }>('arbor://bennu/debug-status', (e) => {
        if (e.payload.status !== 'terminated') return;
        const tab = tabForRun(e.payload.session_id);
        if (tab?.spec.kind === 'attach' && tab.live) detached(tab.id);
      }),
    );
    add(
      // A program the assistant started under the debugger gets a console tab like any launch of
      // the user's, so its output and its stops are read where they are expected.
      await listen<AssistantRunEvent>('arbor://bennu/assistant-run', (e) => adoptRun(e.payload)),
    );
    return detach;
  }
  function detach() {
    for (const f of unlisteners) f();
    unlisteners = [];
    attached = false;
  }

  /** Compile the project. Opens the Build dock (unless `focus` is false — a compile that is
   *  the first half of a launch belongs on the Run console, not on Maven's log), streams the
   *  log, resolves with the parsed result (or null on a hard failure). No-op while already
   *  building. */
  async function build(root: string, focus = true, module = ''): Promise<BuildResult | null> {
    // Queued behind an earlier build or validation of THIS project; another project's does not
    // make it wait. The panel's log and result describe the build that ran last.
    return locks.run(rootKey(root), async () => {
      ok = null;
      tool = '';
      diagnostics = [];
      clearLog();
      if (focus) bennuUiStore.showBottom('build');
      push(module ? `Compiling ${module}…` : `Compiling ${root}…`, 'meta');
      try {
        const res = await ipcBuild(root, module);
        tool = res.tool;
        ok = res.ok;
        diagnostics = res.diagnostics;
        diagnosticsAt = Date.now();
        push(
          res.ok
            ? `Build succeeded (${res.tool}).`
            : `Build failed (${res.tool}) — ${res.diagnostics.length} problem(s).`,
          res.ok ? 'meta' : 'err',
        );
        return res;
      } catch (e) {
        ok = false;
        push(`Build error: ${e instanceof Error ? e.message : String(e)}`, 'err');
        return null;
      }
    });
  }

  /**
   * Build a Patina mod: the real compiler runs on the whole mod (in the Patina package) and the Build panel shows what it said —
   * checker and compiler problems with `file:line:col`, the counts, the capabilities and host functions the mod uses, and the
   * schemas. Nothing is produced (a mod is compiled from sources at every load). `path` is a `.ptn` of the mod or its folder; `root`
   * is the open project, whose build lane this takes so it does not overlap a Maven or Cargo build. Resolves with the report, or null
   * on a hard failure (the package missing or older than `build`: the log says which).
   */
  async function buildPatinaMod(root: string, path: string, focus = true): Promise<PatinaBuildReport | null> {
    return locks.run(rootKey(root), async () => {
      ok = null;
      tool = '';
      diagnostics = [];
      clearLog();
      if (focus) bennuUiStore.showBottom('build');
      push(`Building the Patina mod of ${path}…`, 'meta');
      try {
        const res = await ipcPatinaBuild(path);
        tool = 'patina';
        ok = res.ok;
        diagnostics = toBuildDiagnostics(res);
        diagnosticsAt = Date.now();
        push(patinaHeadline(res), res.ok ? 'meta' : 'err');
        return res;
      } catch (e) {
        ok = false;
        push(`Build error: ${e instanceof Error ? e.message : String(e)}`, 'err');
        return null;
      }
    });
  }

  /** Validate the WHOLE project without compiling (the `validate` build type): stream progress,
   *  collect timing stats + diagnostics. Opens the Build dock. No-op while already busy. Shares the
   *  BE single-run guard with the Maven build, so a concurrent start is refused there too. */
  async function validateProject(root: string): Promise<ProjectValidationResult | null> {
    // One validation at a time (its progress and result are single), and it takes its project's
    // lane, so a build of the same project waits for it rather than being refused by the backend.
    if (validating) return null;
    validating = true;
    validatingRoot = root;
    return locks.run(rootKey(root), async () => {
      validationResult = null;
      validateProgress = { done: 0, total: 0 };
      clearLog();
      bennuDiagnosticsStore.clearProjectDiagnostics();
      bennuUiStore.showBottom('build');
      push(`Validating ${root} (no compile)…`, 'meta');
      try {
        const res = await ipcValidateProject(root);
        validationResult = res;
        // Route the per-file diagnostics to the Problems panel (where problems belong).
        bennuDiagnosticsStore.setProjectDiagnostics(res.diagnostics);
        push(
          `Validated ${res.total_files} file(s) in ${formatMs(res.total_ms)} — ` +
            `${res.error_count} error(s), ${res.warning_count} warning(s). ` +
            `avg ${res.avg_ms.toFixed(1)}ms, max ${res.max_ms}ms` +
            (res.max_file ? ` (${res.max_file.split('/').pop()})` : ''),
          res.error_count > 0 ? 'err' : 'meta',
        );
        return res;
      } catch (e) {
        push(`Validation error: ${e instanceof Error ? e.message : String(e)}`, 'err');
        return null;
      } finally {
        validating = false;
        validateProgress = null;
      }
    });
  }

  /** Cancel the running whole-project validation (the Build panel's Cancel while validating). The BE
   *  stops the sweep and discards its partial results; the in-flight `validateProject` promise then
   *  resolves with an empty result. Best-effort. */
  async function cancelValidation(): Promise<void> {
    if (!validating) return;
    try {
      await ipcCancelValidation(validatingRoot);
    } catch {
      /* best-effort — the BE may already have finished */
    }
  }

  /** Persist the preferred build type (filesystem config) and update the reactive state. Merges into
   *  the existing config so the other bennu settings are preserved. */
  async function setPreferredBuildType(type: BuildType): Promise<void> {
    preferredBuildType = type;
    try {
      const cfg = await getBennuConfig();
      await setBennuConfig({ ...cfg, preferred_build_type: type });
    } catch {
      /* best-effort persistence — the in-memory choice still applies this session */
    }
  }

  /**
   * Run the preferred build type for `root` (the split-button main action + Ctrl+F9). With a `.ptn` file active
   * (`activeFile`) it builds that file's Patina mod instead — see {@link buildPatinaMod}.
   *
   * "Validate (no compile)" is the whole-project **Java** analysis sweep, so on a Cargo
   * project it is not an alternative — it is a different language's feature. The
   * preference is per-profile, not per-project, so a user who left it on `validate` while
   * working on a Java tree would otherwise press Ctrl+F9 on a Rust one and get an empty
   * sweep instead of `cargo check`. The stored preference is left untouched: it still
   * applies to the Java projects it was chosen for.
   */
  async function runPreferred(root: string, activeFile?: string | null): Promise<void> {
    // A Patina file in the editor: the build is the mod's, whatever the project around it is (a Voriz checkout is a Cargo project).
    if (isPatinaPath(activeFile)) {
      await buildPatinaMod(root, activeFile!);
      return;
    }
    if (preferredBuildType === 'validate' && !projectStore.isCargo) {
      await validateProject(root);
    } else {
      await build(root);
    }
  }

  /**
   * Build, then — if the compile is clean — launch the program, with its output going to
   * the Run console.
   *
   * The compile is part of the launch, so the console narrates it ("Compiling…", and what
   * went wrong if it did) while Maven's own log goes where build logs go. Being sent to the
   * Build panel and then having to come back is the reason a Run tool window exists at all.
   */
  /**
   * Open a console tab for a launch about to happen, and return its id.
   *
   * Shared by both launchers because everything here is about the *console* rather than about what
   * is being run: the tab strip's capacity, which tab is in front, and the window that output can
   * arrive in before the backend has answered with a run id.
   */
  function openTab(spec: RunSpec, label: string, subject: string): string {
    tabSeq += 1;
    const id = `rt-${tabSeq}`;
    const tab: RunTab = {
      id,
      label,
      subject,
      command: '',
      workingDir: '',
      lines: [],
      runId: null,
      live: false,
      stopping: false,
      finished: false,
      exitCode: null,
      durationMs: null,
      startedAt: 0,
      spec,
    };
    // Oldest FINISHED tabs go first — never the one that is still running.
    const kept = tabs.slice();
    while (kept.length >= MAX_TABS) {
      const victim = kept.findIndex((t) => !t.live);
      if (victim === -1) break;
      kept.splice(victim, 1);
    }
    tabs = [...kept, tab];
    focusTab(id);
    bennuUiStore.showBottom('run');
    return id;
  }

  /** Open a console tab for a run the assistant already started (the backend launched it). The
   *  output that arrived before this tab existed is replayed by {@link claimRun}. */
  function adoptRun(p: AssistantRunEvent) {
    const spec: JvmRunSpec = {
      kind: 'jvm',
      root: p.root,
      module: p.module,
      mainClass: p.main_class,
      args: p.args,
      vmArgs: p.vm_args,
      workingDir: p.working_dir ?? '',
      env: {},
      label: p.label,
      debug: true,
      debugSuspend: p.suspend,
      classpathScope: p.classpath_scope,
    };
    const id = openTab(spec, p.label, p.main_class);
    patchTab(id, { live: true, startedAt: Date.now() });
    claimRun(id, p.run_id, { command: p.command ?? '', workingDir: p.working_dir ?? '' });
  }

  /**
   * Compile what a launch will run, narrating into its console tab. `true` when the classes are
   * current; on `false` the tab is already marked finished and says why.
   *
   * One function for the two launchers that start a JVM on the project's own classes (an
   * application and a Tomcat), so "what counts as a usable build" is decided once.
   */
  async function compileBeforeRun(id: string, root: string, module: string): Promise<boolean> {
    pushTo(
      id,
      locks.isBusy(rootKey(root)) ? 'Waiting for the build in progress on this project…' : 'Compiling…',
      'meta',
    );
    // Only the module being run (and what it is built from) — see `bennu_build`'s `module`.
    const res = await build(root, false, module);
    if (res?.ok && res.tool === 'up-to-date') {
      // Worth saying: the launch was instant because there was nothing to compile, not
      // because the compile was skipped by accident.
      pushTo(id, 'Up to date — nothing to compile.', 'meta');
    }
    if (!res || !res.ok) {
      const n = res?.diagnostics.length ?? 0;
      pushTo(
        id,
        n > 0
          ? `Build failed — ${n} problem(s). The Build panel has the log.`
          : 'Build failed. The Build panel has the log.',
        'err',
      );
      patchTab(id, { finished: true });
      return false;
    }
    if (res.tool === 'javac') {
      // The fallback compiles into `target/bennu-classes`, which no run classpath reads: launching
      // now would run whatever `target/classes` held before, and look exactly like a fresh build.
      pushTo(
        id,
        'Maven could not be started, so the classes this run would use were not rebuilt. ' +
          'Check that Maven is installed (or the project has mvnw), then run again.',
        'err',
      );
      patchTab(id, { finished: true });
      return false;
    }
    return true;
  }

  /**
   * Start Tomcat for a configuration: compile, then let the backend generate the server's base and
   * start it. The console is the server's own — Stop kills it, ⟳ repeats the launch, and the
   * debugger attaches the way it does for any JVM.
   */
  async function launchTomcat(spec: TomcatRunSpec): Promise<void> {
    const id = openTab(spec, spec.label, `Tomcat :${spec.cfg.tomcat.httpPort}`);
    if (!(await compileBeforeRun(id, spec.root, spec.cfg.module.trim()))) return;

    patchTab(id, { live: true, startedAt: Date.now() });
    try {
      const handle = await ipcRunTomcat(spec.root, runConfigToDto(spec.cfg), {
        env: spec.env,
        debug: spec.debug,
      });
      claimRun(id, handle.run_id, { command: handle.command, workingDir: handle.working_dir });
    } catch (e) {
      patchTab(id, { live: false, finished: true });
      // The refusals — a port in use, a Tomcat that needs a newer Java — name what to change, so they
      // are kept in the tab beside the launch that did not happen.
      pushTo(id, `Could not start: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  }

  /** Runs whose browser has already been opened, so a restart that prints the line again does not
   *  open a second tab. */
  const browserOpened = new Set<string>();

  /** Open the application once Tomcat says it has started — the line `catalina` prints last. */
  function noteTomcatOutput(runId: string, text: string) {
    if (!text.includes('Server startup in') || browserOpened.has(runId)) return;
    const tab = tabForRun(runId);
    if (!tab || tab.spec.kind !== 'tomcat') return;
    browserOpened.add(runId);
    const t = tab.spec.cfg.tomcat;
    if (!t.openBrowser) return;
    const path = t.contextPath.trim() || '/';
    void openUrl(`http://localhost:${t.httpPort}${path.endsWith('/') ? path : path + '/'}`);
  }

  async function launch(spec: JvmRunSpec): Promise<void> {
    // A launch is never refused for a compile in flight: another project's compile does not
    // concern it, and an earlier one of THIS project is waited for (see `build`). A program already
    // RUNNING is no reason at all — a server and the client that talks to it are two runs.
    const cls = spec.mainClass.trim();
    if (!cls) return;

    // A new tab, not a cleared buffer: the previous run stays readable beside this one.
    const id = openTab(spec, spec.label || cls.split('.').pop() || cls, cls);
    if (!(await compileBeforeRun(id, spec.root, spec.module))) return;

    patchTab(id, { live: true, startedAt: Date.now() });
    try {
      const handle = await ipcRun(spec.root, cls, {
        module: spec.module,
        args: spec.args,
        vmArgs: spec.vmArgs,
        workingDir: spec.workingDir,
        env: spec.env,
        debug: spec.debug,
        debugSuspend: spec.debugSuspend,
        classpathScope: spec.classpathScope,
      });
      claimRun(id, handle.run_id, {
        command: handle.command,
        workingDir: handle.working_dir,
      });
    } catch (e) {
      patchTab(id, { live: false, finished: true });
      pushTo(id, `Could not start: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  }

  /**
   * Attach the debugger to a JVM that is already running, narrating into a console tab.
   *
   * A refusal — nothing listening, a port that is not a debug port — is a toast with the backend's
   * own words (they name the port and what was missing) and is kept in the tab as well, so the
   * transcript says why this one never attached.
   */
  async function launchAttach(spec: AttachRunSpec): Promise<void> {
    const where = `127.0.0.1:${spec.port}`;
    const id = openTab(spec, spec.label || `JVM on ${spec.port}`, where);
    patchTab(id, { live: true, startedAt: Date.now(), command: `attach ${where}` });
    pushTo(id, `Attaching to ${where}…`, 'meta');
    try {
      const handle = await debugAttach(spec.root, spec.port);
      claimRun(id, handle.session_id);
      pushTo(id, 'Attached. The program keeps running; Stop detaches and leaves it running.', 'meta');
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      patchTab(id, { live: false, finished: true });
      pushTo(id, message, 'err');
      toastStore.show(message, 'error');
    }
  }

  /**
   * Launch a script, streaming into the Run console.
   *
   * No compile step and no build guard: a script is not built, and it is not what serializes on
   * `target/` either. The refusals — a `.bat` on a Mac, a `.sh` on a Windows box with no Git Bash
   * — arrive from the backend as an error, and are printed into the tab rather than swallowed into
   * a toast: the answer names a program and a place to install it, and that is worth keeping on
   * screen next to what you tried to run.
   */
  async function launchScript(spec: ScriptRunSpec): Promise<void> {
    const name = spec.file.split(/[\\/]/).pop() ?? spec.file;
    const id = openTab(spec, spec.label || name, name);
    patchTab(id, { live: true, startedAt: Date.now() });
    try {
      const handle = await ipcRunScript(spec.root, spec.file, {
        args: spec.args,
        workingDir: spec.workingDir,
        env: spec.env,
        shell: spec.shell,
      });
      claimRun(id, handle.run_id, { command: handle.command, workingDir: handle.working_dir });
    } catch (e) {
      patchTab(id, { live: false, finished: true });
      pushTo(id, `Could not start: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  }

  /**
   * Launch a cargo command, streaming into the Run console.
   *
   * No compile step, and that is the whole difference from {@link launch}: a cargo subcommand *is*
   * the build, so prefixing it with one would compile the workspace twice. The console narrates the
   * command instead, since `cargo check` on a cold workspace is a minute of silence otherwise.
   */
  async function launchCargo(spec: CargoRunSpec): Promise<void> {
    // See `launch`: the compile is what serializes, not the running.
    if (building) return;
    const id = openTab(spec, spec.label, spec.invocation.command);
    patchTab(id, { live: true, startedAt: Date.now() });
    try {
      // The one difference: a debug launch has to build first, because a native binary cannot be
      // debugged by starting it differently the way a JVM can — the debugger has to be what starts it.
      const handle = spec.debug
        ? await ipcCargoDebug(spec.root, spec.invocation, {
            workingDir: spec.workingDir,
            env: spec.env,
          })
        : await ipcCargoRun(spec.root, spec.invocation, {
            workingDir: spec.workingDir,
            env: spec.env,
          });
      claimRun(id, handle.run_id, {
        command: handle.command,
        workingDir: handle.working_dir,
      });
    } catch (e) {
      patchTab(id, { live: false, finished: true });
      // The backend's message carries the install hint when a rustup component is what is missing —
      // which is the difference between "clippy is broken" and "clippy is not installed".
      pushTo(id, `Could not start: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  }

  /**
   * Launch Maven goals, streaming into the Run console.
   *
   * No compile step, for the same reason a cargo command has none: this *is* the build. What the
   * console adds over a terminal is that the tab is the run — Stop kills the tree, ⟳ repeats it
   * with the profiles it had, and the log is annotated like every other.
   */
  async function launchMaven(spec: MavenRunSpec): Promise<void> {
    const id = openTab(spec, spec.label, spec.goals.join(' '));
    patchTab(id, { live: true, startedAt: Date.now() });
    try {
      const handle = await ipcMavenGoal(spec.root, spec.goals, {
        module: spec.module,
        profiles: spec.profiles,
        skipTests: spec.skipTests,
        offline: spec.offline,
      });
      claimRun(id, handle.run_id, { command: handle.command, workingDir: handle.working_dir });
    } catch (e) {
      patchTab(id, { live: false, finished: true });
      // Printed into the tab rather than swallowed into a toast: when the reason is "no Maven
      // launcher was found", it is the sentence that says what to install, and it belongs next to
      // the goal that did not run.
      pushTo(id, `Could not start: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  }

  /** Start a Gradle task run in its own console tab — `launchMaven`'s twin. */
  async function launchGradle(spec: GradleRunSpec): Promise<void> {
    const id = openTab(spec, spec.label, spec.tasks.join(' '));
    patchTab(id, { live: true, startedAt: Date.now() });
    try {
      const handle = await ipcGradleTask(spec.root, spec.tasks, {
        module: spec.module,
        skipTests: spec.skipTests,
        offline: spec.offline,
      });
      claimRun(id, handle.run_id, { command: handle.command, workingDir: handle.working_dir });
    } catch (e) {
      patchTab(id, { live: false, finished: true });
      // Printed into the tab rather than swallowed into a toast, for the same reason as Maven's:
      // "no Gradle launcher was found" is the sentence that says what to install.
      pushTo(id, `Could not start: ${e instanceof Error ? e.message : String(e)}`, 'err');
    }
  }

  /**
   * Launch a named run configuration — every field of it, which is the difference between a
   * run configuration and a main class.
   *
   * The one place that knows a configuration's KIND decides who runs it: an application
   * goes to the JVM launcher and the Run console, a `junit` one to the test runner and the
   * Tests panel. Callers (▷, the selector, the editor) say "run this configuration" and are
   * not each required to know the difference.
   */
  async function runConfig(root: string, cfg: RunConfig, debug = false): Promise<void> {
    if (!isRunKind(cfg.kind)) {
      // Written by a newer Bennu. Say so rather than launching some approximation of it.
      bennuUiStore.showBottom('run');
      pushRun(`“${cfg.name}” is a ${cfg.kind} configuration, which this version cannot run.`, 'err');
      return;
    }
    if (cfg.kind === 'attach') {
      // Nothing to run: an Attach configuration only ever debugs. ▶ says so instead of doing
      // something else under the Run button's name.
      if (!debug) {
        toastStore.show(
          `“${cfg.name}” attaches to a running JVM, so it only debugs — use Debug (Shift+F9).`,
          'info',
        );
        return;
      }
      const port = attachPortOf(cfg);
      if (port === null) {
        toastStore.show(`“${cfg.name}” has no valid port: use a number from 1 to 65535.`, 'error');
        return;
      }
      await launchAttach({ kind: 'attach', root, port, label: cfg.name });
      return;
    }
    const env = await launchEnv(root, cfg);
    if (!env) return;
    if (cfg.kind === 'tomcat') {
      if (!cfg.tomcat.home.trim()) {
        bennuUiStore.showBottom('run');
        pushRun(`“${cfg.name}” has no Tomcat chosen — pick an installation or download one in the configuration.`, 'err');
        return;
      }
      await launchTomcat({ kind: 'tomcat', root, cfg, env, label: debug ? `Debug ${cfg.name}` : cfg.name, debug });
      return;
    }
    if (cfg.kind === 'cargo') {
      // Debugging a cargo configuration is the configuration you have, with a debugger. The backend
      // builds the target first and launches the binary under an adapter — `cargo run` cannot be
      // debugged directly, because it execs the program itself and never hands anyone a path.
      await launchCargo({
        kind: 'cargo',
        root,
        invocation: cargoInvocationOf(cfg),
        workingDir: cfg.workingDir.trim(),
        env,
        label: debug ? `Debug ${cfg.name}` : cfg.name,
        debug,
      });
      return;
    }
    if (cfg.kind === 'script') {
      const file = cfg.scriptFile.trim();
      if (!file) {
        bennuUiStore.showBottom('run');
        pushRun(`“${cfg.name}” has no script to run — name one in the configuration.`, 'err');
        return;
      }
      if (debug) {
        // There is no debugger to attach here: a shell script's "debugger" is `set -x`, and
        // pretending otherwise by running it plainly under a Debug button would be a lie about
        // what just happened.
        bennuUiStore.showBottom('run');
        pushRun('A script configuration cannot be debugged — running it instead.', 'err');
      }
      await launchScript({
        kind: 'script',
        root,
        file,
        shell: cfg.scriptShell,
        args: splitArgs(cfg.programArgs),
        workingDir: cfg.workingDir.trim(),
        env,
        label: cfg.name,
      });
      return;
    }
    if (cfg.kind === 'junit') {
      if (debug) {
        // Maven forks its own JVM for Surefire, so the agent would have to go through
        // `argLine` rather than onto our command line — a different launch path, not a flag.
        // Saying so beats silently running the tests without a debugger attached.
        bennuUiStore.showBottom('run');
        pushRun('Debugging a JUnit configuration is not supported yet — running it instead.', 'err');
      }
      await bennuTestStore.run(root, testScopeOf(cfg));
      return;
    }
    // A Spring Boot configuration need not name its class: a Boot module has exactly one
    // `@SpringBootApplication`, so asking would be asking a question with one answer.
    const cls = cfg.mainClass.trim() || (await bootClassOf(root, cfg));
    if (!cls) {
      bennuUiStore.showBottom('run');
      pushRun(
        cfg.kind === 'springboot'
          ? 'No @SpringBootApplication class found in this module — name one in the configuration.'
          : 'This configuration has no main class.',
        'err',
      );
      return;
    }
    await launch({
      kind: 'jvm',
      root,
      module: cfg.module.trim(),
      mainClass: cls,
      args: splitArgs(cfg.programArgs),
      vmArgs: vmArgsOf(cfg),
      workingDir: cfg.workingDir.trim(),
      env,
      label: cfg.name,
      debug,
      // Only meaningful under the debugger, and only when the configuration asked: a launch
      // that begins frozen is the exception, not the default.
      debugSuspend: debug && cfg.debugSuspend,
      classpathScope: cfg.classpathScope,
    });
  }

  /**
   * The environment `cfg` launches with: its `.env` file, read **now**, with the rows typed in the
   * configuration on top. Read at every launch rather than imported once, so the file stays the
   * source of truth.
   *
   * `null` when the file was named and could not be read — reported in the Run console, and the
   * launch is abandoned: starting a service without the database password the file was meant to
   * supply fails later, further from the cause, and sometimes against the wrong database.
   */
  async function launchEnv(root: string, cfg: RunConfig): Promise<Record<string, string> | null> {
    const own = envRecord(cfg.env);
    const file = cfg.envFile.trim();
    if (!file) return own;
    try {
      return { ...(await ipcLoadEnvFile(root, file)), ...own };
    } catch (e) {
      bennuUiStore.showBottom('run');
      pushRun(e instanceof Error ? e.message : String(e), 'err');
      return null;
    }
  }

  /** The `@SpringBootApplication` entry point of `cfg`'s module, when there is exactly one.
   *  Empty for anything else — including two of them, which is a real ambiguity and not
   *  something to resolve by picking the first. */
  async function bootClassOf(root: string, cfg: RunConfig): Promise<string> {
    if (cfg.kind !== 'springboot') return '';
    const found = (await bennuMainClassStore.load(root)).filter(
      (m) => m.spring_boot && (!cfg.module.trim() || m.module === cfg.module.trim()),
    );
    return found.length === 1 ? found[0].fqcn : '';
  }

  /**
   * The VM arguments a configuration launches with: what was typed, plus — for a Spring Boot
   * one — its profiles as `-Dspring.profiles.active=…`.
   *
   * Appended rather than merged: a typed `-Dspring.profiles.active` would be overridden by
   * the later one, so whoever filled in the Profiles field wins over whoever left a stale
   * value in VM arguments. Adding it here and not in the field itself keeps the two
   * separately editable, which is the reason the field exists.
   */
  function vmArgsOf(cfg: RunConfig): string[] {
    const args = splitArgs(cfg.vmArgs);
    const profiles = cfg.profiles.trim();
    if (cfg.kind === 'springboot' && profiles) {
      args.push(`-Dspring.profiles.active=${profiles}`);
    }
    return args;
  }

  /** A `junit` configuration's two fields as the runner's scope. An empty target degrades to
   *  "everything" rather than running a scope that names nothing. */
  function testScopeOf(cfg: RunConfig): TestScope {
    const target = cfg.testTarget.trim();
    if (!target) return { kind: 'all' };
    if (cfg.testScope === 'module') return { kind: 'module', module: target };
    if (cfg.testScope === 'class') return { kind: 'classes', classes: [target] };
    return { kind: 'all' };
  }

  /**
   * Run the ACTIVE run configuration for `root` (the titlebar ▶ / Shift+F10 path).
   *
   * With no configuration yet, it does not give up: it scans the project for entry points
   * and, when there is exactly ONE, creates the configuration and runs it. A project with a
   * single `main` needing you to open an editor and type its fully-qualified name before ▶
   * does anything is a button that does not work. Several entry points is a real question,
   * so that returns false and the caller opens the editor.
   */
  async function runActive(root: string, debug = false): Promise<boolean> {
    const cfg = bennuRunConfigStore.activeFor(root);
    // A Spring Boot configuration is runnable without a class of its own — `runConfig`
    // resolves the module's `@SpringBootApplication`. So is a Cargo one, which has a command
    // rather than a class.
    if (cfg && (cfg.mainClass.trim() || cfg.kind !== 'application')) {
      await runConfig(root, cfg, debug);
      return true;
    }
    if (bennuRunConfigStore.configsFor(root).length) return false;

    // A Cargo project has no `main` class to scan for; its entry points are the workspace's binary
    // targets. One of them is an answer; several is a real ambiguity `cargo run` itself refuses to
    // resolve, so the editor opens instead of launching the wrong program.
    if (projectStore.isCargo) return await runSoleCargoBinary(root, debug);

    const found = await bennuMainClassStore.load(root);
    if (found.length !== 1) return false;
    const only = found[0];
    // A Boot entry point makes a Spring Boot configuration, not a bare Application — so its
    // Profiles field is there the first time you go looking for it.
    const id = bennuRunConfigStore.create(
      root,
      only.spring_boot ? 'springboot' : 'application',
      {
        name: only.fqcn.split('.').pop() || only.fqcn,
        mainClass: only.fqcn,
        module: only.module ?? '',
      },
    );
    bennuRunConfigStore.setActive(root, id);
    const created = bennuRunConfigStore.activeFor(root);
    if (created) await runConfig(root, created, debug);
    return true;
  }

  /**
   * "Attach to JVM…": attach with the active Attach configuration, else with the first one the
   * project has. With none, one is created (port 5005) and the editor opens on it, because the
   * port is the one thing the user has to confirm before anything can happen.
   */
  async function attachToJvm(root: string): Promise<void> {
    const active = bennuRunConfigStore.activeFor(root);
    const cfg = active?.kind === 'attach'
      ? active
      : bennuRunConfigStore.configsFor(root).find((c) => c.kind === 'attach');
    if (!cfg) {
      const id = bennuRunConfigStore.create(root, 'attach');
      bennuRunConfigStore.setActive(root, id);
      bennuUiStore.openRunConfig();
      return;
    }
    bennuRunConfigStore.setActive(root, cfg.id);
    await runConfig(root, cfg, true);
  }

  /**
   * Create and run a Cargo configuration for the workspace's ONLY binary, if there is one.
   *
   * The Cargo counterpart of the single-`main` shortcut above, and it exists for the same reason: a
   * project with one binary should not need you to open a form and fill in a crate name before ▶
   * does anything. Returns false when there is no single answer, and the caller opens the editor.
   */
  async function runSoleCargoBinary(root: string, debug: boolean): Promise<boolean> {
    const ws = await cargoWorkspace(root).catch(() => null);
    if (!ws) return false;
    const bins = ws.crates.flatMap((c) =>
      c.targets.filter((t) => t.kind === 'bin').map((t) => ({ crate: c.name, target: t.name })),
    );
    if (bins.length !== 1) return false;
    const only = bins[0];
    const id = bennuRunConfigStore.create(root, 'cargo', {
      name: only.target,
      module: only.crate,
      cargoCommand: 'run',
      cargoTargetKind: 'bin',
      cargoTarget: only.target,
      cargoWorkspace: false,
    });
    bennuRunConfigStore.setActive(root, id);
    const created = bennuRunConfigStore.activeFor(root);
    if (created) await runConfig(root, created, debug);
    return true;
  }

  /**
   * Repeat a run, exactly — the ⟳ on a tab repeats THAT tab's run, not the most recent one.
   * Without a tab id it repeats the one you are looking at, which is what the header's ⟳
   * means. The result is a new tab: a rerun is another run, and overwriting the transcript
   * you were comparing against is the thing tabs exist to prevent.
   */
  async function rerunApp(tabId?: string): Promise<void> {
    const from = tabId ? tabs.find((t) => t.id === tabId) : activeTab;
    if (!from) return;
    // Only THIS run is stopped, and only when it is still live: other tabs (other programs, other
    // projects) keep running — a rerun restarts one run, it is not a "stop everything".
    if (from.live) await stopTab(from.id);
    if (from.spec.kind === 'cargo') {
      await launchCargo(from.spec);
      return;
    }
    if (from.spec.kind === 'script') {
      await launchScript(from.spec);
      return;
    }
    if (from.spec.kind === 'maven') {
      await launchMaven(from.spec);
      return;
    }
    if (from.spec.kind === 'gradle') {
      await launchGradle(from.spec);
      return;
    }
    if (from.spec.kind === 'attach') {
      await launchAttach(from.spec);
      return;
    }
    if (from.spec.kind === 'tomcat') {
      await launchTomcat(from.spec);
      return;
    }
    if (from.spec.kind === 'external') {
      await externalRunners.get(from.spec.runner)?.rerun(from.spec.payload);
      return;
    }
    await launch(from.spec);
  }

  /**
   * The run a console verb acts on: the tab in front when it is live, else the only live one.
   *
   * The tab in front first, because the console shows one transcript and Stop under it means that
   * program. `null` rather than a guess when several are running and none of them is the one being
   * looked at — killing whichever happened to be first in the list is not a thing to do to a
   * program by accident.
   */
  function targetTab(): RunTab | null {
    if (activeTab?.live) return activeTab;
    return liveTabs.length === 1 ? liveTabs[0] : null;
  }

  /** Feed one line to the running program's stdin, echoing it into its tab — a terminal
   *  echoes what you type, and without it the transcript reads as the program answering
   *  questions nobody asked. */
  async function sendInput(text: string): Promise<void> {
    const tab = targetTab();
    if (!tab?.runId) return;
    pushTo(tab.id, text, 'in');
    try {
      await ipcRunInput(tab.runId, text);
    } catch (e) {
      pushTo(
        tab.id,
        `Could not write to the program: ${e instanceof Error ? e.message : String(e)}`,
        'err',
      );
    }
  }

  /** Stop the run in front — the backend kills the whole process tree. The tab stays `live`
   *  until the exit event lands, so the console shows "stopping…" instead of claiming the
   *  program is gone while it is still winding down. See {@link targetTab} for which run. */
  async function stop(): Promise<void> {
    const tab = targetTab();
    if (tab) await stopTab(tab.id);
  }

  /** Stop one specific run (not "the one in front") and wait, briefly, for its exit event so a
   *  rerun does not race the port the old process still holds. */
  async function stopTab(id: string): Promise<void> {
    const tab = tabs.find((t) => t.id === id);
    if (!tab?.runId) return;
    patchTab(tab.id, { stopping: true });
    await cancelRunOf(tab);
    for (let waited = 0; waited < 3000 && tabs.find((t) => t.id === id)?.live; waited += 100) {
      await new Promise((r) => setTimeout(r, 100));
    }
  }

  async function cancelRunOf(tab: RunTab): Promise<void> {
    if (!tab.runId) return;
    if (tab.spec.kind === 'external') {
      await externalRunners.get(tab.spec.runner)?.stop();
      return;
    }
    if (tab.spec.kind === 'attach') {
      // Nothing of ours to kill: Stop is a detach, and the program carries on without a debugger.
      await bennuDebugStore.detachSession(tab.runId);
      detached(tab.id);
      return;
    }
    try {
      await ipcCancelRun(tab.runId);
    } catch {
      // The exit event may already be in flight; if it never comes, the flag is cleared by
      // the next launch.
    }
  }

  // ── runs owned by another store ─────────────────────────────────────────────
  const externalRunners = new Map<string, ExternalRunner>();

  /** Register the verbs behind an `external` tab (Stop, ⟳). Idempotent per name. */
  function registerExternalRunner(name: string, runner: ExternalRunner) {
    externalRunners.set(name, runner);
  }

  /** Open a live console tab for a run another store drives; returns the tab id to write to. */
  function beginExternal(runner: string, payload: string, label: string, subject: string): string {
    const id = openTab({ kind: 'external', runner, payload }, label, subject);
    // `runId` only marks the tab as stoppable (Stop needs one); the runner owns the real thing.
    patchTab(id, { live: true, startedAt: Date.now(), runId: `external:${runner}` });
    return id;
  }

  /** One line into an external tab's transcript. */
  function externalLine(id: string, text: string, stream: RunLogLine['stream'] = 'out', log?: LogAnnotation) {
    pushTo(id, text, stream, log);
  }

  /** An external run ended. `stopped` = the user asked for it, which the console words differently. */
  function endExternal(id: string, opts: { stopped?: boolean; failed?: boolean } = {}) {
    const tab = tabs.find((t) => t.id === id);
    if (!tab || !tab.live) return;
    const durationMs = tab.startedAt ? Date.now() - tab.startedAt : null;
    patchTab(id, {
      live: false, runId: null, finished: true, durationMs, stopping: false,
      exitCode: opts.failed ? 1 : null,
    });
    const took = durationMs === null ? '' : ` after ${formatMs(durationMs)}`;
    pushTo(
      id,
      opts.failed ? `Stopped on an error${took}.` : opts.stopped ? `Stopped${took}.` : `Finished${took}.`,
      opts.failed ? 'err' : 'meta',
    );
  }

  /** Close a tab. A LIVE one is stopped first — closing the only window onto a program you
   *  started, and leaving it running, is how an orphan happens. */
  async function closeTab(id: string): Promise<void> {
    const tab = tabs.find((t) => t.id === id);
    if (!tab) return;
    if (tab.live && tab.runId && tab.spec.kind === 'attach') {
      // Closing the window onto a program we only attached to must not kill it.
      patchTab(tab.id, { stopping: true });
      await bennuDebugStore.detachSession(tab.runId);
    } else if (tab.live && tab.runId && tab.spec.kind === 'external') {
      await externalRunners.get(tab.spec.runner)?.stop();
    } else if (tab.live && tab.runId) {
      try {
        await ipcCancelRun(tab.runId);
      } catch {
        /* best-effort — it is going away either way */
      }
    }
    const i = tabs.findIndex((t) => t.id === id);
    const next = tabs.filter((t) => t.id !== id);
    tabs = next;
    if (activeTabId === id) {
      // The neighbour, the way every tab strip does it.
      focusTab((next[i] ?? next[i - 1] ?? next[next.length - 1] ?? null)?.id ?? null);
    }
  }

  return {
    get building() { return building; },
    get running() { return running; },
    get validating() { return validating; },
    /**
     * Busy = a compile or a validation is in flight — what disables the build / ▷ buttons.
     *
     * A live RUN is deliberately not part of it. Those two share the backend's build guard and
     * genuinely cannot overlap; a running program cannot stop you starting another one, which is
     * the whole point of a console with several tabs. Ask {@link running} for that.
     */
    get active() { return building || (validating && rootKey(validatingRoot) === currentKey()); },
    /** Every run in flight — what the console's tab strip marks live. */
    get liveTabs() { return liveTabs; },
    /** Whether Stop / stdin have an unambiguous target: see `targetTab`. */
    get canStop() { return targetTab() !== null; },
    get stopping() { return activeTab?.stopping ?? false; },
    get tool() { return tool; },
    get ok() { return ok; },
    get diagnostics() { return diagnostics; },
    /** When {@link diagnostics} were produced (epoch ms); 0 when no build has run. */
    get diagnosticsAt() { return diagnosticsAt; },
    /** The BUILD log (mvn / javac / validation). */
    get lines() { return lines; },

    // ── the Run console ───────────────────────────────────────────────────────
    // One tab per run. The singular getters below are the ACTIVE tab's — every consumer
    // outside the console itself is asking about the run you are looking at.
    /** Every run, oldest first — the console's tab strip. */
    get tabs() { return tabs; },
    get activeTabId() { return activeTabId; },
    get activeTab() { return activeTab; },
    /** Whether the ACTIVE tab is the one currently running. */
    get activeIsLive() { return activeTab?.live ?? false; },
    /** The active tab's output. */
    get runLines() { return activeTab?.lines ?? []; },
    /** The command line actually spawned (from the backend). */
    get runCommand() { return activeTab?.command ?? ''; },
    get runWorkingDir() { return activeTab?.workingDir ?? ''; },
    /** The run configuration's name, or the class for an ad-hoc launch. */
    get runLabel() { return activeTab?.label ?? ''; },
    get runExitCode() { return activeTab?.exitCode ?? null; },
    /** True once the active run has exited (however it exited). */
    get runFinished() { return activeTab?.finished ?? false; },
    get runDurationMs() { return activeTab?.durationMs ?? null; },
    /** Whether there is a run to repeat — any tab will do, ⟳ repeats the active one. */
    get canRerun() { return activeTab !== null; },
    /** Whether the console has anything to show at all. */
    get hasRunOutput() { return tabs.length > 0; },
    get validationResult() { return validationResult; },
    get validateProgress() { return validateProgress; },
    get preferredBuildType() { return preferredBuildType; },

    attach,
    registerExternalRunner,
    beginExternal,
    externalLine,
    endExternal,
    build,
    buildPatinaMod,
    validateProject,
    cancelValidation,
    runPreferred,
    setPreferredBuildType,
    runConfig,
    attachToJvm,
    moveTab,
    /** The environment a configuration launches with — its own rows over its env file — or `null` when the file could not be read (already reported in the console). */
    launchEnv,
    /**
     * Run a cargo command that is not a saved configuration — what the Cargo tool window's rows do.
     *
     * Ad-hoc on purpose: clicking `check` on a crate should not leave a configuration behind for
     * every crate you have ever checked. The tab still carries the invocation, so ⟳ repeats it.
     */
    /**
     * Run one main class, without a saved configuration — what the ▶ in the editor's gutter does.
     *
     * Ad-hoc for the same reason `runCargoCommand` is: pressing ▶ beside a `main` means "run
     * this, now", and leaving a configuration behind for every class anyone has ever glanced at
     * would turn the configuration list into a history of clicks. A run worth keeping is one you
     * name, in the dialog that exists for it.
     *
     * `runtime` scope and no arguments, which is what an unconfigured run *is*: a class needing
     * VM flags or a working directory is a class needing a configuration, and the gutter's menu
     * says so by offering to make one.
     */
    async runMainClass(
      root: string,
      opts: { mainClass: string; module?: string; label?: string; debug?: boolean },
    ): Promise<void> {
      await launch({
        kind: 'jvm',
        root,
        module: opts.module ?? '',
        mainClass: opts.mainClass,
        args: [],
        vmArgs: [],
        workingDir: '',
        env: {},
        label: opts.label ?? opts.mainClass.split('.').pop() ?? opts.mainClass,
        debug: !!opts.debug,
        debugSuspend: false,
        classpathScope: 'runtime',
      });
    },

    /**
     * Run a script file — what ▶ beside a `.sh` / `.cmd` / `.ps1` does.
     *
     * Ad-hoc like {@link runMainClass}: no arguments, no environment, the script's own directory.
     * A script that needs any of those is one you want a configuration for.
     */
    async runScript(root: string, file: string, opts: { args?: string[] } = {}): Promise<void> {
      await launchScript({
        kind: 'script',
        root,
        file,
        shell: '',
        args: opts.args ?? [],
        workingDir: '',
        env: {},
        label: file.split(/[\\/]/).pop() ?? file,
      });
    },

    /**
     * Run Maven goals that are not a saved configuration — what the Maven tool window's rows do.
     *
     * Ad-hoc for the same reason {@link runCargoCommand} is: pressing `install` on a module means
     * "install it, now", and leaving a configuration behind for every phase anyone has pressed
     * would turn the configuration list into a click history.
     *
     * The options travel WITH the run — the tab holds the profiles and the toggles that were set
     * when it was pressed, so ⟳ repeats the build that happened rather than the one the panel is
     * configured for by then.
     */
    async runMavenGoals(
      root: string,
      goals: string[],
      opts: {
        module?: string;
        profiles?: string[];
        skipTests?: boolean;
        offline?: boolean;
        label?: string;
      } = {},
    ): Promise<void> {
      const module = opts.module ?? '';
      const leaf = module ? module.split('/').filter(Boolean).pop() ?? module : '';
      await launchMaven({
        kind: 'maven',
        root,
        module,
        goals,
        profiles: opts.profiles ?? [],
        skipTests: !!opts.skipTests,
        offline: !!opts.offline,
        label: opts.label ?? (leaf ? `${goals.join(' ')} · ${leaf}` : goals.join(' ')),
      });
    },

    /**
     * Run Gradle tasks in a project of the build, in a console tab of their own. The counterpart of
     * {@link runMavenGoals}: the options travel WITH the run, so ⟳ repeats the build that happened.
     */
    async runGradleTasks(
      root: string,
      tasks: string[],
      opts: { module?: string; skipTests?: boolean; offline?: boolean; label?: string } = {},
    ): Promise<void> {
      const module = opts.module ?? '';
      const leaf = module ? module.split(':').filter(Boolean).pop() ?? module : '';
      await launchGradle({
        kind: 'gradle',
        root,
        module,
        tasks,
        skipTests: !!opts.skipTests,
        offline: !!opts.offline,
        label: opts.label ?? (leaf ? `${tasks.join(' ')} · ${leaf}` : tasks.join(' ')),
      });
    },

    async runCargoCommand(
      root: string,
      invocation: CargoInvocation,
      label: string,
      opts: { workingDir?: string; env?: Record<string, string>; debug?: boolean } = {},
    ): Promise<void> {
      await launchCargo({
        kind: 'cargo',
        root,
        invocation,
        label,
        workingDir: opts.workingDir ?? '',
        env: opts.env ?? {},
        // Under the debugger the binary is built first and launched by the adapter — see
        // `launchCargo`. Set by the ▶'s sibling lens (`rust-analyzer.debugSingle`).
        debug: opts.debug ?? false,
      });
    },
    runActive,
    rerunApp,
    sendInput,
    stop,
    closeTab,
    /** Show a tab. */
    showTab(id: string) {
      if (tabs.some((t) => t.id === id)) focusTab(id);
    },
    /** Clear the BUILD log + last result (the Build panel's "clear" action). */
    clear() {
      clearLog();
      diagnostics = [];
      ok = null;
      tool = '';
      validationResult = null;
    },
    /** Close every FINISHED run (the console's 🗑). The live one stays — clearing the console
     *  is a tidy-up, not a way to kill a program. */
    /** Empty the transcript of one run (the tab in front by default) and keep the run itself —
     *  live or finished, the tab stays: this is "clear console", not "close". */
    clearTabOutput(tabId?: string) {
      const id = tabId ?? activeTabId;
      if (id) patchTab(id, { lines: [] });
    },
    clearRun() {
      const live = tabs.filter((t) => t.live);
      tabs = live;
      focusTab(live[0]?.id ?? null);
    },
  };
}

export const bennuRunStore = createBennuRunStore();
