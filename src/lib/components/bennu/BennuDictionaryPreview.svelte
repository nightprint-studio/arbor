<script lang="ts">
  /**
   * A `.df` dictionary, read like one: a searchable list of headwords on the left, the selected
   * entry's definition rendered on the right.
   *
   * Read-only and live, like the table preview — it shows the buffer, re-read a moment after the
   * typing stops. The read is **asynchronous and sliced** (`parseDictionary`): a real dictionary is
   * ~65k entries in ~27 MB, and parsing that in one go would freeze the editor. The list appears
   * when the read completes, with a spinner until then.
   *
   * ## Search
   *
   * Two scopes, because they answer different questions. **Words** looks at the headword and its
   * inflected forms (so `cose` finds `cosa`), ranked exact → prefix → contains. **Everywhere**
   * also reads the definitions' text, which is how you find every entry that mentions a term.
   * Matches are marked in the definition. `↑`/`↓` move the selection from the search field, so
   * finding and reading is one gesture.
   *
   * The definition is untrusted markup from a file: it goes through `renderDefinition`, which
   * keeps a handful of text tags and no attributes whatever.
   */
  import { onDestroy, untrack } from 'svelte';
  import { Code2, Maximize2, Minimize2 } from 'lucide-svelte';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import ColumnPanes from '$lib/components/shared/ui/ColumnPanes.svelte';
  import VirtualList from '$lib/components/shared/ui/VirtualList.svelte';
  import SearchBar from '$lib/components/shared/ui/SearchBar.svelte';
  import ToggleButton from '$lib/components/shared/ui/ToggleButton.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import { parseDictionary, renderDefinition, type DictEntry } from '$lib/utils/dictionary';

  let {
    text,
    loading = false,
    full = false,
    onToggleFull,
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
    /** Back to the source alone. */
    onClose?: () => void;
  } = $props();

  let entries = $state.raw<DictEntry[]>([]);
  let reading = $state(false);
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
    if (first || untrack(() => entries.length) === 0) { first = false; run(); } else timer = setTimeout(run, 800);
  });
  onDestroy(() => { clearTimeout(timer); generation++; });

  async function read(source: string) {
    const mine = ++generation;
    reading = true;
    try {
      const done = await parseDictionary(source, { isStale: () => mine !== generation });
      if (mine === generation) entries = done;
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
  // A new result set starts at its best match.
  $effect(() => { void results; untrack(() => { selected = 0; }); });

  const current = $derived<DictEntry | null>(results[selected] ?? null);
  const definition = $derived(current ? renderDefinition(current.html, applied) : '');

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') { selected = Math.min(results.length - 1, selected + 1); e.preventDefault(); }
    else if (e.key === 'ArrowUp') { selected = Math.max(0, selected - 1); e.preventDefault(); }
    else if (e.key === 'PageDown') { selected = Math.min(results.length - 1, selected + 12); e.preventDefault(); }
    else if (e.key === 'PageUp') { selected = Math.max(0, selected - 12); e.preventDefault(); }
  }
</script>

<div class="dc">
  <PaneHeader title="Dictionary">
    {#snippet end()}
      {#if reading || loading}<Spinner size={11} />{/if}
      <span class="dc-count">
        {applied ? `${results.length.toLocaleString()} of ` : ''}{entries.length.toLocaleString()} entries
      </span>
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
            <h3 class="dc-title">{current.head}</h3>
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
  .dc-title { margin: 0; font-size: var(--font-size-lg, 16px); color: var(--text-primary); }
  .dc-pron-big { margin-top: 2px; color: var(--text-muted); font-size: var(--font-size-xs); }
  .dc-forms { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 8px; }
  /* The definition is the file's own markup, so it can only be styled from outside. */
  .dc-def { margin-top: 10px; font-size: var(--font-size-sm); color: var(--text-primary); line-height: 1.5; }
  .dc-def :global(p) { margin: 10px 0 2px; }
  .dc-def :global(ol), .dc-def :global(ul) { margin: 2px 0; padding-left: 22px; }
  .dc-def :global(small) { color: var(--text-muted); }
  .dc-def :global(mark) { background: color-mix(in srgb, var(--warning) 35%, transparent); color: inherit; border-radius: 2px; }
</style>
