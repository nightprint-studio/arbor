<script lang="ts">
  /**
   * The tables an entity is generated for — several at once, one file each. A filter, the checklist,
   * and whether tables that already have an entity are listed at all.
   */
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import FieldChecklist from '../generate/FieldChecklist.svelte';

  let {
    tables,
    mapped,
    selected = $bindable<string[]>([]),
  }: {
    /** Every table, with how many columns it has. */
    tables: { name: string; columns: number }[];
    /** The tables that already have an entity. */
    mapped: (table: string) => boolean;
    selected?: string[];
  } = $props();

  let filter = $state('');
  let onlyUnmapped = $state(true);

  const shown = $derived(
    tables.filter((t) =>
      (!onlyUnmapped || !mapped(t.name) || selected.includes(t.name))
      && t.name.toLowerCase().includes(filter.trim().toLowerCase())),
  );
  const hidden = $derived(tables.filter((t) => mapped(t.name)).length);

  let tcEl = $state<HTMLElement | null>(null);
  /** ↓ from the filter moves into the tables it filtered (the list is one Tab stop of its own). */
  function intoList(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    const box = tcEl?.querySelector<HTMLElement>('input[type=checkbox][tabindex="0"]');
    if (box) { e.preventDefault(); box.focus(); }
  }
</script>

<div class="tc" bind:this={tcEl}>
  <Input value={filter} size="sm" block placeholder="Filter tables" ariaLabel="Filter tables" oninput={(v) => (filter = v)} onkeydown={intoList} autofocus />
  <FieldChecklist
    items={shown.map((t) => ({ name: t.name, detail: `${t.columns} col`, badge: mapped(t.name) ? 'mapped' : undefined }))}
    bind:selected
    ariaLabel="Tables"
    empty={filter ? 'No table matches.' : 'No tables.'}
    maxHeight={220}
  />
  <Toggle size="sm" label="Only tables without an entity"
    description={hidden ? `${hidden} already mapped ${onlyUnmapped ? 'are hidden' : 'are listed'}` : undefined}
    checked={onlyUnmapped} onchange={(v) => (onlyUnmapped = v)} />
</div>

<style>
  .tc { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
</style>
