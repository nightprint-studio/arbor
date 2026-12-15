<script lang="ts">
  /**
   * A `.df` dictionary, read like one: a searchable list of headwords on the left, the selected
   * entry's definition rendered on the right — and editable, one entry at a time.
   *
   * Live: it shows the buffer, re-read a moment after the typing stops. The read is **asynchronous
   * and sliced** (`parseDictionary`): a real dictionary is ~65k entries in ~27 MB, and parsing that
   * in one go would freeze the editor.
   *
   * ## Search
   *
   * Two scopes, because they answer different questions. **Words** looks at the headword and its
   * inflected forms (so `cose` finds `cosa`), ranked exact → prefix → contains. **Everywhere**
   * also reads the definitions' text. Matches are marked in the definition. `↑`/`↓` move the
   * selection from the search field, so finding and reading is one gesture.
   *
   * ## Editing
   *
   * An entry is a few lines (`@`, `:`, `&`, body) at known line numbers, so an edit **replaces that
   * span** and nothing else — every other byte of the file is untouched. The host does the write
   * (`onEdit`: the buffer for a file the editor holds, the backend for one too large for it); this
   * component then patches its own list in place, shifting the line numbers after the change, rather
   * than re-reading 30 MB to learn about one word. Blocked while a re-read is pending, because the
   * line numbers are those of the text last read.
   *
   * The definition is untrusted markup from a file: it goes through `renderDefinition`, which keeps
   * a handful of text tags and no attributes whatever.
   */
  import { onDestroy, untrack } from 'svelte';
  import { Code2, Maximize2, Minimize2, Pencil, Plus, Trash2 } from 'lucide-svelte';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import ColumnPanes from '$lib/components/shared/ui/ColumnPanes.svelte';
  import VirtualList from '$lib/components/shared/ui/VirtualList.svelte';
  import SearchBar from '$lib/components/shared/ui/SearchBar.svelte';
  import ToggleButton from '$lib/components/shared/ui/ToggleButton.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import BennuFieldsModal, { type FieldSpec } from './BennuFieldsModal.svelte';
  import {
    buildEntry, parseDictionary, renderDefinition, serializeEntry, type DictEntry, type EntryFields,
  } from '$lib/utils/dictionary';
  import { lineCount } from '$lib/utils/line-splice';

  let {
    text,
    loading = false,
    full = false,
    onToggleFull,
    onEdit,
    onClose,
  }: {
    /** The buffer's text — what you are looking at, not what is on disk. */
    text: string;
    /** The text is still being fetched (a file too large for the editor reads itself). */
    loading?: boolean;
    /** Shown as the whole tab rather than beside the source. */
    full?: boolean;
    /** Switch between beside-the-source and the whole tab. Absent when there is no source to go back to. */
    onToggleFull?: () => void;
    /**
     * Replace lines `from..=to` of the file with `text` (insert when `to === from - 1`, delete when
     * `text` is `null`). Resolves whether it was written. Absent makes the view read-only.
     */
    onEdit?: (from: number, to: number, text: string | null) => Promise<boolean>;
    /** Back to the source alone. */
    onClose?: () => void;
  } = $props();

  let entries = $state.raw<DictEntry[]>([]);
  let reading = $state(false);
  /** The source changed and the re-read has not landed: line numbers are not trustworthy yet. */
  let outdated = $state(false);
  let generation = 0;

  // Re-read after the typing pauses. The first read starts at once; the previous entries stay on
  // screen until the new ones replace them, so the list never blanks mid-edit.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let first = true;
  $effect(() => {
    const next = text;
    clearTimeout(timer);
    const run = () => void read(next);
    // Immediately when there is nothing on screen yet (first read, or a big file's text arriving).
    if (first || untrack(() => entries.length) === 0) { first = false; run(); }
    else { outdated = true; timer = setTimeout(run, 800); }
  });
  onDestroy(() => { clearTimeout(timer); generation++; });

  async function read(source: string) {
    const mine = ++generation;
    reading = true;
    try {
      const done = await parseDictionary(source, { isStale: () => mine !== generation });
      if (mine === generation) { entries = done; outdated = false; }
    } finally {
      if (mine === generation) reading = false;
    }
  }

  // ── Search ───────────────────────────────────────────────────────────────
  let query = $state('');
  let everywhere = $state(false);
  // The query the list is computed from: the field is instant, the 27 MB scan is not.
  let applied = $state('');
  let queryTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const q = query;
    clearTimeout(queryTimer);
    queryTimer = setTimeout(() => (applied = q.trim().toLowerCase()), 150);
  });
  onDestroy(() => clearTimeout(queryTimer));

  const results = $derived.by<DictEntry[]>(() => {
    const q = applied;
    if (!q) return entries;
    const field = everywhere ? 'hay' : 'key';
    const exact: DictEntry[] = [];
    const prefix: DictEntry[] = [];
    const rest: DictEntry[] = [];
    for (const e of entries) {
      if (!e[field].includes(q)) continue;
      const head = e.head.toLowerCase();
      if (head === q) exact.push(e);
      else if (head.startsWith(q)) prefix.push(e);
      else rest.push(e);
    }
    return exact.concat(prefix, rest);
  });

  // ── Selection ────────────────────────────────────────────────────────────
  let selected = $state(0);
  let selectedHead = '';

  // The entries were replaced (a re-read, or an edit): keep the same word selected, not the same row.
  // Declared BEFORE the reset below so that, when both fire for a new search, the reset wins.
  $effect(() => {
    const list = results;
    untrack(() => {
      const i = selectedHead ? list.findIndex((e) => e.head === selectedHead) : -1;
      selected = i >= 0 ? i : Math.min(selected, Math.max(0, list.length - 1));
    });
  });
  // A new search starts at its best match.
  $effect(() => { void applied; void everywhere; untrack(() => { selected = 0; }); });

  const current = $derived<DictEntry | null>(results[selected] ?? null);
  $effect(() => { selectedHead = current?.head ?? ''; });
  const definition = $derived(current ? renderDefinition(current.html, applied) : '');

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') { selected = Math.min(results.length - 1, selected + 1); e.preventDefault(); }
    else if (e.key === 'ArrowUp') { selected = Math.max(0, selected - 1); e.preventDefault(); }
    else if (e.key === 'PageDown') { selected = Math.min(results.length - 1, selected + 12); e.preventDefault(); }
    else if (e.key === 'PageUp') { selected = Math.max(0, selected - 12); e.preventDefault(); }
    else if (e.key === 'F2') { e.preventDefault(); openEdit(); }
  }

  // ── Editing ──────────────────────────────────────────────────────────────
  type Dialog = { kind: 'edit' | 'add' | 'delete' } | null;
  let dialog = $state<Dialog>(null);
  const canEdit = $derived(!!onEdit && !outdated && !reading);

  const fieldsOf = (e: DictEntry | null): FieldSpec[] => [
    { key: 'head', label: 'Headword', value: e?.head ?? '' },
    { key: 'pron', label: 'Pronunciation', value: e?.pron ?? '', hint: 'As written, e.g. /ˈkɔ.sa/ — leave empty for none.' },
    { key: 'forms', label: 'Forms', value: (e?.forms ?? []).join('\n'), multiline: true, hint: 'One inflected form per line.' },
    { key: 'html', label: 'Definition (HTML)', value: e?.html ?? '', multiline: true, hint: 'One line in the file — line breaks are folded to spaces.' },
  ];
  const toFields = (v: Record<string, string>): EntryFields => ({
    head: v.head, pron: v.pron, forms: v.forms.split('\n'), html: v.html,
  });

  function openEdit() { if (canEdit && current) dialog = { kind: 'edit' }; }
  function openAdd() { if (canEdit) dialog = { kind: 'add' }; }
  function openDelete() { if (canEdit && current) dialog = { kind: 'delete' }; }

  /** Entries after `index` have their lines moved by `by`. */
  function shifted(list: DictEntry[], index: number, by: number): DictEntry[] {
    return list.map((e, i) => (i > index && by !== 0 ? { ...e, line: e.line + by, endLine: e.endLine + by } : e));
  }

  async function saveEdit(v: Record<string, string>) {
    const old = current;
    if (!old || !onEdit) throw new Error('nothing selected');
    const fields = toFields(v);
    if (!fields.head.trim()) throw new Error('A headword is required.');
    const block = serializeEntry(fields);
    if (!(await onEdit(old.line, old.endLine, block))) throw new Error('not written');
    const at = entries.indexOf(old);
    const span = lineCount(block);
    const made = buildEntry(fields, old.line, old.line + span - 1);
    const next = shifted(entries, at, span - (old.endLine - old.line + 1));
    next[at] = made;
    selectedHead = made.head;
    entries = next;
  }

  async function saveAdd(v: Record<string, string>) {
    if (!onEdit) throw new Error('read-only');
    const fields = toFields(v);
    if (!fields.head.trim()) throw new Error('A headword is required.');
    // Before the selected entry (or at the top), followed by the blank line that ends an entry.
    const at = current ? entries.indexOf(current) : 0;
    const line = current ? current.line : 1;
    const block = serializeEntry(fields);
    if (!(await onEdit(line, line - 1, `${block}\n`))) throw new Error('not written');
    const span = lineCount(block);
    const made = buildEntry(fields, line, line + span - 1);
    const moved = entries.map((e, i) => (i >= at ? { ...e, line: e.line + span + 1, endLine: e.endLine + span + 1 } : e));
    moved.splice(at, 0, made);
    selectedHead = made.head;
    entries = moved;
  }

  async function confirmDelete() {
    const old = current;
    dialog = null;
    if (!old || !onEdit) return;
    const at = entries.indexOf(old);
    const nextEntry = entries[at + 1];
    // The blank line that ends the entry goes with it — unless the next entry starts right there.
    const to = nextEntry && nextEntry.line === old.endLine + 1 ? old.endLine : old.endLine + 1;
    if (!(await onEdit(old.line, to, null))) return;
    const removed = to - old.line + 1;
    const next = shifted(entries, at, -removed);
    next.splice(at, 1);
    selectedHead = '';
    entries = next;
  }
</script>

<div class="dc">
  <PaneHeader title="Dictionary">
    {#snippet end()}
      {#if reading || loading}<Spinner size={11} />{/if}
      <span class="dc-count">
        {applied ? `${results.length.toLocaleString()} of ` : ''}{entries.length.toLocaleString()} entries
      </span>
      {#if onEdit}
        <IconButton tooltip="Add an entry before the selected one" size={22} disabled={!canEdit} onclick={openAdd}>
          <Plus size={13} />
        </IconButton>
      {/if}
      {#if onToggleFull}
        <IconButton tooltip={full ? 'Show it beside the source' : 'Show only the dictionary, as a full tab'} size={22} onclick={onToggleFull}>
          {#if full}<Minimize2 size={13} />{:else}<Maximize2 size={13} />{/if}
        </IconButton>
      {/if}
      {#if onClose}
        <IconButton tooltip="Show the source alone" size={22} onclick={onClose}>
          <Code2 size={13} />
        </IconButton>
      {/if}
    {/snippet}
  </PaneHeader>

  <div class="dc-search">
    <div class="dc-field">
      <SearchBar
        bind:query
        showRegex={false}
        showCounter={false}
        placeholder={everywhere ? 'Search headwords, forms and definitions…' : 'Search headwords and forms…'}
        ariaLabel="Search the dictionary"
        onkeydown={onSearchKey}
      />
    </div>
    <ToggleButton
      pressed={everywhere}
      label="Aa"
      title={everywhere ? 'Search headwords and forms only' : 'Search the definitions too'}
      onclick={() => (everywhere = !everywhere)}
    />
  </div>

  <div class="dc-body">
    <ColumnPanes leftWidth="42%">
      {#snippet left()}
        {#if results.length === 0}
          <EmptyState message={reading || loading ? 'Reading the dictionary…' : applied ? 'No entry matches.' : 'This file has no entries.'} />
        {:else}
          <VirtualList items={results} rowHeight={26} scrollTo={selected} ariaLabel="Entries">
            {#snippet row({ item, index })}
              <button
                type="button"
                class="dc-row"
                class:on={index === selected}
                role="option"
                aria-selected={index === selected}
                onclick={() => (selected = index)}
                ondblclick={openEdit}
              >
                <span class="dc-head">{item.head}</span>
                {#if item.pron}<span class="dc-pron">{item.pron}</span>{/if}
              </button>
            {/snippet}
          </VirtualList>
        {/if}
      {/snippet}
      {#snippet right()}
        {#if current}
          <div class="dc-entry">
            <div class="dc-titlebar">
              <h3 class="dc-title">{current.head}</h3>
              {#if onEdit}
                <IconButton tooltip="Edit this entry" shortcut="F2" size={22} disabled={!canEdit} onclick={openEdit}>
                  <Pencil size={13} />
                </IconButton>
                <IconButton tooltip="Delete this entry" size={22} disabled={!canEdit} onclick={openDelete}>
                  <Trash2 size={13} />
                </IconButton>
              {/if}
            </div>
            {#if current.pron}<div class="dc-pron-big">{current.pron}</div>{/if}
            {#if current.forms.length}
              <div class="dc-forms">
                {#each current.forms as form, i (form + i)}
                  <Badge variant="tone" tone="neutral" size="sm" label={form} />
                {/each}
              </div>
            {/if}
            <!-- Sanitised by renderDefinition: an allow-list of text tags, no attributes. -->
            <div class="dc-def">{@html definition}</div>
          </div>
        {:else}
          <EmptyState message="Select an entry." />
        {/if}
      {/snippet}
    </ColumnPanes>
  </div>
</div>

{#if dialog?.kind === 'edit'}
  <BennuFieldsModal title="Edit entry" fields={fieldsOf(current)} width="640px" onSave={saveEdit} onClose={() => (dialog = null)} />
{:else if dialog?.kind === 'add'}
  <BennuFieldsModal title="New entry" fields={fieldsOf(null)} confirmLabel="Add" width="640px" onSave={saveAdd} onClose={() => (dialog = null)} />
{:else if dialog?.kind === 'delete' && current}
  <ConfirmModal
    title="Delete entry"
    message={`Delete “${current.head}” from the dictionary?`}
    detail="The entry's lines are removed from the file. Nothing else in it changes."
    variant="danger"
    confirmLabel="Delete"
    onConfirm={() => void confirmDelete()}
    onCancel={() => (dialog = null)}
  />
{/if}

<style>
  .dc { flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--bg-base); }
  .dc-count { font-size: var(--font-size-2xs); color: var(--text-muted); white-space: nowrap; }
  .dc-search { display: flex; align-items: center; gap: 6px; flex: none; padding: 6px 8px; border-bottom: 1px solid var(--border-subtle); }
  .dc-field { flex: 1; min-width: 0; }
  .dc-body { flex: 1; min-height: 0; }

  .dc-row {
    display: flex; align-items: baseline; gap: 8px; width: 100%; height: 26px; padding: 0 10px;
    border: none; background: transparent; color: var(--text-primary);
    font: inherit; font-size: var(--font-size-xs); text-align: left; cursor: pointer; overflow: hidden;
  }
  .dc-row:hover { background: var(--bg-hover); }
  .dc-row.on { background: var(--accent-subtle); }
  .dc-head { font-weight: 600; white-space: nowrap; }
  .dc-pron { color: var(--text-muted); font-size: var(--font-size-2xs); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  .dc-entry { flex: 1; min-height: 0; overflow: auto; padding: 12px 16px; }
  .dc-titlebar { display: flex; align-items: center; gap: 4px; }
  .dc-title { margin: 0; margin-right: auto; font-size: var(--font-size-lg, 16px); color: var(--text-primary); }
  .dc-pron-big { margin-top: 2px; color: var(--text-muted); font-size: var(--font-size-xs); }
  .dc-forms { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 8px; }
  /* The definition is the file's own markup, so it can only be styled from outside. */
  .dc-def { margin-top: 10px; font-size: var(--font-size-sm); color: var(--text-primary); line-height: 1.5; }
  .dc-def :global(p) { margin: 10px 0 2px; }
  .dc-def :global(ol), .dc-def :global(ul) { margin: 2px 0; padding-left: 22px; }
  .dc-def :global(small) { color: var(--text-muted); }
  .dc-def :global(mark) { background: color-mix(in srgb, var(--warning) 35%, transparent); color: inherit; border-radius: 2px; }
</style>
