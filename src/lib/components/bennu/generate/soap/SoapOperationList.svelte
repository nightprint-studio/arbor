<script lang="ts">
  /**
   * The operations a WSDL offers, to pick the one the call is written for: a filter field, and one card
   * per operation with its SOAPAction and what it takes and answers with.
   *
   * Keyboard: type to narrow; ↑ / ↓ in the filter field move the choice through the matches (the cards are
   * also real buttons, so Tab and Space work too, but a service with forty operations should not need forty Tabs).
   */
  import FilterInput from '$lib/components/shared/ui/FilterInput.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import type { WsdlOperation } from '$lib/ipc/bennu/soap';
  import { filterOperations, operationDetail, stepOperation } from './operations';

  let {
    operations,
    selected = $bindable(''),
    onpick,
  }: {
    operations: readonly WsdlOperation[];
    /** The chosen operation's name. */
    selected?: string;
    /** The choice was made by the reader (not by the list keeping itself valid). */
    onpick?: (name: string) => void;
  } = $props();

  let query = $state('');
  const matches = $derived(filterOperations(operations, query));
  const options = $derived(
    matches.map((op) => ({
      value: op.name,
      label: op.name,
      description: [op.action, operationDetail(op)].filter(Boolean).join(' · '),
      disabled: !op.modelled,
    })),
  );

  function pick(name: string) {
    selected = name;
    onpick?.(name);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    pick(stepOperation(matches, selected, e.key === 'ArrowDown' ? 1 : -1));
  }
</script>

<div class="ol" role="presentation" {onkeydown}>
  <FilterInput
    bind:value={query}
    placeholder="Filter operations"
    ariaLabel="Filter operations"
    shown={matches.length}
    total={operations.length}
  />
  {#if options.length > 0}
    <div class="ol-list">
      <RadioGroup value={selected} {options} appearance="card" direction="vertical" size="sm" block onchange={pick} />
    </div>
  {:else}
    <p class="ol-empty">No operation matches “{query}”.</p>
  {/if}
</div>

<style>
  .ol { display: flex; flex-direction: column; gap: 8px; min-height: 0; flex: 1; }
  .ol-list { flex: 1; min-height: 120px; overflow-y: auto; padding-right: 2px; }
  .ol-empty { margin: 4px 2px; font-size: var(--font-size-xs); color: var(--text-muted); }
</style>
