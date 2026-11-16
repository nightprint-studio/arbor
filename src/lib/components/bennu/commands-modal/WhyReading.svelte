<script lang="ts">
  /**
   * The Reading part of Why: each word of the command as a chip with what it was read as. Picking a word opens its
   * correction under the chips; picking it again (or Esc) closes it. ←/→ walk the chips.
   */
  import type { CommandRuleLine, CommandWord } from '$lib/ipc/bennu/commands';
  import WordChip from './WordChip.svelte';
  import WordCorrection from './WordCorrection.svelte';

  let { root, reading, onSaved }: { root: string; reading: CommandWord[]; onSaved: (line: CommandRuleLine) => void } = $props();

  let picked = $state<number | null>(null);
  let chips = $state<HTMLDivElement | null>(null);

  function walk(e: KeyboardEvent) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    const all = [...(chips?.querySelectorAll<HTMLButtonElement>('button') ?? [])];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    e.preventDefault();
    all[Math.max(0, Math.min(all.length - 1, at + (e.key === 'ArrowRight' ? 1 : -1)))]?.focus();
  }
</script>

{#if reading.length}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="chips" bind:this={chips} onkeydown={walk} role="group" aria-label="The command's words">
    {#each reading as w, i (i)}
      <WordChip word={w} selected={picked === i} onpick={() => (picked = picked === i ? null : i)} />
    {/each}
  </div>
  {#if picked !== null && reading[picked]}
    <WordCorrection {root} word={reading[picked]}
                    onSaved={(l) => { picked = null; onSaved(l); }}
                    onClose={() => { const at = picked; picked = null; requestAnimationFrame(() => chips?.querySelectorAll<HTMLButtonElement>('button')[at ?? 0]?.focus()); }} />
  {:else}
    <p class="hint">Pick a word to correct how it was read.</p>
  {/if}
{:else}
  <p class="hint">No words read.</p>
{/if}

<style>
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .hint { margin: 0; font-size: var(--font-size-xs); color: var(--text-muted); }
</style>
