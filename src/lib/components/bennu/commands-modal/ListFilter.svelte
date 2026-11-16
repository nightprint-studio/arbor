<script lang="ts">
  /**
   * The one filter every list of the «Short commands» window has: the shared FilterInput with its «12 of 48», and,
   * when the rows have kinds, the chips that narrow to some of them.
   *
   * `data-section-filter` is how the window finds it for `Ctrl+F` / `/`: the first one on screen in the section
   * showing takes the focus. Esc in the field clears it (FilterInput stops the key there, so the window stays open).
   */
  import FilterInput from '$lib/components/shared/ui/FilterInput.svelte';
  import ChipBar, { type ChipItem } from '$lib/components/shared/ui/ChipBar.svelte';

  let {
    query = $bindable(''),
    selected = $bindable<string[]>([]),
    chips = [],
    shown,
    total,
    placeholder = 'Filter…',
    ariaLabel,
    chipsLabel = 'Filter by kind',
  }: {
    query?: string;
    /** The chips picked; none is every kind. */
    selected?: string[];
    chips?: ChipItem[];
    shown: number;
    total: number;
    placeholder?: string;
    ariaLabel?: string;
    chipsLabel?: string;
  } = $props();
</script>

<div class="lf" data-section-filter>
  <div class="field">
    <FilterInput bind:value={query} {placeholder} ariaLabel={ariaLabel ?? placeholder} {shown} {total} />
  </div>
  {#if chips.length}
    <ChipBar items={chips} {selected} multi size="sm" ariaLabel={chipsLabel} onSelect={(s) => (selected = s as string[])} />
  {/if}
</div>

<style>
  .lf { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; min-width: 0; }
  .field { flex: 1 1 200px; min-width: 160px; display: flex; }
</style>
