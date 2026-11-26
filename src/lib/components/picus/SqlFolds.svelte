<script lang="ts">
  /**
   * Keeps one SQL editor's fold ranges current. Renders nothing.
   *
   * Where a buffer folds comes from `picus-parse` (see `sql-folds.ts`); this is the wiring every Picus
   * editor host needs — a query tab, a script, a table's DDL — written once. The effect re-runs on each
   * change of the text, the editor or the nested-queries setting; the feed it makes is debounced, so
   * typing costs one parse when it pauses, and disposing it on the next run drops an answer that is
   * about text already gone.
   *
   * The editor's descriptor must say `serverFold` (`sqlLanguage` does): that is what installs the gutter
   * the ranges feed.
   */
  import { untrack } from 'svelte';

  import { picusSettingsStore } from '$lib/stores/picus/settings.svelte';

  import { createSqlFoldFeed, type EditorFoldRange } from './sql-folds';

  /** Structural, like the other editor handles: the two calls this uses. */
  interface FoldableEditor {
    getValue: () => string;
    setFoldRanges: (ranges: readonly EditorFoldRange[]) => void;
  }

  interface Props {
    editor: FoldableEditor | null;
    /** The host's copy of the buffer — the trigger; the text that is read comes from the editor. */
    text: string;
  }

  let { editor, text }: Props = $props();

  $effect(() => {
    const held = editor;
    if (!held) return;
    void text;
    const nested = picusSettingsStore.foldNestedQueries;
    const feed = createSqlFoldFeed(
      (ranges) => held.setFoldRanges(ranges),
      (sent) => held.getValue() === sent,
    );
    feed.request(untrack(() => held.getValue()), nested);
    return () => feed.dispose();
  });
</script>
