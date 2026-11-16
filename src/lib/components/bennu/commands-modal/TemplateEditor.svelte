<script lang="ts">
  /**
   * A template of the user's, editable: a new one, a copy of Bennu's (Customize), or one already saved.
   *
   * Tab walks id → where → words → keys → text → Save; `Ctrl/Cmd+S` saves from anywhere in the tab. Words and keys
   * are lists, one entry each (Enter adds, Backspace on the empty field removes the last). A key is `name=value`.
   */
  import { Save, Trash2, Undo2 } from 'lucide-svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import TokenListInput from '$lib/components/shared/ui/TokenListInput.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import { javaLanguage } from '../java-lang';
  import SourceBadge from './SourceBadge.svelte';
  import { draftProblem, formatKey, normaliseWord, parseKey, type TemplateDraft } from './commands-model';

  let {
    draft = $bindable(), root, saved, overrides, dirty, busy, onSave, onRemove, onRevert,
  }: {
    draft: TemplateDraft;
    root: string;
    /** It is already in a file (so it can be removed). */
    saved: boolean;
    /** It replaces one of Bennu's of the same id. */
    overrides: boolean;
    dirty: boolean;
    busy: boolean;
    onSave: () => void;
    onRemove: () => void;
    /** Drops the edits (a saved one goes back to its file, a new one or a copy is abandoned). */
    onRevert: () => void;
  } = $props();

  const problem = $derived(draftProblem(draft));
  const normaliseKey = (raw: string) => { const k = parseKey(raw); return k ? formatKey(k) : null; };
</script>

<div class="edit">
  <header class="head">
    {#if draft.idEditable}
      <Input bind:value={draft.id} size="sm" ariaLabel="Template id" placeholder="family.name" autofocus />
    {:else}
      <code class="id" use:tooltip={draft.id}>{draft.id}</code>
    {/if}
    {#if saved}<SourceBadge source={draft.scope} about={`Your template, in the ${draft.scope}'s templates.java`} />{/if}
    {#if overrides}<Badge variant="tone" size="sm" tone="warning" label="replaces Bennu's" tooltip="Bennu's template of the same id is not used while this one exists." />{/if}
    <span class="spacer"></span>
    {#if draft.scopeEditable}
      <RadioGroup
        value={root ? draft.scope : 'profile'}
        options={[{ value: 'project', label: 'Project', disabled: !root }, { value: 'profile', label: 'Profile' }]}
        size="sm"
        nowrap
        onchange={(v) => (draft.scope = v as 'project' | 'profile')}
      />
    {/if}
  </header>

  <div class="lists">
    <div class="field">
      <span class="label">Words</span>
      <TokenListInput
        values={draft.words}
        onchange={(next) => (draft.words = next)}
        normalise={normaliseWord}
        placeholder="Add a word the command can say…"
        emptyMessage="No words: reached by the command's meaning only."
        ariaLabel="Words"
      />
    </div>
    <div class="field">
      <span class="label">Keys</span>
      <TokenListInput
        values={draft.keys}
        onchange={(next) => (draft.keys = next)}
        normalise={normaliseKey}
        placeholder="name=value"
        emptyMessage="No keys."
        ariaLabel="Keys"
      />
    </div>
  </div>

  <div class="code">
    <CodeEditor value={draft.text} language={javaLanguage} oninput={(t) => (draft.text = t)} placeholder="Java, with ⦃name⦄ where Bennu fills in" />
  </div>

  <footer class="foot">
    {#if problem}<span class="problem">{problem}</span>{:else if dirty}<span class="hint">Unsaved changes</span>{/if}
    <span class="spacer"></span>
    {#if saved}
      <Button variant="ghost" size="sm" onclick={onRemove} tooltip="Remove it — Bennu's of this id, if any, is used again">
        {#snippet iconStart()}<Trash2 size={13} />{/snippet}
        Remove
      </Button>
    {/if}
    <Button variant="ghost" size="sm" disabled={saved && !dirty} onclick={onRevert}>
      {#snippet iconStart()}<Undo2 size={13} />{/snippet}
      {saved ? 'Revert' : 'Discard'}
    </Button>
    <Button variant="primary" size="sm" disabled={!!problem || !dirty || busy} loading={busy} onclick={onSave} tooltip={{ content: 'Save the template', shortcut: 'Ctrl+S' }}>
      {#snippet iconStart()}<Save size={13} />{/snippet}
      Save
    </Button>
  </footer>
</div>

<style>
  .edit { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .head { display: flex; align-items: center; gap: 8px; min-height: 28px; }
  .spacer { flex: 1; }
  .id { font-family: var(--font-code); font-size: var(--font-size-sm); font-weight: 600; color: var(--text-primary); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lists { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .field { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .label { font-size: var(--font-size-2xs); color: var(--text-muted); }
  .code {
    flex: 1; min-height: 120px; display: flex; flex-direction: column; overflow: hidden;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); background: var(--bg-base);
  }
  .code:focus-within { border-color: var(--accent); }
  .code :global(.cm-editor) { flex: 1; min-height: 0; }
  .foot { display: flex; align-items: center; gap: 6px; }
  .problem { font-size: var(--font-size-2xs); color: var(--warning); }
  .hint { font-size: var(--font-size-2xs); color: var(--text-muted); }
</style>
