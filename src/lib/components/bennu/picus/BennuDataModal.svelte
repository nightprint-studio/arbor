<script lang="ts">
  /**
   * The rows a short command asked for in words (`? clienti di Milano`): the SQL Picus read it as, and the first rows
   * of its result. Read-only; Picus is where a result is worked on.
   *
   * Keyboard: the grid takes ↑↓ once focused (Tab), Esc closes.
   */
  import { Database } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import CodePreview from '$lib/components/shared/ui/CodePreview.svelte';
  import DataGrid, { type DataGridColumn } from '$lib/components/shared/ui/DataGrid.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import { bennuDataAskStore as data } from '$lib/stores/bennu/data-ask.svelte';
  import { languageForPath } from '../languages';

  let { onClose }: { onClose: () => void } = $props();

  const columns = $derived<DataGridColumn[]>(data.columns.map((c, i) => ({ id: String(i), label: c.name, hint: c.type })));
  const shown = $derived(data.total !== null && data.total > data.rows.length ? `${data.rows.length} of ${data.total}` : String(data.rows.length));
</script>

<Modal {onClose} width="900px" height="min(640px, 88vh)" padBody={false} ariaLabel="Data from the database">
  {#snippet header()}
    <ModalHeader onClose={onClose}>
      <Database size={14} />
      <span class="modal-title">{data.question}</span>
      {#if data.columns.length > 0}
        <Badge label={`${shown} rows`} size="sm" />
      {/if}
    </ModalHeader>
  {/snippet}

  <div class="body">
    {#if data.sql}
      <CodePreview text={data.sql} language={languageForPath('query.sql')} />
    {/if}
    {#if data.error}
      <Alert variant="error" text={data.error} />
    {:else if data.loading}
      <div class="center"><Spinner size={16} /></div>
    {:else if data.columns.length === 0}
      <EmptyState message="No rows" />
    {:else}
      <div class="grid">
        <DataGrid {columns} rows={data.rows} showRowNumbers sortable resizable />
      </div>
    {/if}
  </div>
</Modal>

<style>
  .body { display: flex; flex-direction: column; gap: 8px; height: 100%; padding: 8px; min-height: 0; }
  .grid { flex: 1; min-height: 0; }
  .center { display: flex; justify-content: center; padding: 32px 0; }
</style>
