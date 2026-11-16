<script lang="ts">
  /**
   * «Not this one, because…» on a candidate. Each reason is the rule that says it, shown before it is saved; the first
   * two teach WHEN the call is used (only when the command says a word, or the user's own words read like a command),
   * and «never» comes last, because it hides the call even when it is asked for.
   *
   * «In your words» is read by the backend (`commandReason`) a moment after the typing stops: its words come back as
   * chips — what names this call, a negation, a number — with the rule it teaches, or why it teaches none.
   *
   * Keyboard: arrows pick a reason, Tab reaches its field and Save, `Ctrl/Cmd+Enter` saves, Esc closes.
   */
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import { commandReason, type CommandCandidate, type CommandReasonReading, type CommandRuleLine, type CommandWord } from '$lib/ipc/bennu/commands';
  import RuleSave from './RuleSave.svelte';
  import WordChip from './WordChip.svelte';
  import { onlyRule, rejectOptions, splitLabel, type OnlyScope, type RejectReason } from './why-model';

  let { root, candidate, command, reading, onSaved, onClose }: {
    root: string;
    candidate: CommandCandidate;
    command: string;
    reading: CommandWord[];
    onSaved: (line: CommandRuleLine) => void;
    onClose: () => void;
  } = $props();

  const options = $derived(rejectOptions(reading, candidate.label));
  const parts = $derived(splitLabel(candidate.label));
  let reason = $state<RejectReason>('only');
  let word = $state('');
  let scope = $state<OnlyScope>('type');
  let text = $state('');
  let read = $state<CommandReasonReading | null>(null);
  let readingBusy = $state(false);
  let saver = $state<ReturnType<typeof RuleSave> | null>(null);
  let box = $state<HTMLDivElement | null>(null);

  $effect(() => { requestAnimationFrame(() => box?.querySelector<HTMLInputElement>('input[type=radio]:checked')?.focus()); });

  // The reason is read ~300 ms after the last key; an answer to older text is dropped.
  let seq = 0;
  $effect(() => {
    const t = text.trim();
    if (!t) { read = null; readingBusy = false; return; }
    const mine = ++seq;
    readingBusy = true;
    const timer = setTimeout(async () => {
      try {
        const r = await commandReason(root, candidate.label, candidate.code, command, t);
        if (mine === seq) read = r;
      } catch (e) {
        if (mine === seq) read = { words: [], rule: null, explain: String(e) };
      } finally {
        if (mine === seq) readingBusy = false;
      }
    }, 300);
    return () => clearTimeout(timer);
  });

  const rule = $derived.by(() => {
    if (reason === 'only') return onlyRule(candidate.label, scope, word);
    if (reason === 'words') return read?.rule ?? null;
    return options.find((o) => o.id === reason)?.rule ?? null;
  });
  const empty = $derived(
    reason === 'only' ? 'Say which word the command must have.'
      : reason === 'words' ? (read ? `No rule: ${read.explain}` : 'Say why, the way you would say it.')
        : 'Nothing to save.',
  );

  function onKeydown(e: KeyboardEvent) {
    // The radios' own arrows: the candidates' list must not take them for a walk between cards.
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') e.stopPropagation();
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onClose(); }
    else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); e.stopPropagation(); void saver?.save(); }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="not" bind:this={box} onkeydown={onKeydown} role="group" aria-label={`Not ${candidate.label}, because…`}>
  <p class="head">Not <code>{candidate.label}</code>, because…</p>
  <RadioGroup bind:value={reason} appearance="radio" direction="vertical" size="sm"
              options={options.map((o) => ({ value: o.id, label: o.label, description: o.hint }))} />

  {#if reason === 'only'}
    <div class="extra row">
      <Input bind:value={word} size="sm" placeholder="archiviate" ariaLabel="The word the command must say" />
      {#if parts.method}
        <RadioGroup bind:value={scope} size="sm" nowrap
                    options={[{ value: 'type', label: `all of ${parts.type}` }, { value: 'method', label: `only .${parts.method}` }]} />
      {/if}
    </div>
  {:else if reason === 'words'}
    <div class="extra">
      <Input bind:value={text} size="sm" block placeholder="non ho chiesto le archiviate" ariaLabel="Why, in your words" />
      {#if readingBusy}
        <div class="readout"><Spinner size="sm" /> <span class="explain">Reading…</span></div>
      {:else if read}
        <div class="readout">
          {#if read.words.length}
            <div class="chips">{#each read.words as w, i (i)}<WordChip word={w} />{/each}</div>
          {/if}
          <p class="explain">{read.explain}</p>
        </div>
      {/if}
    </div>
  {/if}

  <RuleSave bind:this={saver} {root} {rule} {empty} {onSaved} onCancel={onClose} />
</div>

<style>
  .not { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-elevated); }
  .head { margin: 0; font-size: var(--font-size-sm); font-weight: 600; color: var(--text-primary); }
  .head code { font-family: var(--font-code); font-weight: 600; }
  .extra { padding-left: 24px; display: flex; flex-direction: column; gap: 8px; }
  .extra.row { flex-direction: row; align-items: center; gap: 10px; }
  .readout { display: flex; flex-direction: column; gap: 6px; padding: 8px 10px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-base); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .explain { margin: 0; font-size: var(--font-size-xs); color: var(--text-secondary); }
</style>
