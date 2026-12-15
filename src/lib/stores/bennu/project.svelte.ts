/**
 * Bennu project store — the open Java project + its file tree + open-editor model.
 *
 * `openProject` resolves the manifest (modules / JDK / capabilities) and the file
 * tree; file source text is read lazily via `bennu_read_file` and cached (so
 * re-selecting a tab is instant and edits aren't re-read off disk). The editor
 * fan-out owns the live buffer: it pushes edits via `setSource(path, text)` and
 * reads `sourceOf(path)` / `activeSource`.
 *
 * Rune store — the single approved shape: private `$state`, a returned object of
 * getters + methods (see CLAUDE.md · "Store pattern").
 *
 * MOCK fallback — see `bennu-mock.ts`. `openProject` tries real IPC first and, if
 * `bennu-be` isn't attached (calls reject / BackendNotRunning), gracefully falls
 * back to the demo project so the shell is validatable without the backend. There
 * is also an explicit `loadDemo()` affordance. Remove both when the BE is live.
 */

import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import {
  moveToPackage as ipcMoveToPackage,
  openProject as ipcOpenProject,
  activateProject as ipcActivateProject,
  projectTree as ipcProjectTree,
  projectInfo as ipcProjectInfo,
  readFile as ipcReadFile,
  readFileForView as ipcReadFileForView,
  spliceFileLines as ipcSpliceFileLines,
  writeFile as ipcWriteFile,
  fileStamps as ipcFileStamps,
  renamePath as ipcRenamePath,
  isExternallyModifiedError,
  projectDiagnostics as ipcProjectDiagnostics,
} from '$lib/ipc/bennu';
import { projectModules, type ProjectModule } from '$lib/ipc/bennu/modules';
import {
  hasEcosystem, modulesFromKind, moduleOfFile, moduleRefs, ofKinds, type ModuleRef,
} from '$lib/components/bennu/project-modules';
// Splicing byte-offset edits into a source string — shared with the rename-preview apply, which is
// where it started.
import { applyByteEditsChecked } from '$lib/components/bennu/rename-apply';
import { isJavaFile } from '$lib/components/bennu/file-kind';
import { formatBuffer } from '$lib/ipc/bennu/format';
import { bennuFormatStyleStore } from './format-style.svelte';
import { javaKindStore } from './java-kinds.svelte';
import { bennuDebugStore } from './debug.svelte';
// Which files open as a preview instead of as text — one predicate, so the store (which
// decides whether to read the file at all), `saveText` (which refuses to write one) and the
// editor (which decides what to mount) cannot disagree about what has a buffer behind it.
import { opensAsPreview } from '$lib/utils/preview-files';
import { isDictionaryFile } from '$lib/utils/dictionary';
import { spliceLines } from '$lib/utils/line-splice';
import { isDelimitedFile } from '$lib/utils/delimited';
// Live re-index — kept in its own IPC file to avoid racing edits on index.ts.
import { didChange as ipcDidChange } from '$lib/ipc/bennu/nav';
// Told when the index changed under open files without a build (a new or deleted type).
import { bennuIndexStore } from './index.svelte';
import { bennuMainClassStore } from './main-classes.svelte';
// Local history — told about the one kind of change the editor cannot infer from its own
// actions. Kept in its own IPC file, like the rest of the per-domain bennu surface.
import { noteExternal as ipcNoteExternal } from '$lib/ipc/bennu/history';
// The Problems store — a save triggers a silent cross-file re-validation that refreshes it.
import { bennuDiagnosticsStore } from './diagnostics.svelte';
// Workspace store owns the SET of named workspaces + persistence; this store is the live runtime
// of the ACTIVE workspace only. It reports its session snapshot up on every change (see
// `persistWorkspace`). Circular import is safe: neither store touches the other at construction.
import { workspacesStore } from './workspaces.svelte';
// Projects that failed to open because their directory is gone. Circular import, safe for the same
// reason as the workspace store's: neither store touches the other at construction.
import { projectHealthStore } from './project-health.svelte';
// Autosave gate — the user's persisted preference (config-backed).
import { bennuSettingsStore } from './settings.svelte';
// Which tree rows are open, per project — written into each project's session (see
// `snapshotSession`). A leaf store: it imports nothing back from here.
import { treeExpansionStore } from './tree-expansion.svelte';
import { bennuNavStore } from './nav-history.svelte';
// Which files are open in which of the editor's two panes — a pure model; see its notes.
import {
  activate as activateTab, activeOf, allTabs, close as closeTab, closeAll as closeAllTabs,
  closeOthers as closeOtherTabs, closeToRight as closeTabsToRight, emptyPanes, focus as focusPaneIn,
  fromStored, merge as mergePanes, moveTo as moveTabTo, open as openTab, paneOf, reorder as reorderTabs, replacePath,
  toStored, type PaneIndex, type Panes,
} from './editor-panes';
import { directoryKeys, relativeKey } from '$lib/components/bennu/tree-expansion';
import { findNode, graftChildren, hasUnloaded, nextUnloadedOnTheWay, openAndUnlisted } from './tree-graft';
import type { ProjectSession } from '$lib/ipc/bennu/config';
import { composeSnapshot, inStoredOrder } from './session-snapshot';
import { createPendingPatches } from './pending-patches';
import type { ProjectInfo, SourceEdit, TreeNode } from '$lib/types/bennu';
import { toastStore } from '$lib/feedback/stores/toasts.svelte';
// MOCK — remove when bennu-be serves real data.
import { DEMO_PROJECT, DEMO_TREE, DEMO_ROOT, isDemoPath, demoReadFile } from './bennu-mock';

/** Extensions Bennu refuses to open in the text editor: opening a large binary would
 *  make `bennu_read_file` (UTF-8 decode) choke — a `.xcf` once froze the window. The
 *  guard is by extension (cheap, no read).
 *
 *  **Previewed files are not in this set** — images and `.docx` open as a preview instead (see
 *  {@link opensAsPreview}). What makes that safe is that they never enter the source cache at all: no
 *  text is read for them, so nothing downstream can mistake one for an empty buffer and write it
 *  back. `saveText` refuses them outright as the second line of that defence. */
const BINARY_EXTENSIONS = new Set([
  'svgz', 'xcf', 'psd', 'ai',
  'pdf', 'zip', 'jar', 'war', 'ear', 'class', 'exe', 'dll', 'so', 'dylib', 'bin',
  'o', 'obj', 'a', 'lib', '7z', 'gz', 'bz2', 'xz', 'tar', 'rar', 'iso', 'dmg',
  'mp3', 'mp4', 'm4a', 'wav', 'flac', 'ogg', 'avi', 'mov', 'mkv', 'webm',
  // `.eot` stays: no engine loads it, so there is nothing a viewer could show. Its three
  // siblings moved to `opensAsPreview` — see `isFontFile`.
  'eot', 'db', 'sqlite', 'mdb', 'keystore', 'jks',
]);

function isBinaryPath(path: string): boolean {
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf('.');
  if (dot < 0) return false;
  return BINARY_EXTENSIONS.has(name.slice(dot + 1).toLowerCase());
}

/** Canonical form of a file/dir path used as a tab key + `activeFilePath` + BE argument.
 *  Forward slashes only: Windows accepts them for every FS op, and the BE keys files by
 *  forward-slash paths (JSP include targets, the class index, the form-analysis include
 *  graph), while the OS file picker + project tree hand us native `\`. Normalizing at the
 *  store boundary means a file opened via ANY caller keys the SAME tab (no duplicates) and
 *  the active path matches the BE's string-keyed lookups. Drive-letter case is left as-is
 *  (Windows FS is case-insensitive; the BE compares paths component-wise). */
function canonPath(p: string): string {
  return p.replace(/\\/g, '/');
}

/** A project-tree node with every `path` in the subtree canonicalized (so tree selection —
 *  `selectedId` vs a node's id — matches the canonical `activeFilePath`). */
function canonTree(node: TreeNode): TreeNode {
  return { ...node, path: canonPath(node.path), children: node.children.map(canonTree) };
}

/** Debounce (ms) for the live re-index `bennu_did_change` on editor edits — long
 *  enough that a burst of keystrokes coalesces into one BE patch, short enough that
 *  completion/definition reflect an edit almost immediately. Never blocks typing
 *  (the call is fire-and-forget on the BE blocking pool). */
const REINDEX_DEBOUNCE_MS = 400;

/** Idle delay (ms) before autosave writes a modified buffer. Long enough that a burst of typing
 *  coalesces into one save; short enough that "did it save?" is never a worry. Save-on-tab-switch and
 *  save-on-window-blur cover the cases where you leave before this fires. */
const AUTOSAVE_DEBOUNCE_MS = 1200;

function createProjectStore() {
  let project = $state<ProjectInfo | null>(null);
  let tree = $state<TreeNode | null>(null);
  // True while the open project is the mock demo (backend absent / explicit demo).
  // MOCK — remove when bennu-be serves real data.
  let isDemo = $state(false);
  // Recently-opened project roots (session-only; the switcher lists them).
  let recentProjects = $state<string[]>([]);
  // Source cache keyed by absolute path. SvelteMap so reads are reactive.
  const sources = new SvelteMap<string, string>();
  // Encoding the file was decoded from, keyed by path (Phase 0 keeps it for later
  // round-tripping; the editor just displays the text).
  const encodings = new SvelteMap<string, string>();

  // ── External changes ──────────────────────────────────────────────────────────
  // The on-disk stamp each cached buffer corresponds to (see `FileStamp`). Every save
  // passes it back as the overwrite guard, and `checkExternalChanges` compares against a
  // fresh stat to notice a file something else rewrote. Plain Map — nothing renders a stamp.
  const stamps = new Map<string, string>();
  // Paths whose on-disk content diverged from our buffer AND whose buffer has unsaved
  // edits, so neither side can be discarded without asking. Reactive: the tab strip badges
  // them and the conflict modal is driven off it. Autosave is suspended for these — it
  // would only produce refused writes and a toast per attempt.
  const conflicted = new SvelteSet<string>();
  // Files too large for the editor (past the backend's per-read ceiling) that have a viewer: a
  // dictionary or a table export of tens of megabytes. They get a tab with NO buffer, like an image,
  // and their text lives here, read by the viewer's own call. saveText refuses them for the same
  // reason it refuses previews: a stray Ctrl+S must not write an empty buffer over the file.
  const viewerOnly = new SvelteSet<string>();
  const viewerTexts = new SvelteMap<string, string>();
  // What the viewer has written since it read the file, and the stamp that write left on disk. Plain
  // Maps on purpose: an edit is applied to the viewer's own rows, and a reactive text here would make
  // it re-parse a 30 MB file for every cell. A tab that is opened again reads the edited text.
  const viewerEdited = new Map<string, string>();
  const viewerStamps = new Map<string, string>();
  // Which files are open in which of the editor's two panes — see `editor-panes.ts`, which also keeps
  // the invariants. What the rest of the store and the app call "the open tabs" and "the active file"
  // is derived from it, so those stay what they always were: all of them, and the focused pane's.
  let panes = $state<Panes>(emptyPanes);
  const activeFilePath = $derived(activeOf(panes));
  const openFilePaths = $derived(allTabs(panes));

  // ── Where the caret was, per open tab ─────────────────────────────────────────
  // Persisted with the session, so a restart reopens the tabs *at the line you were on* rather
  // than at the top of each file. Absolute-path keyed and global like `sources`, because a file
  // opened from another workspace project is the same buffer wherever it is listed.
  //
  // Plain Map: nothing renders a caret from here. The editor reads it once, when it mounts a tab
  // it has no live view state for; from then on the live per-tab snapshot in `BennuEditor` is the
  // finer answer (it carries the scroll offset too) and this is only what gets written to disk.
  //
  // The scroll offset (pixels) rides with the caret: a caret alone reopens the tab on the right line
  // but with that line centred, not where the page was scrolled to.
  interface RememberedView { line: number; col: number; scroll?: number }
  const carets = new Map<string, RememberedView>();

  /** `"line:col"` or `"line:col:scroll"` ⇄ the view, for the persisted (TOML-friendly) form.
   *  Tolerant on the way in: anything that is not two positive integers (and an optional third) is
   *  "no remembered caret". The scroll is an optional suffix so a session written before it existed
   *  still reads. */
  function parseCaret(text: string): RememberedView | null {
    const m = /^(\d+):(\d+)(?::(\d+))?$/.exec(text.trim());
    if (!m) return null;
    const line = Number(m[1]);
    const col = Number(m[2]);
    if (!(line > 0 && col > 0)) return null;
    const scroll = m[3] ? Number(m[3]) : 0;
    return scroll > 0 ? { line, col, scroll } : { line, col };
  }

  function formatCaret(c: RememberedView): string {
    return c.scroll && c.scroll > 0 ? `${c.line}:${c.col}:${Math.round(c.scroll)}` : `${c.line}:${c.col}`;
  }

  // ── Workspace (N projects) ────────────────────────────────────────────────────
  // The flat `project`/`tree`/`openFilePaths`/`activeFilePath` above are the ACTIVE project's
  // live, reactive view. The other workspace projects live stashed in `sessions` (plain map —
  // inactive projects don't need reactivity); switching is stash-current + load-target, so it's
  // instant with no reopen. `sources`/`encodings` stay global (absolute-path keyed), so a file
  // opened from another project ("foreign") caches the same way and never duplicates.
  interface StashedSession {
    info: ProjectInfo;
    tree: TreeNode | null;
    panes: Panes;
  }
  const sessions = new Map<string, StashedSession>();
  // The workspace member roots (canonical), in switch order. Always includes the active root.
  let workspaceRoots = $state<string[]>([]);
  /**
   * Members of the stored workspace that did NOT open at restore — the backend was not routable yet,
   * a drive was unplugged, a directory was moved. They keep their stored session here and in every
   * snapshot: dropping them (as a snapshot of only the live members did) turned one slow start into
   * the loss of that project's tabs and caret the next time anything was saved.
   */
  let unopened: ProjectSession[] = [];
  /** The stored workspace's own order and the project it wanted on screen — for a retry. */
  let restoreOrder: string[] = [];
  let wantedRoot = '';
  /**
   * A restore is running: the flat state is half built (no project, some members), so it is not
   * the session. A snapshot taken now — by a window close, a workspace switch, a debounce that
   * fires — would be an empty or partial one that overwrites the real thing. `snapshotSession`
   * answers `null` for the duration.
   */
  let restoring = false;
  // Every build manifest of every workspace project (`bennu_project_modules`), keyed by root. What the
  // rail and the tool windows read — NOT `project.kind`, which stays the single primary kind that
  // drives the Java index. A root with no entry yet is represented by its primary kind alone (see
  // `modulesOfRoot`), so the rail does not flicker while the answer is in flight.
  let modulesByRoot = $state<Record<string, ProjectModule[]>>({});
  const moduleLoadSeq = new Map<string, number>();

  // Live re-index — one pending debounce timer per edited path. On each edit we
  // reset the path's timer; when it fires we hand the BE the current full text via
  // `bennu_did_change` so it patches the index. Demo paths never fire (no BE).
  const reindexTimers = new Map<string, ReturnType<typeof setTimeout>>();

  // ── Dirty tracking + autosave ──────────────────────────────────────────────────
  // `savedContent` holds each open file's last-SAVED text; a file is dirty when its live buffer
  // differs. Comparing content (not a "touched" flag) keeps a file from re-marking dirty when its
  // controlled value re-syncs from the cache after a save. `dirty` is reactive so tabs can badge it.
  const savedContent = new Map<string, string>();
  const dirty = new SvelteSet<string>();
  // One pending autosave timer per edited path (mirrors `reindexTimers`).
  const autosaveTimers = new Map<string, ReturnType<typeof setTimeout>>();

  function autosaveEnabled(): boolean {
    return bennuSettingsStore.autosave;
  }

  // When each open file's buffer was last edited. Not reactive: it is only ever read alongside a
  // signal that already is (the build's own diagnostics), and making it reactive would re-run every
  // dependent derivation on every keystroke.
  const editedAt = new Map<string, number>();

  /** Recompute `path`'s dirty state from its live text vs the last-saved snapshot. */
  function markDirty(path: string, text: string) {
    if (text !== (savedContent.get(path) ?? text)) dirty.add(path);
    else dirty.delete(path);
  }

  function cancelAutosave(path: string) {
    const t = autosaveTimers.get(path);
    if (t !== undefined) { clearTimeout(t); autosaveTimers.delete(path); }
  }

  /** Debounced autosave for `path`: after an idle it saves the buffer IF it's still dirty, autosave
   *  is on, and it's a real (non-demo) file. Reset on every edit, like the re-index debounce.
   *
   *  A **conflicted** path is skipped: the file changed on disk under an edited buffer, so a
   *  write would be refused by the backend guard anyway — retrying it every 1.2s would just
   *  spin and toast. Autosave resumes for that path once the conflict is resolved. */
  function scheduleAutosave(path: string) {
    cancelAutosave(path);
    if (!autosaveEnabled() || isDemoPath(path) || conflicted.has(path)) return;
    autosaveTimers.set(path, setTimeout(() => {
      autosaveTimers.delete(path);
      if (dirty.has(path)) void saveText(path, sources.get(path) ?? '');
    }, AUTOSAVE_DEBOUNCE_MS));
  }

  /**
   * Format a Java buffer ahead of an explicit save when the project's style asks for it.
   *
   * Never blocks the save: any failure leaves the buffer as it was. Not run by the idle autosave —
   * reformatting half-typed code under a caret that stopped for a second would be a surprise, and
   * the next Ctrl+S (or leaving the window) formats it anyway.
   */
  async function formatBeforeSave(path: string): Promise<void> {
    if (!bennuFormatStyleStore.formatOnSave || !isJavaFile(path) || isDemoPath(path)) return;
    const text = sources.get(path);
    if (text === undefined) return;
    try {
      const edits = await formatBuffer(
        path, text, bennuSettingsStore.tabSize, bennuSettingsStore.indentStyle !== 'tabs',
      );
      // Typed in the meantime: the edits were computed for text that is gone.
      if (!edits.length || sources.get(path) !== text) return;
      // On screen: through the editor, as one undo step (its input handler updates `sources`).
      if (applyLive(path, edits)) return;
      const { text: formatted, rejected } = applyByteEditsChecked(text, edits);
      if (!rejected.length) sources.set(path, formatted);
    } catch { /* formatting must never stand between the user and their save */ }
  }

  /** Save every file with unsaved edits (used by save-on-window-blur). Ungated — the caller decides
   *  when; it saves whatever is dirty, sequentially so the writes don't stampede the BE. A
   *  conflicted path is skipped rather than refused-and-toasted once per blur. */
  async function saveAllDirty() {
    for (const p of [...dirty]) {
      if (conflicted.has(p)) continue;
      await formatBeforeSave(p);
      await saveText(p, sources.get(p) ?? '');
    }
  }

  /**
   * Notice files that changed on disk behind the editor, and act per file:
   *
   * * buffer **clean** → adopt the new content silently. There is nothing to lose and
   *   nothing to decide; this is what makes a `git checkout` or a generator run just show
   *   up, the way IntelliJ does it.
   * * buffer **dirty** → mark it {@link conflicted}. Both versions matter, so the UI asks.
   *   Autosave stands down for that file until it is resolved.
   *
   * A file that has been **deleted** is neither: it raises no conflict, and its stamp is
   * simply dropped. There is no "version on disk" to weigh the buffer against, so there is
   * nothing to decide — dropping the stamp also lifts the write guard, so a later save
   * recreates the file (the same call the backend allows for exactly this reason). The tab
   * keeps showing what it had; closing it is the user's call, and it is the only gesture that
   * actually agrees with the deletion.
   *
   * Cheap enough to call often (one `stat` per open tab, no reads): the window calls it on
   * focus, on tab activation and on a slow tick while focused. Silent on failure — a poll
   * that can't reach the backend must never interrupt anything.
   */
  async function checkExternalChanges(): Promise<void> {
    if (isDemo) return;
    const watched = openFilePaths.filter((p) => !isDemoPath(p) && stamps.has(p));
    if (!watched.length) return;

    let current;
    try {
      current = await ipcFileStamps(watched);
    } catch {
      return; // BE absent / busy — try again on the next tick
    }

    // Every file whose on-disk state no longer matches what we read. Collected and sent in
    // one call rather than one per file: the poll runs on every focus, and a round trip per
    // watched tab would make noticing a change cost more than the change.
    const changed: string[] = [];

    for (const entry of current) {
      const known = stamps.get(entry.file);
      // `known` may have gone (tab closed, project switched) while the stat was in flight.
      if (known === undefined || known === entry.stamp) continue;
      changed.push(entry.file);

      if (!entry.exists) {
        // Deleted — see the note above. Dropping the stamp both stops the every-tick report
        // and lifts the guard, so the buffer can be written back if the user saves.
        stamps.delete(entry.file);
        continue;
      }

      if (dirty.has(entry.file)) {
        conflicted.add(entry.file);
        cancelAutosave(entry.file);
      } else {
        // eslint-disable-next-line no-await-in-loop
        await adoptFromDisk(entry.file, true);
      }
    }

    // Tell the local history what the outside world did — including the deletions, which is
    // how an `rm` from a terminal ends up in the Deleted list with its content still there.
    // Fire-and-forget and last: it must never delay adopting a change, and a history that
    // cannot be written is not a reason to stop editing.
    if (changed.length && project?.root) {
      void ipcNoteExternal(project.root, changed).catch(() => { /* history is best-effort */ });
    }
  }

  function rememberRecent(root: string) {
    recentProjects = [root, ...recentProjects.filter((p) => p !== root)].slice(0, 10);
  }

  /** Fire `bennu_did_change` for `path` with its current cached text, patching the
   *  BE index. Fire-and-forget: swallow errors (BE absent / not indexed yet) so a
   *  re-index never surfaces as a failure while typing. Skips demo paths. */
  function reindexNow(path: string, announce = false) {
    const t = reindexTimers.get(path);
    if (t !== undefined) { clearTimeout(t); reindexTimers.delete(path); }
    // MOCK — demo files have no backing project; never call the BE.
    if (isDemoPath(path)) return;
    const text = sources.get(path);
    if (text === undefined) return;
    const patch = ipcDidChange(path, text)
      // A NEW type reaches the index only now. Every open file that was validated a moment ago —
      // the class that was just made to implement an interface this file declares — judged it
      // against an index that did not have it, and nothing would re-check it until its next edit.
      .then(() => { if (announce) bennuIndexStore.noteIndexPatched(); })
      .catch(() => { /* BE absent / unowned — ignore */ });
    // Inside a bulk edit the open files are re-checked once, when every file it wrote is indexed.
    if (bulkEditDepth > 0) bulkPatches.track(patch);
  }

  /** Debounced re-index: reset `path`'s timer so a keystroke burst coalesces into
   *  one BE patch. Never blocks the edit that triggered it. */
  function scheduleReindex(path: string) {
    if (isDemoPath(path)) return; // MOCK — no BE for demo files
    const existing = reindexTimers.get(path);
    if (existing !== undefined) clearTimeout(existing);
    reindexTimers.set(path, setTimeout(() => reindexNow(path), REINDEX_DEBOUNCE_MS));
  }

  // ── Live Problems panel: a SILENT cross-file re-validation after a save ───────────────────────
  // Saving a file can change diagnostics in OTHER files (a fixed/added method resolves elsewhere).
  // A save schedules a debounced, silent whole-project re-validation (cheap — the incremental cache
  // makes it near-instant) whose grouped diagnostics refresh the Problems panel, so cross-file
  // effects show without the user re-running "Validate". The debounce also lets the save's live
  // index patch land first, so dependents resolve against the new members.
  /**
   * Depth of the open bulk edits (see [`applyEditsAcrossFiles`]). While non-zero, a save does not
   * schedule its own cross-file re-validation: the bulk does one at the end for all of them.
   * A counter rather than a flag so nested bulk edits can't end each other's suppression.
   */
  let bulkEditDepth = 0;
  /** The index patches the open bulk edit started — see [`inBulkEdit`]. */
  const bulkPatches = createPendingPatches();
  let problemsRefreshTimer: ReturnType<typeof setTimeout> | undefined;
  let problemsRefreshToken = 0;
  /** A whole-project validation is already running — see [`runProblemsRefresh`]. */
  let problemsRefreshInFlight = false;
  /** Something asked for a refresh while one was running / a bulk edit was open. */
  let problemsRefreshPending = false;
  const PROBLEMS_REFRESH_DEBOUNCE_MS = 600;
  function scheduleProblemsRefresh() {
    const root = project?.root;
    if (!root || isDemo) return;
    // Only once the user has opted into the project-wide view (ran "Validate" at least once) — a
    // save shouldn't flood the panel unasked on a project with thousands of dependency problems.
    if (!bennuDiagnosticsStore.armed) return;
    // Inside a bulk edit, every one of hundreds of saves would schedule its own whole-project
    // validation. Remember that one is wanted and run it ONCE when the bulk finishes.
    if (bulkEditDepth > 0) {
      problemsRefreshPending = true;
      return;
    }
    if (problemsRefreshTimer !== undefined) clearTimeout(problemsRefreshTimer);
    problemsRefreshTimer = setTimeout(() => runProblemsRefresh(root), PROBLEMS_REFRESH_DEBOUNCE_MS);
  }

  /**
   * Run the silent whole-project validation — at most one at a time.
   *
   * The debounce above coalesces *scheduling*; it says nothing about a run already under way. A
   * save landing after a validation started used to begin a second one, and since each re-validates
   * the whole project and the backend serves them one after another, they stacked up: a large
   * rename put dozens in the queue, each waiting behind the last, which is what turned it into
   * minutes of an unresponsive editor with everything else stuck behind them.
   *
   * So: one runs, anything asked for meanwhile collapses into a single trailing run. The result is
   * the same panel content — only the redundant work is gone.
   */
  function runProblemsRefresh(root: string) {
    if (project?.root !== root) return; // switched project during the debounce
    if (problemsRefreshInFlight) {
      problemsRefreshPending = true;
      return;
    }
    problemsRefreshInFlight = true;
    const mine = ++problemsRefreshToken;
    void ipcProjectDiagnostics(root)
      .then((list) => {
        // Ignore a superseded response or one for a project no longer active. `null` = index not
        // ready → leave the panel untouched.
        if (mine !== problemsRefreshToken || project?.root !== root) return;
        if (list) bennuDiagnosticsStore.refreshProjectDiagnostics(list);
      })
      .catch(() => { /* BE absent — leave the panel as-is */ })
      .finally(() => {
        problemsRefreshInFlight = false;
        if (problemsRefreshPending) {
          problemsRefreshPending = false;
          scheduleProblemsRefresh();
        }
      });
  }

  /** Run `body` as one bulk edit: per-save whole-project re-validation is suppressed throughout,
   *  and runs once at the end if any save asked for it. */
  async function inBulkEdit<T>(body: () => Promise<T>): Promise<T> {
    bulkEditDepth += 1;
    try {
      return await body();
    } finally {
      bulkEditDepth -= 1;
      if (bulkEditDepth === 0 && problemsRefreshPending) {
        problemsRefreshPending = false;
        scheduleProblemsRefresh();
      }
      // The open files were validated against the index before the edit: a call that passed one
      // argument too many keeps its error after the declaration, in another file, gained the
      // parameter. Once every written file is indexed, tell the open editors to check again.
      if (bulkEditDepth === 0) {
        void bulkPatches.drain().then((any) => { if (any) bennuIndexStore.noteIndexPatched(); });
      }
    }
  }

  /** Build the active workspace's session snapshot from the live flat state (active project) +
   *  the stashed sessions (the other members). Pure — used both to persist and to flush the live
   *  state into the workspace store before a workspace switch. Empty for the demo / no project. */
  function snapshotSession(): { active_project: string; projects: ProjectSession[] } | null {
    const activeRoot = project?.root;
    // Mid-restore, demo and nothing-on-screen each have their own answer — see `composeSnapshot`.
    const early = composeSnapshot({ restoring, isDemo, activeRoot, live: [], unopened, wantedRoot, canon: canonPath });
    if (restoring || isDemo) return early;
    // The ACTIVE root comes from the live flat state, the rest from their stashed sessions.
    // `workspaceRoots` always includes the active root. With nothing on screen the members can still
    // be there (a project moved into an empty workspace is attached without taking the screen), and
    // they are part of the session: leaving them out is how a move into one was lost.
    const roots = !activeRoot ? workspaceRoots : workspaceRoots.includes(activeRoot) ? workspaceRoots : [activeRoot];
    // The carets ride alongside the tab list, one slot per tab — see `ProjectSession.open_carets`
    // for why it is a parallel array and not a table.
    const caretsFor = (paths: string[]) =>
      paths.map((p) => {
        const c = carets.get(p);
        return c ? formatCaret(c) : '';
      });
    const projects = roots.map((r) => {
      if (r === activeRoot) {
        return {
          root: r,
          ...toStored(panes),
          open_carets: caretsFor(openFilePaths),
          ...treeExpansionStore.snapshot(r),
          ...bennuNavStore.snapshot(r),
        };
      }
      const s = sessions.get(r);
      const stored = toStored(s?.panes ?? emptyPanes);
      return {
        root: r,
        ...stored,
        open_carets: caretsFor(stored.open_files),
        ...treeExpansionStore.snapshot(r),
        ...bennuNavStore.snapshot(r),
      };
    });
    return composeSnapshot({ restoring, isDemo, activeRoot, live: projects, unopened, wantedRoot, canon: canonPath });
  }

  // Persist the active workspace's session (open tabs + active tab per project) debounced, so the
  // next launch restores it. Routes THROUGH the workspace store (which owns the named-workspace
  // list + the `workspace.toml` write). Never persists the demo or a null project; a burst of tab
  // opens/closes coalesces into one write.
  let persistTimer: ReturnType<typeof setTimeout> | undefined;
  /** `delay` is longer for the caret, which changes on every arrow key: a tab open is one event
   *  the user is waiting on, a caret move is hundreds a minute, and both write the same file. */
  function persistWorkspace(delay = 300) {
    if (persistTimer) clearTimeout(persistTimer);
    persistTimer = setTimeout(() => {
      if (!project || isDemo) return;
      const snap = snapshotSession();
      if (snap) workspacesStore.saveActiveSession(snap);
    }, delay);
  }
  /** How long the caret must sit still before its position is worth a write. */
  const CARET_PERSIST_MS = 1500;
  /** Folding a tree open is a burst — a folder, then the one inside it, then Expand all — so the
   *  write waits for the burst to end, like the caret's. */
  const EXPANSION_PERSIST_MS = 800;
  // Which rows are open travels in the same session write as the tabs, through the same debounce.
  treeExpansionStore.onChange(() => persistWorkspace(EXPANSION_PERSIST_MS));
  // Back / Forward stops go in the same write: a jump is one event, but a run of them is a burst.
  bennuNavStore.onChange(() => persistWorkspace(EXPANSION_PERSIST_MS));

  /** Open a file as the active tab (loads source + encoding if needed), refusing binaries.
   *  The persistence-free core, shared by the public {@link openFile} (which persists after)
   *  and boot-time restore (which persists once at the end). */
  async function openFileInternal(path: string) {
    path = canonPath(path);
    if (isBinaryPath(path)) {
      toastStore.show(`Can't open ${path.split(/[\\/]/).pop()} — binary file`, 'info');
      return;
    }
    // A previewed file gets a tab but no buffer: the viewer reads the bytes itself, so nothing
    // decodes megabytes of PNG — or a ZIP of XML — as UTF-8 on the way to a text editor.
    if (opensAsPreview(path)) {
      panes = openTab(panes, path);
      return;
    }
    // A file the backend refuses to hand over as text (binary content, too large) gets no tab:
    // an empty editable buffer over it is the one outcome that could later be saved back.
    if (!(await ensureLoaded(path))) return;
    // Where it is already open if it is (focusing that pane), else in the focused pane.
    panes = openTab(panes, path);
  }

  /** Read a file's source + encoding into the cache if not already present. The
   *  project root is passed so the backend resolves the pom-declared encoding.
   *  Demo paths are served from the mock (no IPC). */
  async function ensureLoaded(path: string): Promise<boolean> {
    if (sources.has(path)) return true;
    // One read per file at a time. A double click, or a go-to racing a tree click, used to start two
    // reads of the same file; the slower one then wrote the disk text over whatever had been typed
    // in the buffer after the first landed, and both ended in a tab-open.
    const running = loadingFiles.get(path);
    if (running) return running;
    const read = loadFromDisk(path);
    loadingFiles.set(path, read);
    try { return await read; } finally { loadingFiles.delete(path); }
  }
  const loadingFiles = new Map<string, Promise<boolean>>();

  async function loadFromDisk(path: string): Promise<boolean> {
    // MOCK — demo files never touch the backend.
    if (isDemoPath(path)) {
      const res = demoReadFile(path);
      sources.set(path, res.text);
      savedContent.set(path, res.text); // freshly loaded → not dirty
      encodings.set(path, res.encoding);
      return true;
    }
    try {
      const res = await ipcReadFile(project?.root ?? path, path);
      sources.set(path, res.text);
      savedContent.set(path, res.text);
      encodings.set(path, res.encoding);
      stamps.set(path, res.stamp);
      return true;
    } catch (e) {
      const refusal = readRefusal(path, String(e));
      if (refusal && isTooLarge(String(e)) && (isDictionaryFile(path) || isDelimitedFile(path))) {
        // Not an error: the file is read by its viewer instead of by the editor.
        viewerOnly.add(path);
        void loadViewerText(path);
        return true;
      }
      if (refusal) {
        toastStore.show(refusal, 'info');
        return false;
      }
      sources.set(path, '');
      savedContent.set(path, '');
      encodings.set(path, 'utf-8');
      // No stamp: the read failed, so we know nothing about what's on disk. An absent stamp
      // disables the overwrite guard, which is right — refusing a save here would only trap
      // the buffer, and there is no external edit to protect.
      stamps.delete(path);
      return true;
    }
  }

  /** An edit to a buffer: cache, dirty state, live re-index and autosave — what a keystroke does. */
  function applyBufferEdit(path: string, text: string) {
    sources.set(path, text);
    editedAt.set(path, Date.now());
    markDirty(path, text);
    scheduleReindex(path);
    scheduleAutosave(path);
  }

  const isTooLarge = (message: string) => message.includes('are returned per read');

  /** Read a viewer-only file's text (no size ceiling). Failure is told, and leaves the tab empty. */
  async function loadViewerText(path: string): Promise<void> {
    try {
      const res = await ipcReadFileForView(project?.root ?? path, path);
      viewerStamps.set(path, res.stamp);
      viewerTexts.set(path, res.text);
    } catch (e) {
      viewerTexts.set(path, '');
      toastStore.show(`Can't read ${path.split(/[\\/]/).pop()}: ${String(e)}`, 'error');
    }
  }

  /** What to tell the user when the backend REFUSES to return a file as text, or `null` for any other
   *  failure (which keeps its old behaviour). The refusals are the backend's deliberate answers — a
   *  binary file, or one past the size a single read returns — not read errors. */
  function readRefusal(path: string, message: string): string | null {
    const name = path.split(/[\\/]/).pop() ?? path;
    if (message.includes('binary file')) return `Can't open ${name} — binary file`;
    if (message.includes('are returned per read')) return `${name} is too large to open in the editor`;
    return null;
  }

  function applyProject(info: ProjectInfo, nextTree: TreeNode | null, demo: boolean) {
    project = { ...info, root: canonPath(info.root) };
    tree = nextTree ? canonTree(nextTree) : null;
    isDemo = demo;
    rememberRecent(info.root);
    // Reset the open-file model for the new project.
    panes = emptyPanes;
    sources.clear();
    encodings.clear();
    carets.clear();
    // Drop dirty/save state from the previous project.
    savedContent.clear();
    dirty.clear();
    // …and its external-change bookkeeping: a stamp belongs to a buffer we no longer hold.
    stamps.clear();
    conflicted.clear();
    // Drop any pending re-index / autosave timers from the previous project.
    for (const t of reindexTimers.values()) clearTimeout(t);
    reindexTimers.clear();
    for (const t of autosaveTimers.values()) clearTimeout(t);
    autosaveTimers.clear();
  }

  /** MOCK — load the built-in demo project (explicit affordance + BE-down fallback). */
  function loadDemoProject() {
    applyProject(DEMO_PROJECT, DEMO_TREE, true);
  }

  /** Stash the active project's live state into `sessions` (so a later switch restores it). */
  function stashActive() {
    if (project) {
      sessions.set(project.root, { info: project, tree, panes });
    }
  }

  /** Load a stashed session into the flat (active) state. Sources stay in the global cache, so
   *  the active file's text is fetched lazily by the caller if not already present. */
  function loadSession(s: StashedSession) {
    project = s.info;
    tree = s.tree;
    panes = s.panes;
    isDemo = false;
  }

  /**
   * Open `p` as a **member** of the workspace — a session in memory, its tree loading in the
   * background — without putting it on screen. `warm` says whether to start its engines now (only
   * for the one that is about to be shown). Resolves to the canonical root, or `null` when it did
   * not open (a vanished directory is announced, not thrown).
   *
   * Shared by a workspace restore and by moving a project into the live workspace, which are the
   * same act: a stored session becoming a live one.
   */
  async function openMember(p: ProjectSession, warm: boolean, quiet = false): Promise<string | null> {
    let info;
    try {
      info = await ipcOpenProject(p.root, warm);
    } catch (err) {
      // Not awaited: the status question is a round-trip, and the rest of the workspace should
      // not wait on explaining one project that is not coming.
      // A retry is silent: it asks again about a project the user was already told about.
      if (!quiet) void projectHealthStore.explainFailedOpen(p.root, err);
      return null;
    }
    const root = canonPath(info.root);
    projectHealthStore.settle(root);
    // Before the tree load below, whose completion prunes against it. Replaces whatever was in
    // memory: the same project in another workspace remembers its own rows, like its own tabs.
    treeExpansionStore.seed(root, p);
    bennuNavStore.seed(root, p);
    const paths = p.open_files.map(canonPath);
    const panesOfSession = fromStored({
      open_files: paths,
      active_file: p.active_file ? canonPath(p.active_file) : '',
      split_files: (p.split_files ?? []).map(canonPath),
      first_active: p.first_active ? canonPath(p.first_active) : '',
      split_active: p.split_active ? canonPath(p.split_active) : '',
    });
    // The carets ride positionally alongside the tabs, and a session written before they
    // existed simply has none — hence the index-wise read rather than a zip.
    paths.forEach((path, i) => {
      const caret = parseCaret(p.open_carets?.[i] ?? '');
      if (caret) carets.set(path, caret);
    });
    sessions.set(root, {
      info: { ...info, root },
      tree: null,
      panes: panesOfSession,
    });
    workspaceRoots = [...workspaceRoots, root];
    rememberRecent(root);
    loadTreeInto(root);
    loadModules(root);
    return root;
  }

  /** The modules of `root`: what the backend said, else what its primary kind implies. */
  function modulesOfRoot(root: string): readonly ProjectModule[] {
    const known = modulesByRoot[root];
    if (known) return known;
    const info = root === project?.root ? project : sessions.get(root)?.info;
    return modulesFromKind(info?.kind);
  }

  /** The modules of the ACTIVE project, flattened. The other projects of the workspace are not listed:
   *  the tool windows and the rail follow the project you are working in, and switching to another one
   *  switches them with it. */
  function allModuleRefs(): ModuleRef[] {
    if (!project) return [];
    const root = project.root;
    return moduleRefs([root], { [root]: modulesOfRoot(root) });
  }

  /** Read `root`'s module list in the background. A failure keeps what is there (or the primary-kind
   *  fallback): a missing answer must not take tools off the rail. Latest request per root wins. */
  function loadModules(root: string) {
    if (isDemo) return;
    const seq = (moduleLoadSeq.get(root) ?? 0) + 1;
    moduleLoadSeq.set(root, seq);
    void projectModules(root).then(
      (mods) => {
        if (moduleLoadSeq.get(root) !== seq || !workspaceRoots.includes(root)) return;
        modulesByRoot = { ...modulesByRoot, [root]: mods };
      },
      () => { /* keep the fallback */ },
    );
  }

  function forgetModules(root?: string) {
    if (root === undefined) {
      modulesByRoot = {};
      moduleLoadSeq.clear();
      return;
    }
    const { [root]: _gone, ...rest } = modulesByRoot;
    modulesByRoot = rest;
    moduleLoadSeq.delete(root);
  }

  /** Latest tree request per root — see `loadTreeInto`. */
  const treeLoadSeq = new Map<string, number>();

  /** How deep the first answer goes: the top level of the project. A folder's children are fetched when it is opened
   *  (see `loadDir`), so a project with a hundred thousand files costs the same to show as one with a hundred. The
   *  backend follows a chain of single-folder directories to its end whatever the depth, which keeps a row like
   *  `com.acme.app` from changing under the user when its last link arrives. */
  const INITIAL_TREE_DEPTH = 1;
  /** The most rounds of "list the open folders that are still unlisted"; each round lists one more level. */
  const MAX_RESTORE_ROUNDS = 64;

  /** Put `t` where the tree lives: the stashed session and, when it is the active project, the live `tree`. */
  function installTree(root: string, t: TreeNode) {
    const s = sessions.get(root);
    if (s) s.tree = t;
    if (project?.root === root) tree = t;
  }

  /** The tree currently held for `root`, live or stashed. */
  function treeOf(root: string): TreeNode | null {
    if (project?.root === root) return tree;
    return sessions.get(root)?.tree ?? null;
  }

  /** List the folders the user had open that the first answer did not reach, a level at a time, grafting each into
   *  `t`; stops when none is left, the project was switched, or a newer load superseded this one. */
  async function restoreOpenFolders(root: string, t: TreeNode, seq: number): Promise<TreeNode> {
    let current = t;
    for (let round = 0; round < MAX_RESTORE_ROUNDS; round++) {
      const wanted = openAndUnlisted(current, treeExpansionStore.openPaths(root));
      if (wanted.length === 0) break;
      const answers = await Promise.all(wanted.map((dir) => ipcProjectTree(dir, 1).then((f) => ({ dir, f: canonTree(f) }), () => null)));
      if (treeLoadSeq.get(root) !== seq) return current;
      let grew = false;
      for (const a of answers) {
        if (!a) continue;
        current = graftChildren(current, a.dir, a.f);
        grew = true;
      }
      if (!grew) break;
    }
    return current;
  }

  /** Fetch `root`'s file tree in the background, updating BOTH the stashed session and — when it's
   *  the active project — the live `tree`. The root guard drops a stale tree from a superseded open.
   *
   *  The sequence guard drops a stale tree from a superseded *load*: a Bennu-side create reloads,
   *  the watcher reloads again a moment later, and the first reply arriving last used to put the
   *  folder that had just appeared back out of the tree.
   *
   *  The answer is the top level only. A first load puts it on screen at once and then lists the folders that were
   *  open last time; a reload keeps showing the old tree until those are listed too, so folders do not close and
   *  open again at every change on disk. */
  function loadTreeInto(root: string): Promise<void> {
    const seq = (treeLoadSeq.get(root) ?? 0) + 1;
    treeLoadSeq.set(root, seq);
    return ipcProjectTree(root, INITIAL_TREE_DEPTH)
      .then(async (t) => {
        if (treeLoadSeq.get(root) !== seq) return;
        let ct = canonTree(t);
        if (!treeOf(root)) installTree(root, ct);
        ct = await restoreOpenFolders(root, ct, seq);
        if (treeLoadSeq.get(root) !== seq) return;
        installTree(root, ct);
        treeEpoch++;
        // Only here — every open folder listed, and no newer request having superseded this one — is it
        // safe to forget the remembered folders that are gone. A failed or stale load forgets nothing.
        // A remembered folder under one the tree has not listed is unknown, not gone: it stays.
        const live = directoryKeys(root, ct);
        for (const open of treeExpansionStore.openPaths(root)) {
          if (nextUnloadedOnTheWay(ct, open) !== null) {
            const key = relativeKey(root, open);
            if (key) live.add(key);
          }
        }
        treeExpansionStore.prune(root, 'project', live);
      })
      .catch(() => { /* leave the tree empty — the project still opened */ });
  }

  /** Bumped when a tree LOAD lands (not when a folder is grafted in): what re-reads things that depend on the project's
   *  files — the git marks — without doing it again for every folder opened. */
  let treeEpoch = $state(0);

  /** Folders being fetched, by path, so a second request for one that is already on its way joins it. */
  const dirLoads = new Map<string, Promise<void>>();
  /** Folders whose fetch is taking long enough to show a spinner (see `slowDirs`). */
  let slowDirPaths = $state<ReadonlySet<string>>(new Set());
  const SLOW_DIR_MS = 250;

  /** Fetch one folder's children and graft them into the tree (live and stashed). */
  function loadDir(path: string): Promise<void> {
    const root = project?.root;
    if (!root || isDemo) return Promise.resolve();
    const dir = canonPath(path);
    const pending = dirLoads.get(dir);
    if (pending) return pending;
    const slow = setTimeout(() => (slowDirPaths = new Set([...slowDirPaths, dir])), SLOW_DIR_MS);
    const done = ipcProjectTree(dir, 1)
      .then((fresh) => {
        const base = treeOf(root);
        if (!base) return;
        installTree(root, graftChildren(base, dir, canonTree(fresh)));
      })
      .catch(() => { /* the folder stays as it was; opening it again retries */ })
      .finally(() => {
        clearTimeout(slow);
        dirLoads.delete(dir);
        if (slowDirPaths.has(dir)) {
          const next = new Set(slowDirPaths);
          next.delete(dir);
          slowDirPaths = next;
        }
      });
    dirLoads.set(dir, done);
    return done;
  }

  /** Fetch every folder on the way to `path` — a file to reveal, a folder to open — one level at a time. */
  async function ensureTreePath(path: string): Promise<void> {
    const root = project?.root;
    if (!root) return;
    for (let i = 0; i < MAX_RESTORE_ROUNDS; i++) {
      const next = nextUnloadedOnTheWay(treeOf(root), canonPath(path));
      if (!next) return;
      await loadDir(next);
      // a fetch that failed leaves the folder unlisted: stop rather than ask again for ever
      if (nextUnloadedOnTheWay(treeOf(root), canonPath(path)) === next) return;
    }
  }

  /** Replace the tree with the whole of it, for what has to look through every folder (filtering by name,
   *  expand-all). The cap on a tree's size still applies. A no-op when nothing is left unlisted. */
  async function loadFullTree(): Promise<void> {
    const root = project?.root;
    if (!root || isDemo || !hasUnloaded(treeOf(root))) return;
    const seq = (treeLoadSeq.get(root) ?? 0) + 1;
    treeLoadSeq.set(root, seq);
    try {
      const full = canonTree(await ipcProjectTree(root));
      if (treeLoadSeq.get(root) === seq) installTree(root, full);
    } catch { /* the tree stays as it was */ }
  }

  /** Ensure `path`'s source is loaded, then return it (''), for consumers (rename
   *  apply) that need a file's current text whether or not a tab is open. */
  async function loadText(path: string): Promise<string> {
    await ensureLoaded(path);
    return sources.get(path) ?? '';
  }

  /**
   * Write `text` to `path`: update the cache, persist to disk (`bennu_write_file`, skipped
   * for demo/BE-absent), and flush a live re-index. The editor's controlled `value`
   * re-syncs from the updated cache, so an open buffer reflects the change.
   *
   * ## The overwrite guard
   *
   * The buffer's stamp rides along, so the backend **refuses** the write when something
   * else changed the file since we read it. That refusal is the point: autosave used to
   * overwrite an external edit silently, which is data loss on a timer. On a refusal the
   * path is marked {@link conflicted} — the buffer keeps its edits, stays dirty, autosave
   * stands down, and the UI asks which side wins.
   *
   * `force` skips the guard, for the "keep mine" resolution. It is the only way to overwrite
   * a file that changed, and it is never automatic.
   *
   * Returns whether the content reached disk. Callers that chain filesystem work on a save
   * (the package move) must not proceed on `false`.
   */
  async function saveText(path: string, text: string, force = false): Promise<boolean> {
    // A previewed file has no buffer, so anything asking to write one is asking to overwrite the
    // file with an empty string. Refused here rather than trusted not to happen: a stray Ctrl+S on
    // a preview tab would otherwise be silent data loss.
    if (opensAsPreview(path) || viewerOnly.has(path)) return false;
    // Not known to the editor yet: a file this write creates, or one nobody opened. Either way the
    // index may be learning of it only from this save.
    const unseen = !sources.has(path);
    sources.set(path, text);
    // A write is an edit too — a rename splices its files through here, never through `setSource`.
    // Without this, the build's marks on a renamed file would outlive the rename that moved them.
    editedAt.set(path, Date.now());
    if (isDemoPath(path)) {
      // MOCK — no disk behind a demo file; treat it as saved so the tab goes clean.
      markSaved(path, text);
      return true;
    }
    // The tree's icon follows what the file declares (a new `interface` is not a class). Read
    // BEFORE the write: the file watcher can put a newly created file in the tree before the write
    // returns, and a row drawn then wore the default class icon.
    if (isJavaFile(path)) javaKindStore.observe(path, text);
    try {
      const res = await ipcWriteFile(
        project?.root ?? path,
        path,
        text,
        force ? undefined : stamps.get(path),
      );
      encodings.set(path, res.encoding);
      stamps.set(path, res.stamp);
      conflicted.delete(path);
    } catch (err) {
      if (isExternallyModifiedError(err)) {
        // Somebody else owns the newer version. Keep our edits, keep the file dirty, stop
        // autosave from retrying, and surface it — `dirty` must NOT be cleared, or the
        // unsaved work would look saved.
        conflicted.add(path);
        cancelAutosave(path);
        toastStore.show(
          `${path.split(/[\\/]/).pop()} changed on disk — your edits were not overwritten`,
          'warning',
        );
        return false;
      }
      /* BE absent / other I/O failure — cache updated, disk not (best-effort, as before) */
    }
    // Now clean: record the saved snapshot, clear the dirty mark, and drop a pending autosave (this
    // write supersedes it). Best-effort: even if the disk write failed above, we don't loop-retry.
    markSaved(path, text);
    reindexNow(path, unseen && isJavaFile(path));
    if (isJavaFile(path) && project?.root) bennuMainClassStore.noteSaved(project.root, path, text);
    // Refresh the Problems panel project-wide (silent, debounced) so cross-file effects of this
    // save appear without a manual "Validate".
    scheduleProblemsRefresh();
    return true;
  }

  /**
   * Apply byte-offset edits across files: group by file, splice each one, persist.
   *
   * Here rather than in each caller because there are three of them — a language server's
   * `workspace/applyEdit`, a code action's edit list, and the edits a file rename implies — and every
   * one needs the same steps: read the file's *current* text (which is the buffer when a tab has it),
   * splice byte spans, write it back through the same guard an ordinary save goes through.
   *
   * Returns how many files could not be written. Counted per file rather than aborting: the others
   * are still correct, and stopping halfway leaves a project that neither builds nor explains itself.
   */
  /**
   * Applies edits to a file the EDITOR has open, as a transaction of its own — `true` when it did.
   *
   * Registered by the editor. A file that is open must not have its text swapped underneath it: the
   * editor treats a new `value` as "this document was replaced", swaps the whole text and EMPTIES the
   * undo history (anything undoable would apply to positions of a document that is gone). So a rename
   * wrote the files, and the next Ctrl+Z found nothing to undo — or, with typing before it, undid
   * against the wrong text. Applied through the editor, the whole rename is ONE undo step and the
   * caret and scroll position stay where they were.
   */
  type LiveEditApplier = (file: string, edits: readonly SourceEdit[]) => boolean;
  // One per mounted editor — the split editor has two, and each answers only for the file it shows
  // (a file is open in one pane at a time), so the first that takes the edits is the right one.
  const liveEditAppliers = new Set<LiveEditApplier>();

  /** Register an editor's applier; returns the unregistering function. */
  function setLiveEditApplier(applier: LiveEditApplier): () => void {
    liveEditAppliers.add(applier);
    return () => {
      liveEditAppliers.delete(applier);
    };
  }

  function applyLive(file: string, edits: readonly SourceEdit[]): boolean {
    for (const applier of liveEditAppliers) if (applier(file, edits)) return true;
    return false;
  }

  async function applyEditsAcrossFiles(edits: readonly SourceEdit[]): Promise<number> {
    const byFile = new Map<string, SourceEdit[]>();
    for (const e of edits) {
      const list = byFile.get(e.file);
      if (list) list.push(e);
      else byFile.set(e.file, [e]);
    }
    // One bulk edit, not N independent saves: a project-wide rename touches hundreds of files, and
    // letting each schedule its own whole-project re-validation queues hundreds of them on the
    // backend — every one redundant with the last. One runs when the whole set is written.
    return inBulkEdit(() => writeEditedFiles(byFile));
  }

  /** Write one file per entry, applying its edits. Returns how many files could not be written
   *  (or held an edit that no longer matched). Always run inside [`inBulkEdit`]. */
  async function writeEditedFiles(byFile: Map<string, SourceEdit[]>): Promise<number> {
    let failed = 0;
    for (const [file, fileEdits] of byFile) {
      try {
        const current = await loadText(file);
        // Checked, not blind: an edit whose `old` no longer matches the bytes at its range is
        // dropped. That is the difference between a rename that quietly does nothing to one name
        // and one that splices it into the middle of an unrelated line — which is what a plan
        // computed in the wrong coordinate space does, and what the buffer cannot tell apart
        // without this. A file with ANY rejected edit counts as failed, so the caller reports it
        // rather than announcing a clean run.
        const { text, rejected } = applyByteEditsChecked(current, fileEdits);
        if (rejected.length) {
          console.warn(
            `bennu: ${rejected.length} edit(s) in ${file} did not match the file and were skipped`,
            rejected,
          );
          failed += 1;
          continue;
        }
        // The file on screen takes the edits as a transaction (one undo step); its own input handler
        // brings the store's copy up to date, and that copy is what is written. Anything not on
        // screen has no history to protect and is written from the spliced text.
        if (applyLive(file, fileEdits)) {
          const live = sources.get(file) ?? text;
          if (!(await saveText(file, live))) failed += 1;
          continue;
        }
        if (!(await saveText(file, text))) failed += 1;
      } catch {
        failed += 1;
      }
    }
    return failed;
  }

  /** Record `text` as `path`'s on-disk baseline: clean, no pending autosave, not conflicted. */
  function markSaved(path: string, text: string) {
    savedContent.set(path, text);
    dirty.delete(path);
    conflicted.delete(path);
    cancelAutosave(path);
  }

  /**
   * Adopt the on-disk content of `path`, discarding whatever the buffer held.
   *
   * Serves both the explicit "take theirs" resolution and the silent refresh of a clean
   * buffer — and those differ in one way that matters. `onlyIfClean` re-checks dirtiness
   * **after** the read: the caller decided the buffer was clean before awaiting, and a
   * keystroke landing during that await would otherwise be thrown away by the very refresh
   * that was supposed to be lossless. The explicit resolution passes `false`, because there
   * discarding the buffer is exactly what was asked for.
   */
  async function adoptFromDisk(path: string, onlyIfClean = false) {
    try {
      const res = await ipcReadFile(project?.root ?? path, path);
      if (onlyIfClean && dirty.has(path)) {
        // Typed while we were reading. Don't touch the buffer; record the stamp so the next
        // poll sees the file has moved on and raises this as a proper conflict instead.
        stamps.set(path, res.stamp);
        conflicted.add(path);
        cancelAutosave(path);
        return;
      }
      sources.set(path, res.text);
      encodings.set(path, res.encoding);
      stamps.set(path, res.stamp);
      markSaved(path, res.text);
      reindexNow(path);
    } catch {
      /* unreadable (deleted mid-flight) — leave the buffer alone; the conflict flag stands */
    }
  }

  /** Who has to hear that a file changed path — the editor, whose per-file view state and undo
   *  history are keyed by it. Called BEFORE the tabs are re-pointed: once the old path is no longer
   *  open, what is filed under it is pruned. */
  const relocationListeners = new Set<(from: string, to: string) => void>();

  /**
   * Everything that follows a file to its new path, whichever way it got there (a rename, a move, a
   * move to its package's folder): what the tree knows it declares, its cached text, encoding and
   * caret, its breakpoints, the editor's view state and undo history — all keyed by path, and each
   * one, left behind, was a small way the file lost its past at the moment it was renamed. Then the
   * open files re-validate and the class list is read again: the backend has already re-indexed both
   * paths before answering the move.
   */
  async function followRelocation(path: string, newPath: string, source: string): Promise<void> {
    javaKindStore.moved(path, newPath);
    if (isJavaFile(newPath)) javaKindStore.observe(newPath, source);
    for (const listener of relocationListeners) listener(path, newPath);

    // The cached text carries over so a reopened tab is instant; the old stamp is dropped — it
    // describes a path that no longer exists, and a stale one would make the next save refuse.
    sources.set(newPath, source);
    savedContent.set(newPath, source);
    const enc = encodings.get(path);
    if (enc) encodings.set(newPath, enc);
    const caret = carets.get(path);
    if (caret) carets.set(newPath, caret);
    for (const table of [sources, savedContent, encodings, carets, stamps]) table.delete(path);
    dirty.delete(path);
    conflicted.delete(path);
    cancelAutosave(path);
    if (project?.root) bennuDebugStore.renameFileBreakpoints(project.root, path, newPath);
    bennuIndexStore.noteIndexPatched();
    try {
      const [fresh] = await ipcFileStamps([newPath]);
      if (fresh?.stamp) stamps.set(newPath, fresh.stamp);
    } catch { /* the guard simply stays off for this path until it is re-read */ }
  }

  /** The body a rename and a move both are: `path` ends up at `targetPath`, code and tabs
   *  following. A closure and not a method, so the two callers reach it without `this` — the
   *  store is an object literal, and a consumer that destructures a method would break one. */
  async function relocate(path: string, targetPath: string): Promise<string> {
    const target = canonPath(targetPath);
    if (target === canonPath(path)) return path;

    const wasOpen = openFilePaths.includes(path);
    const source = sources.get(path) ?? (await loadText(path));
    if (dirty.has(path) && !(await saveText(path, source))) {
      throw new Error('The file changed on disk — resolve that first, then move it');
    }

    const res = await ipcRenamePath(project?.root ?? '', path, target);
    const newPath = canonPath(res.new_path);
    await followRelocation(path, newPath, source);

    // Re-point the tab only if one was open: renaming from the tree must not open the file.
    // The tab keeps its pane and its place; only its name changes.
    panes = replacePath(panes, path, newPath);
    if (wasOpen) await openFileInternal(newPath);

    // AFTER the move: the edits are expressed against files as they are now, and one of them is
    // very often the renamed file itself.
    if (res.edits.length) {
      const failed = await applyEditsAcrossFiles(res.edits);
      if (failed) {
        throw new Error(`Renamed, but ${failed} file(s) referring to it could not be updated`);
      }
    }
    if (project?.root && !isDemo) loadTreeInto(project.root);
    persistWorkspace();
    return newPath;
  }

  return {
    get project()        { return project; },
    get tree()           { return tree; },
    get capabilities()   { return project?.capabilities ?? null; },
    /** Which manifest governs the active project. `'maven'` with nothing open, so the
     *  Java-only chrome keeps its usual (disabled) shape rather than collapsing. */
    get kind()           { return project?.kind ?? 'maven'; },
    /** True when the active project is a Cargo one — gate Java-only UI (JDK, Maven,
     *  Dependencies, Generate, validation, index status) on `!isCargo`. */
    get isCargo()        { return project?.kind === 'cargo'; },
    /** True for a folder with no manifest Bennu models (Node/Angular, SQL-only…): editor only,
     *  so build-tool, test and dependency tooling has nothing to show. */
    get isPlain()        { return project?.kind === 'plain'; },
    /** True when the Java model applies — the only kind that builds a symbol index, resolves a JDK
     *  and detects capabilities. Gate that chrome on this rather than on `!isCargo`, which would
     *  claim it for a plain folder too. `true` with nothing open, like {@link kind}. */
    get isJava()         { const k = project?.kind ?? 'maven'; return k === 'maven' || k === 'gradle'; },
    get activeFilePath() { return activeFilePath; },

    // ── Editor panes ──────────────────────────────────────────────────────────────
    // The editor can be split in two. `activeFilePath` and `openFilePaths` above keep their meaning —
    // the focused pane's file, and every open file — and these are the per-pane view of the same state.
    /** Whether the editor is split in two. */
    get isSplit() { return panes.tabs[1].length > 0; },
    /** The pane that has the focus. */
    get focusedPane(): PaneIndex { return panes.focused; },
    /** The open tabs of `pane`, in strip order. */
    paneTabs(pane: PaneIndex): readonly string[] { return panes.tabs[pane]; },
    /** The active tab of `pane`, which is not "the active file" unless the pane has the focus. */
    paneActive(pane: PaneIndex): string | null { return panes.active[pane]; },
    /** Give `pane` the focus. A pane that does not exist cannot have it. */
    focusPane(pane: PaneIndex) {
      if (panes.focused === pane) return;
      panes = focusPaneIn(panes, pane);
    },
    /**
     * Move a tab to `pane` (at `index`, the end by default) and focus it there. Moving to the second
     * pane when there is none splits the editor; moving the last tab out of a pane collapses it. A
     * file lives in one pane at a time, so this MOVES it — it never leaves a copy behind.
     */
    moveTab(path: string, pane: PaneIndex, index?: number) {
      path = canonPath(path);
      const next = moveTabTo(panes, path, pane, index);
      if (next === panes) return;
      panes = next;
      for (const active of panes.active) if (active) void ensureLoaded(active);
      persistWorkspace();
    },
    /** Close the split: the second pane's tabs join the first's. */
    unsplit() {
      const next = mergePanes(panes);
      if (next === panes) return;
      panes = next;
      persistWorkspace();
    },
    /** Reorder the tabs of one pane: the tab at `from` ends up at `to`. */
    reorderTab(pane: PaneIndex, from: number, to: number) {
      const next = reorderTabs(panes, pane, from, to);
      if (next === panes) return;
      panes = next;
      persistWorkspace();
    },
    /**
     * `path` written relative to the open project's root, forward slashes — the root itself
     * being `.`. Falls back to the absolute path when it is outside the project, which is the
     * honest answer rather than a chain of `../`.
     *
     * On the store because the root is: every panel that shows a path to a person wants it
     * short, and a second copy of this arithmetic is a second place to get the trailing
     * separator wrong.
     */
    relativePath(path: string): string {
      const fwd = canonPath(path);
      const root = project?.root;
      if (!root) return fwd;
      const rootFwd = canonPath(root).replace(/\/+$/, '');
      if (fwd === rootFwd) return '.';
      const prefix = rootFwd + '/';
      return fwd.startsWith(prefix) ? fwd.slice(prefix.length) : fwd;
    },
    get openFilePaths()  { return openFilePaths; },

    /**
     * Remember where the caret is in `path`, so a restart reopens the tab on that line.
     *
     * Called on every caret move, which is why the write is debounced hard (see
     * {@link CARET_PERSIST_MS}) and why the map is not reactive: nothing on screen reads it —
     * the editor keeps its own, finer, per-tab view state for the length of a session.
     */
    rememberCaret(path: string, line: number, col: number) {
      const key = canonPath(path);
      const before = carets.get(key);
      if (before && before.line === line && before.col === col) return;
      carets.set(key, { line, col, scroll: before?.scroll });
      persistWorkspace(CARET_PERSIST_MS);
    },

    /**
     * Remember how far `path` is scrolled (pixels), so a restart reopens the tab where the page
     * was, not just on the caret's line. Same persistence path and debounce as the caret.
     *
     * Scrolling back to the top (`0`) is a position and is recorded. The caller must not report while
     * a restored tab is still mounting — the editor says 0 then, and that would wipe the offset
     * waiting to be applied (see the restore effect in `BennuEditor`).
     */
    rememberScroll(path: string, scroll: number) {
      const key = canonPath(path);
      const before = carets.get(key);
      const next = Math.max(0, Math.round(scroll));
      if ((before?.scroll ?? 0) === next) return;
      carets.set(key, { line: 1, col: 1, ...before, scroll: next });
      persistWorkspace(CARET_PERSIST_MS);
    },

    /** The remembered caret (and scroll) for `path`, or `null`. The editor asks once, when it opens
     *  a tab it has no live view state for — a restored session being exactly that case. */
    caretOf(path: string): { line: number; col: number; scroll?: number } | null {
      return carets.get(canonPath(path)) ?? null;
    },

    /** True while the open project is the mock demo. MOCK — remove with the mock. */
    get isDemo()         { return isDemo; },
    /** Recently-opened project roots (most recent first). */
    get recentProjects() { return recentProjects; },
    /** The workspace member projects for the switcher: `{ root, name }` in switch order. */
    get workspaceProjects(): { root: string; name: string }[] {
      return workspaceRoots.map((r) => {
        const info = r === project?.root ? project : sessions.get(r)?.info;
        // `||`, not `??`: a session whose info has not been named yet carries an empty string, which `??` keeps — and the
        // switcher drew it as a nameless entry until the project was opened and the name arrived
        return { root: r, name: info?.name || r.split(/[\\/]/).filter(Boolean).pop() || r };
      });
    },
    /** True when the workspace holds more than one project (drives showing the switcher UI). */
    get hasWorkspace(): boolean { return workspaceRoots.length > 1; },
    // ── Build modules ─────────────────────────────────────────────────────────────
    // The build tools the WORKSPACE carries, independent of the primary `kind`: a Tauri project is
    // `plain` by kind and still has a Cargo module in `src-tauri`. Rail visibility reads these, so it
    // is stable — it follows the set of projects and manifests, never the active file or tab.
    /** Every module of every workspace project, flattened in workspace order. */
    get workspaceModules(): ModuleRef[] { return allModuleRefs(); },
    /** Whether any workspace project carries `kind` (Maven, Cargo…). */
    hasModule(kind: ProjectModule['kind']): boolean { return hasEcosystem(allModuleRefs(), kind); },
    /** The workspace's modules of the given ecosystems. */
    modulesOf(...kinds: ProjectModule['kind'][]): ModuleRef[] { return ofKinds(allModuleRefs(), kinds); },
    /** The module `path` is in, across the whole workspace. */
    moduleOfFile(path: string | null | undefined): ModuleRef | undefined {
      return moduleOfFile(allModuleRefs(), path ? canonPath(path) : path);
    },
    /** Display name of the workspace project rooted at `root`. */
    projectNameOf(root: string): string {
      const info = root === project?.root ? project : sessions.get(root)?.info;
      return info?.name ?? (root.split('/').pop() || root);
    },

    /** Every open project root. Read by the filesystem watcher, which wants the whole set rather
     *  than one root at a time — see `bennu_watch_roots`. */
    get workspaceRoots(): string[] { return workspaceRoots; },
    /** True when `path` isn't under the active project's root — a "foreign" tab (opened from
     *  another workspace project), which the tab strip badges (mirrors Corvus). */
    isForeign(path: string): boolean {
      const root = project?.root;
      if (!root) return false;
      const p = canonPath(path).toLowerCase();
      const r = root.toLowerCase();
      return !(p === r || p.startsWith(r.endsWith('/') ? r : `${r}/`));
    },
    /** Encoding of the active file (defaults to `UTF-8`). */
    get activeEncoding() { return activeFilePath ? (encodings.get(activeFilePath) ?? 'UTF-8') : null; },
    /** Cached source of the active file (or '' when none / not yet loaded). */
    get activeSource()   { return activeFilePath ? (sources.get(activeFilePath) ?? '') : ''; },

    /** Cached source for `path` ('' when not loaded). */
    sourceOf(path: string): string { return sources.get(path) ?? ''; },
    /** A file the editor could not hold but a viewer can show — it has a tab and no buffer. */
    isViewerOnly(path: string | null | undefined): boolean { return !!path && viewerOnly.has(path); },
    /** The text of a viewer-only file; '' until its read lands (see {@link viewerLoading}). */
    viewerTextOf(path: string): string {
      const read = viewerTexts.get(path);
      return viewerEdited.get(path) ?? read ?? '';
    },
    viewerLoading(path: string): boolean { return viewerOnly.has(path) && !viewerTexts.has(path); },
    /** Decoded encoding for `path` (defaults to `UTF-8`). */
    encodingOf(path: string): string { return encodings.get(path) ?? 'UTF-8'; },

    /** Force-reload `path` from disk, discarding its cached source/encoding — e.g. after a
     *  decompiled tab's real sources were downloaded and the backend rewrote the file. A no-op for a
     *  path that was never loaded (nothing open to refresh). Updating the reactive `sources` map
     *  re-renders the open editor. */
    async reload(path: string): Promise<void> {
      const p = canonPath(path);
      if (!sources.has(p)) return; // nothing open to refresh
      try {
        // Read-then-set (no intermediate clear) so the open editor never flashes empty.
        const res = await ipcReadFile(project?.root ?? p, p);
        sources.set(p, res.text);
        savedContent.set(p, res.text);
        encodings.set(p, res.encoding);
        // The buffer now matches disk, so the new stamp is the baseline and any conflict
        // over this file is settled by definition.
        stamps.set(p, res.stamp);
        dirty.delete(p);
        conflicted.delete(p);
      } catch { /* keep the current content on a read failure */ }
    },

    /** Open a project as a **new single-project workspace** (replaces the current one, dropping
     *  the other members). Use {@link addProject} to add to the existing workspace instead.
     *  Tries real IPC; on backend-absent failure, falls back to the demo project so the shell
     *  stays populated. MOCK — drop the catch when bennu-be is live. */
    async openProject(dir: string) {
      try {
        const info = await ipcOpenProject(dir);
        // Show the project shell immediately, then load the (potentially large) tree in the
        // background — awaiting it here is what made opening lag.
        applyProject(info, null, false); // resets the flat state + source cache
        sessions.clear();                // a fresh workspace: drop the previous members
        unopened = [];
        workspaceRoots = [project!.root];
        forgetModules();
        loadTreeInto(project!.root);
        loadModules(project!.root);
        persistWorkspace();
      } catch (err) {
        // MOCK — bennu-be not attached: fall back to the demo so opening the
        // window still shows a populated tree. Remove when the BE serves data.
        loadDemoProject();
        throw err; // let callers still observe the failure (they ignore it)
      }
    },

    /** Add a project to the current workspace and switch to it (keeping the existing members).
     *  The current project's tabs are stashed; the new project opens with an empty tab set.
     *  Resolves `false` when `dir` did not open (BE absent / not a project). */
    async addProject(dir: string): Promise<boolean> {
      let info;
      try {
        info = await ipcOpenProject(dir);
      } catch {
        return false; // BE absent / not a project — openProject owns the demo fallback
      }
      const root = canonPath(info.root);
      projectHealthStore.settle(root);
      // Already a member → just switch to it.
      if (workspaceRoots.includes(root)) { void this.switchProject(root); return true; }
      stashActive();
      const canonInfo: ProjectInfo = { ...info, root };
      sessions.set(root, { info: canonInfo, tree: null, panes: emptyPanes });
      loadSession(sessions.get(root)!);
      workspaceRoots = [...workspaceRoots, root];
      rememberRecent(root);
      loadTreeInto(root);
      loadModules(root);
      persistWorkspace();
      return true;
    },

    /** Whether some member of the stored workspace is still waiting to open. */
    get hasUnopened() { return unopened.length > 0; },

    /** Forget a stored member that did not open — the user removed it (or located it elsewhere). */
    forgetUnopened(root: string) {
      const key = canonPath(root);
      unopened = unopened.filter((u) => canonPath(u.root) !== key);
    },

    /**
     * Ask again for the members that did not open at restore — silently, and keeping the stored
     * order. Called when the backend announces itself (it is spawned lazily, so the first attempt can
     * lose that race) and after a restore that left some behind. If nothing is on screen yet the
     * remembered project is shown as soon as it opens. Resolves to whether anything was retried.
     */
    async retryUnopened(): Promise<boolean> {
      if (restoring || unopened.length === 0) return false;
      restoring = true;
      try {
        const pending = unopened;
        unopened = [];
        for (const p of pending) {
          // eslint-disable-next-line no-await-in-loop
          const root = await openMember(p, !project && canonPath(p.root) === wantedRoot, true);
          if (!root) unopened.push(p);
        }
        // Back in the order the workspace was stored in.
        workspaceRoots = inStoredOrder(workspaceRoots, restoreOrder);
        if (!project && workspaceRoots.length > 0) {
          const target = workspaceRoots.includes(wantedRoot) ? wantedRoot : workspaceRoots[0];
          if (target !== wantedRoot) void ipcActivateProject(target).catch(() => {});
          loadSession(sessions.get(target)!);
          if (activeFilePath) await ensureLoaded(activeFilePath);
        }
      } finally {
        restoring = false;
      }
      persistWorkspace();
      return true;
    },

    /** Take a stored session into the live workspace as a background member — the project stays
     *  where it is on screen. For moving a project into the workspace that is showing. Resolves to
     *  whether it opened. */
    async attachMember(p: ProjectSession): Promise<boolean> {
      if (workspaceRoots.includes(canonPath(p.root))) return true;
      const root = await openMember(p, false);
      if (root) {
        unopened = unopened.filter((u) => canonPath(u.root) !== root);
        persistWorkspace();
      }
      return root !== null;
    },

    /** Put the members in `roots` order (roots that are not members are ignored; members left out
     *  keep their relative order after the listed ones). Order is the user's — the manager's drag
     *  and the title-bar tree both show it. */
    reorderMembers(roots: string[]) {
      const wanted = roots.map(canonPath).filter((r) => workspaceRoots.includes(r));
      workspaceRoots = [...wanted, ...workspaceRoots.filter((r) => !wanted.includes(r))];
      persistWorkspace();
    },

    /** Switch the active project to `root` (an existing workspace member). Instant — the target's
     *  state is already in memory; only the active file's source is (lazily) ensured. No-op when
     *  `root` is already active or isn't a member. */
    async switchProject(root: string) {
      root = canonPath(root);
      if (project?.root === root) return;
      const s = sessions.get(root);
      if (!s) return;
      // Timing, so "the switch feels slow" can be answered with a number: how long until the new
      // project is actually painted, and how much of that is the file read behind it. Read it in
      // the devtools console (filter "bennu switch"); it costs two timestamps and a frame callback.
      const t0 = performance.now();
      stashActive();
      loadSession(s);
      requestAnimationFrame(() =>
        requestAnimationFrame(() =>
          console.debug(`bennu switch → ${root}: first paint after ${(performance.now() - t0).toFixed(0)}ms`)));
      // Somebody is now looking at this one. Idempotent when its server is already up — and it
      // is what starts one for a member that was restored in the background.
      void ipcActivateProject(root).catch(() => {});
      if (activeFilePath) {
        const tFile = performance.now();
        await ensureLoaded(activeFilePath);
        console.debug(`bennu switch → ${root}: active file ready after ${(performance.now() - tFile).toFixed(0)}ms`);
      }
      persistWorkspace();
    },

    /** Remove `root` from the workspace (dropping its stashed session). If it was active, switch
     *  to another member (or clear when it was the last). */
    closeProject(root: string) {
      root = canonPath(root);
      if (!workspaceRoots.includes(root)) return;
      const wasActive = project?.root === root;
      sessions.delete(root);
      workspaceRoots = workspaceRoots.filter((r) => r !== root);
      forgetModules(root);
      // And what its language servers were reporting. The Problems panel groups server
      // diagnostics by root and shows every group it holds, so without this a closed project kept
      // contributing its problems to the one still open — a `cargo check` from a Rust workspace
      // nobody has looked at since, listed under a Java project.
      bennuDiagnosticsStore.forgetRoot(root);
      if (wasActive) {
        const next = workspaceRoots[0];
        if (next && sessions.has(next)) {
          loadSession(sessions.get(next)!);
          if (activeFilePath) void ensureLoaded(activeFilePath);
        } else {
          project = null; tree = null; panes = emptyPanes;
        }
      }
      persistWorkspace();
    },

    /** MOCK — explicitly load the built-in demo project. Remove with the mock. */
    loadDemo() { loadDemoProject(); },

    /**
     * Re-fetch the active project's file tree (e.g. after creating a new file on disk, so it
     * appears in the Project tool). No-op when no project is open / on the demo.
     *
     * Awaitable, because revealing what was just created has to happen *after* the row for it
     * exists: the tree is the list the reveal searches, and asking it to sit on a path it has
     * not been told about yet answers "that isn't inside this project".
     */
    refreshTree(): Promise<void> {
      const r = project?.root;
      return r && !isDemo ? loadTreeInto(r) : Promise.resolve();
    },

    /**
     * Re-fetch the tree of `root`, whichever project it belongs to.
     *
     * What the filesystem watcher calls. Keyed by root and not "the active one" because a change
     * can land in a workspace member that is not on screen: reloading the active tree for it would
     * be a reload that fixes nothing, and the member's tree would stay wrong until it was next
     * switched to. A root this window does not have open is ignored.
     */
    get treeEpoch() { return treeEpoch; },
    /** Fetch one folder's children into the tree (a no-op while it is already on its way). */
    loadDir,
    /** Fetch every folder on the way to a path, so a file or folder deep in the project can be shown. */
    ensureTreePath,
    /** Fetch the whole tree, for what has to look through every folder. */
    loadFullTree,
    /** Paths of folders whose fetch is slow enough to show a spinner. */
    get slowDirs(): ReadonlySet<string> { return slowDirPaths; },
    refreshTreeOf(root: string) {
      if (isDemo) return;
      if (project?.root === root) {
        loadTreeInto(root);
        return;
      }
      if (workspaceRoots.includes(root)) loadTreeInto(root);
    },

    /**
     * Re-read `root`'s project model from its manifest — name, modules, JDK, capabilities,
     * declared encoding — and put it back wherever that root's model is held.
     *
     * The manifest is not frozen at open. Renaming an `<artifactId>` renames the project, and
     * until this existed the new name reached nothing that was already showing the old one: the
     * window title, the workspace switcher and Canopy's recents all kept it until the project was
     * closed and opened again. Deliberately NOT a re-open — that would restart a language server
     * and rebuild an index every time somebody saves a pom.
     *
     * Silent on failure: a pom mid-edit does not parse, and the model already on screen is a
     * better answer than an error about a file the user is in the middle of writing.
     */
    async refreshProjectInfo(root: string): Promise<void> {
      if (isDemo) return;
      const canon = canonPath(root);
      if (project?.root !== canon && !sessions.has(canon)) return;
      // A manifest appeared, vanished or moved: the module list changes with it (a `src-tauri` added
      // to a Node project puts Cargo on the rail), and it does not depend on the pom parsing.
      loadModules(canon);
      let info: ProjectInfo;
      try {
        info = await ipcProjectInfo(canon);
      } catch {
        return;
      }
      // `root` from the canonical key, not from the reply: every tab, session and lookup in this
      // store is keyed by the canonical form, and a native-separator root here would key a
      // second, parallel copy of the same project.
      const next: ProjectInfo = { ...info, root: canon };
      const s = sessions.get(canon);
      if (s) s.info = next;
      // Assigned rather than mutated: `project` is the reactive handle the title bar, the
      // switcher and the recents effect all read, and only a new object re-fires them.
      if (project?.root === canon) project = next;
    },

    /** The active workspace's session snapshot (open tabs per member project). The workspace store
     *  calls this to flush the live state into a workspace before switching to another. */
    snapshotSession,

    /** Clear the active view entirely (no project / tabs) — used when the workspace store activates
     *  a freshly-created empty workspace. Persistence-free; the store owns the write. */
    clearAll() {
      unopened = [];
      sessions.clear();
      workspaceRoots = [];
      forgetModules();
      project = null;
      tree = null;
      panes = emptyPanes;
      isDemo = false;
      stamps.clear();
      conflicted.clear();
      for (const t of reindexTimers.values()) clearTimeout(t);
      reindexTimers.clear();
    },

    /** Load a whole workspace's projects into the live runtime — the boot-restore / workspace-switch
     *  entry point (driven by the workspace store, which owns the persisted set). Opens each
     *  project's manifest, stashes a session per project, then activates `active` (or the first that
     *  opened) and loads its active file. A project that fails to open is skipped and explained — a
     *  vanished directory is announced with Locate / Remove, anything else is logged; nothing opened
     *  leaves the window empty (no demo fallback). Persistence-free — the store persists after. */
    async loadWorkspace(projects: ProjectSession[], active: string) {
      restoring = true;
      unopened = [];
      wantedRoot = canonPath(active);
      restoreOrder = projects.map((p) => canonPath(p.root));
      try {
        await this.loadWorkspaceMembers(projects, active);
      } finally {
        restoring = false;
      }
    },

    /** The body of {@link loadWorkspace}, which only adds the "a restore is running" bracket around it. */
    async loadWorkspaceMembers(projects: ProjectSession[], active: string) {
      sessions.clear();
      workspaceRoots = [];
      forgetModules();
      project = null;
      tree = null;
      panes = emptyPanes;
      isDemo = false;
      // Which one will end up on screen, decided before the loop so the others can be opened
      // WITHOUT a language server. Opening five Cargo projects used to warm-start five
      // rust-analyzers — one indexing run and up to a gigabyte apiece — for four projects
      // nobody was looking at. The rest start on the first request against one of their files,
      // or when `switchProject` announces them.
      const wanted = canonPath(active);
      for (const p of projects) {
        // eslint-disable-next-line no-await-in-loop
        const opened = await openMember(p, canonPath(p.root) === wanted);
        if (!opened) unopened.push(p); // keeps its stored tabs — see `unopened`
      }
      if (!workspaceRoots.length) return; // nothing opened (all gone / BE down)
      // Activate the remembered active project (or the first that opened), then load its active file.
      const target = workspaceRoots.includes(wanted) ? wanted : workspaceRoots[0];
      // The fallback case is the one that needs saying so: the remembered project was gone, so
      // the project now on screen is one that was opened as a background member and has no
      // server. Announcing it is what starts one.
      if (target !== wanted) void ipcActivateProject(target).catch(() => {});
      loadSession(sessions.get(target)!);
      if (activeFilePath) await ensureLoaded(activeFilePath);
    },

    /** Open a file as the active editor tab (loads its source + encoding if needed).
     *  Binary files are refused with a toast (opening one would choke the UTF-8 read
     *  — a `.xcf` once froze the window). */
    async openFile(path: string) {
      // Canonicalize (forward slashes) so a file opened via different callers — the project
      // tree (native `\`), a JSP include go-to or the class index (BE forward-slash) — keys
      // the SAME tab instead of a duplicate, and the active path matches the BE's
      // forward-slash file keys (e.g. the form-analysis include graph). The open logic lives
      // in `openFileInternal` (shared with boot restore); this wrapper persists the session.
      await openFileInternal(path);
      persistWorkspace();
    },

    /** Apply byte-offset edits across files (a server's `applyEdit`, a code action, a rename's
     *  implied edits). Returns how many files could not be written. */
    applyEdits: applyEditsAcrossFiles,
    /** Let the editor take the edits for the file it has open, as one undo step. */
    setLiveEditApplier,

    /**
     * Rename the file at `path` to `newName` in the same directory.
     *
     * The order matters and is the backend's: it asks the language server what the rename implies
     * *before* moving anything, then moves, then hands back the edits — so a failed move leaves both
     * the tree and the code untouched. Applying those edits is this side's job, because they go
     * through the same write path as a save (and so through the same external-change guard).
     *
     * The buffer is saved first, for the same reason `moveFileToPackage` does it: the rename carries
     * whatever is on disk, and unsaved edits left behind would be edits to a path that no longer
     * exists.
     *
     * Returns the new path. Throws with a message the caller can show — the refusals (a name already
     * taken, a missing directory) are the interesting outcomes, not exceptional ones.
     */
    /** Be told when a file changes path (rename / move), before its tabs are re-pointed — for state
     *  keyed by path that has to follow it. Returns the unsubscribe. */
    onRelocated(listener: (from: string, to: string) => void): () => void {
      relocationListeners.add(listener);
      return () => relocationListeners.delete(listener);
    },

    async renameFile(path: string, newName: string): Promise<string> {
      const trimmed = newName.trim();
      if (!trimmed) throw new Error('A file needs a name');
      const parent = path.replace(/[\\/][^\\/]*$/, '');
      return relocate(path, `${parent}/${trimmed}`);
    },

    /**
     * Move the file at `path` into the directory `dir`, keeping its name.
     *
     * The same operation as a rename — one `bennu_rename_path` with a different destination — and
     * deliberately the same code, because everything that is delicate about it is delicate for
     * both: the buffer that has to be saved first, the tab that has to follow, the caches keyed by
     * a path that no longer exists, and the refactor edits the backend hands back.
     *
     * Throws when the destination already holds a file of that name — the backend refuses it
     * (`rename_path`), because overwriting is not what dropping a file on a folder means.
     */
    async moveFile(path: string, dir: string): Promise<string> {
      const name = path.split(/[\\/]/).pop() ?? path;
      return relocate(path, `${dir.replace(/[\\/]+$/, '')}/${name}`);
    },


    /** Move the file at `path` into the folder matching the `package` it declares (the filesystem
     *  alternative to the change-package edit). Saves the buffer first, moves it on disk, then
     *  re-points the tab + refreshes the tree to the new location. Returns the new path, or throws
     *  with a message the caller can surface. */
    async moveFileToPackage(path: string): Promise<string> {
      const source = sources.get(path) ?? (await loadText(path));
      // Persist the buffer so the on-disk move carries the current text. A refused save means
      // the file changed under us — moving it would carry the stale text to the new path and
      // lose the other edit, so stop and let the conflict be resolved first.
      if (!(await saveText(path, source))) {
        throw new Error('The file changed on disk — resolve that first, then move it');
      }
      const res = await ipcMoveToPackage(path, source);
      const newPath = canonPath(res.new_path);
      // The same following-through a rename does (the backend has re-indexed both paths).
      await followRelocation(path, newPath, source);
      // Re-point the tab: drop the old path, open the new one, refresh the tree to show the move.
      panes = replacePath(panes, path, newPath);
      await openFileInternal(newPath);
      if (project?.root && !isDemo) loadTreeInto(project.root);
      persistWorkspace();
      return newPath;
    },

    /** Close a tab; pick a neighbour as active. */
    closeFile(path: string) {
      if (paneOf(panes, path) === null) return;
      // The neighbour that takes over is the one in the SAME pane, and closing the last tab of a
      // pane collapses the split — see `editor-panes.ts`.
      panes = closeTab(panes, path);
      // A CLEAN buffer is not kept: nothing watches a closed file's stamp, so a later checkout, Imber
      // edit or structural replace left the cached text stale — and a rename's edits were then spliced
      // into it, refused, and reported as "could not be updated". The next read goes to the disk. A
      // dirty one stays (see below).
      if (!dirty.has(path) && !conflicted.has(path)) {
        for (const table of [sources, savedContent, stamps]) table.delete(path);
      }
      // The conflict flag deliberately SURVIVES the close. Closing a tab doesn't discard its
      // unsaved edits here (`dirty` and the buffer both persist, so reopening restores them),
      // so clearing the flag would re-arm autosave on a file that is still mid-conflict — the
      // exact overwrite this guards against. `conflictedPaths` hides it from the modal while
      // no tab shows it; the decision comes back with the tab.
      // A restored neighbour may be lazy, in whichever pane it took over.
      for (const active of panes.active) if (active) void ensureLoaded(active);
      persistWorkspace();
    },

    /**
     * Files (or folders, and everything under them) that were DELETED: their tabs close, and
     * everything kept for them goes — the buffer, the dirty mark, a pending autosave, the stamp.
     *
     * A plain close keeps a tab's unsaved edits on purpose, and that is exactly wrong here: the
     * dirty buffer stayed behind, and the next autosave (or the save-all on blur) wrote it back —
     * recreating the file that had just been deleted.
     */
    forgetPaths(paths: string[]) {
      const gone = paths.map(canonPath);
      const under = (p: string) => {
        const c = canonPath(p);
        return gone.some((g) => c === g || c.startsWith(`${g}/`));
      };
      const known = new Set<string>([...sources.keys(), ...dirty, ...openFilePaths]);
      for (const path of known) {
        if (!under(path)) continue;
        cancelAutosave(path);
        if (paneOf(panes, path) !== null) panes = closeTab(panes, path);
        for (const table of [sources, savedContent, encodings, carets, stamps]) table.delete(path);
        dirty.delete(path);
        conflicted.delete(path);
      }
      for (const active of panes.active) if (active) void ensureLoaded(active);
      persistWorkspace();
    },

    /** Close every tab except `path` — it becomes the active one (so the surviving
     *  tab is always focused, regardless of what was active before). No-op when the
     *  path isn't open. */
    closeOthers(path: string) {
      if (paneOf(panes, path) === null) return;
      panes = closeOtherTabs(panes, path);
      void ensureLoaded(path);
      persistWorkspace();
    },

    /** Close all open tabs. */
    closeAll() {
      panes = closeAllTabs();
      persistWorkspace();
    },

    /** Close every tab to the right of `path` (keeps `path` and everything before it).
     *  If the active tab was among those closed, `path` becomes active so focus stays
     *  on a surviving tab. No-op when the path isn't open. */
    closeToRight(path: string) {
      const next = closeTabsToRight(panes, path);
      if (next === panes) return; // not open, or nothing to the right
      panes = next;
      void ensureLoaded(path);
      persistWorkspace();
    },

    /** Set the active tab (must already be open). With autosave on, the file you're LEAVING is saved
     *  first if it has unsaved edits (IntelliJ saves on tab switch). Ensures the target's source is
     *  loaded — a tab restored from the workspace, or a foreign file, may not be cached yet — then
     *  persists. */
    async setActive(path: string) {
      // Canonical, like every other path the store keys by: a caller holding a native `\` path —
      // the OS picker, the tree, a backend payload — was comparing it against forward-slashed keys
      // and missing, and a miss here used to be a silent `return`, which from outside is a click
      // that did nothing at all.
      path = canonPath(path);
      if (paneOf(panes, path) === null) {
        // Asked for a tab that is not in the list: open it. Somebody wanting to look at that file
        // is what the request means, and refusing it without a word is the one outcome nobody can
        // debug from the screen.
        await openFileInternal(path);
        persistWorkspace();
        return;
      }
      // The file you are leaving is the one that was active IN THIS PANE: switching tabs within a
      // pane leaves that pane's tab, and arriving in the other pane leaves nothing behind (the file
      // you were editing there is still on screen).
      const leaving = panes.active[paneOf(panes, path) as PaneIndex];
      if (leaving && leaving !== path && autosaveEnabled() && dirty.has(leaving)) {
        await saveText(leaving, sources.get(leaving) ?? '');
      }
      panes = activateTab(panes, path);
      await ensureLoaded(path);
      persistWorkspace();
      // Arriving at a tab is the moment its staleness matters: a clean buffer refreshes
      // itself before you read it, and a dirty one raises its conflict before you type into
      // a version that is about to lose. Fire-and-forget — never make a tab switch wait on I/O.
      void checkExternalChanges();
    },

    /** Update the cached source (editor edits route here): recompute dirty, schedule a debounced
     *  live re-index (so the BE index tracks the edit), and schedule a debounced autosave. */
    setSource(path: string, text: string) { applyBufferEdit(path, text); },

    /**
     * Replace, insert (`to === from - 1`) or delete (`text === null`) whole lines of a file — what a
     * preview's inline edit (a table row, a dictionary entry) does. A buffered file is edited in its
     * buffer like any keystroke (dirty, autosaved); a viewer-only file, which has no buffer, is
     * spliced on disk by the backend, in its own encoding and line endings. `false` when it was refused.
     */
    async replaceLines(path: string, from: number, to: number, text: string | null): Promise<boolean> {
      const name = path.split(/[\\/]/).pop() ?? path;
      try {
        if (viewerOnly.has(path)) {
          const base = viewerEdited.get(path) ?? viewerTexts.get(path);
          if (base === undefined) return false;
          const res = await ipcSpliceFileLines(project?.root ?? path, path, from, to, text, viewerStamps.get(path));
          viewerStamps.set(path, res.stamp);
          viewerEdited.set(path, spliceLines(base, from, to, text));
          return true;
        }
        const src = sources.get(path);
        if (src === undefined) return false;
        applyBufferEdit(path, spliceLines(src, from, to, text));
        return true;
      } catch (e) {
        toastStore.show(`Couldn't edit ${name}: ${String(e)}`, 'error');
        return false;
      }
    },

    /** When `path`'s buffer was last edited (epoch ms), or 0 if it has not been since the project
     *  opened. What tells a COMPILER diagnostic from a live one: a build's errors describe the text
     *  the compiler read, so once the buffer has moved they describe nothing. */
    editedAt(path: string): number {
      return editedAt.get(path) ?? 0;
    },

    /** Force an immediate live re-index of `path` (explicit save — flushes any
     *  pending debounce). No-op for demo/unloaded paths. */
    reindexNow(path: string) { reindexNow(path); },

    /** Ensure + return a file's current text (loads it if no tab is open). */
    loadText,
    /** Write `text` to a file: cache + disk + re-index. Used by save + rename apply. Returns
     *  whether it reached disk — `false` when the file changed underneath and the write was
     *  refused (a conflict is raised instead of an overwrite). */
    saveText,
    /** Save the active file's current buffer to disk. `false` when there is no active file —
     *  or when the save was **refused** because the file changed on disk (the conflict is
     *  raised instead), so the caller's "Saved" toast doesn't claim something that didn't
     *  happen. */
    async saveActive(): Promise<boolean> {
      const p = activeFilePath;
      if (!p) return false;
      await formatBeforeSave(p);
      return saveText(p, sources.get(p) ?? '');
    },

    // ── Dirty / autosave ──────────────────────────────────────────────────
    /** Whether `path` has unsaved edits (buffer differs from the last-saved snapshot). */
    isDirty(path: string): boolean { return dirty.has(path); },
    /** Every path with unsaved edits (reactive) — for a tab "modified" badge. */
    get dirtyPaths(): string[] { return [...dirty]; },
    /** Save every file with unsaved edits — the save-on-window-blur entry point (see BennuWindow).
     *  Ungated: the caller gates on the autosave setting. */
    saveAllDirty,

    // ── External changes ──────────────────────────────────────────────────
    /** Poll the open tabs for on-disk changes: adopt silently when the buffer is clean, raise
     *  a conflict when it isn't. Call on window focus, tab activation and a slow tick. */
    checkExternalChanges,
    /** Whether `path` changed on disk while its buffer had unsaved edits — neither side can be
     *  discarded without asking. Its autosave is suspended while this holds. */
    isConflicted(path: string): boolean { return conflicted.has(path); },
    /** Paths awaiting an external-change decision, restricted to the ones a tab is showing
     *  (reactive). The modal reads the first; the tab strip badges them.
     *
     *  Filtered to open tabs on purpose: the flag outlives a tab close (see `closeFile`), and
     *  a modal demanding a decision about a file with nothing on screen would be unanswerable.
     *  The suppression of autosave keys off the unfiltered set, so a closed-and-reopened
     *  conflict is still safe. */
    get conflictedPaths(): string[] {
      return openFilePaths.filter((p) => conflicted.has(p));
    },
    /** Resolve a conflict by **taking the version on disk**, discarding the buffer's edits. */
    async resolveTakeDisk(path: string) { await adoptFromDisk(path); },
    /** Resolve a conflict by **keeping the buffer**, overwriting what is on disk. The only
     *  route past the guard, and never automatic. */
    async resolveKeepMine(path: string) {
      await saveText(path, sources.get(path) ?? '', true);
    },
    // There is deliberately no "dismiss": a conflict is a fact about the file, and clearing
    // the flag without choosing would re-arm autosave into the very overwrite this prevents.
    // Deferring the decision is a *presentation* concern — the modal remembers what it has
    // already shown, while the tab badge keeps the file findable until a side is picked.
  };
}

export const projectStore = createProjectStore();

// MOCK — the sentinel demo root, re-exported for consumers that badge the demo.
export { DEMO_ROOT };
