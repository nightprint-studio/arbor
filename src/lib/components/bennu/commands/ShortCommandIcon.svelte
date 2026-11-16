<script lang="ts">
  /**
   * The short command's mark (see `command-icon.ts`): a text cursor, a spark, the lines it writes. Takes `size` like a
   * lucide icon, so it drops into any icon slot typed for one.
   */
  import { COMMAND_ICON_PATHS } from './command-icon';

  let { size = 18 }: { size?: number } = $props();
</script>

<svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  {#each COMMAND_ICON_PATHS as p (p.d)}
    <path d={p.d} fill={p.fill ? 'currentColor' : 'none'} />
  {/each}
</svg>
