<script lang="ts">
  /**
   * Settings › Java › Editor aids — what the editor draws over Java code without it being in the file:
   * hints, usage counts, the profiler's numbers, the import block folded. They used to sit among the
   * editor's general switches, where half of them did nothing for any other language.
   */
  import { Wand2 } from 'lucide-svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import SettingsSplit from '$lib/components/shared/ui/SettingsSplit.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
  import EditorAidsPreview from './EditorAidsPreview.svelte';

  const s = bennuSettingsStore;
</script>

<div class="section-header">
  <h2>Editor aids</h2>
  <p>What the editor draws over Java code without it being in the file. The preview shows what each switch adds.</p>
</div>
<SettingsSplit>
<div class="card">
  <div class="card-section-title"><Wand2 size={12} /> In the text</div>
  <FormRow label="Inlay hints" description="Draw the parameter name in front of each argument that doesn't already say what it is, and the type a `var` was inferred as. Not part of the file — they can't be selected or copied.">
    <Toggle checked={s.inlayHints} onchange={(v) => s.setInlayHints(v)} ariaLabel="Inlay hints" />
  </FormRow>
  <FormRow label="Usage counts" description="Draw how many places use each class, method and field above it, and fade the name of one nothing reaches. It is the whole-project reference index answering, so it says nothing until the index is built. A member carrying an annotation, one that overrides something, and main are never faded: a framework can reach any of them by name, and an index cannot see that.">
    <Toggle checked={s.usageCounts} onchange={(v) => s.setUsageCounts(v)} ariaLabel="Usage counts" />
  </FormRow>
  <FormRow label="Profiler hints" description="Draw the profiler's numbers where they belong: after each measured method (share of CPU, self time, allocations) and as a heat bar beside the hot lines. Nothing is drawn until you have recorded a profile; numbers from before your last edit of the file are shown dimmed.">
    <Toggle checked={s.profilerHints} onchange={(v) => s.setProfilerHints(v)} ariaLabel="Profiler hints" />
  </FormRow>
</div>
<div class="card">
  <div class="card-section-title"><Wand2 size={12} /> Imports</div>
  <FormRow label="Fold imports by default" description="Collapse the import block to import … when a file opens. What you change stays until you close the tab. Needs code folding to be on.">
    <Toggle checked={s.foldImports} disabled={!s.foldingEnabled}
            onchange={(v) => s.setFoldImports(v)} ariaLabel="Fold imports by default" />
  </FormRow>
</div>
{#snippet preview()}
<div class="card">
  <div class="card-section-title"><Wand2 size={12} /> Preview</div>
  <EditorAidsPreview inlayHints={s.inlayHints} usageCounts={s.usageCounts}
                     profilerHints={s.profilerHints} foldImports={s.foldImports && s.foldingEnabled} />
</div>
{/snippet}
</SettingsSplit>
