<script lang="ts">
  /**
   * Reasoning — how the calls a command could be are ranked, and when a near tie is a question: per level (project,
   * profile), with a quick profile, two thresholds and the weights; a measurement of the draft against the tuning in
   * use; and the weights learned from corrections.
   *
   * Every change is a draft until `Ctrl/Cmd+S` (or Save). Remove drops the level's file in the draft — the level above
   * takes over once saved — and Revert takes the draft back to the file.
   */
  import { Save, Trash2, Undo2 } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Tabs, { type TabItem } from '$lib/components/shared/ui/Tabs.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import NumberStepper from '$lib/components/shared/ui/NumberStepper.svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { commandTuning, commandTuningSave, type CommandTuning, type CommandTuningView } from '$lib/ipc/bennu/commands';
  import WeightsTable from './WeightsTable.svelte';
  import MeasurePanel from './MeasurePanel.svelte';
  import LearnedWeightsCard from './LearnedWeightsCard.svelte';
  import { ORIGIN_LABEL, PRESETS, presetOf, presetTuning, sameTuning, tidy, tuningOrigin, type PresetId } from './reasoning-model';

  let { root }: { root: string } = $props();

  type Scope = 'project' | 'profile';
  let view = $state<CommandTuningView | null>(null);
  let failed = $state(false);
  let busy = $state(false);
  let scope = $state<Scope>('project');
  const level = $derived<Scope>(root ? scope : 'profile');
  let saved = $state<Record<Scope, CommandTuning | null>>({ project: null, profile: null });
  let draft = $state<Record<Scope, CommandTuning | null>>({ project: null, profile: null });

  const copy = (t: CommandTuning | null) => (t ? { ...t, weights: t.weights ? [...t.weights] : null } : null);

  /** Reads the levels; `keepDrafts` keeps unsaved edits (after a change to the learned weights). */
  async function load(keepDrafts = false) {
    try {
      const v = await commandTuning(root);
      view = v;
      saved = { project: copy(v.project), profile: copy(v.profile) };
      if (!keepDrafts) draft = { project: copy(v.project), profile: copy(v.profile) };
      failed = false;
    } catch {
      failed = true;
    }
  }
  $effect(() => { void root; void load(); });

  const dirtyOf = (s: Scope) => !sameTuning(draft[s], saved[s]);
  const dirty = $derived(dirtyOf(level));
  const current = $derived(draft[level]);
  const scopes = $derived<TabItem[]>([
    { id: 'project', label: 'Project', disabled: !root, badge: dirtyOf('project') ? '●' : undefined, tooltip: root ? 'This project’s tuning, shared through the repository' : 'No project open' },
    { id: 'profile', label: 'Profile', badge: dirtyOf('profile') ? '●' : undefined, tooltip: 'Your tuning in every project' },
  ]);
  const preset = $derived(view ? presetOf(current, view.bennu_weights) : null);

  /** The draft of this level, made from the tuning in use when the level has none yet. */
  function ensure(): CommandTuning {
    if (!draft[level]) draft[level] = copy(view?.effective ?? { weights: null, tie_margin: 0, min_confidence: 0 });
    return draft[level]!;
  }
  function applyPreset(id: PresetId) { if (view) draft[level] = presetTuning(id, view.bennu_weights); }
  function customizeWeights() { if (view) ensure().weights = [...view.bennu_weights]; }
  function setWeight(i: number, v: number) { const t = ensure(); if (t.weights) t.weights[i] = v; }

  async function save() {
    if (busy || !dirty) return;
    busy = true;
    const s = level;
    try {
      await commandTuningSave(root, s === 'project', $state.snapshot(draft[s]));
      toastStore.show(`Bennu: ${s} tuning ${draft[s] ? 'saved' : 'removed'}`, 'success');
      const others = { ...draft };
      await load();
      // Saving one level must not drop the other's unsaved edits.
      const other: Scope = s === 'project' ? 'profile' : 'project';
      draft[other] = others[other];
    } catch (e) {
      toastStore.show(`Could not save the tuning: ${e}`, 'error');
    } finally {
      busy = false;
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 's') {
      e.preventDefault(); e.stopPropagation(); void save();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="reasoning" onkeydown={onKeydown}>
  {#if failed}
    <Alert variant="warning" title="Could not read the tuning">The backend did not answer. Try again in a moment.</Alert>
  {:else if !view}
    <EmptyState message="Reading…" compact />
  {:else}
    <div class="bar">
      <Tabs items={scopes} value={level} onSelect={(id) => (scope = id as Scope)} variant="segmented" size="sm" ariaLabel="Whose tuning" />
      <span class="in-use">In use: <Badge variant="tone" size="sm" tone="accent" label={ORIGIN_LABEL[tuningOrigin(view)]} /></span>
      <span class="spacer"></span>
      <Button variant="ghost" size="sm" disabled={!dirty} onclick={() => (draft[level] = copy(saved[level]))}>
        {#snippet iconStart()}<Undo2 size={13} />{/snippet}
        Revert
      </Button>
      <Button variant="ghost" size="sm" disabled={!current} onclick={() => (draft[level] = null)} tooltip="Drop this level’s tuning: the level above is used once saved">
        {#snippet iconStart()}<Trash2 size={13} />{/snippet}
        Remove
      </Button>
      <Button variant="primary" size="sm" disabled={!dirty || busy} loading={busy} onclick={save} tooltip={{ content: 'Save this level', shortcut: 'Ctrl+S' }}>
        {#snippet iconStart()}<Save size={13} />{/snippet}
        Save
      </Button>
    </div>

    <div class="cols">
      <div class="left">
        {#if !current}
          <p class="note">Nothing set for the {level}{dirty ? ' (removed — save to apply)' : ''}: {ORIGIN_LABEL[tuningOrigin(view)]} is used. Pick a profile or change a value to set it here.</p>
        {/if}
        <div class="presets">
          <span class="label">Profile</span>
          <RadioGroup
            value={preset ?? ''}
            options={PRESETS.map((p) => ({ value: p.id, label: p.label, description: p.about }))}
            size="sm"
            nowrap
            onchange={(v) => applyPreset(v as PresetId)}
          />
          {#if current && !preset}<Badge variant="tone" size="sm" tone="neutral" label="custom" />{/if}
        </div>
        <div class="thresholds">
          <FormRow label="Caution" description="Two answers scoring closer than this are a question rather than a guess.">
            <NumberStepper value={(current ?? view.effective).tie_margin} min={0} max={50} step={0.1} size="sm" narrow ariaLabel="Tie margin"
                           onchange={(v) => (ensure().tie_margin = tidy(Math.max(0, v)))} />
          </FormRow>
          <FormRow label="Least confidence" description="Code answers less sure than this are not shown; the command says it is unsure instead.">
            <NumberStepper value={Math.round((current ?? view.effective).min_confidence * 100)} min={0} max={100} step={5} suffix="%" size="sm" narrow ariaLabel="Least confidence, in percent"
                           onchange={(v) => (ensure().min_confidence = tidy(Math.min(100, Math.max(0, v)) / 100))} />
          </FormRow>
        </div>
        <WeightsTable
          features={view.features}
          bennu={view.bennu_weights}
          learned={view.learned_examples > 0 ? view.learned_weights : []}
          weights={current?.weights ?? null}
          editable={!!current}
          onchange={setWeight}
          onCustomize={customizeWeights}
          onReset={() => { if (current) current.weights = null; }}
        />
      </div>
      <div class="right">
        <MeasurePanel {root} draft={current} />
        <LearnedWeightsCard {root} {view} onChanged={() => load(true)} />
      </div>
    </div>
  {/if}
</div>

<style>
  .reasoning { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .bar { display: flex; align-items: center; gap: 8px; }
  .in-use { display: inline-flex; align-items: center; gap: 5px; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .spacer { flex: 1; }
  .cols { flex: 1; min-height: 0; display: grid; grid-template-columns: 1fr 340px; gap: 12px; }
  .left, .right { min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 10px; padding-bottom: 6px; }
  .note { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); font-style: italic; }
  .presets { display: flex; align-items: center; gap: 8px; }
  .label { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-primary); }
  .thresholds { display: flex; flex-direction: column; border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); padding: 0 10px; }
</style>
