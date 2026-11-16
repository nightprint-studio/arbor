<script lang="ts">
  /**
   * The window's tour: a card per step, and around the part of the window the step talks about a ring that dims the
   * rest. A step whose target is not on screen (Why has nothing explained yet) is centred instead of pointing nowhere.
   *
   * Keyboard: → / Enter next, ← back, Esc ends it (stopped here: the window stays open). Tab walks the card's buttons.
   */
  import { onMount, tick } from 'svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import type { CommandsTab } from '$lib/stores/bennu/ui.svelte';
  import TourPicture from './TourPicture.svelte';
  import { placeCard, TOUR_STEPS, type Rect } from './tour-model';

  let { host, onSection, onDone }: {
    /** The window's body: where targets are looked up, and what the card stays inside. */
    host: HTMLElement;
    onSection: (id: CommandsTab) => void;
    onDone: () => void;
  } = $props();

  let at = $state(0);
  let card = $state<HTMLDivElement | null>(null);
  let spot = $state<Rect | null>(null);
  let pos = $state<{ left: number; top: number } | null>(null);
  const step = $derived(TOUR_STEPS[at]);
  const last = $derived(at === TOUR_STEPS.length - 1);

  function targetOf(name: string | undefined): HTMLElement | null {
    if (!name) return null;
    if (name === 'nav') return host.querySelector('nav');
    return host.querySelector<HTMLElement>(`[data-tour="${name}"]`);
  }

  async function place() {
    if (step.section) onSection(step.section);
    await tick();
    await new Promise((r) => requestAnimationFrame(r));
    const el = targetOf(step.target);
    const b = host.getBoundingClientRect();
    const bounds = { left: b.left, top: b.top, width: b.width, height: b.height };
    if (el) {
      el.scrollIntoView({ block: 'nearest' });
      const r = el.getBoundingClientRect();
      const height = Math.min(r.height, b.bottom - r.top - 8);
      spot = { left: r.left - 4, top: r.top - 4, width: r.width + 8, height: Math.max(24, height + 8) };
    } else {
      spot = null;
    }
    const size = { width: card?.offsetWidth ?? 380, height: card?.offsetHeight ?? 200 };
    pos = placeCard(spot, size, bounds);
    card?.focus();
  }

  $effect(() => { void at; void place(); });
  onMount(() => {
    const onResize = () => void place();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  });

  function go(d: number) {
    const n = at + d;
    if (n < 0) return;
    if (n >= TOUR_STEPS.length) onDone();
    else at = n;
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onDone(); }
    else if (e.key === 'ArrowRight' || (e.key === 'Enter' && e.target === card)) { e.preventDefault(); e.stopPropagation(); go(1); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); e.stopPropagation(); go(-1); }
  }
</script>

{#if spot}
  <div class="spot" style:left="{spot.left}px" style:top="{spot.top}px" style:width="{spot.width}px" style:height="{spot.height}px"></div>
{:else}
  <div class="dim"></div>
{/if}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div bind:this={card} class="card" role="dialog" aria-label="How it works" aria-describedby="tour-body" tabindex="-1"
     style:left="{pos?.left ?? -9999}px" style:top="{pos?.top ?? -9999}px" onkeydown={onKeydown}>
  <span class="step">How it works · {at + 1} of {TOUR_STEPS.length}</span>
  <h3>{step.title}</h3>
  <p id="tour-body">{step.body}</p>
  {#if step.picture}<TourPicture kind={step.picture} />{/if}
  <div class="nav">
    <span class="dots" aria-hidden="true">{#each TOUR_STEPS as _, i (i)}<i class:on={i === at}></i>{/each}</span>
    <Button variant="ghost" size="sm" onclick={onDone} tooltip={{ content: 'End the tour', shortcut: 'Esc' }}>Skip</Button>
    {#if at > 0}<Button variant="secondary" size="sm" onclick={() => go(-1)} tooltip={{ content: 'Back', shortcut: '←' }}>Back</Button>{/if}
    <Button variant="primary" size="sm" onclick={() => go(1)} tooltip={{ content: last ? 'Done' : 'Next', shortcut: '→' }}>{last ? 'Done' : 'Next'}</Button>
  </div>
</div>

<style>
  .dim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); z-index: 20; }
  .spot {
    position: fixed; z-index: 20; pointer-events: none; border-radius: var(--radius-lg);
    box-shadow: 0 0 0 2px var(--accent), 0 0 0 9999px rgba(0, 0, 0, 0.55);
    transition: left var(--transition-fast), top var(--transition-fast), width var(--transition-fast), height var(--transition-fast);
  }
  .card {
    position: fixed; z-index: 21; width: 380px; padding: 14px 16px;
    background: var(--bg-elevated); border: 1px solid var(--border-subtle); border-radius: var(--radius-lg);
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.5); outline: none;
    display: flex; flex-direction: column; gap: 6px;
  }
  .step { font-size: var(--font-size-2xs); font-weight: 600; text-transform: uppercase; letter-spacing: 0.06em; color: var(--accent); }
  h3 { margin: 0; font-size: var(--font-size-lg); font-weight: 600; color: var(--text-primary); }
  p { margin: 0; font-size: var(--font-size-sm); line-height: 1.5; color: var(--text-secondary); }
  .nav { display: flex; align-items: center; gap: 6px; margin-top: 8px; }
  .dots { display: flex; gap: 5px; margin-right: auto; }
  .dots i { width: 6px; height: 6px; border-radius: 50%; background: var(--border); }
  .dots i.on { background: var(--accent); }
</style>
