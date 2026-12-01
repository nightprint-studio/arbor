<script lang="ts">
  /**
   * WatchesHost — a window's side of watches, mounted once per product window: follows the list, runs the
   * window's own action when a watch asks it to (`arbor://watch/ide-action`, sent to this window alone), and shows
   * the list when it is opened.
   *
   * `run` is the window's palette runner: the same `(id, arg)` a short command or the palette would call.
   */
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import WatchesModal from './WatchesModal.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { WATCH_IDE_ACTION, type WatchIdeAction } from '$lib/ipc/watches';
  import { watchesStore } from '$lib/stores/watches.svelte';

  let { product, run }: { product: string; run: (id: string, arg?: string) => boolean } = $props();

  onMount(() => {
    void watchesStore.start();
    const off = listen<WatchIdeAction>(WATCH_IDE_ACTION, (e) => {
      const ask = e.payload;
      if (ask.target !== product) return;
      if (!run(ask.id, ask.arg ?? undefined)) toastStore.show(`${ask.what}: not available here now`, 'error');
    });
    return () => {
      void off.then((f) => f());
      watchesStore.stop();
    };
  });
</script>

{#if watchesStore.open}
  <WatchesModal onClose={() => watchesStore.hide()} />
{/if}
