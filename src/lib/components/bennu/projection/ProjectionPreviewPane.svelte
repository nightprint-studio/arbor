<script lang="ts">
  /**
   * Column 3 — what gets written: the Java (every file, or the nested type), the repository declaration
   * that hands it back, and the query as it will read. For "Check existing" it is the fixes, as the text
   * they change.
   */
  import Tabs from '$lib/components/shared/ui/Tabs.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import { languageForPath } from '../languages';
  import { fixesDiff } from './projection-model';
  import type { ProjectionDraft } from './projection-draft.svelte';

  let { draft }: { draft: ProjectionDraft } = $props();

  /** Module singletons — a fresh descriptor per render would remount the editor. */
  const javaLang = languageForPath('Preview.java');
  const sqlLang = languageForPath('preview.sql');
  const diffLang = languageForPath('preview.txt');

  let tab = $state<'java' | 'repo' | 'query'>('java');
  const plan = $derived(draft.plan);
  const auditing = $derived(draft.source === 'audit');

  const tabs = [
    { id: 'java', label: 'Java' },
    { id: 'repo', label: 'Repository' },
    { id: 'query', label: 'Query' },
  ];
  const code = $derived.by(() => {
    if (auditing) return draft.fixes.length ? fixesDiff(draft.auditSourceText, draft.fixes) : '';
    if (!plan) return '';
    return tab === 'java' ? plan.java : tab === 'repo' ? plan.repository : plan.query;
  });
  const language = $derived(auditing ? diffLang : tab === 'query' ? sqlLang : javaLang);

  const tail = (path: string) => path.split(/[\\/]/).slice(-3).join('/');
  /** Where the shown text lands, and whether that is a new file or an edit. */
  const detail = $derived.by((): { label: string; tone: 'success' | 'warning' | 'info' } | null => {
    if (auditing) return draft.repositoryFile ? { label: `${tail(draft.repositoryFile)}`, tone: 'warning' } : null;
    if (!plan) return null;
    if (tab === 'java') {
      if (plan.files.length) return { label: `…/${tail(plan.files[0].path)}`, tone: 'success' };
      if (plan.insertion) return { label: tail(plan.insertion.file), tone: 'warning' };
    }
    if (tab === 'repo') return { label: draft.repository?.simple ?? 'a repository', tone: 'info' };
    return { label: draft.analysis ? (draft.analysis.native ? 'native' : 'JPQL') : 'derived', tone: 'info' };
  });
</script>

<section class="pv" aria-label="What gets written">
  <PaneHeader title="3 · What gets written" />
  <div class="pv-head">
    {#if auditing}
      <Tabs items={[{ id: 'fixes', label: 'Suggested fixes' }]} value="fixes" size="sm" />
    {:else}
      <Tabs items={tabs} value={tab} size="sm" onSelect={(id) => (tab = id as typeof tab)} />
    {/if}
    {#if detail}<span class="pv-detail"><span class="pv-file">{detail.label}</span><Badge variant="tone" size="sm" tone={detail.tone} label={detail.tone === 'success' ? 'new' : detail.tone === 'warning' ? 'edit' : 'info'} /></span>{/if}
  </div>
  {#if !code}
    <EmptyState message={auditing ? 'Nothing to fix' : 'Fill the form and the generated code appears here.'} description={auditing ? 'The mapping is consistent.' : undefined} />
  {:else}
    <div class="pv-code">
      <CodeEditor value={code} {language} readOnly wrap />
    </div>
  {/if}
</section>

<style>
  .pv { display: flex; flex-direction: column; min-width: 0; min-height: 0; overflow: hidden; }
  .pv-head { display: flex; align-items: center; gap: 10px; padding: 6px 10px 4px; flex: none; }
  .pv-detail { margin-left: auto; display: inline-flex; align-items: center; gap: 6px; min-width: 0; }
  .pv-file { font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  /* `min-width: 0` all the way down: one long generated line must not widen the column. */
  .pv-code { flex: 1; min-width: 0; min-height: 0; display: flex; overflow: hidden; padding: 0 6px 6px; }
  .pv-code > :global(.code-editor) { flex: 1; min-width: 0; min-height: 0; }
  .pv-code :global(.cm-editor) { height: 100%; min-width: 0; max-width: 100%; }
  .pv-code :global(.cm-scroller) { overflow-x: auto; }
</style>
