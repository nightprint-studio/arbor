<script lang="ts">
  /**
   * What is wrong, or worth knowing, about the draft — the backend's list, shown as it comes. An error
   * turns the primary button off; a warning does not.
   */
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import type { JpaPlanCheck } from '$lib/ipc/bennu/jpa';

  let { checks, error = '' }: { checks: JpaPlanCheck[]; error?: string } = $props();

  const tone = { error: 'error', warning: 'warning', info: 'info', ok: 'success' } as const;
  const label = { error: 'error', warning: 'fix', info: 'note', ok: 'ok' } as const;
</script>

<div class="ck" aria-live="polite">
  {#if error}
    <div class="ck-row"><Badge variant="tone" size="sm" tone="error" label="error" /><span>{error}</span></div>
  {/if}
  {#each checks as c, i (i)}
    <div class="ck-row"><Badge variant="tone" size="sm" tone={tone[c.level]} label={label[c.level]} /><span>{c.message}</span></div>
  {/each}
</div>

<style>
  .ck { display: flex; flex-direction: column; gap: 5px; }
  .ck-row { display: flex; align-items: flex-start; gap: 8px; font-size: var(--font-size-xs); color: var(--text-secondary); line-height: 1.5; }
  .ck-row :global(.badge) { flex: none; margin-top: 1px; }
</style>
