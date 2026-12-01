<script lang="ts">
  /**
   * Create projection — an interface, a record or a class over the columns of a query or the fields of
   * an entity, written beside the repository that returns it.
   *
   * Three columns, read left to right: **where the columns come from**, **what it looks like**, **what
   * gets written**. The result is the backend's plan, refreshed as the draft changes; nothing is
   * written until the button, and then as one undoable edit per file.
   *
   * A mapping that already exists is checked here too ("Check existing"): the same comparison the
   * editor underlines, with the fixes spelled out before they are applied.
   */
  import { Layers } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import Kbd from '$lib/components/shared/internal/Kbd.svelte';
  import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
  import ProjectionSourcePane from './ProjectionSourcePane.svelte';
  import ProjectionShapePane from './ProjectionShapePane.svelte';
  import ProjectionAuditTable from './ProjectionAuditTable.svelte';
  import ProjectionPreviewPane from './ProjectionPreviewPane.svelte';
  import { createProjectionDraft } from './projection-draft.svelte';
  import { createLabel } from './projection-model';

  let { onClose }: { onClose: () => void } = $props();

  const draft = createProjectionDraft(bennuUiStore.jpaGenerateFile, bennuUiStore.jpaGenerateChecks ? 'audit' : null);

  const sub = $derived([draft.repository?.simple, draft.entity?.simple].filter(Boolean).join(' · '));
  const auditing = $derived(draft.source === 'audit');
  const primary = $derived(
    auditing
      ? draft.fixes.length ? `Apply ${draft.fixes.length} fix${draft.fixes.length === 1 ? '' : 'es'}` : 'Nothing to apply'
      : createLabel(draft.plan),
  );
  const summary = $derived(
    auditing
      ? draft.fixes.length ? 'Edits the query text — one undoable change' : 'The mapping is consistent'
      : (draft.plan?.summary ?? ''),
  );

  async function confirm() {
    if (draft.canApply && (await draft.apply())) onClose();
  }

  // The dialog opens while the project is read, with nothing to focus but the footer; once the form is
  // there, the caret goes to its first control — once, so a later reload never pulls it back.
  let pjEl = $state<HTMLElement | null>(null);
  let focusedForm = false;
  $effect(() => {
    if (focusedForm || draft.loading || !pjEl) return;
    const first = pjEl.querySelector<HTMLElement>(
      '[data-modal-autofocus], button:not([disabled]):not([tabindex="-1"]), input:not([disabled]):not([tabindex="-1"]), textarea:not([disabled])',
    );
    if (!first) return;
    focusedForm = true;
    first.focus();
  });
</script>

<!-- Ctrl+Enter through the Modal, which answers only while it is on top: the package chooser it opens
     keeps its own. -->
<Modal {onClose} width="min(1360px, 96vw)" height="min(820px, 94vh)" padBody={false} ariaLabel="Create projection" onSubmit={() => void confirm()}>
  {#snippet header()}
    <ModalHeader {onClose}>
      <span class="pj-crest"><Layers size={15} /></span>
      <span class="pj-heading">
        <span class="modal-title">Create projection</span>
        {#if sub}<span class="pj-sub">{sub}</span>{/if}
      </span>
    </ModalHeader>
  {/snippet}

  <div class="pj" bind:this={pjEl}>
    {#if draft.loadError}
      <Alert variant="error">{draft.loadError}</Alert>
    {:else if draft.loading}
      <div class="pj-wait"><Spinner size={16} /> <span>Reading the project…</span></div>
    {:else if !draft.form?.entities.length}
      <EmptyState message="No entities in this project" description="A projection reads an @Entity — there is none to read." />
    {:else}
      <div class="pj-cols">
        <ProjectionSourcePane {draft} />
        {#if auditing}<ProjectionAuditTable {draft} />{:else}<ProjectionShapePane {draft} />{/if}
        <ProjectionPreviewPane {draft} />
      </div>
    {/if}
  </div>

  {#snippet footer()}
    <ModalFooter>
      <span class="pj-summary" title={summary}>{summary}</span>
      <span class="pj-hints"><Kbd keys={['Ctrl', 'Enter']} /> confirm <Kbd keys={['Esc']} /> close</span>
      <Button variant="ghost" onclick={onClose}>Cancel</Button>
      <Button
        variant="primary"
        disabled={!draft.canApply}
        tooltip={{ content: auditing ? 'Apply the fixes' : 'Write the projection', shortcut: 'Ctrl+Enter' }}
        onclick={() => void confirm()}
      >
        {primary}
      </Button>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  .pj { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .pj-wait { display: flex; align-items: center; gap: 8px; padding: 24px; color: var(--text-muted); font-size: var(--font-size-sm); }
  .pj-cols {
    flex: 1; min-height: 0; display: grid;
    grid-template-columns: minmax(250px, 0.8fr) minmax(0, 1.55fr) minmax(0, 1.1fr);
  }
  /* A hairline between columns, not a gap: they are one surface read in three parts. */
  .pj-cols > :global(section + section) { border-left: 1px solid var(--border-subtle); }
  .pj-crest {
    width: 26px; height: 26px; flex-shrink: 0; display: grid; place-items: center;
    border-radius: var(--radius-sm); background: var(--accent-subtle, rgba(255, 255, 255, 0.06)); color: var(--accent-primary);
  }
  .pj-heading { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .pj-sub { font-size: var(--font-size-2xs); color: var(--text-muted); font-family: var(--font-code); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pj-summary { margin-right: auto; font-size: var(--font-size-xs); color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .pj-hints { display: inline-flex; align-items: center; gap: 6px; font-size: var(--font-size-2xs); color: var(--text-muted); }
</style>
