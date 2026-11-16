<script lang="ts">
  /**
   * One word of a command as Bennu read it: the word, and under it its role, what it stands for and its number. The one
   * shape a word has wherever the window shows a reading (the command's, a reason's).
   *
   * With `onpick` it is a button (the Reading section, where a word is picked to be corrected); without, plain text.
   */
  import type { CommandWord } from '$lib/ipc/bennu/commands';
  import { wordCaption } from './why-model';

  let { word, selected = false, onpick }: { word: CommandWord; selected?: boolean; onpick?: () => void } = $props();

  const caption = $derived(wordCaption(word));
  const tone = $derived(word.role === 'unknown' ? 'unknown' : word.role === 'filler' ? 'filler' : word.role === 'names' ? 'names' : '');
</script>

{#if onpick}
  <button type="button" class="chip {tone}" class:selected aria-pressed={selected} onclick={onpick}>
    <span class="w">{word.text}</span><span class="r">{caption}</span>
  </button>
{:else}
  <span class="chip {tone}"><span class="w">{word.text}</span><span class="r">{caption}</span></span>
{/if}

<style>
  .chip {
    display: inline-flex; flex-direction: column; align-items: flex-start; gap: 1px; min-width: 52px;
    padding: 4px 9px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md);
    background: var(--bg-elevated); text-align: left; font: inherit; color: inherit;
  }
  button.chip { cursor: pointer; transition: border-color var(--transition-fast); }
  button.chip:hover { border-color: var(--border); }
  button.chip:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .chip.selected { border-color: var(--border-focus); box-shadow: 0 0 0 1px var(--border-focus); }
  .w { font-family: var(--font-code); font-size: var(--font-size-sm); color: var(--text-primary); }
  .r { font-size: var(--font-size-2xs); color: var(--text-muted); white-space: nowrap; }
  .filler { background: transparent; border-style: dashed; }
  .filler .w { color: var(--text-muted); }
  .unknown { border-color: color-mix(in srgb, var(--warning) 50%, transparent); background: var(--warning-subtle); }
  .unknown .r { color: var(--warning); }
  .names { border-color: color-mix(in srgb, var(--accent) 45%, transparent); }
  .names .r { color: var(--text-secondary); }
</style>
