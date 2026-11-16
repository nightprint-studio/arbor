<script lang="ts">
  /**
   * The templates, grouped by family, with a filter over ids, families and words, and by source; then «From your
   * project», the calls the project writes as templates — loaded the first time that group is opened (or its chip
   * picked), and matched on receiver, method, text and the values seen. Its rows open as `mined:<index>`.
   *
   * ↓ from the search goes into the list, ↑/↓ walk it, Enter (or a click) opens a template on the right. Opening is
   * on Enter rather than on focus because the detail may hold unsaved edits, and walking past a row must not ask
   * about them.
   */
  import { onMount, untrack } from 'svelte';
  import type { ChipItem } from '$lib/components/shared/ui/ChipBar.svelte';
  import ListFilter from './ListFilter.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import type { CommandProjectTemplate, CommandTemplateRow } from '$lib/ipc/bennu/commands';
  import MinedGroup from './MinedGroup.svelte';
  import { groupTemplates } from './commands-model';
  import { minedMatches } from './project-templates-model';

  let {
    rows, selected, onOpen, mined, minedLoading, minedFailed, onLoadMined,
  }: {
    rows: CommandTemplateRow[];
    selected: string | null;
    onOpen: (id: string) => void;
    /** The project's templates, `null` until first loaded. */
    mined: CommandProjectTemplate[] | null;
    minedLoading: boolean;
    minedFailed: string | null;
    onLoadMined: () => void;
  } = $props();

  /** The prefix of a project template's selection key. */
  const MINED = 'mined:';

  // The search is where this tab starts. Focused a frame after mounting: the modal moves focus to its first control in
  // a microtask when it opens, and this has to land after that, and after an Alt+digit tab switch too.
  let el = $state<HTMLDivElement | null>(null);
  onMount(() => {
    const raf = requestAnimationFrame(() => el?.querySelector<HTMLInputElement>('[data-section-filter] input')?.focus());
    return () => cancelAnimationFrame(raf);
  });

  let query = $state('');
  let sources = $state<string[]>([]);
  const groups = $derived(groupTemplates(rows, query, sources));
  const count = (s: string) => rows.filter((r) => r.source === s).length;
  const chips = $derived<ChipItem[]>([
    { id: 'bennu', label: 'Bennu', count: count('bennu'), tone: 'muted' },
    { id: 'project', label: 'Project', count: count('project'), tone: 'accent' },
    { id: 'profile', label: 'Profile', count: count('profile'), tone: 'info' },
    { id: 'mined', label: 'From project', count: mined?.length, tone: 'neutral', tooltip: 'Templates mined from the project’s own calls' },
  ]);

  let minedOpen = $state(false);
  const minedVisible = $derived(!sources.length || sources.includes('mined'));
  const minedRows = $derived(minedVisible && mined
    ? mined.map((template, index) => ({ template, index })).filter(({ template }) => minedMatches(template, query))
    : []);
  const shown = $derived(groups.reduce((n, g) => n + g.rows.length, 0) + minedRows.length);
  const total = $derived(rows.length + (mined?.length ?? 0));
  const selectedMined = $derived(selected?.startsWith(MINED) ? Number(selected.slice(MINED.length)) : null);

  function toggleMined() {
    minedOpen = !minedOpen;
    if (minedOpen && !mined && !minedLoading) onLoadMined();
  }

  // Picking the «From project» chip opens the group (and so loads it).
  $effect(() => {
    if (sources.includes('mined')) untrack(() => { if (!minedOpen) toggleMined(); });
  });
</script>

<div class="tlist" bind:this={el} use:listNav={{ fromInput: '[data-section-filter] input', pageKeys: true }}>
  <ListFilter bind:query bind:selected={sources} {chips} {shown} total={rows.length} placeholder="Id, word or family" chipsLabel="Filter by source" />
  <div class="groups">
    {#each groups as g (g.family)}
      <div class="family">{g.label}<span class="n">{g.rows.length}</span></div>
      {#each g.rows as r (r.id)}
        <button
          type="button"
          class="item"
          class:active={r.id === selected}
          data-list-item
          aria-current={r.id === selected}
          onclick={() => onOpen(r.id)}
        >
          <span class="dot src-{r.source}" aria-hidden="true"></span>
          <span class="id" use:tooltip={r.id}>{g.family && r.id.startsWith(`${g.family}.`) ? r.id.slice(g.family.length + 1) : r.id}</span>
          {#if r.words.length}<span class="words">{r.words.join(' ')}</span>{/if}
        </button>
      {/each}
    {:else}
      {#if !minedVisible || !minedRows.length}
        <EmptyState message={query || sources.length ? 'No template matches.' : 'No templates.'} compact />
      {/if}
    {/each}
    {#if minedVisible}
      <MinedGroup rows={minedRows} total={mined?.length ?? null} open={minedOpen} loading={minedLoading} failed={minedFailed}
                  selected={selectedMined} onToggle={toggleMined} onOpen={(i) => onOpen(`${MINED}${i}`)} />
    {/if}
  </div>
</div>

<style>
  .tlist { display: flex; flex-direction: column; gap: 6px; height: 100%; min-height: 0; }
  .groups { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; }
  .family {
    display: flex; align-items: baseline; gap: 6px; padding: 8px 8px 3px;
    font-family: var(--font-code); font-size: var(--font-size-2xs); font-weight: 600; color: var(--text-muted);
  }
  .n { margin-left: auto; font-family: var(--font-ui-sans); font-weight: 400; }
  .item {
    display: flex; align-items: center; gap: 7px; width: 100%; min-height: 26px; padding: 2px 8px 2px 14px;
    background: none; border: none; border-radius: var(--radius-sm, 4px); text-align: left; cursor: pointer;
    color: var(--text-secondary); outline: none;
  }
  .item:hover { background: var(--bg-hover); }
  .item:focus-visible { box-shadow: inset 0 0 0 1px var(--accent); }
  .item.active { background: var(--bg-selected, var(--bg-hover)); color: var(--text-primary); }
  .id { font-family: var(--font-code); font-size: var(--font-size-xs); white-space: nowrap; min-width: 0; overflow: hidden; text-overflow: ellipsis; flex-shrink: 1; }
  .words { flex: 1; }
  .words { font-size: var(--font-size-2xs); color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .dot { width: 6px; height: 6px; border-radius: 50%; flex-shrink: 0; display: inline-block; }
  .src-bennu { background: var(--text-disabled); }
  .src-project { background: var(--accent); }
  .src-profile { background: var(--info); }
</style>
