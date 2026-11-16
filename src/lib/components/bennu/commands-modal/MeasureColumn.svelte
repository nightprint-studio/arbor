<script lang="ts">
  /** One side of a measurement: how many of the project's own calls came back right, asked, silent or wrong. */
  import StackedBar from '$lib/components/shared/ui/StackedBar.svelte';
  import type { CommandMeasure } from '$lib/ipc/bennu/commands';
  import { measureRows, percent } from './reasoning-model';

  let { title, measure }: { title: string; measure: CommandMeasure } = $props();
  const rows = $derived(measureRows(measure));
</script>

<div class="col">
  <div class="head"><span class="title">{title}</span><span class="n">{measure.n} calls</span></div>
  {#each rows as r (r.id)}
    <div class="row">
      <span class="label">{r.label}</span>
      <StackedBar segments={[{ id: r.id, label: r.label, value: r.count, tone: r.tone }]} max={Math.max(1, measure.n)} ariaLabel={`${r.label}: ${percent(r.share)}`} />
      <span class="pct">{percent(r.share)}</span>
    </div>
  {/each}
</div>

<style>
  .col { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .head { display: flex; align-items: baseline; gap: 6px; }
  .title { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-primary); }
  .n { margin-left: auto; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .row { display: grid; grid-template-columns: 44px 1fr 34px; gap: 6px; align-items: center; }
  .label { font-size: var(--font-size-2xs); color: var(--text-secondary); }
  .pct { font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-secondary); text-align: right; }
</style>
