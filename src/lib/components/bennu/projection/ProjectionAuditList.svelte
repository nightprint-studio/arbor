<script lang="ts">
  /**
   * "Check existing" — the `@Query` methods of the repository this was opened on that return a
   * projection, with how many of their rows need a look. Picking one shows its comparison in the middle.
   */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import type { ProjectionDraft } from './projection-draft.svelte';

  let { draft }: { draft: ProjectionDraft } = $props();

  const audits = $derived(draft.audits);
  const trouble = (rows: { level: string }[]) => rows.filter((r) => r.level === 'warning').length;
</script>

<div class="al-label">Projection ↔ query pairs in {draft.repository?.simple ?? 'this repository'}</div>
{#if draft.auditError}
  <p class="al-hint">{draft.auditError}</p>
{:else if !audits}
  <div class="al-wait"><Spinner size={12} /> <span>Comparing…</span></div>
{:else if !audits.length}
  <EmptyState compact message="Nothing to compare" description="No @Query method of this repository returns a projection the project has." />
{:else}
  <!-- One Tab stop: ↑↓ walk the methods, Enter or Space picks the one focused. -->
  <div class="al-list" role="listbox" aria-label="Methods" use:listNav={{ selector: '[role=option]', roving: true, pageKeys: true }}>
    {#each audits as a (a.method)}
      {@const n = trouble(a.rows)}
      <button type="button" class="al-item" class:on={draft.auditPick === a.method} role="option" aria-selected={draft.auditPick === a.method} onclick={() => draft.setAuditPick(a.method)}>
        <span class="al-top">
          <b class="al-name">{a.method}()</b>
          <Badge variant="tone" size="sm" tone={n ? 'warning' : 'success'} label={n ? `${n} to fix` : 'ok'} />
        </span>
        <span class="al-sub">→ {a.projection} · {a.native ? 'native' : 'JPQL'}</span>
      </button>
    {/each}
  </div>
{/if}
<p class="al-hint">
  Bennu pairs a projection with the method that returns it. Every getter is checked against the column the query really
  produces — its name, the spelling the driver hands back, and its type — and the other way round: columns nobody reads.
</p>

<style>
  .al-label { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-secondary); }
  .al-wait { display: flex; align-items: center; gap: 8px; color: var(--text-muted); font-size: var(--font-size-xs); }
  .al-list { display: flex; flex-direction: column; gap: 4px; }
  .al-item {
    display: flex; flex-direction: column; gap: 2px; text-align: left; width: 100%;
    padding: 7px 10px; border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle); background: var(--bg-base); color: var(--text-primary); cursor: pointer;
  }
  .al-item:hover { background: var(--bg-hover); }
  .al-item.on { border-color: var(--accent-primary); background: var(--accent-subtle, var(--bg-hover)); }
  .al-top { display: flex; align-items: center; gap: 6px; }
  .al-name { font-family: var(--font-code); font-size: var(--font-size-sm); }
  .al-top :global(.badge) { margin-left: auto; }
  .al-sub { font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted); }
  .al-hint { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); line-height: 1.5; }
</style>
