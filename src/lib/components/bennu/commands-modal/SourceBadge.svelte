<script lang="ts">
  /** Where a word or a template comes from — one badge, one colour per source, the same in every tab. */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { wordSource, type WordSource } from './commands-model';

  let { source, about }: { source: WordSource; /** Overrides the tooltip (a template's source says other things). */ about?: string } = $props();

  const s = $derived(wordSource(source));
</script>

<Badge variant="tone" size="sm" tone={s.tone} label={s.label} tooltip={about ?? s.about} />
