<script lang="ts">
  /**
   * BennuBulkEditModal — the preview of a change the short command asked for across the project (annotations added or
   * taken off, constructor injection, JUnit 5, a class moved to another package). Every edit is listed file by file
   * before anything is written; Ctrl+Enter applies them through `projectStore.applyEdits`, the write path that checks
   * each edit against the text it was planned on, then moves the file the change implies.
   */
  import { Layers } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import BennuRefactorPreview from './BennuRefactorPreview.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuBulkEditStore as s } from '$lib/stores/bennu/bulk-edit.svelte';

  let { onClose }: { onClose: () => void } = $props();

  let applying = $state(false);
  const canApply = $derived(!!s.preview && s.preview.total_edits > 0 && !s.preview.blocked && !applying && !s.planning);

  async function apply() {
    const p = s.preview;
    if (!p || !canApply) return;
    // The plan was made against the files on disk: an unsaved buffer is other text.
    const unsaved = p.files.map((f) => f.file).filter((f) => projectStore.isDirty(f));
    if (unsaved.length) {
      toastStore.show(`Save ${unsaved.map((f) => f.split('/').pop()).join(', ')} first — the change was planned on what is on disk`, 'warning');
      return;
    }
    applying = true;
    try {
      const failed = await projectStore.applyEdits(p.files.flatMap((f) => f.edits));
      // The file moves after the edits: they are addressed to its old path.
      if (!failed && p.file_rename) {
        const dir = p.file_rename.to.replace(/\/[^/]*$/, '');
        await projectStore.moveFile(p.file_rename.from, dir);
      }
      const summary = `${p.total_edits} edit(s) in ${p.files.length} file(s)`;
      toastStore.show(failed ? `${failed} file(s) could not be written · ${summary}` : `${s.title} · ${summary}`, failed ? 'error' : 'success');
      if (!failed) onClose();
    } catch (e) {
      toastStore.show(`The change could not be completed: ${e}`, 'error');
    } finally {
      applying = false;
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
      e.preventDefault();
      void apply();
    }
  }
</script>

<Modal {onClose} width="760px" height="620px" padBody={false} ariaLabel="Bulk edit">
  {#snippet header()}
    <ModalHeader {onClose}>
      <Layers size={14} />
      <span class="modal-title">{s.title}</span>
    </ModalHeader>
  {/snippet}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="body" onkeydown={onKeydown}>
    {#if s.error}
      <div class="err"><Alert variant="error" text={s.error} compact /></div>
    {/if}
    <BennuRefactorPreview
      preview={s.preview}
      planning={s.planning}
      valid={!s.error}
      invalidMessage="Nothing to plan."
      emptyMessage="Nothing in the project fits — no edits to make."
    />
  </div>

  {#snippet footer()}
    <ModalFooter align="end">
      <Button variant="secondary" size="sm" onclick={onClose}>Cancel</Button>
      <Button variant="primary" size="sm" onclick={apply} disabled={!canApply} tooltip={{ content: 'Apply every edit listed', shortcut: 'Ctrl+Enter' }}>
        {applying ? 'Applying…' : 'Apply'}
      </Button>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  .modal-title { font-size: var(--font-size-md); font-weight: 600; color: var(--text-primary); }
  .body { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .err { padding: 10px 14px 0; }
</style>
