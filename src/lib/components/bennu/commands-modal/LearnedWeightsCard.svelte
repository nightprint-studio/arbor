<script lang="ts">
  /**
   * The weights learned from corrections — every «It was this one» and every answer you changed is an example. On, they
   * rank the candidates when neither the project nor the profile sets weights. The learned values sit beside Bennu's in
   * the weights table; here are the switch, how many examples there are and how many the weights already agree with,
   * and a way to forget them all. *Learn from the project* teaches them from the project's own calls too: half of a
   * sample teach, the other half judge, and the result is kept only when it measures better there.
   */
  import { GraduationCap, Trash2 } from 'lucide-svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import StackedBar from '$lib/components/shared/ui/StackedBar.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { commandLearnFromProject, commandLearnedWeights, type CommandLearnedFromProject, type CommandTuningView } from '$lib/ipc/bennu/commands';
  import { percent } from './reasoning-model';

  let { root, view, onChanged }: { root: string; view: CommandTuningView; onChanged: () => void } = $props();

  let confirming = $state(false);
  let learning = $state(false);
  let learned = $state<CommandLearnedFromProject | null>(null);
  const examples = $derived(view.learned_examples + view.project_examples);

  async function learnFromProject() {
    if (learning) return;
    learning = true;
    try {
      learned = await commandLearnFromProject(root);
      if (learned.adopted) onChanged();
    } catch (e) {
      toastStore.show(`Could not learn from the project: ${e}`, 'error');
    } finally {
      learning = false;
    }
  }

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
  <p class="about">Learned from your corrections and, if you ask, from the project’s own calls; used when neither the project nor the profile sets weights.</p>
  {#if view.learned_examples > 0}
    <div class="agree">
      <span>{view.learned_agreement} of {view.learned_examples} corrections agree with them</span>
      <span class="pct">{percent(view.learned_agreement / view.learned_examples)}</span>
    </div>
    <StackedBar segments={[{ id: 'agree', label: 'Agreement', value: view.learned_agreement, tone: 'success' }]} max={view.learned_examples} ariaLabel="Corrections the learned weights agree with" />
  {:else}
    <p class="about">No corrections yet — «It was this one» in the Why tab is one.</p>
  {/if}
  {#if view.project_examples > 0}
    <p class="about">{view.project_examples} examples taught by the project’s own calls.</p>
  {/if}
  {#if learned}
    <Alert variant={learned.adopted ? 'success' : 'info'} compact title={learned.adopted ? 'Learned from the project' : 'Kept the current ranking'}>
      {learned.examples} examples; on {learned.after.n} calls not learned from: right {learned.before.right} → {learned.after.right}, wrong {learned.before.wrong} → {learned.after.wrong}.{#if learned.why_not} {learned.why_not}{/if}
    </Alert>
  {/if}
  <div class="actions">
    {#if learning}<Spinner size="sm" label="Learning…" />{/if}
    <Button variant="secondary" size="sm" disabled={learning || !root} onclick={learnFromProject} tooltip={root ? 'Learn the ranking from the project’s own calls, kept only if it measures better' : 'Needs a project open'}>
      {#snippet iconStart()}<GraduationCap size={13} />{/snippet}
      Learn from the project
    </Button>
    <Button variant="ghost" size="sm" disabled={examples === 0} onclick={() => (confirming = true)}>
      {#snippet iconStart()}<Trash2 size={13} />{/snippet}
      Forget corrections
    </Button>
  </div>
</section>

{#if confirming}
  <ConfirmModal
    title="Forget every correction?"
    message={`The ${view.learned_examples} corrections and ${view.project_examples} project examples the weights were learned from are forgotten.`}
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
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 6px; }
</style>
