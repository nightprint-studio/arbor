<script lang="ts">
  /**
   * The diff of a `.tsv` / `.csv`, drawn as a table.
   *
   * A line diff of a table answers "which lines changed" and leaves the reader to count tabs to
   * find out *which cell*. Here every hunk line is split into its cells, and where a removed line
   * is followed by an added one (the usual shape of "one value was edited") the two are paired and
   * only the cells that differ are marked — so a change in column 14 of a 30-column row is the one
   * coloured cell and not two walls of text.
   *
   * It is built from the hunks alone — no second read of either version — so it shows exactly
   * what the text view shows, in the same order, with the same context. It is a **view**: nothing
   * here stages, selects or copies lines (the text view keeps those), which is why the host offers
   * the switch back.
   *
   * Capped at `MAX_LINES`: a newly added 200k-row export is a table nobody reads here, and
   * drawing it would stall the panel (see the "never freeze the UI" rule).
   */
  import type { DiffFile, LineKind } from '$lib/types/corvus/git';
  import {
    delimiterForPath, delimiterName, sniffDelimiter, splitDelimitedLine, type Delimiter,
  } from '$lib/utils/delimited';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';

  let { file }: { file: DiffFile } = $props();

  const MAX_LINES = 2000;

  interface Row {
    kind: LineKind;
    cells: string[];
    /** Columns whose value differs from the line this one was paired with. */
    changed: Set<number>;
    lineno?: number;
  }
  interface Block { header: string; rows: Row[] }

  /** The delimiter: the extension's, else the most common winner over the first lines. */
  function chooseDelimiter(f: DiffFile): Delimiter {
    const fixed = delimiterForPath(f.path);
    if (fixed) return fixed;
    const votes = new Map<Delimiter, number>();
    let seen = 0;
    for (const hunk of f.hunks) {
      for (const line of hunk.lines) {
        const d = sniffDelimiter(line.content);
        votes.set(d, (votes.get(d) ?? 0) + 1);
        if (++seen >= 20) break;
      }
      if (seen >= 20) break;
    }
    return [...votes.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? ',';
  }

  const delimiter = $derived(chooseDelimiter(file));

  const built = $derived.by(() => {
    const blocks: Block[] = [];
    let width = 0;
    let used = 0;
    let capped = false;
    for (const hunk of file.hunks) {
      const rows: Row[] = [];
      let pendingRemoved: Row[] = [];
      let paired = 0;
      for (const line of hunk.lines) {
        if (used >= MAX_LINES) { capped = true; break; }
        used++;
        const cells = splitDelimitedLine(line.content, delimiter);
        width = Math.max(width, cells.length);
        const row: Row = {
          kind: line.kind, cells, changed: new Set(),
          lineno: line.kind === 'removed' ? line.old_lineno : line.new_lineno,
        };
        rows.push(row);
        if (line.kind === 'removed') {
          // A new run of removals after a run of additions starts a new pairing.
          if (paired > 0) { pendingRemoved = []; paired = 0; }
          pendingRemoved.push(row);
        } else if (line.kind === 'added' && paired < pendingRemoved.length) {
          const before = pendingRemoved[paired++];
          const n = Math.max(before.cells.length, cells.length);
          for (let c = 0; c < n; c++) {
            if ((before.cells[c] ?? '') !== (cells[c] ?? '')) { before.changed.add(c); row.changed.add(c); }
          }
        } else if (line.kind === 'context') {
          pendingRemoved = []; paired = 0;
        }
      }
      blocks.push({ header: hunk.header, rows });
      if (capped) break;
    }
    return { blocks, width, capped };
  });

  const SIGN: Record<LineKind, string> = { added: '+', removed: '−', context: '' };
</script>

<div class="td">
  <div class="td-meta">
    <Badge variant="tone" tone="neutral" size="sm" label={`${delimiterName(delimiter)}-separated`} />
    {#if built.capped}
      <Alert variant="info" compact
        text={`Showing the first ${MAX_LINES} lines — switch to the text diff for the rest.`} />
    {/if}
  </div>

  <div class="td-scroll">
    <table class="td-grid">
      <thead>
        <tr>
          <th class="td-gut"></th>
          <th class="td-sign"></th>
          {#each Array(built.width) as _, c (c)}
            <th class="td-col">{c + 1}</th>
          {/each}
        </tr>
      </thead>
      {#each built.blocks as block, bi (block.header + bi)}
        <tbody>
          <tr class="td-hunk"><td colspan={built.width + 2}>{block.header}</td></tr>
          {#each block.rows as row, ri (ri)}
            <tr class="td-row td-{row.kind}">
              <td class="td-gut">{row.lineno ?? ''}</td>
              <td class="td-sign">{SIGN[row.kind]}</td>
              {#each Array(built.width) as _, c (c)}
                <td class="td-cell" class:td-changed={row.changed.has(c)}>{row.cells[c] ?? ''}</td>
              {/each}
            </tr>
          {/each}
        </tbody>
      {/each}
    </table>
  </div>
</div>

<style>
  .td { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .td-meta { display: flex; align-items: center; gap: 8px; flex: none; padding: 5px 8px; }
  .td-scroll { flex: 1; min-height: 0; overflow: auto; }
  .td-grid {
    border-collapse: separate; border-spacing: 0;
    font-family: var(--font-code, monospace); font-size: var(--font-size-xs);
  }
  .td-grid th, .td-grid td {
    padding: 1px 8px; white-space: pre; max-width: 360px;
    overflow: hidden; text-overflow: ellipsis;
    border-right: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
  }
  .td-grid thead th {
    position: sticky; top: 0; z-index: 2;
    background: var(--bg-elevated); color: var(--text-muted);
    font-weight: 600; text-align: center;
  }
  .td-gut, .td-sign {
    color: var(--text-disabled); text-align: right; user-select: none;
    background: var(--bg-elevated);
  }
  .td-sign { width: 14px; text-align: center; padding: 1px 4px; }
  .td-hunk td {
    background: var(--bg-elevated); color: var(--text-muted);
    font-size: var(--font-size-2xs); white-space: pre; max-width: none;
  }
  .td-added   { background: var(--diff-add-bg); }
  .td-removed { background: var(--diff-del-bg); }
  .td-added .td-sign   { color: var(--success); }
  .td-removed .td-sign { color: var(--danger, var(--error)); }
  /* The cell that actually differs: the row tint says "this line changed", this says where. */
  .td-added .td-changed   { background: var(--diff-add-bg-strong, rgba(95, 173, 86, 0.28)); font-weight: 600; }
  .td-removed .td-changed { background: var(--diff-del-bg-strong, rgba(199, 84, 80, 0.28)); font-weight: 600; }
</style>
