<script lang="ts">
  /**
   * A template from the project's own calls, read-only: the call, its slots with their types, and the way the project
   * writes it — how often, where, the values seen in code and in tests (the Inspect section's shape view). «Inspect»
   * opens the method in Inspect; «Try» puts a command made of the method's words and a value seen into the Try box.
   */
  import { FlaskConical, ScanSearch } from 'lucide-svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import type { CommandProjectTemplate } from '$lib/ipc/bennu/commands';
  import InspectShape from './InspectShape.svelte';
  import { MINED_ABOUT, minedLabel, tryCommandFor, usageLabel } from './project-templates-model';

  let { root, template, onInspect, onTry }: {
    root: string;
    template: CommandProjectTemplate;
    onInspect: (method: string) => void;
    onTry: (command: string) => void;
  } = $props();

  const label = $derived(minedLabel(template));
  const slots = $derived(template.slots.map(([name]) => ({ name })));
</script>

<div class="view">
  <header class="head">
    <code class="id">{label}</code>
    <Badge variant="tone" size="sm" tone="neutral" label="from your project" tooltip={MINED_ABOUT} />
    <span class="use">{usageLabel(template)}</span>
    <span class="spacer"></span>
    <Button variant="secondary" size="sm" onclick={() => onInspect(label)} tooltip="Everything Bennu reads about this method">
      {#snippet iconStart()}<ScanSearch size={13} />{/snippet}
      Inspect
    </Button>
    <Button variant="secondary" size="sm" onclick={() => onTry(tryCommandFor(template))} tooltip="Try a command made of the method's words and a value seen">
      {#snippet iconStart()}<FlaskConical size={13} />{/snippet}
      Try
    </Button>
  </header>
  {#if template.slots.length}
    <dl class="slots">
      {#each template.slots as [name, type], i (i)}
        <dt><code>{name}</code></dt><dd><code>{type}</code></dd>
      {/each}
    </dl>
  {:else}
    <p class="none">No slot: the call is written the same way every time.</p>
  {/if}
  <InspectShape shape={template} {slots} {root} />
  {#if template.file_count > template.files.length}
    <p class="none">…and {template.file_count - template.files.length} more files.</p>
  {/if}
</div>

<style>
  .view { display: flex; flex-direction: column; gap: 10px; min-height: 0; overflow-y: auto; }
  .head { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .id { font-family: var(--font-code); font-size: var(--font-size-sm); font-weight: 600; color: var(--text-primary); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .use { font-size: var(--font-size-2xs); color: var(--text-muted); white-space: nowrap; }
  .spacer { flex: 1; }
  .slots { display: grid; grid-template-columns: max-content 1fr; gap: 3px 14px; margin: 0; font-size: var(--font-size-xs); }
  .slots dt { color: var(--text-primary); }
  .slots dd { margin: 0; color: var(--text-muted); }
  .slots code { font-family: var(--font-code); }
  .none { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); font-style: italic; }
</style>
