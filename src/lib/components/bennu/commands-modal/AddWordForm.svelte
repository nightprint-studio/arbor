<script lang="ts">
  /**
   * The inline form that adds a word of the user's: the word, what it means, and which glossary it goes in.
   *
   * Keyboard: the word field takes focus on opening; Enter in either field or Ctrl/Cmd+Enter anywhere adds it; Esc
   * closes the form without closing the window (it is stopped here).
   */
  import { Plus } from 'lucide-svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { commandWordSave } from '$lib/ipc/bennu/commands';
  import { normaliseWord } from './commands-model';

  let { root, onSaved, onCancel }: { root: string; onSaved: (word: string) => void; onCancel: () => void } = $props();

  let word = $state('');
  let meaning = $state('');
  // A word belongs to the project by default — that is the glossary the team shares — unless there is no project.
  let scope = $state<'project' | 'profile'>('project');
  let busy = $state(false);
  const effectiveScope = $derived(root ? scope : 'profile');

  const ready = $derived(!!normaliseWord(word) && meaning.trim().length > 0 && !busy);

  async function save() {
    const w = normaliseWord(word);
    if (!w || !meaning.trim() || busy) return;
    busy = true;
    try {
      await commandWordSave(root, effectiveScope === 'project', w, meaning.trim());
      onSaved(w);
      word = '';
      meaning = '';
    } catch (e) {
      toastStore.show(`Could not save the word: ${e}`, 'error');
    } finally {
      busy = false;
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onCancel(); return; }
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey || (e.target as HTMLElement).tagName === 'INPUT')) {
      e.preventDefault();
      void save();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="add" onkeydown={onKeydown}>
  <Input bind:value={word} size="sm" placeholder="Word (prot, sosp…)" ariaLabel="Word" autofocus />
  <span class="eq">=</span>
  <Input bind:value={meaning} size="sm" placeholder="What it means (protocollo; sospesa, suspended)" ariaLabel="Meaning" block />
  <RadioGroup
    value={effectiveScope}
    options={[
      { value: 'project', label: 'Project', disabled: !root },
      { value: 'profile', label: 'Profile' },
    ]}
    size="sm"
    nowrap
    onchange={(v) => (scope = v as 'project' | 'profile')}
  />
  <Button variant="primary" size="sm" disabled={!ready} onclick={save} tooltip={{ content: 'Add the word', shortcut: 'Enter' }}>
    {#snippet iconStart()}<Plus size={13} />{/snippet}
    Add
  </Button>
  <Button variant="ghost" size="sm" onclick={onCancel} tooltip={{ content: 'Close the form', shortcut: 'Esc' }}>Cancel</Button>
</div>

<style>
  .add {
    display: grid; grid-template-columns: 180px auto 1fr auto auto auto; gap: 8px; align-items: center;
    padding: 8px 10px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px);
    background: var(--bg-elevated);
  }
  .eq { color: var(--text-muted); font-family: var(--font-code); }
</style>
