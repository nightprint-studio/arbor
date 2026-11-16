<script lang="ts">
  /**
   * «From your project» in the templates' list: the calls the project writes that Bennu turns into templates, read-only.
   * Folded until first opened — opening it is what loads them, since a big project gives thousands — and drawn
   * {@link MINED_PAGE} at a time, with «Show more».
   *
   * The rows are list items like the catalog's: ↑/↓ walk them, Enter (or a click) opens one on the right.
   */
  import { ChevronRight } from 'lucide-svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import type { CommandProjectTemplate } from '$lib/ipc/bennu/commands';
  import MinedText from './MinedText.svelte';
  import { MINED_ABOUT, MINED_PAGE, minedLabel, usageLabel } from './project-templates-model';

  let {
    rows, total, open, loading, failed, selected, onToggle, onOpen,
  }: {
    /** The rows the filter lets through, each with its index in the full list (the selection key). */
    rows: { template: CommandProjectTemplate; index: number }[];
    /** All of them, once loaded. */
    total: number | null;
    open: boolean;
    loading: boolean;
    failed: string | null;
    selected: number | null;
    onToggle: () => void;
    onOpen: (index: number) => void;
  } = $props();

  let limit = $state(MINED_PAGE);
  const drawn = $derived(rows.slice(0, limit));
</script>

<button type="button" class="head" class:open aria-expanded={open} onclick={onToggle} use:tooltip={MINED_ABOUT}>
  <ChevronRight size={11} class="chev" />
  <span class="label">From your project</span>
  {#if total !== null}<span class="n">{rows.length === total ? total : `${rows.length} of ${total}`}</span>{/if}
</button>

{#if open}
  {#if loading}
    <div class="note"><Spinner size="sm" /> Reading the project's calls…</div>
  {:else if failed}
    <p class="note err">Could not read them: {failed}</p>
  {:else if total === 0}
    <p class="note">None yet. {MINED_ABOUT}</p>
  {:else}
    {#each drawn as { template, index } (index)}
      <button type="button" class="item" class:active={index === selected} data-list-item aria-current={index === selected} onclick={() => onOpen(index)}>
        <span class="line">
          <span class="name">{minedLabel(template)}</span>
          {#if template.tests_only}<Badge variant="tone" size="sm" tone="info" label="tests only" />{/if}
          <span class="use">{usageLabel(template)}</span>
        </span>
        <MinedText {template} />
      </button>
    {:else}
      <p class="note">No call matches.</p>
    {/each}
    {#if rows.length > drawn.length}
      <div class="more">
        <Button variant="ghost" size="xs" onclick={() => (limit += MINED_PAGE)}>Show {Math.min(MINED_PAGE, rows.length - drawn.length)} more of {rows.length - drawn.length}</Button>
      </div>
    {/if}
  {/if}
{/if}

<style>
  .head {
    display: flex; align-items: center; gap: 6px; width: 100%; padding: 8px 8px 3px;
    background: none; border: none; cursor: pointer; text-align: left; border-radius: var(--radius-sm);
    font-family: var(--font-code); font-size: var(--font-size-2xs); font-weight: 600; color: var(--text-muted);
  }
  .head:hover { color: var(--text-primary); }
  .head:focus-visible { box-shadow: inset 0 0 0 1px var(--accent); outline: none; }
  .head :global(.chev) { transition: transform var(--transition-fast); }
  .head.open :global(.chev) { transform: rotate(90deg); }
  .n { margin-left: auto; font-family: var(--font-ui-sans); font-weight: 400; }
  .item {
    display: flex; flex-direction: column; align-items: stretch; gap: 1px; width: 100%; padding: 3px 8px 3px 14px;
    background: none; border: none; border-radius: var(--radius-sm); text-align: left; cursor: pointer;
    color: var(--text-secondary); outline: none; min-width: 0;
  }
  .item:hover { background: var(--bg-hover); }
  .item:focus-visible { box-shadow: inset 0 0 0 1px var(--accent); }
  .item.active { background: var(--bg-selected, var(--bg-hover)); color: var(--text-primary); }
  .line { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .name { font-family: var(--font-code); font-size: var(--font-size-xs); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .use { margin-left: auto; flex-shrink: 0; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .note { display: flex; align-items: center; gap: 6px; margin: 0; padding: 4px 8px 4px 14px; font-size: var(--font-size-2xs); color: var(--text-muted); line-height: 1.45; }
  .note.err { color: var(--error); }
  .more { padding: 2px 8px 2px 10px; }
</style>
