<script lang="ts">
  /** One compact section of the Inspect tab: a title, an optional count, the body in a hairline box. */
  import type { Snippet } from 'svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';

  let { title, count, children }: { title: string; count?: number; children: Snippet } = $props();
</script>

<section class="sec" aria-label={title}>
  <header class="head">
    <span class="title">{title}</span>
    {#if count !== undefined}<Badge variant="count" label={String(count)} />{/if}
  </header>
  <div class="body">{@render children()}</div>
</section>

<style>
  .sec { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .head { display: flex; align-items: center; gap: 6px; }
  .title { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-primary); }
  .body {
    display: flex; flex-direction: column; gap: 4px; min-width: 0;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); padding: 6px 10px;
  }
</style>
