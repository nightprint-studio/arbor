<script lang="ts">
  /**
   * The formatter's live preview — a snippet formatted with the style being edited and shown read-only in
   * the real editor (so it is coloured exactly like the buffer), with the right margin drawn where the
   * style puts it.
   *
   * One snippet per topic (`format-sample.ts`): the page opens the one that shows the option group in
   * front of it, and the tabs switch to any other. Above the code, the preview says what it is showing
   * when that is not simply "the style the rows say": a detection not applied yet, a project that formats
   * differently from the global style, or a formatter that gave up on the snippet.
   */
  import { Eye } from 'lucide-svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import CodePreview from '$lib/components/shared/ui/CodePreview.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import Tabs from '$lib/components/shared/ui/Tabs.svelte';
  import { languageForPath } from '../languages';
  import { FORMAT_SAMPLES, type FormatSampleId } from '../format-sample';

  interface Props {
    /** The formatted snippet; empty until the first answer lands. */
    text: string;
    /** Why the last attempt failed, if it did. */
    error: string | null;
    /** `false` when the formatter fell back to re-indenting the snippet. */
    complete: boolean;
    /** The right margin of the style shown — the guide's column. */
    width: number;
    sample: FormatSampleId;
    onsample: (id: FormatSampleId) => void;
    /** The preview shows a detection that is not applied yet. */
    detection: boolean;
    /** Options on which the open project formats differently from the style shown (Global scope). */
    projectDiffers: number;
    onshowproject?: () => void;
  }

  let { text, error, complete, width, sample, onsample, detection, projectDiffers, onshowproject }: Props = $props();

  const language = languageForPath('Preview.java');
  const tabs = FORMAT_SAMPLES.map((s) => ({ id: s.id, label: s.label }));
</script>

<section class="fp" aria-label="Formatter preview">
  <div class="fp-head">
    <span class="card-section-title"><Eye size={12} /> Preview</span>
    <span class="fp-margin">margin {width > 0 ? `${width} col` : 'off'}</span>
  </div>
  <Tabs items={tabs} value={sample} variant="segmented" size="sm" scroll ariaLabel="Preview snippet"
        onSelect={(id) => onsample(id as FormatSampleId)} />

  {#if error}
    <Alert variant="error" compact text={`The preview could not be produced: ${error}`} />
  {:else if !complete}
    <Alert variant="warning" compact
           text="The formatter could not apply this style to the snippet safely, so it is only re-indented here. A file hit by the same case is re-indented the same way." />
  {/if}
  {#if detection}
    <Alert variant="info" compact text="Showing the detected style on top of the current one — nothing is stored until you apply it." />
  {:else if projectDiffers > 0}
    <div class="fp-note">
      <span>The open project formats differently on {projectDiffers} {projectDiffers === 1 ? 'option' : 'options'} (its own style, .editorconfig or detection).</span>
      {#if onshowproject}<Button variant="ghost" size="xs" onclick={onshowproject}>Show the project’s</Button>{/if}
    </div>
  {/if}

  <div class="fp-code">
    {#if text}
      <CodePreview {text} {language} rulerColumn={width > 0 ? width : undefined} />
    {:else if !error}
      <div class="fp-wait"><Spinner block label="Formatting…" /></div>
    {/if}
  </div>
</section>

<style>
  .fp { display: flex; flex-direction: column; gap: 8px; min-height: 0; height: 100%; }
  .fp-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .fp-margin { font-size: var(--font-size-2xs); color: var(--text-muted); font-variant-numeric: tabular-nums; }
  .fp-note {
    display: flex; align-items: center; gap: 8px; flex-wrap: wrap;
    font-size: var(--font-size-xs); color: var(--text-muted);
  }
  .fp-code {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-base);
  }
  .fp-wait { height: 100%; display: flex; align-items: center; justify-content: center; }
</style>
