<script lang="ts">
  /**
   * What «Detect from project…» found: each measured habit and how consistently the code follows it,
   * with the choice of storing the lot as the project's style or dropping it — and, below, what was
   * measured but left out and why, so "it did not pick up my style" has an answer: "72% of your ifs
   * have no braces; a convention needs 80%".
   */
  import { ScanSearch } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Collapsible from '$lib/components/shared/ui/Collapsible.svelte';
  import PropertyList, { type PropertyRow } from '$lib/components/shared/ui/PropertyList.svelte';
  import { describeValue, optionFor } from '../format-options';
  import type { FormatDetection, FormatUndecided } from '$lib/types/bennu-format';

  interface Props {
    detection: FormatDetection;
    onapply: () => void;
    ondismiss: () => void;
  }

  let { detection, onapply, ondismiss }: Props = $props();

  const labelOf = (key: string) => optionFor(key)?.label ?? key;
  const pct = (share: number) => `${Math.round(share * 100)}%`;

  const rows = $derived<PropertyRow[]>(
    detection.evidence.map((e) => ({
      label: labelOf(e.key),
      value: `${describeValue(e.key, e.value)} — ${pct(e.share)} of ${e.samples}`,
    })),
  );

  function why(u: FormatUndecided): string {
    const leaning = `${describeValue(u.key, u.value)} in ${pct(u.share)} of ${u.samples}`;
    return u.reason === 'few_samples'
      ? `${leaning} — too few to tell (30 needed)`
      : `${leaning} — not consistent enough (80% needed)`;
  }

  const undecided = $derived<PropertyRow[]>(
    (detection.undecided ?? []).map((u) => ({ label: labelOf(u.key), value: why(u) })),
  );
</script>

<div class="card">
  <div class="card-section-title"><ScanSearch size={12} /> Detected from {detection.files} {detection.files === 1 ? 'file' : 'files'}</div>
  {#if rows.length}
    <PropertyList {rows} />
  {:else}
    <p class="set-hint">Nothing in this project’s code points one way strongly enough to call it a style.</p>
  {/if}
  {#if undecided.length}
    <Collapsible chevron>
      {#snippet header()}<span class="fd-more">Measured but not proposed ({undecided.length})</span>{/snippet}
      <p class="set-hint">These habits were seen, but not often or not consistently enough to impose. Set them by hand if they are your style.</p>
      <PropertyList rows={undecided} />
    </Collapsible>
  {/if}
  <div class="fd-actions">
    <Button variant="ghost" size="sm" onclick={ondismiss}>Dismiss</Button>
    <Button variant="primary" size="sm" disabled={!rows.length} onclick={onapply}>Apply as project style</Button>
  </div>
</div>

<style>
  .fd-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 10px; }
  .fd-more { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-secondary); }
</style>
