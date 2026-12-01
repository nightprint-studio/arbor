<script lang="ts">
  /**
   * The queries near where the modal was opened, as a list — the repository's own first, then the
   * entity's, then the rest of the project — and a box for one that is pasted (with or without the
   * `@Query(…)` around it). What the backend makes of the text is said under the box, quietly: a query
   * being typed is not yet wrong.
   */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import Textarea from '$lib/components/shared/ui/Textarea.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import type { JpaQueryScope } from '$lib/ipc/bennu/jpa';
  import type { ProjectionDraft } from './projection-draft.svelte';

  let { draft }: { draft: ProjectionDraft } = $props();

  const queries = $derived(draft.sources?.queries ?? []);
  const repoName = $derived(draft.repository?.simple ?? '');
  const entityName = $derived(draft.entity?.simple ?? '');

  /** Group headings, in the order the backend sends the groups. */
  const headings = $derived<Record<JpaQueryScope, string>>({
    repository: repoName ? `In ${repoName}` : 'In this repository',
    entity: entityName ? `Other queries on ${entityName}` : 'Same entity',
    project: 'Elsewhere in the project',
  });
  const groups = $derived.by(() => {
    const out: { scope: JpaQueryScope; items: { index: number; label: string; kind: string; native: boolean; sub: string }[] }[] = [];
    queries.forEach((q, index) => {
      let g = out.find((x) => x.scope === q.scope);
      if (!g) out.push((g = { scope: q.scope, items: [] }));
      g.items.push({ index, label: q.label, kind: q.kind, native: q.native, sub: q.text.replace(/\s+/g, ' ').slice(0, 64) });
    });
    return out;
  });
  const a = $derived(draft.analysis);
</script>

<div class="qp-label">Queries in the project</div>
<!-- One Tab stop: ↑↓ walk the queries, Enter or Space picks the one focused. -->
<div class="qp-list" role="listbox" aria-label="Queries in the project" use:listNav={{ selector: '[role=option]', roving: true, pageKeys: true }}>
  {#each groups as g (g.scope)}
    <div class="qp-group">{headings[g.scope]}</div>
    {#each g.items as q (q.index)}
      <button type="button" class="qp-item" class:on={draft.pickedIndex === q.index} role="option" aria-selected={draft.pickedIndex === q.index} onclick={() => draft.pickQuery(q.index)}>
        <span class="qp-top">
          <b class="qp-name">{q.label}</b>
          <Badge variant="tone" size="sm" tone={q.native ? 'warning' : 'info'} label={q.native ? 'native' : 'JPQL'} />
        </span>
        <span class="qp-sub"><span class="qp-kind">{q.kind}</span>{q.sub}</span>
      </button>
    {/each}
  {:else}
    <EmptyState compact message="No query to pick" description="The project has no @Query or named query yet — paste one below." />
  {/each}
</div>

<div class="qp-label">Query text <span class="qp-dim">— or paste your own, JPQL or native, with or without <code>@Query(…)</code></span></div>
<Textarea bind:value={draft.queryText} framed minRows={5} maxRows={10} placeholder="select x.id as code, x.name from …" ariaLabel="Query text" />

<div class="qp-status" aria-live="polite">
  {#if draft.analysing && !a}
    <Spinner size={11} /> <span>Reading the query…</span>
  {:else if a}
    <Badge variant="tone" size="sm" tone={a.native ? 'warning' : 'info'} label={a.native ? 'native' : 'JPQL'} />
    <span>{a.columns.length} column{a.columns.length === 1 ? '' : 's'}{a.entity ? ` · reads ${a.entity}` : ''}</span>
  {:else if draft.analyseError}
    <span class="qp-hint">{draft.analyseError}</span>
  {:else}
    <span class="qp-hint">Each column becomes a property, called by its alias and typed from the entity field it reads.</span>
  {/if}
</div>

<style>
  .qp-label { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-secondary); }
  .qp-dim { font-weight: 400; color: var(--text-muted); }
  .qp-list { display: flex; flex-direction: column; gap: 4px; max-height: 260px; overflow: auto; }
  .qp-group { margin-top: 4px; font-size: var(--font-size-2xs); letter-spacing: 0.05em; text-transform: uppercase; color: var(--text-faint); }
  .qp-item {
    display: flex; flex-direction: column; gap: 2px; text-align: left; width: 100%;
    padding: 7px 10px; border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle); background: var(--bg-base); color: var(--text-primary); cursor: pointer;
  }
  .qp-item:hover { background: var(--bg-hover); }
  .qp-item.on { border-color: var(--accent-primary); background: var(--accent-subtle, var(--bg-hover)); }
  .qp-top { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .qp-name { font-size: var(--font-size-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .qp-top :global(.badge) { margin-left: auto; }
  .qp-sub { font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .qp-kind { margin-right: 6px; color: var(--text-faint); }
  .qp-status { display: flex; align-items: center; gap: 8px; font-size: var(--font-size-xs); color: var(--text-secondary); min-height: 20px; }
  .qp-hint { color: var(--text-muted); font-size: var(--font-size-2xs); line-height: 1.5; }
</style>
