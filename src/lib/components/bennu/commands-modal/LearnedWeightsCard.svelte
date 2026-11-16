<script lang="ts">
  /**
   * The weights learned from corrections — every «It was this one» and every answer you changed is an example. On, they
   * rank the candidates when neither the project nor the profile sets weights. The learned values sit beside Bennu's in
   * the weights table; here are the switch, how many examples there are and how many the weights already agree with,
   * and a way to forget them all.
   */
  import { Trash2 } from 'lucide-svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import StackedBar from '$lib/components/shared/ui/StackedBar.svelte';
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { commandLearnedWeights, type CommandTuningView } from '$lib/ipc/bennu/commands';
  import { percent } from './reasoning-model';

  let { root, view, onChanged }: { root: string; view: CommandTuningView; onChanged: () => void } = $props();

  let confirming = $state(false);

  async function change(c: { enabled?: boolean; reset?: boolean }) {
    try {
      await commandLearnedWeights(root, c);
      onChanged();
    } catch (e) {
      toastStore.show(`Could not change the learned weights: ${e}`, 'error');
    }
  }
</script>

<section class="learned" aria-label="Learned weights">
  <div class="head">
    <Toggle checked={view.learned_enabled} onchange={(v) => change({ enabled: v })} label="Learned weights" ariaLabel="Use the learned weights" />
  </div>
  <p class="about">Learned from your corrections; used when neither the project nor the profile sets weights.</p>
  {#if view.learned_examples > 0}
    <div class="agree">
      <span>{view.learned_agreement} of {view.learned_examples} corrections agree with them</span>
      <span class="pct">{percent(view.learned_agreement / view.learned_examples)}</span>
    </div>
    <StackedBar segments={[{ id: 'agree', label: 'Agreement', value: view.learned_agreement, tone: 'success' }]} max={view.learned_examples} ariaLabel="Corrections the learned weights agree with" />
  {:else}
    <p class="about">No corrections yet — «It was this one» in the Why tab is one.</p>
  {/if}
  <div class="actions">
    <Button variant="ghost" size="sm" disabled={view.learned_examples === 0} onclick={() => (confirming = true)}>
      {#snippet iconStart()}<Trash2 size={13} />{/snippet}
      Forget corrections
    </Button>
  </div>
</section>

{#if confirming}
  <ConfirmModal
    title="Forget every correction?"
    message={`The ${view.learned_examples} corrections the weights were learned from are forgotten.`}
    detail="The learned weights go back to Bennu’s. This cannot be undone."
    variant="danger"
    confirmLabel="Forget"
    onConfirm={() => { confirming = false; void change({ reset: true }); }}
    onCancel={() => (confirming = false)}
  />
{/if}

<style>
  .learned { display: flex; flex-direction: column; gap: 6px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); padding: 8px 10px; }
  .about { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .agree { display: flex; font-size: var(--font-size-2xs); color: var(--text-secondary); }
  .pct { margin-left: auto; font-family: var(--font-code); }
  .actions { display: flex; justify-content: flex-end; }
</style>
