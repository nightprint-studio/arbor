<script lang="ts">
  /**
   * What the method is and what is said about it: each overload, the verb its name reads as, the receiver's words a
   * command must say, where the receiver is already a field, its javadoc words, the rules naming it, how often it is
   * called and how often its answers were kept.
   */
  import { tooltip } from '$lib/actions/tooltip';
  import type { CommandInspection } from '$lib/ipc/bennu/commands';
  import InspectSection from './InspectSection.svelte';
  import { actionLabel, doesLabels, keptLabel, signature } from './inspect-model';

  let { info }: { info: CommandInspection } = $props();
</script>

<InspectSection title="Declaration" count={info.declared.length}>
  {#each info.declared as d, i (i)}
    <code class="sig" use:tooltip={`${info.method}${signature(d)}`}>{info.method}{signature(d)}</code>
  {/each}
  <dl class="facts">
    <dt>Action</dt>
    <dd class:none={!info.action}>{actionLabel(info.action)}</dd>
    <dt>Say</dt>
    <dd class="chips">{#each info.subject as w, i (i)}<span class="chip">{w}</span>{:else}<span class="none">nothing of the receiver</span>{/each}</dd>
    <dt>Held by</dt>
    <dd class="chips">{#each info.held_by as h, i (i)}<code class="chip" use:tooltip={h}>{h}</code>{:else}<span class="none">no class has it as a field</span>{/each}</dd>
    <dt>Does</dt>
    <dd class="chips">{#each doesLabels(info.does ?? []) as d, i (i)}<span class="chip">{d}</span>{:else}<span class="none">no construct of the catalog in its body</span>{/each}</dd>
    <dt>Words</dt>
    <dd class="chips">{#each info.words as w, i (i)}<span class="chip">{w}</span>{:else}<span class="none">no javadoc</span>{/each}</dd>
    <dt>Rules</dt>
    <dd class="rules">{#each info.rules as r, i (i)}<code class="ellipsis" use:tooltip={r}>{r}</code>{:else}<span class="none">no rule names it</span>{/each}</dd>
    <dt>Calls</dt>
    <dd>{info.calls} in the project</dd>
    <dt>Kept</dt>
    <dd class:none={info.kept === null}>{keptLabel(info.kept)}</dd>
  </dl>
</InspectSection>

<style>
  .sig {
    font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-primary);
    min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .facts { display: grid; grid-template-columns: 60px minmax(0, 1fr); gap: 3px 10px; margin: 4px 0 0; font-size: var(--font-size-2xs); }
  dt { color: var(--text-muted); }
  dd { margin: 0; color: var(--text-secondary); min-width: 0; }
  .chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .rules { display: flex; flex-direction: column; gap: 2px; }
  .chip {
    max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    padding: 0 6px; border-radius: var(--radius-sm, 4px); background: var(--bg-elevated); border: 1px solid var(--border-subtle); line-height: 16px;
  }
  code.chip, .rules code { font-family: var(--font-code); }
  .ellipsis { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .none { color: var(--text-muted); font-style: italic; }
</style>
