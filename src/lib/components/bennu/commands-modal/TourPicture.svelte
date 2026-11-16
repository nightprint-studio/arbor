<script lang="ts">
  /** The tour's pictures of what happens in the editor: the field, the ghost text, a question. Static and neutral. */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Kbd from '$lib/components/shared/internal/Kbd.svelte';
  import ShortCommandIcon from '$lib/components/bennu/commands/ShortCommandIcon.svelte';
  import type { TourPicture } from './tour-model';

  let { kind }: { kind: TourPicture } = $props();
</script>

<div class="pic" aria-hidden="true">
  {#if kind === 'type'}
    <div class="line"><span class="kw">return</span> <span class="field"><ShortCommandIcon size={11} /> cerca ordini in stato bozza<span class="caret"></span></span></div>
  {:else if kind === 'ghost'}
    <div class="line"><span class="kw">return</span> <span class="ghost">orderService.search(OrderFilter.builder()…)</span> <Badge variant="tone" size="sm" tone="success" label="62%" /></div>
    <div class="keys"><Kbd label="Tab" size="sm" /> accept <Kbd label="Esc" size="sm" /> drop <Kbd label="Alt+Shift+Y" size="sm" /> why</div>
  {:else}
    <div class="line">trova ordine con codice A12</div>
    <div class="ask">
      <b>Which method?</b>
      <span class="opt sel"><Kbd label="1" size="sm" /> orderService.findByCode("A12")</span>
      <span class="opt"><Kbd label="2" size="sm" /> orderQueryService.byCode("A12")</span>
      <span class="opt">☑ Remember</span>
    </div>
  {/if}
</div>

<style>
  .pic {
    margin-top: 6px; padding: 8px 10px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md);
    background: var(--bg-base); font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-secondary);
    display: flex; flex-direction: column; gap: 6px; overflow: hidden;
  }
  .line { display: flex; align-items: center; gap: 6px; white-space: nowrap; }
  .kw { color: var(--warning); }
  .field {
    display: inline-flex; align-items: center; gap: 5px; padding: 1px 6px;
    border: 1px solid var(--border-focus); border-radius: var(--radius-sm); background: var(--bg-input); color: var(--text-primary);
  }
  .caret { width: 1.5px; height: 12px; background: var(--text-primary); }
  .ghost { color: var(--text-disabled); font-style: italic; overflow: hidden; text-overflow: ellipsis; }
  .keys { display: flex; align-items: center; gap: 5px; font-family: var(--font-ui-sans); color: var(--text-muted); }
  .ask {
    display: flex; flex-direction: column; gap: 3px; padding: 6px 8px;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-elevated);
  }
  .ask b { font-family: var(--font-ui-sans); color: var(--text-primary); font-weight: 600; }
  .opt { display: flex; align-items: center; gap: 6px; }
  .opt.sel { color: var(--text-primary); }
</style>
