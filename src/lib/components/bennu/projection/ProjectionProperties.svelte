<script lang="ts">
  /**
   * The properties table: each one is a source (a column of the query, or a field of the entity), the name
   * it will have and its type. What an interface or a record inherits from the projections it extends is
   * listed first and locked — it is already decided there.
   */
  import Checkbox from '$lib/components/shared/ui/Checkbox.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import type { ProjectionDraft } from './projection-draft.svelte';
  import { isNestedRow } from './projection-model';

  let { draft }: { draft: ProjectionDraft } = $props();

  const COMMON_TYPES = ['String', 'Long', 'Integer', 'BigDecimal', 'Boolean', 'Instant', 'LocalDate', 'LocalDateTime', 'UUID'];

  const inherited = $derived(
    draft.extendsList.flatMap((parent) =>
      (draft.sources?.projections.find((p) => p.simple === parent)?.members ?? []).map((m) => ({ ...m, parent })),
    ),
  );
  const count = $derived(inherited.length + draft.rows.filter((r) => r.include).length);
  const hint = $derived(draft.source === 'entity' ? 'Nothing selected — tick properties on the left.' : 'Pick or write a query on the left.');
</script>

<datalist id="pj-types">{#each COMMON_TYPES as t (t)}<option value={t}></option>{/each}</datalist>

<div class="pr" role="table" aria-label="Properties">
  <div class="pr-head" role="row">
    <span></span><span>Source</span><span></span><span>Property</span><span>Type</span><span></span>
  </div>
  {#each inherited as m (m.parent + m.name)}
    <div class="pr-row pr-locked" role="row">
      <span></span>
      <span class="pr-src">—</span>
      <span class="pr-arrow">→</span>
      <span class="pr-mono">{m.name}</span>
      <span class="pr-mono pr-type">{m.type_text}</span>
      <Badge variant="tone" size="sm" tone="info" label={m.parent} />
    </div>
  {/each}
  {#each draft.rows as r (r.key)}
    {@const nested = isNestedRow(r, draft.shape)}
    <div class="pr-row" class:pr-off={!r.include} role="row">
      <Checkbox checked={r.include} ariaLabel={`Include ${r.source}`} onchange={(on) => draft.editRow(r.key, { include: on })} />
      <span class="pr-src" title={r.source}>{r.source}</span>
      <span class="pr-arrow">→</span>
      <Input size="sm" quiet value={nested ? r.path.split('.').pop() : r.name} disabled={nested} ariaLabel={`Property for ${r.source}`} oninput={(v) => draft.editRow(r.key, { name: v })} />
      <Input size="sm" quiet value={r.type_text} attrs={{ list: 'pj-types' }} ariaLabel={`Type of ${r.source}`} oninput={(v) => draft.editRow(r.key, { type: v })} />
      {#if nested}
        <Badge variant="tone" size="sm" tone="neutral" label="nested" tooltip="A getter of a nested interface, called by the last name of its path" />
      {:else if r.type_text === 'Object' || !r.type_text.trim()}
        <Badge variant="tone" size="sm" tone="warning" label="no type" tooltip={r.note || 'Pick the type this holds'} />
      {:else if r.inferred}
        <Badge variant="tone" size="sm" tone="success" label="inferred" />
      {:else}
        <span></span>
      {/if}
    </div>
  {:else}
    {#if !inherited.length}<EmptyState compact message={hint} />{/if}
  {/each}
</div>
<span class="pr-count" aria-live="polite">{count} propert{count === 1 ? 'y' : 'ies'}</span>

<style>
  .pr { border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-base); overflow-x: auto; }
  .pr-head, .pr-row {
    display: grid; grid-template-columns: 22px minmax(90px, 1.1fr) 14px minmax(110px, 1fr) minmax(90px, 0.9fr) 66px;
    align-items: center; gap: 6px; padding: 3px 8px; min-width: 520px;
  }
  .pr-head { font-size: var(--font-size-2xs); color: var(--text-faint); text-transform: uppercase; letter-spacing: 0.05em; border-bottom: 1px solid var(--border-subtle); padding-top: 5px; padding-bottom: 5px; }
  .pr-row { border-bottom: 1px solid var(--border-subtle); }
  .pr-row:last-child { border-bottom: 0; }
  .pr-off { opacity: 0.5; }
  .pr-locked { background: var(--bg-elevated); }
  .pr-src { font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-secondary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pr-arrow { color: var(--text-faint); text-align: center; }
  .pr-mono { font-family: var(--font-code); font-size: var(--font-size-xs); }
  .pr-type { color: var(--syntax-type, var(--text-secondary)); }
  .pr-count { font-size: var(--font-size-2xs); color: var(--text-muted); }
</style>
