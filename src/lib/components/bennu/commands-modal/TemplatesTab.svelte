<script lang="ts">
  /**
   * Templates — the Java text the commands write, the user's over Bennu's. The list on the left, the template on the
   * right (read-only for Bennu's, a form for the user's), and a box to try a command under both.
   *
   * «From your project» rows are the project's own calls as templates, read-only: loaded on first opening, shown with
   * their slots and values, a step away from Inspect and from the Try box.
   *
   * Keyboard: `Ctrl/Cmd+N` starts a new template (in the family of the one open), `Ctrl/Cmd+S` saves the one being
   * edited. Opening another template while one has unsaved edits asks first, with the shared confirmation.
   */
  import { Plus } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import {
    commandProjectTemplates, commandTemplateForget, commandTemplateSave, commandTemplates, type CommandProjectTemplate, type CommandTemplateRow,
  } from '$lib/ipc/bennu/commands';
  import ProjectTemplateView from './ProjectTemplateView.svelte';
  import TemplateList from './TemplateList.svelte';
  import TemplateView from './TemplateView.svelte';
  import TemplateEditor from './TemplateEditor.svelte';
  import TemplateTry from './TemplateTry.svelte';
  import { draftOf, freshTemplateId, parseKey, sameDraft, type TemplateDraft } from './commands-model';

  let { root, onWhy, onInspect }: {
    root: string;
    /** Opens the Why tab on a command typed in the Try box. */
    onWhy: (command: string) => void;
    /** Opens Inspect on a method (`Type.method`). */
    onInspect: (method: string) => void;
  } = $props();

  let mined = $state<CommandProjectTemplate[] | null>(null);
  let minedLoading = $state(false);
  let minedFailed = $state<string | null>(null);
  let tryBox = $state<ReturnType<typeof TemplateTry> | null>(null);

  async function loadMined() {
    if (minedLoading) return;
    minedLoading = true;
    try {
      mined = await commandProjectTemplates(root);
      minedFailed = null;
    } catch (e) {
      minedFailed = String(e);
    } finally {
      minedLoading = false;
    }
  }

  let rows = $state<CommandTemplateRow[] | null>(null);
  let failed = $state(false);
  let selectedId = $state<string | null>(null);
  /** What is being edited; `null` while a Bennu template is only being read. */
  let draft = $state<TemplateDraft | null>(null);
  /** The draft as it is in its file, to tell an edit; `null` for a new one or a copy, which are unsaved by nature. */
  let baseline = $state<TemplateDraft | null>(null);
  let busy = $state(false);
  /** A step that would drop unsaved edits, waiting for a yes. */
  let pending = $state<(() => void) | null>(null);
  let removing = $state(false);

  const selected = $derived(rows?.find((r) => r.id === selectedId) ?? null);
  const minedSelected = $derived(selectedId?.startsWith('mined:') ? mined?.[Number(selectedId.slice(6))] ?? null : null);
  const dirty = $derived(!!draft && (!baseline || !sameDraft(draft, baseline)));
  const defaultScope = $derived<'project' | 'profile'>(root ? 'project' : 'profile');

  async function load(keep: string | null = selectedId) {
    try {
      rows = await commandTemplates(root);
      failed = false;
      open(keep ?? rows[0]?.id ?? null);
    } catch {
      failed = true;
    }
  }
  $effect(() => { void root; void load(null); });

  /** Shows a template: a form for the user's, the read-only view for Bennu's. */
  function open(id: string | null) {
    selectedId = id;
    const row = rows?.find((r) => r.id === id);
    if (row && row.source !== 'bennu') {
      draft = draftOf(row, row.source, false);
      baseline = draftOf(row, row.source, false);
    } else {
      draft = null;
      baseline = null;
    }
  }

  /** Runs `step` now, or after a yes when it would drop unsaved edits. */
  function guard(step: () => void) {
    if (dirty) pending = step;
    else step();
  }

  function customize(row: CommandTemplateRow) {
    draft = draftOf(row, defaultScope, true);
    baseline = null;
  }

  function startNew() {
    guard(() => {
      const family = selected?.family ?? '';
      selectedId = null;
      draft = {
        id: freshTemplateId(family, rows?.map((r) => r.id) ?? []), words: [], keys: [], text: '',
        scope: defaultScope, idEditable: true, scopeEditable: true,
      };
      baseline = null;
    });
  }

  async function save() {
    if (!draft || busy || !dirty) return;
    const d = draft;
    busy = true;
    try {
      const keys = d.keys.map(parseKey).filter((k): k is [string, string] => !!k);
      await commandTemplateSave(root, d.scope === 'project', d.id.trim(), d.words, keys, d.text);
      toastStore.show(`Bennu: template ${d.id} saved`, 'success');
      await load(d.id.trim());
    } catch (e) {
      toastStore.show(`Could not save the template: ${e}`, 'error');
    } finally {
      busy = false;
    }
  }

  async function remove() {
    removing = false;
    if (!selected || selected.source === 'bennu') return;
    const row = selected;
    try {
      await commandTemplateForget(root, row.source === 'project', row.id);
      await load(row.overrides ? row.id : null);
    } catch (e) {
      toastStore.show(`Could not remove the template: ${e}`, 'error');
    }
  }

  function revert() {
    open(selectedId);
  }

  function onKeydown(e: KeyboardEvent) {
    const mod = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey;
    if (mod && e.key.toLowerCase() === 's') { e.preventDefault(); e.stopPropagation(); void save(); }
    else if (mod && e.key.toLowerCase() === 'n') { e.preventDefault(); e.stopPropagation(); startNew(); }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="templates" onkeydown={onKeydown}>
  {#if failed}
    <Alert variant="warning" title="Could not read the templates">The backend did not answer. Try again in a moment.</Alert>
  {:else if !rows}
    <EmptyState message="Reading…" compact />
  {:else}
    <div class="split">
      <div class="left">
        <TemplateList {rows} selected={selectedId} onOpen={(id) => guard(() => open(id))}
                      {mined} {minedLoading} {minedFailed} onLoadMined={loadMined} />
        <Button variant="secondary" size="sm" block onclick={startNew} tooltip={{ content: 'A template of your own', shortcut: 'Ctrl+N' }}>
          {#snippet iconStart()}<Plus size={13} />{/snippet}
          New template
        </Button>
      </div>
      <div class="right">
        {#if draft}
          <TemplateEditor
            bind:draft
            {root}
            saved={!!selected && selected.source !== 'bennu' && !draft.scopeEditable}
            overrides={draft.scopeEditable ? rows.some((r) => r.id === draft?.id && r.source === 'bennu') : !!selected?.overrides}
            {dirty}
            {busy}
            onSave={save}
            onRemove={() => (removing = true)}
            onRevert={revert}
          />
        {:else if minedSelected}
          <ProjectTemplateView {root} template={minedSelected} {onInspect} onTry={(c) => tryBox?.tryCommand(c)} />
        {:else if selected}
          <TemplateView row={selected} onCustomize={() => selected && customize(selected)} />
        {:else}
          <EmptyState message="No template open." description="Pick one on the left, or start a new one with Ctrl+N." />
        {/if}
      </div>
    </div>
    <TemplateTry bind:this={tryBox} {root} {onWhy} />
  {/if}
</div>

{#if pending}
  <ConfirmModal
    title="Discard the changes?"
    message="The template being edited has changes that are not saved."
    variant="warning"
    confirmLabel="Discard"
    onConfirm={() => { const step = pending; pending = null; draft = null; baseline = null; step?.(); }}
    onCancel={() => (pending = null)}
  />
{/if}

{#if removing && selected}
  <ConfirmModal
    title="Remove this template?"
    message={`«${selected.id}» is removed from the ${selected.source}'s templates.`}
    detail={selected.overrides ? "Bennu's template of the same id is used again." : 'Commands that reached it will no longer write it.'}
    variant="danger"
    confirmLabel="Remove"
    onConfirm={remove}
    onCancel={() => (removing = false)}
  />
{/if}

<style>
  .templates { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .split { flex: 1; min-height: 0; display: grid; grid-template-columns: 280px 1fr; gap: 10px; }
  .left { display: flex; flex-direction: column; gap: 6px; min-height: 0; border-right: 1px solid var(--border-subtle); padding-right: 10px; }
  .right { min-height: 0; min-width: 0; display: flex; flex-direction: column; }
</style>
