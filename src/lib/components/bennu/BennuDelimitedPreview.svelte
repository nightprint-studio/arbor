<script lang="ts">
  /**
   * A `.tsv` / `.csv`, as a table, beside its source.
   *
   * Read-only and live: it shows the **buffer**, not the file on disk, so a cell you just typed
   * appears here a moment later. Editing stays in the source pane — a grid that wrote back would
   * need a serializer that reproduces the file's quoting and line endings byte for byte, and a
   * viewer that quietly rewrote a delimiter is worse than one that never claimed to edit.
   *
   * Sorting and the per-column filters belong to the grid. They reorder what is *drawn*; the file
   * is never touched.
   *
   * Parsing is debounced and bounded (`DEFAULT_MAX_ROWS`): a keystroke in a 40 MB export must not
   * cost a parse of 40 MB, and a table that says "showing the first 5000 rows" is more useful
   * than one that makes the editor stutter.
   */
  import { onDestroy, untrack } from 'svelte';
  import { Code2, Maximize2, Minimize2, Plus, Trash2 } from 'lucide-svelte';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import DataGrid, { type DataGridColumn } from '$lib/components/shared/ui/DataGrid.svelte';
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import BennuFieldsModal, { type FieldSpec } from './BennuFieldsModal.svelte';
  import {
    delimiterForPath, delimiterName, parseDelimited, serializeRow, sniffDelimiter, type ParsedDelimited,
  } from '$lib/utils/delimited';
  import { spliceLines } from '$lib/utils/line-splice';

  let {
    path,
    text,
    loading = false,
    full = false,
    onToggleFull,
    onEdit,
    onClose,
  }: {
    path: string;
    /** The buffer's text — what you are looking at, not what is on disk. */
    text: string;
    /** The text is still being fetched (a file too large for the editor reads itself). */
    loading?: boolean;
    /** Shown as the whole tab rather than beside the source. */
    full?: boolean;
    /** Switch between beside-the-source and the whole tab. Absent when there is no source to go back to. */
    onToggleFull?: () => void;
    /**
     * Replace lines `from..=to` of the file with `text` (insert when `to === from - 1`, delete when
     * `text` is `null`). Resolves whether it was written. Absent makes the table read-only.
     */
    onEdit?: (from: number, to: number, text: string | null) => Promise<boolean>;
    /** Back to the source alone. */
    onClose?: () => void;
  } = $props();

  let headerRow = $state(true);

  // Parsed after the typing pauses; the previous table stays on screen meanwhile.
  let shownText = $state('');
  /** The source changed and the table has not caught up: its row spans are not trustworthy yet. */
  let outdated = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const next = text;
    clearTimeout(timer);
    // The first text is drawn at once — a panel that opens empty for 200 ms looks broken.
    if (!shownText) shownText = next;
    else if (next !== untrack(() => shownText)) {
      outdated = true;
      timer = setTimeout(() => { shownText = next; outdated = false; }, 200);
    }
  });
  onDestroy(() => clearTimeout(timer));

  const delimiter = $derived(delimiterForPath(path) ?? sniffDelimiter(shownText));
  const parsed = $derived<ParsedDelimited>(parseDelimited(shownText, delimiter));

  const NUMBER = /^[-+]?(\d+([.,]\d+)?|[.,]\d+)$/;
  /** A column is numeric when everything sampled in it is — alignment is information. */
  function isNumeric(rows: string[][], col: number): boolean {
    let seen = 0;
    for (const row of rows) {
      const cell = row[col]?.trim();
      if (!cell) continue;
      if (!NUMBER.test(cell)) return false;
      if (++seen >= 200) break;
    }
    return seen > 0;
  }

  const head = $derived(headerRow ? (parsed.rows[0] ?? []) : []);
  const body = $derived(headerRow ? parsed.rows.slice(1) : parsed.rows);

  const columns = $derived<DataGridColumn[]>(
    Array.from({ length: parsed.width }, (_, c) => ({
      id: String(c),
      label: head[c]?.trim() || `col ${c + 1}`,
      type: isNumeric(body, c) ? 'number' : 'text',
      width: 150,
    })),
  );
  // The grid is positional, so a short row is padded rather than left ragged.
  const rows = $derived(body.map((r) => (r.length === parsed.width ? r : [...r, ...Array(parsed.width - r.length).fill('')])));

  // ── Editing ──────────────────────────────────────────────────────────────
  //
  // A row is a known span of lines, so an edit rewrites THAT row and nothing else: the other rows
  // keep their quoting and spacing byte for byte. The host does the write (`onEdit`); the table then
  // applies the same splice to the text it is showing, so it is right at once and without a re-read.
  const canEdit = $derived(!!onEdit && !outdated && !loading);
  let selectedRow = $state<number | null>(null);
  type Dialog = { kind: 'cell'; row: number; col: number } | { kind: 'row'; row: number } | { kind: 'delete'; row: number } | null;
  let dialog = $state<Dialog>(null);

  /** The file row behind a grid row — the header, when there is one, is not in the grid. */
  const sourceIndex = (gridRow: number) => gridRow + (headerRow ? 1 : 0);

  async function write(from: number, to: number, replacement: string | null): Promise<void> {
    if (!onEdit || !(await onEdit(from, to, replacement))) throw new Error('not written');
    shownText = spliceLines(shownText, from, to, replacement);
  }

  async function saveCells(gridRow: number, changes: Map<number, string>) {
    const i = sourceIndex(gridRow);
    const span = parsed.spans[i];
    const cells = [...(parsed.rows[i] ?? [])];
    for (const [col, value] of changes) {
      while (cells.length <= col) cells.push('');
      cells[col] = value;
    }
    await write(span.from, span.to, serializeRow(cells, delimiter));
  }

  const cellFields = (row: number, col: number): FieldSpec[] => [
    { key: 'v', label: columns[col]?.label ?? `col ${col + 1}`, value: parsed.rows[sourceIndex(row)]?.[col] ?? '', multiline: true },
  ];
  /** Every cell of a row as a field — worth it for a table of a screenful of columns, not for 200. */
  const ROW_FORM_MAX = 30;
  const rowFields = (row: number): FieldSpec[] =>
    columns.map((c, i) => ({ key: String(i), label: c.label, value: parsed.rows[sourceIndex(row)]?.[i] ?? '' }));

  function openRow(row: number) {
    if (canEdit && parsed.width <= ROW_FORM_MAX) dialog = { kind: 'row', row };
  }

  async function addRow() {
    if (!canEdit) return;
    // Below the selected row; with none selected, at the end of what is shown (the file's end, unless cut).
    const at = selectedRow !== null ? parsed.spans[sourceIndex(selectedRow)] : parsed.spans.at(-1);
    const after = at ? at.to : 0;
    try {
      await write(after + 1, after, serializeRow(Array(parsed.width).fill(''), delimiter));
      selectedRow = selectedRow !== null ? selectedRow + 1 : Math.max(0, rows.length);
    } catch { /* the host has said why */ }
  }

  async function confirmDelete(row: number) {
    dialog = null;
    const span = parsed.spans[sourceIndex(row)];
    try {
      await write(span.from, span.to, null);
      selectedRow = null;
    } catch { /* the host has said why */ }
  }
</script>

<div class="dp">
  <PaneHeader title="Table">
    {#snippet end()}
      <Badge variant="tone" tone="neutral" size="sm" label={delimiterName(delimiter)} />
      <span class="dp-count">{rows.length} row{rows.length === 1 ? '' : 's'} × {parsed.width} col{parsed.width === 1 ? '' : 's'}</span>
      <Toggle size="sm" bind:checked={headerRow} label="Header row" />
      {#if onEdit}
        <IconButton tooltip="Add a row below the selected one" size={22} disabled={!canEdit || (parsed.truncatedRows && selectedRow === null)} onclick={() => void addRow()}>
          <Plus size={13} />
        </IconButton>
        <IconButton tooltip="Delete the selected row" size={22} disabled={!canEdit || selectedRow === null} onclick={() => selectedRow !== null && (dialog = { kind: 'delete', row: selectedRow })}>
          <Trash2 size={13} />
        </IconButton>
      {/if}
      {#if onToggleFull}
        <IconButton tooltip={full ? 'Show it beside the source' : 'Show only the table, as a full tab'} size={22} onclick={onToggleFull}>
          {#if full}<Minimize2 size={13} />{:else}<Maximize2 size={13} />{/if}
        </IconButton>
      {/if}
      {#if onClose}
        <IconButton tooltip="Show the source alone" size={22} onclick={onClose}>
          <Code2 size={13} />
        </IconButton>
      {/if}
    {/snippet}
  </PaneHeader>

  {#if parsed.truncatedRows || parsed.truncatedCols}
    <div class="dp-note">
      <Alert variant="info" compact
        text={parsed.truncatedRows
          ? 'Showing the beginning of the file — the table stops at the first rows.'
          : 'Some rows are wider than the table shows — the excess columns are left out.'} />
    </div>
  {/if}

  <div class="dp-grid">
    <DataGrid
      {columns}
      {rows}
      rowHeight={22}
      filterable
      bind:selectedRow
      editable={canEdit}
      onEditCell={(row, col) => { if (canEdit) dialog = { kind: 'cell', row, col }; }}
      onActivate={openRow}
      ariaLabel={`Table view of ${path}`}
      emptyMessage={loading ? 'Reading the file…' : 'This file has no rows.'}
    />
  </div>
</div>

{#if dialog?.kind === 'cell'}
  {@const d = dialog}
  <BennuFieldsModal title="Edit cell" fields={cellFields(d.row, d.col)} onSave={(v) => saveCells(d.row, new Map([[d.col, v.v]]))} onClose={() => (dialog = null)} />
{:else if dialog?.kind === 'row'}
  {@const d = dialog}
  <BennuFieldsModal title="Edit row" fields={rowFields(d.row)} width="640px"
    onSave={(v) => saveCells(d.row, new Map(Object.entries(v).map(([k, x]) => [Number(k), x])))} onClose={() => (dialog = null)} />
{:else if dialog?.kind === 'delete'}
  {@const d = dialog}
  <ConfirmModal title="Delete row" message="Delete the selected row from the file?"
    detail="Its lines are removed. Nothing else in the file changes." variant="danger" confirmLabel="Delete"
    onConfirm={() => void confirmDelete(d.row)} onCancel={() => (dialog = null)} />
{/if}

<style>
  .dp { flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--bg-base); }
  .dp-count { font-size: var(--font-size-2xs); color: var(--text-muted); white-space: nowrap; }
  .dp-note { padding: 6px 8px 2px; flex: none; }
  .dp-grid { flex: 1; min-height: 0; display: flex; flex-direction: column; }
</style>
