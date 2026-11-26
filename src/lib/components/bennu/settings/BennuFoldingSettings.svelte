<script lang="ts">
  /** Settings › Folding — the fold controls in the gutter. */
  import { FoldVertical } from 'lucide-svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';

  const s = bennuSettingsStore;
</script>

<div class="section-header">
  <h2>Folding</h2>
  <p>Code-folding behaviour in the editor gutter. Folding the import block of a Java file is under <strong>Java › Editor aids</strong>.</p>
</div>
<div class="card">
  <div class="card-section-title"><FoldVertical size={12} /> Regions</div>
  <FormRow label="Enable code folding" description="Show fold controls for methods, classes and blocks.">
    <Toggle checked={s.foldingEnabled} onchange={(v) => s.setFoldingEnabled(v)} ariaLabel="Enable code folding" />
  </FormRow>
  <FormRow label="Fold block comments by default" description="Collapse /* … */ comments when a file opens.">
    <Toggle checked={s.foldBlockComments} disabled={!s.foldingEnabled}
            onchange={(v) => s.setFoldBlockComments(v)} ariaLabel="Fold block comments by default" />
  </FormRow>
  <FormRow label="Fold subqueries and CTEs in SQL files" description="Also offer a fold arrow for multi-line subqueries and WITH … AS ( … ) bodies in .sql files. Functions, views, triggers and BEGIN … END blocks always fold.">
    <Toggle checked={s.foldSqlNestedQueries} disabled={!s.foldingEnabled}
            onchange={(v) => s.setFoldSqlNestedQueries(v)} ariaLabel="Fold subqueries and CTEs in SQL files" />
  </FormRow>
</div>
