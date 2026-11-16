<script lang="ts">
  /**
   * Correcting how one word of a command was read: it is singular, plural, it means something, or it means nothing.
   * Each choice is one rule sentence, shown before it is saved.
   *
   * Keyboard: the choices are a radio group (arrows), Tab reaches the meaning field and Save, `Ctrl/Cmd+Enter` saves,
   * Esc closes the panel — stopped here, so the window stays open.
   */
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import type { CommandRuleLine, CommandWord } from '$lib/ipc/bennu/commands';
  import RuleSave from './RuleSave.svelte';
  import { wordCaption, wordFixOptions, wordFixRule, type WordFix } from './why-model';

  let { root, word, onSaved, onClose }: {
    root: string;
    word: CommandWord;
    onSaved: (line: CommandRuleLine) => void;
    onClose: () => void;
  } = $props();

  const options = $derived(wordFixOptions(word));
  let fix = $state<WordFix>('means');
  let meaning = $state('');
  let saver = $state<ReturnType<typeof RuleSave> | null>(null);
  let box = $state<HTMLDivElement | null>(null);

  // A new word starts on its first choice that is not already how it reads.
  $effect(() => {
    const first = options.find((o) => !o.current);
    fix = first?.id ?? 'means';
    meaning = '';
    requestAnimationFrame(() => box?.querySelector<HTMLInputElement>('input[type=radio]:checked')?.focus());
  });

  const rule = $derived(wordFixRule(word.text, fix, meaning));

  function onKeydown(e: KeyboardEvent) {
    // The radios' own arrows: the candidates' list must not take them for a walk between cards.
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') e.stopPropagation();
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onClose(); }
    else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); e.stopPropagation(); void saver?.save(); }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="fix" bind:this={box} onkeydown={onKeydown} role="group" aria-label={`Correct the reading of ${word.text}`}>
  <p class="head"><code>{word.text}</code> <span>was read as {wordCaption(word)}</span></p>
  <RadioGroup bind:value={fix} appearance="radio" direction="vertical" size="sm"
              options={options.map((o) => ({ value: o.id, label: `«${word.text}» ${o.label}`, description: o.current ? 'already read so' : o.hint, disabled: o.current }))} />
  {#if fix === 'means'}
    <div class="meaning">
      <Input bind:value={meaning} size="sm" block placeholder="Order, OrderState.DRAFT, find…" ariaLabel={`What ${word.text} means`} />
    </div>
  {/if}
  <RuleSave bind:this={saver} {root} {rule} empty="Say what it means." {onSaved} onCancel={onClose} />
</div>

<style>
  .fix { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-elevated); }
  .head { margin: 0; font-size: var(--font-size-xs); color: var(--text-muted); }
  .head code { font-family: var(--font-code); font-size: var(--font-size-sm); color: var(--text-primary); font-weight: 600; }
  .meaning { padding-left: 24px; max-width: 420px; }
</style>
