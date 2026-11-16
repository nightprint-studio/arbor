<script lang="ts">
  /**
   * How it works — the tour's steps as a page to read at one's own pace, with the button that takes the tour (F1).
   */
  import { Compass } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import TourPicture from './TourPicture.svelte';
  import { TOUR_STEPS } from './tour-model';

  let { onTour }: { onTour: () => void } = $props();
</script>

<div class="help">
  <ol class="steps">
    {#each TOUR_STEPS as s, i (i)}
      <li class="step">
        <span class="n">{i + 1}</span>
        <div class="text">
          <b>{s.title}</b>
          <span>{s.body}</span>
          {#if s.picture}<TourPicture kind={s.picture} />{/if}
        </div>
      </li>
    {/each}
  </ol>
  <div class="go">
    <Button variant="primary" size="sm" onclick={onTour} tooltip={{ content: 'Walk through the window', shortcut: 'F1' }}>
      {#snippet iconStart()}<Compass size={13} />{/snippet}
      Take the tour
    </Button>
  </div>
</div>

<style>
  .help { display: flex; flex-direction: column; gap: 14px; max-width: 640px; }
  .steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .step { display: flex; gap: 12px; align-items: flex-start; }
  .n {
    width: 20px; height: 20px; flex-shrink: 0; border-radius: 50%; display: grid; place-items: center;
    background: var(--accent-subtle); color: var(--accent); font-size: var(--font-size-2xs); font-weight: 600;
  }
  .text { display: flex; flex-direction: column; gap: 2px; font-size: var(--font-size-sm); color: var(--text-secondary); line-height: 1.5; }
  .text b { color: var(--text-primary); font-weight: 600; }
  .go { display: flex; }
</style>
