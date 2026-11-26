<script lang="ts">
  /**
   * Column 1 — where the columns come from: the entity's own fields, a query, or (on a repository) the
   * mappings that already exist, to be checked rather than made.
   */
  import Tabs from '$lib/components/shared/ui/Tabs.svelte';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import ProjectionEntityPicker from './ProjectionEntityPicker.svelte';
  import ProjectionQueryPicker from './ProjectionQueryPicker.svelte';
  import ProjectionAuditList from './ProjectionAuditList.svelte';
  import type { ProjectionDraft } from './projection-draft.svelte';
  import type { ProjectionSource } from './projection-model';

  let { draft }: { draft: ProjectionDraft } = $props();

  const items = $derived([
    { id: 'entity', label: 'Entity fields' },
    { id: 'query', label: 'A query' },
    ...(draft.hasRepository ? [{ id: 'audit', label: 'Check existing' }] : []),
  ]);
</script>

<section class="sp" aria-label="Where the columns come from">
  <PaneHeader title="1 · Where the columns come from" />
  <div class="sp-tabs">
    <Tabs {items} value={draft.source} variant="segmented" size="xs" onSelect={(id) => draft.setSource(id as ProjectionSource)} />
  </div>
  <div class="sp-body">
    {#if draft.source === 'entity'}
      <ProjectionEntityPicker {draft} />
    {:else if draft.source === 'query'}
      <ProjectionQueryPicker {draft} />
    {:else}
      <ProjectionAuditList {draft} />
    {/if}
  </div>
</section>

<style>
  .sp { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .sp-tabs { padding: 10px 10px 0; }
  .sp-tabs :global(.tabs) { width: 100%; }
  .sp-body { flex: 1; min-height: 0; overflow: auto; padding: 10px; display: flex; flex-direction: column; gap: 10px; }
</style>
