<script lang="ts">
  /**
   * Column 2 of "Check existing": the comparison of the picked method's query with the projection it
   * returns — every getter, the column it reads, and a verdict — then what else is worth knowing.
   */
  import { Wrench } from 'lucide-svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import type { JpaAuditRow } from '$lib/ipc/bennu/jpa';
  import type { ProjectionDraft } from './projection-draft.svelte';

  let { draft }: { draft: ProjectionDraft } = $props();

  const audit = $derived(draft.audits?.find((a) => a.method === draft.auditPick) ?? null);
  const tone = (r: JpaAuditRow) => (r.level === 'warning' ? 'warning' : r.level === 'info' ? 'info' : 'success');
  const verdict = (r: JpaAuditRow) => (r.level === 'ok' ? 'ok' : r.level === 'warning' ? 'fix' : 'note');
  const problems = $derived(audit?.rows.filter((r) => r.level === 'warning').length ?? 0);
</script>

<section class="at" aria-label="The comparison">
  <PaneHeader title="2 · The comparison" />
  <div class="at-body">
    {#if !audit}
      <EmptyState message="Pick a method on the left" description="Each one is compared with the projection it returns." />
    {:else}
      <div class="at-title">
        <b class="at-mono">{audit.method}()</b><span class="at-arrow">→</span><b class="at-mono">{audit.projection}</b>
        <Badge variant="tone" size="sm" tone={audit.native ? 'warning' : 'info'} label={audit.native ? 'native' : 'JPQL'} />
        <Badge variant="tone" size="sm" tone={problems ? 'warning' : 'success'} label={problems ? `${problems} to fix` : 'all lined up'} />
      </div>
      <div class="at-table" role="table">
        <div class="at-row at-head" role="row"><span>Getter</span><span>Query column</span><span>Type</span><span>Verdict</span></div>
        {#each audit.rows as r, i (audit.method + i)}
          <div class="at-row" class:at-ok={r.level === 'ok'} role="row">
            <span class="at-mono">{r.getter ? `${r.getter}()` : '—'}</span>
            <span class="at-mono">{r.column || '—'}</span>
            <span class="at-mono">{r.getter_type || r.column_type || '—'}{r.getter_type && r.column_type && r.getter_type !== r.column_type ? ` / ${r.column_type}` : ''}</span>
            <span class="at-verdict">
              <Badge variant="tone" size="sm" tone={tone(r)} label={verdict(r)} />
              <span class="at-msg">{r.message}</span>
              {#if r.fix}<span class="at-fix"><Wrench size={11} /> {r.fix.label}</span>{/if}
            </span>
          </div>
        {/each}
      </div>
      {#if audit.native}
        <p class="at-note">
          Native result: matching is by the name the <b>driver</b> returns. PostgreSQL folds an unquoted alias to lower case (Oracle
          and H2 to upper), so <b>as createdAt</b> arrives as <b>createdat</b>. Quote the alias, or use snake_case names.
        </p>
      {:else}
        <p class="at-note">JPQL aliases keep their spelling; matching is exact.</p>
      {/if}
    {/if}
  </div>
</section>

<style>
  .at { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .at-body { flex: 1; min-height: 0; overflow: auto; padding: 10px 12px 14px; display: flex; flex-direction: column; gap: 10px; }
  .at-title { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .at-arrow { color: var(--text-muted); }
  .at-mono { font-family: var(--font-code); font-size: var(--font-size-xs); }
  .at-table { border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-base); overflow-x: auto; }
  .at-row { display: grid; grid-template-columns: minmax(90px, 1fr) minmax(90px, 1fr) minmax(80px, 0.9fr) minmax(180px, 2fr); gap: 8px; padding: 6px 10px; border-bottom: 1px solid var(--border-subtle); min-width: 560px; align-items: start; }
  .at-row:last-child { border-bottom: 0; }
  .at-head { font-size: var(--font-size-2xs); color: var(--text-faint); text-transform: uppercase; letter-spacing: 0.05em; }
  .at-ok { opacity: 0.6; }
  .at-verdict { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px; font-size: var(--font-size-xs); }
  .at-msg { color: var(--text-secondary); }
  .at-fix { display: inline-flex; align-items: center; gap: 4px; color: var(--accent-primary); font-size: var(--font-size-2xs); flex-basis: 100%; }
  .at-note { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); line-height: 1.5; }
</style>
