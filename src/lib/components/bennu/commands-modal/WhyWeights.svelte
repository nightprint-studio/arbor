<script lang="ts">
  /** The weights the explanation was ranked with, one per criterion, in Bennu's order of criteria. */
  import { tooltip } from '$lib/actions/tooltip';
  import type { CommandExplanation } from '$lib/ipc/bennu/commands';
  import { featureInfo, short } from './reasoning-model';

  let { explanation }: { explanation: CommandExplanation } = $props();

  /** The criteria's names come with every candidate, in the order the weights are in. */
  const names = $derived(explanation.candidates[0]?.features.map((f) => f.name) ?? []);
</script>

{#if names.length}
  <div class="grid">
    {#each explanation.weights as w, i (i)}
      {@const info = featureInfo(names[i] ?? `#${i + 1}`)}
      <span class="k" use:tooltip={info.about || null}>{info.label}</span>
      <span class="v">{short(w)}</span>
    {/each}
  </div>
{:else}
  <p class="none">No candidate, so no criterion was weighed.</p>
{/if}

<style>
  .grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr) auto); gap: 4px 14px; font-size: var(--font-size-xs); }
  .k { color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .v { font-family: var(--font-code); color: var(--text-primary); text-align: right; }
  .none { margin: 0; font-size: var(--font-size-xs); color: var(--text-muted); }
</style>
