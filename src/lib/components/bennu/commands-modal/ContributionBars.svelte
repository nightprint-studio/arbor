<script lang="ts">
  /** A candidate's score taken apart: one bar per criterion that added (right, green) or took (left, red) something. */
  import { tooltip } from '$lib/actions/tooltip';
  import type { CommandCandidate } from '$lib/ipc/bennu/commands';
  import { contributionBars, short } from './reasoning-model';

  let { candidate }: { candidate: CommandCandidate } = $props();
  const bars = $derived(contributionBars(candidate));
  const idle = $derived(candidate.features.length - bars.length);
</script>

<div class="bars">
  {#each bars as b (b.name)}
    <span class="label" use:tooltip={b.about || null}>{b.label}</span>
    <span class="track">
      <span class="half neg">{#if b.contribution < 0}<span class="fill" style:width="{b.width * 100}%"></span>{/if}</span>
      <span class="half pos">{#if b.contribution > 0}<span class="fill" style:width="{b.width * 100}%"></span>{/if}</span>
    </span>
    <span class="calc">{short(b.value)} × {short(b.weight)} = <strong class:minus={b.contribution < 0}>{b.contribution > 0 ? '+' : ''}{short(b.contribution)}</strong></span>
  {/each}
</div>
{#if idle > 0}<p class="idle">{idle} other criteria added nothing.</p>{/if}

<style>
  .bars { display: grid; grid-template-columns: minmax(110px, 160px) 1fr auto; gap: 3px 8px; align-items: center; }
  .label { font-size: var(--font-size-2xs); color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .track { display: grid; grid-template-columns: 1fr 1fr; height: 6px; }
  .half { display: flex; background: color-mix(in srgb, var(--border-subtle) 40%, transparent); }
  .half.neg { justify-content: flex-end; border-right: 1px solid var(--border-default); border-radius: 3px 0 0 3px; }
  .half.pos { border-radius: 0 3px 3px 0; }
  .neg .fill { background: var(--error); border-radius: 3px 0 0 3px; }
  .pos .fill { background: var(--success); border-radius: 0 3px 3px 0; }
  .calc { font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted); white-space: nowrap; }
  .calc strong { color: var(--success); font-weight: 600; }
  .calc strong.minus { color: var(--error); }
  .idle { margin: 2px 0 0; font-size: var(--font-size-2xs); color: var(--text-muted); }
</style>
