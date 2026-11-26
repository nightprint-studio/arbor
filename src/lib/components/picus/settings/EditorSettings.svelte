<script lang="ts">
  /**
   * Settings › Editor — how the SQL editors fold.
   *
   * Object definitions (`CREATE FUNCTION / PROCEDURE / TRIGGER / VIEW / TABLE / INDEX / PACKAGE / TYPE`)
   * and `BEGIN … END` / `DO $$ … $$` blocks always have a fold arrow; the one choice here is whether
   * multi-line subqueries and CTEs get one too.
   */
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { picusSettingsStore } from '$lib/stores/picus/settings.svelte';
</script>

<div class="section-header">
  <h2>Editor</h2>
  <p>Collapsing blocks of SQL. Where a block starts and ends is read from the parsed text, so an <code>END</code> inside a string or a comment never closes one.</p>
</div>
<div class="card">
  <FormRow
    label="Fold subqueries and CTEs"
    description="Also offer a fold arrow for multi-line parenthesised subqueries and WITH … AS ( … ) bodies. Off by default: a query with several nested selects turns into a staircase of arrows."
  >
    <Toggle
      checked={picusSettingsStore.foldNestedQueries}
      onchange={(v) => picusSettingsStore.setFoldNestedQueries(v)}
      ariaLabel="Fold subqueries and CTEs"
    />
  </FormRow>
</div>
