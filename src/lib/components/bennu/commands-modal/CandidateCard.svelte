<script lang="ts">
  /**
   * One call a command could be: its rank and confidence, whether the project writes it or it is only declared, and
   * the code. Its score taken apart opens on «Score». «It was this one» (Enter on a card that is not first) records the
   * preference and offers the rule that would say it outright; «Not this one…» opens the reasons, each a rule.
   */
  import { Check, ListPlus, X } from 'lucide-svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import type { CommandCandidate, CommandRuleLine, CommandWord } from '$lib/ipc/bennu/commands';
  import { javaLanguage } from '../java-lang';
  import ContributionBars from './ContributionBars.svelte';
  import NotThisOne from './NotThisOne.svelte';
  import { percent, type Preference } from './reasoning-model';

  let {
    root, candidate, rank, command, reading, preference, onPrefer, onAddRule, onRuleSaved,
  }: {
    root: string;
    candidate: CommandCandidate;
    /** 0 is the answer the command gave. */
    rank: number;
    command: string;
    reading: CommandWord[];
    preference: Preference | null;
    onPrefer: () => void;
    onAddRule: () => void;
    onRuleSaved: (line: CommandRuleLine) => void;
  } = $props();

  let el = $state<HTMLDivElement | null>(null);
  let scoreOpen = $state(false);
  let notOpen = $state(false);
  const tone = $derived(candidate.confidence >= 0.6 ? 'success' : candidate.confidence >= 0.35 ? 'warning' : 'neutral');

  function onKeydown(e: KeyboardEvent) {
    if (e.target !== el || e.key !== 'Enter' || rank === 0) return;
    e.preventDefault();
    onPrefer();
  }
</script>

<!-- The card is the focus stop of a list walked with the arrows and holds its own buttons, so it cannot be a button. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div bind:this={el} class="cand" class:first={rank === 0} data-list-item tabindex="0" role="group" aria-label={`${rank + 1}. ${candidate.label}`} onkeydown={onKeydown}>
  <header class="head">
    <span class="rank">{rank + 1}</span>
    <code class="label" use:tooltip={candidate.label}>{candidate.label}</code>
    {#if !candidate.written}<Badge variant="tone" size="sm" tone="neutral" label="declared only" tooltip="Known only from its declaration: the project never writes it" />{/if}
    <span class="spacer"></span>
    <Badge variant="tone" size="sm" {tone} label={percent(candidate.confidence)} tooltip="Its share of the confidence among the candidates" />
    <Button variant="ghost" size="xs" onclick={() => (scoreOpen = !scoreOpen)} tooltip="What each criterion added">{scoreOpen ? 'Hide score' : 'Score'}</Button>
    {#if rank > 0 && !preference}
      <Button variant="ghost" size="xs" onclick={onPrefer} tooltip={{ content: 'It was this one — learn from it', shortcut: 'Enter' }}>
        {#snippet iconStart()}<Check size={12} />{/snippet}
        It was this one
      </Button>
    {/if}
    <Button variant="ghost" size="xs" onclick={() => (notOpen = !notOpen)} tooltip="Say why it is not this one — as a rule">
      {#snippet iconStart()}<X size={12} />{/snippet}
      Not this one…
    </Button>
  </header>
  {#if candidate.code}
    <div class="code"><CodeEditor value={candidate.code} language={javaLanguage} readOnly lineNumbers={false} /></div>
  {/if}
  {#if scoreOpen}<ContributionBars {candidate} />{/if}
  {#if preference}
    <div class="pref">
      <span class="kept">Kept as a correction — {preference.agreement} of {preference.examples} agree with the learned weights.</span>
      {#if preference.rule}
        <div class="rule">
          <span>A rule would say it outright:</span>
          <code>{preference.rule}</code>
          <Button variant="secondary" size="sm" disabled={preference.added} onclick={onAddRule}>
            {#snippet iconStart()}<ListPlus size={13} />{/snippet}
            {preference.added ? 'Added' : 'Add to rules'}
          </Button>
        </div>
      {/if}
    </div>
  {/if}
  {#if notOpen}
    <NotThisOne {root} {candidate} {command} {reading}
                onSaved={(l) => { notOpen = false; onRuleSaved(l); }}
                onClose={() => { notOpen = false; el?.focus(); }} />
  {/if}
</div>

<style>
  .cand {
    display: flex; flex-direction: column; gap: 6px; padding: 8px 10px; outline: none;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-base);
  }
  .cand.first { border-color: color-mix(in srgb, var(--accent) 50%, var(--border-subtle)); }
  .cand:focus-visible { box-shadow: 0 0 0 1px var(--accent); }
  .head { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .rank {
    width: 18px; height: 18px; border-radius: 50%; display: inline-grid; place-items: center; flex-shrink: 0;
    background: var(--bg-elevated); font-size: var(--font-size-2xs); color: var(--text-secondary);
  }
  .first .rank { background: var(--accent); color: var(--text-on-accent); }
  .label {
    font-family: var(--font-code); font-size: var(--font-size-xs); font-weight: 600; color: var(--text-primary);
    min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .spacer { flex: 1; }
  .code {
    display: flex; flex-direction: column; max-height: 96px; overflow: hidden;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-input);
  }
  .code :global(.cm-editor) { flex: 1; min-height: 0; }
  .pref { display: flex; flex-direction: column; gap: 4px; padding-top: 6px; border-top: 1px dashed var(--border-subtle); }
  .kept { font-size: var(--font-size-2xs); color: var(--success); }
  .rule { display: flex; align-items: center; gap: 8px; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .rule code { font-family: var(--font-code); color: var(--text-primary); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
