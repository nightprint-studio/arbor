<script lang="ts">
  /**
   * Why — for a command, the answer it gave on top, and folded under it: how each word was read (each correctable),
   * every call it could have been with «It was this one» / «Not this one…», the ones set aside with the reason, and
   * the weights in use. Read where the command was typed when the editor handed its place over (`context`), otherwise
   * in the same neutral Java stub as the Try box.
   *
   * A rule saved from here (a word corrected, a reason given) is in use at once, so the command is explained again.
   *
   * Keyboard: Enter in the field explains; Ctrl+F or / opens the candidates and focuses their filter; ↓ from the
   * filter goes to the first candidate and ↑/↓ walk them; Enter on a candidate that is not first says «It was this one».
   */
  import { onMount, tick, untrack } from 'svelte';
  import { HelpCircle } from 'lucide-svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import {
    commandExplain, commandPrefer, commandRuleAdd, type CommandExplanation, type CommandRuleLine,
  } from '$lib/ipc/bennu/commands';
  import type { CommandContext } from '$lib/stores/bennu/ui.svelte';
  import CandidateCard from './CandidateCard.svelte';
  import FoldSection from './FoldSection.svelte';
  import ListFilter from './ListFilter.svelte';
  import WhyAnswer from './WhyAnswer.svelte';
  import WhyReading from './WhyReading.svelte';
  import WhyWeights from './WhyWeights.svelte';
  import { tryStub } from './commands-model';
  import { contextLabel, type Preference } from './reasoning-model';
  import { candidatesSummary, filterCandidates, filterRejected, readingSummary } from './why-model';

  let {
    root, command = '', context = null, onInspect, onTune,
  }: {
    root: string;
    /** The command to explain on opening, or when it changes. */
    command?: string;
    /** Where it was typed; `null` reads it in the neutral stub. */
    context?: CommandContext | null;
    onInspect: (method: string) => void;
    onTune: () => void;
  } = $props();

  const stub = tryStub();
  /** The place in use: the editor's until the user drops it. Read from the prop once — the tab is remounted per request. */
  let place = $state<CommandContext | null>(untrack(() => context));
  const where = $derived(place ?? { file: root ? `${root}/Try.java` : 'Try.java', source: stub.source, offset: stub.offset });
  const placeLabel = $derived(place ? contextLabel(place.file, place.source, place.offset) : null);

  let text = $state('');
  let explained = $state<{ text: string; result: CommandExplanation } | null>(null);
  let busy = $state(false);
  let failed = $state<string | null>(null);
  /** By the candidate's rank: two candidates can share a label (overloads). */
  let preferences = $state<Record<number, Preference>>({});
  let field = $state<HTMLInputElement | undefined>();
  let candidatesEl = $state<HTMLDivElement | null>(null);
  let readingOpen = $state(false);
  let candidatesOpen = $state(false);
  let asideOpen = $state(false);
  let weightsOpen = $state(false);
  let candQuery = $state('');
  let asideQuery = $state('');
  let seq = 0;

  async function explain() {
    const t = text.trim();
    if (!t) { explained = null; return; }
    const mine = ++seq;
    busy = true;
    try {
      const result = await commandExplain(root, where.file, where.source, where.offset, t);
      if (mine !== seq) return;
      explained = { text: t, result };
      preferences = {};
      failed = null;
    } catch (e) {
      if (mine === seq) failed = String(e);
    } finally {
      if (mine === seq) busy = false;
    }
  }

  // A command handed in from outside (the editor's field, the Try box, a probe) is explained at once.
  // Only `command` is a dependency: what the user types afterwards is theirs.
  $effect(() => {
    const c = command;
    untrack(() => { if (c) { text = c; void explain(); } });
  });
  onMount(() => { const raf = requestAnimationFrame(() => field?.focus()); return () => cancelAnimationFrame(raf); });

  /** Ctrl+F / `/`: the candidates' filter, opening them first. */
  export async function focusFilter() {
    if (!explained) { field?.focus(); return; }
    candidatesOpen = true;
    await tick();
    candidatesEl?.querySelector<HTMLInputElement>('[data-section-filter] input')?.focus();
  }

  async function prefer(rank: number, label: string) {
    if (!explained) return;
    try {
      const p = await commandPrefer(root, where.file, where.source, where.offset, explained.text, label);
      preferences[rank] = { ...p, added: false };
    } catch (e) {
      toastStore.show(`Could not keep the correction: ${e}`, 'error');
    }
  }

  /** «It was this one»'s rule, added to the project's rules (the profile's without a project). */
  async function addPreferenceRule(rank: number) {
    const p = preferences[rank];
    if (!p?.rule) return;
    try {
      ruleSaved(await commandRuleAdd(root, !!root, p.rule));
      p.added = true;
    } catch (e) {
      toastStore.show(`Could not add the rule: ${e}`, 'error');
    }
  }

  /** A rule is in use as soon as it is saved: the command is explained again under it. */
  function ruleSaved(line: CommandRuleLine) {
    toastStore.show(`Bennu: rule added — ${line.line}`, 'success');
    void explain();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') { e.preventDefault(); void explain(); }
  }

  const r = $derived(explained?.result ?? null);
  const shownCandidates = $derived(r ? filterCandidates(r.candidates, candQuery) : []);
  const shownRejected = $derived(r ? filterRejected(r.rejected, asideQuery) : []);
</script>

<div class="why">
  <div class="bar" data-tour="why-command">
    <div class="cmd">
      <Input bind:element={field} bind:value={text} size="sm" block ariaLabel="Command to explain"
             placeholder="A command, as typed after Alt+Shift+K — then Enter" onkeydown={onKeydown} />
    </div>
    {#if busy}<Spinner size="sm" />{/if}
    <Button variant="primary" size="sm" disabled={!text.trim() || busy} onclick={explain} tooltip={{ content: 'Explain the command', shortcut: 'Enter' }}>
      {#snippet iconStart()}<HelpCircle size={13} />{/snippet}
      Explain
    </Button>
  </div>

  <p class="where">
    {#if placeLabel}
      <span>in <code>{placeLabel.name}</code>, line {placeLabel.line}</span>
      <Button variant="link" size="xs" onclick={() => { place = null; if (explained) void explain(); }} tooltip="Read the command in a neutral class instead of where it was typed">use a neutral stub</Button>
    {:else}
      <span>in a neutral class: a <code>List&lt;String&gt; items</code> field, the caret inside a method</span>
    {/if}
  </p>

  {#if failed}
    <Alert variant="warning" compact title="Could not explain it">{failed}</Alert>
  {:else if r && explained}
    {#if r.candidates.length}
      <WhyAnswer best={r.candidates[0]} next={r.candidates[1] ?? null} {onInspect} />
    {:else}
      <EmptyState message="No call fits this command." description="How it was read and the calls set aside are below." compact />
    {/if}

    <FoldSection title="Reading" summary={readingSummary(r.reading)} bind:open={readingOpen} tour="why-reading">
      <WhyReading {root} reading={r.reading} onSaved={ruleSaved} />
    </FoldSection>

    <div bind:this={candidatesEl}>
      <FoldSection title="Candidates" summary={candidatesSummary(r.candidates)} bind:open={candidatesOpen} tour="why-candidates">
        <div class="list" use:listNav={{ fromInput: '[data-section-filter] input', pageKeys: true }}>
          <ListFilter bind:query={candQuery} shown={shownCandidates.length} total={r.candidates.length} placeholder="Filter by call or code" />
          {#each shownCandidates as { candidate, rank } (rank)}
            <CandidateCard {root} {candidate} {rank} command={explained.text} reading={r.reading}
                           preference={preferences[rank] ?? null}
                           onPrefer={() => prefer(rank, candidate.label)} onAddRule={() => addPreferenceRule(rank)} onRuleSaved={ruleSaved} />
          {:else}
            <EmptyState message={candQuery ? 'No candidate matches.' : 'No candidate.'} compact />
          {/each}
        </div>
      </FoldSection>
    </div>

    <FoldSection title="Set aside" summary={r.rejected.length ? `${r.rejected.length} · could not be this command` : 'none'} bind:open={asideOpen}>
      <ListFilter bind:query={asideQuery} shown={shownRejected.length} total={r.rejected.length} placeholder="Filter by call or reason" />
      {#each shownRejected as x, i (i)}
        <div class="rej"><code>{x.label}</code><span>{x.why}</span></div>
      {:else}
        <p class="none">{asideQuery ? 'Nothing matches.' : 'Nothing was set aside.'}</p>
      {/each}
    </FoldSection>

    <FoldSection title="Weights in use" summary={r.custom ? 'weights of your own' : 'Bennu’s order'} bind:open={weightsOpen}>
      {#snippet actions()}<Button variant="ghost" size="xs" onclick={onTune} tooltip={{ content: 'Tune the ranking', shortcut: 'Alt+7' }}>Tune</Button>{/snippet}
      <WhyWeights explanation={r} />
    </FoldSection>
  {:else}
    <EmptyState message="Why did a command come out as it did?" description="Type it and press Enter: the answer, how each word was read, every call it could be, and what each criterion added." />
  {/if}
</div>

<style>
  .why { display: flex; flex-direction: column; gap: 10px; }
  .bar { display: flex; align-items: center; gap: 8px; }
  .cmd { flex: 1; min-width: 0; }
  .where { display: flex; align-items: center; gap: 6px; margin: -4px 0 0; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .list { display: flex; flex-direction: column; gap: 8px; }
  .rej { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 3fr); gap: 12px; align-items: baseline; font-size: var(--font-size-xs); color: var(--text-muted); padding: 3px 0; }
  .rej + .rej { border-top: 1px solid color-mix(in srgb, var(--border-subtle) 50%, transparent); }
  .rej code { font-family: var(--font-code); color: var(--text-secondary); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .none { margin: 0; font-size: var(--font-size-xs); color: var(--text-muted); }
</style>
