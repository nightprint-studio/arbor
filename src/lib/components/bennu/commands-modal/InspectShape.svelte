<script lang="ts">
  /**
   * One way the project writes the call: the text (⦃r⦄, ⦃n⦄ left visible — they are where Bennu fills in), how often and
   * where, whether only tests write it or it is only declared, the values seen per slot (code and tests apart) and the
   * words the tests say it with.
   */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import type { CommandShapeView } from '$lib/ipc/bennu/commands';
  import { javaLanguage } from '../java-lang';
  import { relativeFile, valuesBySlot } from './inspect-model';

  let { shape, slots, root }: {
    shape: CommandShapeView;
    /** The slots' names, in the order of the values seen. */
    slots: readonly { name: string }[];
    /** Files under it are shown relative to it. */
    root: string;
  } = $props();

  const inCode = $derived(valuesBySlot(slots, shape.seen));
  const inTests = $derived(valuesBySlot(slots, shape.seen_in_tests));
</script>

<div class="shape">
  <div class="head">
    <span class="count">{shape.count}×</span>
    {#if shape.tests_only}<Badge variant="tone" size="sm" tone="info" label="tests only" />{/if}
    {#if shape.declared}<Badge variant="tone" size="sm" tone="neutral" label="declared" tooltip="Known from the declaration: the project does not write it" />{/if}
    <span class="files">
      {#each shape.files as f, i (i)}
        {@const rel = relativeFile(root, f)}
        <code class="file" use:tooltip={rel}>{rel}</code>
      {/each}
    </span>
  </div>
  <div class="code"><CodeEditor value={shape.text} language={javaLanguage} readOnly lineNumbers={false} /></div>
  {#each [{ label: 'seen', rows: inCode }, { label: 'in tests', rows: inTests }] as group, g (g)}
    {#each group.rows as row, i (i)}
      <div class="seen">
        <span class="k">{group.label} · <code>{row.slot}</code></span>
        <span class="vals">{#each row.values as v, j (j)}<code class="chip" use:tooltip={v}>{v}</code>{/each}</span>
      </div>
    {/each}
  {/each}
  {#if shape.test_words.length}
    <div class="seen">
      <span class="k">test words</span>
      <span class="vals">{#each shape.test_words as w, j (j)}<span class="chip">{w}</span>{/each}</span>
    </div>
  {/if}
</div>

<style>
  .shape { display: flex; flex-direction: column; gap: 4px; min-width: 0; padding-bottom: 6px; border-bottom: 1px solid var(--border-subtle); }
  .shape:last-child { border-bottom: none; padding-bottom: 0; }
  .head { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .count { font-family: var(--font-code); font-size: var(--font-size-xs); font-weight: 600; color: var(--text-primary); }
  .files { display: flex; gap: 6px; min-width: 0; overflow: hidden; }
  .file { font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .code {
    display: flex; flex-direction: column; max-height: 90px; overflow: hidden;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-sm, 4px); background: var(--bg-base);
  }
  .code :global(.cm-editor) { flex: 1; min-height: 0; }
  .seen { display: grid; grid-template-columns: 130px minmax(0, 1fr); gap: 8px; align-items: baseline; font-size: var(--font-size-2xs); }
  .k { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .k code { font-family: var(--font-code); }
  .vals { display: flex; flex-wrap: wrap; gap: 4px; min-width: 0; }
  .chip {
    max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    padding: 0 6px; border-radius: var(--radius-sm, 4px); background: var(--bg-elevated); border: 1px solid var(--border-subtle); line-height: 16px;
    color: var(--text-secondary);
  }
  code.chip { font-family: var(--font-code); }
</style>
