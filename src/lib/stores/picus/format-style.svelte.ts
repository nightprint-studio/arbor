/**
 * The SQL formatter's style, in its layers — what Settings › Formatter edits and what format-on-save
 * reads.
 *
 * Rune store (CLAUDE.md · "Store pattern"). Persistence is the backend's: the global style lives in
 * the active profile's `picus/format.toml`, a project's sparse override in
 * `<repo>/.arbor/picus/format.toml`. Nothing here touches `localStorage`.
 *
 * ## One editing surface, two scopes
 *
 * * **Global** edits the full global style, written as you type (debounced, in order) — it is this
 *   user's preference.
 * * **This project** edits the project's *sparse* override. Rows show the effective value; setting a
 *   key to what the layers below already say removes it from the override, so the file only ever
 *   names what the project really differs on. That file is committed into somebody's repository, so
 *   — like the rest of the project's settings — it is written on an explicit save, never as you type.
 *
 * The merge is repeated locally (`format-layers.ts`) so an edit shows at once.
 */
import {
  formatPreview, formatSetGlobal, formatSetProject, formatSettings,
} from '$lib/ipc/picus/format';
import {
  DEFAULT_FORMAT_STYLE, effectiveStyle, originOf, styleBelowProject, type StyleLayers,
} from '$lib/components/picus/format-layers';
import { FORMAT_SAMPLE } from '$lib/components/picus/format-sample';
import { toastStore } from '$lib/feedback/stores/toasts.svelte';
import type { FormatKey, FormatLayer, FormatPatch, SqlStyle } from '$lib/types/picus-format';

export type FormatScope = 'global' | 'project';

/** Edits to the global style are written this long after the last one. */
const PERSIST_DEBOUNCE_MS = 300;
/** The preview follows the edit this closely. */
const PREVIEW_DEBOUNCE_MS = 150;

const samePatch = (a: FormatPatch | null, b: FormatPatch | null) => JSON.stringify(a ?? {}) === JSON.stringify(b ?? {});

function createFormatStyleStore() {
  let root = $state<string | null>(null);
  let scope = $state<FormatScope>('global');
  let ready = $state(false);
  let defaults = $state<SqlStyle>(DEFAULT_FORMAT_STYLE);
  let global = $state<SqlStyle>(DEFAULT_FORMAT_STYLE);
  /** The override being edited. */
  let project = $state<FormatPatch | null>(null);
  /** The override as it is on disk. */
  let savedProject = $state<FormatPatch | null>(null);
  let savingProject = $state(false);

  let previewText = $state('');
  let previewError = $state<string | null>(null);

  const layers = $derived<StyleLayers>({ defaults, global, project });
  const effective = $derived(effectiveStyle(layers));
  /** The scope in force: a project scope with no project open is the global one. */
  const activeScope = $derived<FormatScope>(root ? scope : 'global');
  /** What the rows show, and what the preview formats. */
  const viewStyle = $derived(activeScope === 'project' ? effective : global);
  const projectDirty = $derived(!samePatch(project, savedProject));

  // ── Loading ────────────────────────────────────────────────────────────────────────────────
  let loadToken = 0;

  /** Read every layer for the project at `projectRoot` (the global one alone without one). */
  async function load(projectRoot?: string | null): Promise<void> {
    const mine = ++loadToken;
    const nextRoot = projectRoot || null;
    try {
      const s = await formatSettings(nextRoot ?? undefined);
      if (mine !== loadToken) return; // a newer load (another project) supersedes this one
      root = nextRoot;
      defaults = s.defaults;
      global = s.global;
      const patch = s.project && Object.keys(s.project).length ? s.project : null;
      project = patch;
      savedProject = patch;
      ready = true;
      schedulePreview();
    } catch {
      // The backend is not up yet (it announces itself and the window loads again): keep what we
      // have, and let the caller's next load fix it.
      if (mine === loadToken && nextRoot !== root) {
        root = nextRoot;
        project = null;
        savedProject = null;
      }
    }
  }

  // ── Persistence ────────────────────────────────────────────────────────────────────────────
  let writeChain: Promise<void> = Promise.resolve();
  let globalTimer: ReturnType<typeof setTimeout> | undefined;

  function enqueue(write: () => Promise<void>) {
    writeChain = writeChain.then(write).catch((err) => {
      toastStore.show(`Could not save the formatter style: ${err}`, 'error');
    });
  }

  function persistGlobal() {
    clearTimeout(globalTimer);
    globalTimer = setTimeout(() => {
      globalTimer = undefined;
      const style = global;
      enqueue(() => formatSetGlobal(style));
    }, PERSIST_DEBOUNCE_MS);
  }

  /** Write anything still waiting out its debounce — for when the page goes away. */
  function flush() {
    if (globalTimer === undefined) return;
    clearTimeout(globalTimer);
    globalTimer = undefined;
    const style = global;
    enqueue(() => formatSetGlobal(style));
  }

  /** Write the project's override to its file. */
  async function saveProject(): Promise<void> {
    const target = root;
    if (!target || savingProject) return;
    savingProject = true;
    const overrides = project;
    try {
      await formatSetProject(target, overrides);
      savedProject = overrides;
      toastStore.show('Formatter style saved in .arbor/picus/format.toml.', 'success');
    } catch (err) {
      toastStore.show(`Could not save the project's formatter style: ${err}`, 'error');
    } finally {
      savingProject = false;
    }
  }

  function discardProject() {
    project = savedProject;
    schedulePreview();
  }

  // ── Preview ────────────────────────────────────────────────────────────────────────────────
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  let previewToken = 0;

  function schedulePreview() {
    clearTimeout(previewTimer);
    previewTimer = setTimeout(runPreview, PREVIEW_DEBOUNCE_MS);
  }

  async function runPreview() {
    const mine = ++previewToken;
    try {
      const text = await formatPreview(viewStyle, FORMAT_SAMPLE);
      if (mine !== previewToken) return; // a newer edit already asked; this answer is stale
      previewText = text;
      previewError = null;
    } catch (err) {
      if (mine !== previewToken) return;
      previewError = String(err);
    }
  }

  // ── Editing ────────────────────────────────────────────────────────────────────────────────
  function set<K extends FormatKey>(key: K, value: SqlStyle[K]) {
    if (activeScope === 'global') {
      global = { ...global, [key]: value } as SqlStyle;
      persistGlobal();
    } else {
      const next: FormatPatch = { ...(project ?? {}) };
      // Equal to what the layers below say: not an override, so it leaves the file.
      if (styleBelowProject(layers)[key] === value) delete next[key];
      else (next as Record<string, unknown>)[key] = value;
      project = Object.keys(next).length ? next : null;
    }
    schedulePreview();
  }

  /** Whether `key` has something of its own in the scope being edited — what a reset would undo. */
  function isModified(key: FormatKey): boolean {
    return activeScope === 'project' ? !!project && key in project : global[key] !== defaults[key];
  }

  function resetKey(key: FormatKey) {
    if (activeScope === 'global') {
      set(key, defaults[key]);
    } else if (project && key in project) {
      const next = { ...project };
      delete next[key];
      project = Object.keys(next).length ? next : null;
      schedulePreview();
    }
  }

  /** Global: back to the defaults. Project: drop the whole override. */
  function resetAll() {
    if (activeScope === 'global') {
      global = defaults;
      persistGlobal();
    } else {
      project = null;
    }
    schedulePreview();
  }

  /** The layer a key's *effective* value comes from; `global` and `default` are not worth a badge. */
  function layerOf(key: FormatKey): FormatLayer {
    return originOf(key, layers);
  }

  return {
    get root() { return root; },
    get ready() { return ready; },
    get scope() { return activeScope; },
    get hasProject() { return !!root; },
    /** The style the rows show and the preview formats. */
    get style() { return viewStyle; },
    /** The style that formats a script in the open project (as last read and edited). */
    get effective() { return effective; },
    get defaults() { return defaults; },
    get hasProjectOverride() { return !!project; },
    get projectDirty() { return projectDirty; },
    get savingProject() { return savingProject; },
    get previewText() { return previewText; },
    get previewError() { return previewError; },
    /** Whether a script is formatted on save, in the project open. */
    get formatOnSave() { return effective.format_on_save; },
    load,
    flush,
    setScope(next: FormatScope) {
      scope = next;
      schedulePreview();
    },
    set,
    isModified,
    resetKey,
    resetAll,
    layerOf,
    saveProject,
    discardProject,
  };
}

export const picusFormatStyleStore = createFormatStyleStore();
