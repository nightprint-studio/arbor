<script lang="ts">
  /**
   * The twelve criteria a candidate is ranked by, with Bennu's weight, the learned one, and the draft's.
   *
   * Without weights of its own (`weights: null`) the draft follows Bennu's order of criteria: the column shows Bennu's
   * values disabled and offers «Customize weights». With its own, each is a stepper (↑/↓ step it, sized to the weight)
   * and «Reset to Bennu» goes back to the order.
   */
  import { Pencil, RotateCcw } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import NumberStepper from '$lib/components/shared/ui/NumberStepper.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import { featureInfo, short, tidy, weightStep } from './reasoning-model';

  let {
    features, bennu, learned, weights, editable, onchange, onCustomize, onReset,
  }: {
    features: string[];
    bennu: number[];
    /** Empty when nothing was learned. */
    learned: number[];
    /** The draft's; `null` is Bennu's order. */
    weights: number[] | null;
    /** The level has a draft to change (otherwise everything is read-only). */
    editable: boolean;
    onchange: (index: number, value: number) => void;
    onCustomize: () => void;
    onReset: () => void;
  } = $props();

  const showLearned = $derived(learned.length === features.length);
</script>

<div class="weights">
  <div class="head">
    <span class="title">Weights</span>
    <span class="mode">{weights ? 'your own — a weighted sum' : 'Bennu’s order — each criterion decides before the next'}</span>
    <span class="spacer"></span>
    {#if weights}
      <Button variant="ghost" size="sm" disabled={!editable} onclick={onReset}>
        {#snippet iconStart()}<RotateCcw size={13} />{/snippet}
        Reset to Bennu
      </Button>
    {:else}
      <Button variant="secondary" size="sm" onclick={onCustomize} tooltip="Start from Bennu’s weights and change them">
        {#snippet iconStart()}<Pencil size={13} />{/snippet}
        Customize weights
      </Button>
    {/if}
  </div>
  <div class="grid" class:learned={showLearned}>
    <span class="col">Criterion</span>
    <span class="col num">Bennu</span>
    {#if showLearned}<span class="col num">Learned</span>{/if}
    <span class="col num">This level</span>
    {#each features as name, i (name)}
      {@const info = featureInfo(name)}
      <span class="name" use:tooltip={info.about || null}>
        <span class="label">{info.label}</span>
        <span class="about">{info.about}</span>
      </span>
      <span class="num muted">{short(bennu[i] ?? 0)}</span>
      {#if showLearned}<span class="num" class:diff={learned[i] !== bennu[i]}>{short(learned[i])}</span>{/if}
      <span class="value">
        <NumberStepper
          value={weights ? weights[i] : bennu[i]}
          step={weightStep(bennu[i] ?? 1)}
          disabled={!weights || !editable}
          size="sm"
          narrow
          ariaLabel={`Weight of ${info.label}`}
          onchange={(v) => onchange(i, tidy(v))}
        />
      </span>
    {/each}
  </div>
</div>

<style>
  .weights { display: flex; flex-direction: column; gap: 6px; }
  .head { display: flex; align-items: center; gap: 8px; }
  .title { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-primary); }
  .mode { font-size: var(--font-size-2xs); color: var(--text-muted); }
  .spacer { flex: 1; }
  .grid {
    display: grid; grid-template-columns: 1fr 52px 96px; gap: 2px 10px; align-items: center;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); padding: 6px 10px;
  }
  .grid.learned { grid-template-columns: 1fr 52px 56px 96px; }
  .col { font-size: var(--font-size-2xs); color: var(--text-muted); padding-bottom: 2px; border-bottom: 1px solid var(--border-subtle); }
  .num { text-align: right; font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-secondary); }
  .num.muted { color: var(--text-muted); }
  .num.diff { color: var(--accent); }
  .name { display: flex; flex-direction: column; min-width: 0; padding: 2px 0; }
  .label { font-size: var(--font-size-xs); color: var(--text-primary); }
  .about { font-size: var(--font-size-2xs); color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .value { display: flex; justify-content: flex-end; }
</style>
