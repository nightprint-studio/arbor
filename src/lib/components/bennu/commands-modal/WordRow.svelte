<script lang="ts">
  /**
   * One word of the Words tab: the word, its meaning, where it comes from, and what that source allows.
   *
   * The row itself is the focus stop (↑/↓ move between rows, from the list's `listNav`): Enter edits the meaning of
   * a word of the user's, Delete forgets it. In the meaning field Enter saves and Esc gives up — stopped here, so it
   * does not close the window.
   */
  import { Pencil, Trash2, Check } from 'lucide-svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import type { CommandWordRow } from '$lib/ipc/bennu/commands';
  import SourceBadge from './SourceBadge.svelte';
  import { wordAbilities } from './commands-model';

  let {
    row, editing, onEdit, onCancelEdit, onSave, onForget,
  }: {
    row: CommandWordRow;
    editing: boolean;
    onEdit: () => void;
    onCancelEdit: () => void;
    onSave: (meaning: string) => void;
    onForget: () => void;
  } = $props();

  const can = $derived(wordAbilities(row.source));
  let draft = $state('');
  let rowEl = $state<HTMLDivElement | null>(null);

  $effect(() => { if (editing) draft = row.meaning; });

  function onRowKey(e: KeyboardEvent) {
    if (editing || e.target !== rowEl) return;
    if (e.key === 'Enter' && can.edit) { e.preventDefault(); onEdit(); }
    else if ((e.key === 'Delete' || e.key === 'Backspace') && can.forget) { e.preventDefault(); onForget(); }
  }

  function onFieldKey(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onCancelEdit(); rowEl?.focus(); }
    else if (e.key === 'Enter') { e.preventDefault(); if (draft.trim()) onSave(draft.trim()); rowEl?.focus(); }
  }
</script>

<!-- The row is the focus stop of a list walked with the arrows, and it holds its own buttons — so it cannot be a
     button itself, and no interactive role fits a container of controls. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  bind:this={rowEl}
  class="row"
  class:editing
  data-list-item
  tabindex="0"
  role="group"
  aria-label={`${row.word} means ${row.meaning}`}
  onkeydown={onRowKey}
>
  <code class="word" use:tooltip={row.word}>{row.word}</code>
  {#if editing}
    <Input bind:value={draft} size="sm" block ariaLabel={`Meaning of ${row.word}`} autofocus onkeydown={onFieldKey} />
  {:else}
    <span class="meaning" use:tooltip={row.meaning}>{row.meaning}</span>
  {/if}
  <SourceBadge source={row.source} />
  <span class="actions">
    {#if editing}
      <IconButton tooltip={{ content: 'Save', shortcut: 'Enter' }} size={24} variant="accent" onclick={() => draft.trim() && onSave(draft.trim())}>
        <Check size={13} />
      </IconButton>
    {:else if can.edit}
      <IconButton tooltip={{ content: 'Edit the meaning', shortcut: 'Enter' }} size={24} onclick={onEdit}><Pencil size={13} /></IconButton>
    {/if}
    {#if can.forget && !editing}
      <IconButton tooltip={{ content: 'Forget this word', shortcut: 'Delete' }} size={24} variant="danger" onclick={onForget}><Trash2 size={13} /></IconButton>
    {/if}
  </span>
</div>

<style>
  .row {
    display: grid; grid-template-columns: minmax(120px, 200px) 1fr auto 60px; gap: 10px; align-items: center;
    padding: 2px 10px; min-height: 30px; border-radius: var(--radius-sm, 4px); outline: none;
  }
  .row:hover { background: var(--bg-hover); }
  .row:focus-visible, .row.editing { background: var(--bg-selected, var(--bg-hover)); box-shadow: inset 2px 0 0 var(--accent); }
  .word { font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meaning { font-size: var(--font-size-xs); color: var(--text-secondary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .actions { display: flex; gap: 2px; justify-content: flex-end; opacity: 0; }
  .row:hover .actions, .row:focus-within .actions, .row.editing .actions { opacity: 1; }
</style>
