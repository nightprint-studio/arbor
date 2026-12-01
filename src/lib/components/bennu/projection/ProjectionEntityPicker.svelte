<script lang="ts">
  /**
   * The entity and its fields, ticked one by one — for a projection made from the entity rather than
   * from a query. A relation's fields are listed under it as `customer.name`; in an interface they
   * become a nested interface, which keeps the projection closed.
   */
  import Select from '$lib/components/shared/ui/Select.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Checkbox from '$lib/components/shared/ui/Checkbox.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import type { ProjectionDraft } from './projection-draft.svelte';

  let { draft }: { draft: ProjectionDraft } = $props();

  const entities = $derived((draft.form?.entities ?? []).filter((e) => e.kind === 'entity'));
  const options = $derived(entities.map((e) => ({ value: e.fqcn, label: e.simple })));
  let listEl = $state<HTMLElement | null>(null);
  /** ↓ from the filter moves into what it filtered. */
  function intoList(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    const box = listEl?.querySelector<HTMLElement>('input[type=checkbox][tabindex="0"]');
    if (box) { e.preventDefault(); box.focus(); }
  }

  const properties = $derived.by(() => {
    const f = draft.filter.trim().toLowerCase();
    return (draft.entity?.properties ?? []).filter((p) => !f || p.path.toLowerCase().includes(f));
  });
</script>

<div class="ep-field">
  <span class="ep-label">Entity</span>
  <Select value={draft.entityFqcn} {options} searchable searchPlaceholder="Find an entity…" onchange={(v) => draft.setEntity(v)} />
</div>

<div class="ep-field">
  <span class="ep-label">Properties <span class="ep-dim">({draft.selected.size} selected)</span></span>
  <Input value={draft.filter} placeholder="Filter…" clearable oninput={(v) => draft.setFilter(v)} onclear={() => draft.setFilter('')} onkeydown={intoList} />
</div>

<!-- One Tab stop: ↑↓ walk the properties (↓ from the filter enters), Space ticks, Ctrl+A all. -->
<div
  class="ep-list"
  role="group"
  aria-label="Entity properties"
  bind:this={listEl}
  use:listNav={{ selector: 'input[type=checkbox]', roving: true, toggleAll: true, pageKeys: true }}
>
  {#each properties as p (p.path)}
    <div class="ep-row" class:ep-child={p.path.includes('.')}>
      <Checkbox
        checked={draft.selected.has(p.path)}
        label={p.path.includes('.') ? p.path.split('.').slice(1).join('.') : p.path}
        onchange={(on) => draft.toggleProperty(p.path, on)}
      />
      <span class="ep-type">{p.type_text}</span>
    </div>
  {:else}
    <EmptyState compact message="No property matches" description={draft.filter ? `Nothing is called like “${draft.filter}”.` : 'This entity has none to read.'} />
  {/each}
</div>
<p class="ep-note">A relation's field becomes a <b>nested</b> interface and the projection stays closed. A record or a class is always flat.</p>

<style>
  .ep-field { display: flex; flex-direction: column; gap: 4px; }
  .ep-label { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-secondary); }
  .ep-dim { font-weight: 400; color: var(--text-muted); }
  .ep-list { border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-base); overflow: auto; min-height: 120px; flex: 1; }
  .ep-row { display: flex; align-items: center; gap: 8px; padding: 3px 10px; }
  .ep-row:hover { background: var(--bg-hover); }
  .ep-child { padding-left: 26px; }
  .ep-type { margin-left: auto; font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted); }
  .ep-note { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); line-height: 1.5; }
</style>
