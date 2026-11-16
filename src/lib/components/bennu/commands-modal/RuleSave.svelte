<script lang="ts">
  /**
   * The last line of every correction in Why: the rule sentence it saves, where it goes (the project's rules or the
   * profile's), and Save. Saving is `commandRuleAdd`, which answers with what the line was read as — or rejects a line
   * that is not a rule, and that refusal is shown here rather than lost in a toast.
   *
   * With no rule there is nothing to save: `empty` says why, and Save stays off.
   */
  import Button from '$lib/components/shared/ui/Button.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import { commandRuleAdd, type CommandRuleLine } from '$lib/ipc/bennu/commands';

  let {
    root, rule, empty = 'Nothing to save yet.', onSaved, onCancel,
  }: {
    root: string;
    rule: string | null;
    empty?: string;
    onSaved: (line: CommandRuleLine) => void;
    onCancel: () => void;
  } = $props();

  let scope = $state<'project' | 'profile'>('project');
  const effective = $derived(root ? scope : 'profile');
  let busy = $state(false);
  let refused = $state<string | null>(null);

  $effect(() => { void rule; refused = null; });

  export async function save() {
    if (!rule || busy) return;
    busy = true;
    try {
      const line = await commandRuleAdd(root, effective === 'project', rule);
      onSaved(line);
    } catch (e) {
      refused = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="save">
  {#if rule}
    <span class="k">Adds to</span>
    <RadioGroup bind:value={scope} size="sm" nowrap disabled={!root}
                options={[{ value: 'project', label: 'Project rules', disabled: !root }, { value: 'profile', label: 'Profile rules' }]} />
    <code class="rule">{rule}</code>
  {:else}
    <span class="none">{empty}</span>
  {/if}
  <span class="spacer"></span>
  <Button variant="ghost" size="sm" onclick={onCancel} tooltip={{ content: 'Close', shortcut: 'Esc' }}>Cancel</Button>
  <Button variant="primary" size="sm" disabled={!rule || busy} loading={busy} onclick={save} tooltip={{ content: 'Save the rule', shortcut: 'Ctrl+Enter' }}>Save rule</Button>
</div>
{#if refused}<p class="refused">Not saved: {refused}</p>{/if}

<style>
  .save {
    display: flex; align-items: center; gap: 10px; flex-wrap: wrap; padding: 8px 10px;
    border: 1px dashed var(--border); border-radius: var(--radius-md); background: var(--bg-input);
  }
  .k { font-size: var(--font-size-xs); color: var(--text-muted); }
  .rule { font-family: var(--font-code); font-size: var(--font-size-sm); color: var(--text-primary); min-width: 0; overflow-wrap: anywhere; }
  .none { font-size: var(--font-size-xs); color: var(--text-muted); }
  .spacer { flex: 1; }
  .refused { margin: 4px 2px 0; font-size: var(--font-size-xs); color: var(--error); }
</style>
