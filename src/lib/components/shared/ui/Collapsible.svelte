<script lang="ts">
  import type { Snippet } from 'svelte';
  import { collapse } from '$lib/utils/collapse';
  import { ChevronRight } from 'lucide-svelte';
  import { animStore } from '$lib/stores/animations.svelte';

  interface Props {
    open?: boolean;
    /** Header snippet. Receives `{ open }` so it can swap icons / styles. */
    header: Snippet<[{ open: boolean }]>;
    children: Snippet;
    /** Animation duration override; defaults to the global panel animation. */
    duration?: number;
    /** Show a leading rotating chevron next to the header (useful for sections without their own indicator). */
    chevron?: boolean;
    /** Disable interaction. */
    disabled?: boolean;
    /** A section in its own hairline box: the header on `--bg-elevated` with room around it, the body on
     *  `--bg-base` under a divider — for a stack of folded sections that each keep a summary line visible. */
    boxed?: boolean;
    onopen?: () => void;
    onclose?: () => void;
  }

  let {
    open = $bindable(false),
    header,
    children,
    duration,
    chevron = false,
    disabled = false,
    boxed = false,
    onopen,
    onclose,
  }: Props = $props();

  const dur = $derived(duration ?? animStore.dPanel);

  function toggle() {
    if (disabled) return;
    open = !open;
    if (open) onopen?.(); else onclose?.();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      toggle();
    }
  }
</script>

<div class="collapsible" class:open class:disabled class:boxed>
  <div
    class="collapsible-header"
    class:has-chevron={chevron}
    onclick={toggle}
    onkeydown={onKeydown}
    role="button"
    tabindex={disabled ? -1 : 0}
    aria-expanded={open}
    aria-disabled={disabled || undefined}
  >
    {#if chevron}
      <ChevronRight class="collapsible-chevron" size={12} />
    {/if}
    <div class="collapsible-header-content">
      {@render header({ open })}
    </div>
  </div>
  {#if open}
    <div class="collapsible-body" transition:collapse={{ duration: dur }}>
      {@render children()}
    </div>
  {/if}
</div>

<style>
  .collapsible-header {
    cursor: pointer;
    user-select: none;
    display: flex;
    align-items: center;
    gap: 6px;
    border-radius: var(--radius-sm);
  }
  .collapsible-header:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .collapsible.disabled .collapsible-header {
    cursor: not-allowed;
    opacity: 0.55;
  }
  .collapsible-header-content { flex: 1; min-width: 0; }

  .collapsible-body { overflow: hidden; }

  .collapsible.boxed {
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md);
    background: var(--bg-base); overflow: hidden;
  }
  .collapsible.boxed .collapsible-header {
    min-height: 34px; padding: 0 12px; border-radius: 0;
    background: var(--bg-elevated); transition: background var(--transition-fast);
  }
  .collapsible.boxed .collapsible-header:hover { background: var(--bg-hover); }
  .collapsible.boxed .collapsible-header:focus-visible { outline-offset: -2px; }
  .collapsible.boxed.open .collapsible-header { border-bottom: 1px solid var(--border-subtle); }

  /* Chevron rotation when open. */
  :global(.collapsible-chevron) {
    transition: transform var(--transition-fast);
    flex-shrink: 0;
    color: var(--text-muted);
  }
  .collapsible.open :global(.collapsible-chevron) { transform: rotate(90deg); }
</style>
