<script lang="ts">
  /** The method's slots — what a command fills: name, type, kind, and for a builder its setters, for an enum its values. */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import type { CommandInspection } from '$lib/ipc/bennu/commands';
  import InspectSection from './InspectSection.svelte';
  import { SLOT_TONE } from './inspect-model';

  let { slots }: { slots: CommandInspection['slots'] } = $props();
</script>

<InspectSection title="Slots" count={slots.length}>
  {#each slots as s, i (i)}
    <div class="slot">
      <code class="name">{s.name}</code>
      <code class="ty" use:tooltip={s.ty}>{s.ty}</code>
      <Badge variant="tone" size="sm" tone={SLOT_TONE[s.kind]} label={s.kind} />
    </div>
    {#if s.inside.length}
      <div class="inside">
        {#each s.inside as x, j (j)}<code class="chip" use:tooltip={x}>{x}</code>{/each}
      </div>
    {/if}
  {:else}
    <span class="none">No arguments: nothing for a command to fill.</span>
  {/each}
</InspectSection>

<style>
  .slot { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr) auto; gap: 8px; align-items: center; }
  .name, .ty { font-family: var(--font-code); font-size: var(--font-size-xs); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name { color: var(--text-primary); }
  .ty { color: var(--text-muted); }
  .inside { display: flex; flex-wrap: wrap; gap: 4px; padding: 0 0 4px 12px; }
  .chip {
    max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-secondary);
    padding: 0 6px; border-radius: var(--radius-sm, 4px); background: var(--bg-elevated); border: 1px solid var(--border-subtle); line-height: 16px;
  }
  .none { font-size: var(--font-size-2xs); color: var(--text-muted); font-style: italic; }
</style>
