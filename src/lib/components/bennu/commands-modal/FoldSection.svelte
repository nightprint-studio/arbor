<script lang="ts">
  /**
   * A folded part of a dense section (Why): the title and a summary line stay visible while it is closed, so the
   * reader knows what is inside without opening it. The shared Collapsible, boxed (Enter/Space on the header).
   *
   * The actions sit over the header's right end rather than inside it: the header is the toggle, and a button inside
   * a toggle is two controls in one.
   */
  import type { Snippet } from 'svelte';
  import Collapsible from '$lib/components/shared/ui/Collapsible.svelte';

  let {
    title, summary = '', open = $bindable(false), tour, actions, children,
  }: {
    title: string;
    summary?: string;
    open?: boolean;
    /** What the tour calls it (`data-tour`). */
    tour?: string;
    actions?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section class="fold" aria-label={title} data-tour={tour}>
  <Collapsible bind:open chevron boxed>
    {#snippet header()}
      <span class="head" class:room={!!actions}>
        <span class="title">{title}</span>
        {#if summary}<span class="summary">{summary}</span>{/if}
      </span>
    {/snippet}
    <div class="body">{@render children()}</div>
  </Collapsible>
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
</section>

<style>
  .fold { position: relative; }
  .head { display: flex; align-items: baseline; gap: 10px; min-width: 0; }
  .head.room { padding-right: 160px; }
  .title { font-size: var(--font-size-sm); font-weight: 600; color: var(--text-primary); flex-shrink: 0; }
  .summary { font-size: var(--font-size-xs); color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .actions { position: absolute; top: 5px; right: 8px; display: flex; gap: 4px; align-items: center; }
  .body { padding: 10px 12px 12px; display: flex; flex-direction: column; gap: 8px; }
</style>
