<script lang="ts">
  /**
   * Probes — commands that should give each written shape back, and what they give now. Each row is a button: Enter (or a
   * click) opens the Why tab on that command, the same way Try → Why does. ↑/↓ walk the rows; the filter (Ctrl+F or /)
   * narrows them by text and by verdict.
   */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import type { CommandInspection } from '$lib/ipc/bennu/commands';
  import type { ChipItem } from '$lib/components/shared/ui/ChipBar.svelte';
  import InspectSection from './InspectSection.svelte';
  import ListFilter from './ListFilter.svelte';
  import { PROBE_TONE } from './inspect-model';
  import { textMatch } from './why-model';

  let { probes, onWhy }: { probes: CommandInspection['probes']; onWhy: (command: string) => void } = $props();

  let query = $state('');
  let results = $state<string[]>([]);
  const RESULTS = ['right', 'asked', 'silent', 'wrong'] as const;
  const chips = $derived(RESULTS.map((r): ChipItem => ({
    id: r, label: r, count: probes.filter((p) => p.result === r).length, tone: PROBE_TONE[r] === 'neutral' ? 'muted' : PROBE_TONE[r],
  })).filter((c) => c.count));
  const shown = $derived(probes.filter((p) => (!results.length || results.includes(p.result)) && textMatch(query, p.command, p.want, p.got)));
</script>

<InspectSection title="Probes" count={probes.length}>
  <div class="list" use:listNav={{ fromInput: '[data-section-filter] input' }}>
    {#if probes.length}
      <ListFilter bind:query bind:selected={results} {chips} shown={shown.length} total={probes.length} placeholder="Filter probes" chipsLabel="Filter by verdict" />
    {/if}
    {#each shown as p, i (i)}
      <button type="button" class="probe" data-list-item onclick={() => onWhy(p.command)}
              use:tooltip={{ content: 'Why — every candidate for this command', shortcut: 'Enter' }}>
        <Badge variant="tone" size="sm" tone={PROBE_TONE[p.result]} label={p.result} />
        <code class="cmd">{p.command}</code>
        <span class="pair"><span class="k">want</span><code>{p.want}</code></span>
        <span class="pair"><span class="k">got</span><code>{p.got || '—'}</code></span>
      </button>
    {:else}
      <span class="none">{probes.length ? 'No probe matches.' : 'No probe: the project writes no call to give back.'}</span>
    {/each}
  </div>
</InspectSection>

<style>
  .list { display: flex; flex-direction: column; gap: 4px; }
  .probe {
    display: grid; grid-template-columns: 56px minmax(0, 1.2fr) minmax(0, 1fr) minmax(0, 1fr); gap: 8px; align-items: center;
    width: 100%; padding: 3px 4px; background: none; border: none; border-radius: var(--radius-sm, 4px);
    text-align: left; cursor: pointer; outline: none; font-size: var(--font-size-2xs); color: var(--text-muted);
  }
  .probe:hover { background: var(--bg-hover); }
  .probe:focus-visible { box-shadow: inset 0 0 0 1px var(--accent); }
  .cmd { color: var(--text-primary); }
  code { font-family: var(--font-code); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-secondary); }
  .pair { display: flex; gap: 4px; min-width: 0; align-items: baseline; }
  .k { flex-shrink: 0; }
  .none { font-size: var(--font-size-2xs); color: var(--text-muted); font-style: italic; }
</style>
