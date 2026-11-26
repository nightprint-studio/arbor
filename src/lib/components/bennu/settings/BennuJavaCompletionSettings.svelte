<script lang="ts">
  /** Settings › Java › Completion — what completion does with Java's types. Smart suggestions, ghost text and
   *  learning read Java code too and are its children in the tree; when the popup opens is under Editor. */
  import { ListTree } from 'lucide-svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';

  const s = bennuSettingsStore;
</script>

<div class="section-header">
  <h2>Java completion</h2>
  <p>
    What completion does with Java's types and imports. When the popup opens and how it matches is under
    <strong>Editor › Completion</strong>; Smart suggestions, ghost text and learning have their own pages below.
  </p>
</div>
<div class="card">
  <div class="card-section-title"><ListTree size={12} /> Imports</div>
  <FormRow label="Auto-import on accept" description="Add the missing import when you accept a completion.">
    <Toggle checked={s.autoImport} onchange={(v) => s.setAutoImport(v)} ariaLabel="Auto-import on accept" />
  </FormRow>
  <FormRow
    label="Order type names by what this project imports"
    description="Counts how many files import each candidate and lets that decide between types with the same name — so List in a project that uses java.util.List everywhere stops offering the one from a jar nobody here has named. Counted during the index build. Off stops the counts being consulted at once, not at the next rebuild; what the file itself imports, and its own package, come first either way."
  >
    <Toggle checked={s.importCensus} onchange={(v) => s.setImportCensus(v)} ariaLabel="Order type names by what this project imports" />
  </FormRow>
</div>
