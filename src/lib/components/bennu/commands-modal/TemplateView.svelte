<script lang="ts">
  /**
   * One of Bennu's templates, read-only: its id, family, words and keys, and the Java text in the editor's own
   * highlighting. Customize copies it into the project or the profile, where it replaces Bennu's.
   */
  import { Copy } from 'lucide-svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import type { CommandTemplateRow } from '$lib/ipc/bennu/commands';
  import { javaLanguage } from '../java-lang';
  import SourceBadge from './SourceBadge.svelte';
  import { formatKey } from './commands-model';

  let { row, onCustomize }: { row: CommandTemplateRow; onCustomize: () => void } = $props();
</script>

<div class="view">
  <header class="head">
    <code class="id" use:tooltip={row.id}>{row.id}</code>
    <SourceBadge source={row.source} about="One of Bennu's templates — read-only. Customize makes a copy of your own that replaces it." />
    <span class="spacer"></span>
    <Button variant="secondary" size="sm" onclick={onCustomize} tooltip="Copy it into the project or the profile, editable">
      {#snippet iconStart()}<Copy size={13} />{/snippet}
      Customize
    </Button>
  </header>
  <dl class="meta">
    <dt>Family</dt>
    <dd>{#if row.family}<code>{row.family}</code>{:else}<span class="none">its own</span>{/if}</dd>
    <dt>Words</dt>
    <dd class="chips">
      {#each row.words as w, i (i)}<span class="chip">{w}</span>{:else}<span class="none">none — reached by the command's meaning, not by a word</span>{/each}
    </dd>
    <dt>Keys</dt>
    <dd class="chips">
      {#each row.keys as k, i (i)}<code class="chip">{formatKey(k)}</code>{:else}<span class="none">none</span>{/each}
    </dd>
  </dl>
  <div class="code">
    <CodeEditor value={row.text} language={javaLanguage} readOnly />
  </div>
</div>

<style>
  .view { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .head { display: flex; align-items: center; gap: 8px; }
  .spacer { flex: 1; }
  .id { font-family: var(--font-code); font-size: var(--font-size-sm); font-weight: 600; color: var(--text-primary); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { display: grid; grid-template-columns: 60px 1fr; gap: 4px 10px; margin: 0; font-size: var(--font-size-xs); }
  dt { color: var(--text-muted); }
  dd { margin: 0; color: var(--text-secondary); }
  .chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .chip {
    padding: 0 6px; border-radius: var(--radius-sm, 4px); background: var(--bg-elevated);
    border: 1px solid var(--border-subtle); font-size: var(--font-size-2xs); line-height: 18px;
  }
  code.chip { font-family: var(--font-code); }
  .none { color: var(--text-muted); font-style: italic; }
  .code {
    flex: 1; min-height: 0; display: flex; flex-direction: column; overflow: hidden;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); background: var(--bg-base);
  }
  .code :global(.cm-editor) { flex: 1; min-height: 0; }
</style>
