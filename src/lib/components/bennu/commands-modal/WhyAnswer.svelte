<script lang="ts">
  /**
   * The answer the command gave, always on top of Why: the call, how sure, by how much it beat the next, and the code.
   * Everything that explains it is folded below; this is what the reader came for.
   */
  import { ScanSearch } from 'lucide-svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import type { CommandCandidate } from '$lib/ipc/bennu/commands';
  import { javaLanguage } from '../java-lang';
  import { percent } from './reasoning-model';

  let { best, next, onInspect }: { best: CommandCandidate; next: CommandCandidate | null; onInspect: (method: string) => void } = $props();

  const tone = $derived(best.confidence >= 0.6 ? 'success' : best.confidence >= 0.35 ? 'warning' : 'neutral');
  const lead = $derived(next ? Math.round((best.confidence - next.confidence) * 100) : null);
</script>

<section class="answer" aria-label="The answer">
  <header class="head">
    <span class="t">Answer</span>
    <code class="label">{best.label}</code>
    <Badge variant="tone" size="sm" tone={best.written ? 'success' : 'neutral'} label={best.written ? 'written by the project' : 'declared only'} />
    <span class="spacer"></span>
    <Badge variant="tone" size="sm" {tone} label={percent(best.confidence)} tooltip="How sure Bennu is" />
  </header>
  {#if best.code}
    <div class="code"><CodeEditor value={best.code} language={javaLanguage} readOnly lineNumbers={false} /></div>
  {/if}
  <footer class="foot">
    <span>{lead === null ? 'the only candidate' : `${lead} points ahead of the next`}</span>
    <Button variant="link" size="xs" onclick={() => onInspect(best.label)} tooltip="Everything Bennu reads about this method">
      {#snippet iconStart()}<ScanSearch size={12} />{/snippet}
      Inspect {best.label}
    </Button>
  </footer>
</section>

<style>
  .answer {
    display: flex; flex-direction: column; gap: 8px; padding: 12px 14px;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-lg); background: var(--bg-elevated);
  }
  .head { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .t { font-size: var(--font-size-sm); font-weight: 600; color: var(--text-primary); }
  .label { font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-secondary); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .spacer { flex: 1; }
  .code {
    display: flex; flex-direction: column; max-height: 120px; overflow: hidden;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-input);
  }
  .code :global(.cm-editor) { flex: 1; min-height: 0; }
  .foot { display: flex; align-items: center; gap: 14px; font-size: var(--font-size-xs); color: var(--text-muted); }
</style>
