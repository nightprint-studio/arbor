<script lang="ts">
  /**
   * Words — every word the commands know, and where it comes from.
   *
   * The filter takes focus (Ctrl+F or / bring it back); ↓ goes into the list and ↑/↓ walk it (`listNav`), Enter on a word of the user's
   * edits its meaning, Delete forgets it. `Ctrl/Cmd+N` opens the add form. Bennu's own dictionary can be large,
   * so the list shows the first {@link LIMIT} rows that match and says how many more the search would reach.
   */
  import { Plus } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import { onMount } from 'svelte';
  import type { ChipItem } from '$lib/components/shared/ui/ChipBar.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { commandWordSave, commandWords, type CommandWordRow } from '$lib/ipc/bennu/commands';
  import AddWordForm from './AddWordForm.svelte';
  import ListFilter from './ListFilter.svelte';
  import WordRow from './WordRow.svelte';
  import ForgetWordConfirm from './ForgetWordConfirm.svelte';
  import { countBySource, filterWords, WORD_SOURCES } from './commands-model';

  let { root }: { root: string } = $props();

  // The search is where this tab starts. Focused a frame after mounting: the modal moves focus to its first control in
  // a microtask when it opens, and this has to land after that, and after an Alt+digit tab switch too.
  let el = $state<HTMLDivElement | null>(null);
  onMount(() => {
    const raf = requestAnimationFrame(() => el?.querySelector<HTMLInputElement>('[data-section-filter] input')?.focus());
    return () => cancelAnimationFrame(raf);
  });

  const LIMIT = 400;

  let rows = $state<CommandWordRow[] | null>(null);
  let failed = $state(false);
  let query = $state('');
  let sources = $state<string[]>([]);
  let adding = $state(false);
  /** `source:word` of the row whose meaning is being edited. */
  let editing = $state<string | null>(null);
  let forgetting = $state<CommandWordRow | null>(null);

  const keyOf = (r: CommandWordRow) => `${r.source}:${r.word}`;

  async function load() {
    try {
      rows = await commandWords(root);
      failed = false;
    } catch {
      failed = true;
    }
  }
  $effect(() => { void root; void load(); });

  const counts = $derived(countBySource(rows ?? []));
  const chips = $derived<ChipItem[]>(WORD_SOURCES.map((s) => ({
    id: s.id, label: s.label, count: counts[s.id] ?? 0, tone: s.tone === 'neutral' ? 'muted' : s.tone, tooltip: s.about,
  })));
  const matching = $derived(filterWords(rows ?? [], query, sources));
  const shown = $derived(matching.slice(0, LIMIT));

  async function saveMeaning(row: CommandWordRow, meaning: string) {
    editing = null;
    try {
      await commandWordSave(root, row.source === 'project', row.word, meaning);
      await load();
    } catch (e) {
      toastStore.show(`Could not save the word: ${e}`, 'error');
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'n') {
      e.preventDefault();
      e.stopPropagation();
      adding = true;
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="words" bind:this={el} onkeydown={onKeydown} use:listNav={{ fromInput: '[data-section-filter] input', pageKeys: true }}>
  <div class="bar">
    <div class="search">
      <ListFilter bind:query bind:selected={sources} {chips} shown={matching.length} total={rows?.length ?? 0}
                  placeholder="Filter words and meanings" chipsLabel="Filter by source" />
    </div>
    <Button variant="secondary" size="sm" onclick={() => (adding = true)} tooltip={{ content: 'Add a word of your own', shortcut: 'Ctrl+N' }}>
      {#snippet iconStart()}<Plus size={13} />{/snippet}
      Add word
    </Button>
  </div>

  {#if adding}
    <AddWordForm {root} onCancel={() => (adding = false)} onSaved={() => { adding = false; void load(); }} />
  {/if}

  {#if failed}
    <Alert variant="warning" title="Could not read the words">The backend did not answer. Try again in a moment.</Alert>
  {:else if !rows}
    <EmptyState message="Reading…" compact />
  {:else}
    <div class="list">
      {#each shown as row, i (i)}
        <WordRow
          {row}
          editing={editing === keyOf(row)}
          onEdit={() => (editing = keyOf(row))}
          onCancelEdit={() => (editing = null)}
          onSave={(m) => saveMeaning(row, m)}
          onForget={() => (forgetting = row)}
        />
      {:else}
        <EmptyState
          message={query || sources.length ? 'No word matches.' : 'No words yet.'}
          description="Add one of your own with Ctrl+N — a shorthand the project uses, or a word in your language."
        />
      {/each}
    </div>
    {#if matching.length > shown.length}
      <p class="more">Showing {shown.length} of {matching.length} — narrow the search to see the rest.</p>
    {/if}
  {/if}
</div>

{#if forgetting}
  <ForgetWordConfirm {root} row={forgetting} onDone={(gone) => { forgetting = null; if (gone) void load(); }} />
{/if}

<style>
  .words { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .bar { display: flex; gap: 8px; align-items: flex-start; }
  .search { flex: 1; min-width: 0; }
  .list { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; padding-bottom: 4px; }
  .more { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); text-align: center; }
</style>
