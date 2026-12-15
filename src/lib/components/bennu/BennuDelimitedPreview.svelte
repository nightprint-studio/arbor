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
  import { onDestroy } from 'svelte';
  import { Code2, Maximize2, Minimize2 } from 'lucide-svelte';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import DataGrid, { type DataGridColumn } from '$lib/components/shared/ui/DataGrid.svelte';
  import {
    delimiterForPath, delimiterName, parseDelimited, sniffDelimiter, type ParsedDelimited,
  } from '$lib/utils/delimited';

  let {
    path,
    text,
    loading = false,
    full = false,
    onToggleFull,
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
    /** Back to the source alone. */
    onClose?: () => void;
  } = $props();

  let headerRow = $state(true);

  // Parsed after the typing pauses; the previous table stays on screen meanwhile.
  let shownText = $state('');
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const next = text;
    clearTimeout(timer);
    // The first text is drawn at once — a panel that opens empty for 200 ms looks broken.
    if (!shownText) shownText = next;
    else timer = setTimeout(() => (shownText = next), 200);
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
</script>

<div class="dp">
  <PaneHeader title="Table">
    {#snippet end()}
      <Badge variant="tone" tone="neutral" size="sm" label={delimiterName(delimiter)} />
      <span class="dp-count">{rows.length} row{rows.length === 1 ? '' : 's'} × {parsed.width} col{parsed.width === 1 ? '' : 's'}</span>
      <Toggle size="sm" bind:checked={headerRow} label="Header row" />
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
      ariaLabel={`Table view of ${path}`}
      emptyMessage={loading ? 'Reading the file…' : 'This file has no rows.'}
    />
  </div>
</div>

<style>
  .dp { flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--bg-base); }
  .dp-count { font-size: var(--font-size-2xs); color: var(--text-muted); white-space: nowrap; }
  .dp-note { padding: 6px 8px 2px; flex: none; }
  .dp-grid { flex: 1; min-height: 0; display: flex; flex-direction: column; }
</style>
