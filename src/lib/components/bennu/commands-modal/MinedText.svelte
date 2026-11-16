<script lang="ts">
  /** A project template's text on one line, each slot a small chip named by the slot (`state`, not `⦃0⦄`). */
  import type { CommandProjectTemplate } from '$lib/ipc/bennu/commands';
  import { textParts } from './project-templates-model';

  let { template }: { template: CommandProjectTemplate } = $props();
  const parts = $derived(textParts(template));
</script>

<span class="text">{#each parts as p, i (i)}{#if p.kind === 'text'}{p.text}{:else}<span class="slot" title={p.type}>{p.name}</span>{/if}{/each}</span>

<style>
  .text {
    font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted);
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0;
  }
  .slot {
    padding: 0 4px; margin: 0 1px; border-radius: var(--radius-sm);
    background: var(--accent-subtle); color: var(--text-primary);
  }
</style>
