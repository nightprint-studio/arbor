<script lang="ts">
  /**
   * Swap recompiled classes into the program being debugged.
   *
   * Optional and manual: nothing changes in the running program until this is pressed. The button
   * says how many classes the VM will take, and the menu says — per class — what it will not and
   * why, so a change that needs a restart is known before the click rather than after a refusal.
   *
   * A Tomcat Bennu started with reloading on reloads by itself: there the button only reports.
   */
  import { Zap } from 'lucide-svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import Dropdown, { type DropdownItem } from '$lib/components/shared/ui/Dropdown.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { bennuDebugStore } from '$lib/stores/bennu/debug.svelte';
  import { bennuHotswapStore } from '$lib/stores/bennu/hotswap.svelte';
  import type { HotswapChangeDto } from '$lib/types/bennu/debug';

  $effect(() => {
    bennuHotswapStore.track(bennuDebugStore.live ? bennuDebugStore.sessionId : null);
  });

  const status = $derived(bennuHotswapStore.status);
  const ready = $derived(bennuHotswapStore.ready);
  const blocked = $derived(bennuHotswapStore.blocked);
  const swappable = $derived(status?.mode === 'jdwp');

  const STATE_LABEL: Record<HotswapChangeDto['state'], string> = {
    ready: 'swap',
    blocked: 'restart',
    'on-load': 'on load',
  };

  const summary = $derived.by(() => {
    if (!status) return 'Hot swap';
    if (status.mode !== 'jdwp') return status.note;
    if (!status.changes.length) return 'Hot swap — the program runs the latest build';
    const parts = [ready ? `${ready} to swap` : '', blocked ? `${blocked} need a restart` : ''].filter(Boolean);
    return `Hot swap — ${parts.join(', ') || `${status.changes.length} not loaded yet`}`;
  });

  async function apply(): Promise<void> {
    try {
      const result = await bennuHotswapStore.apply();
      if (!result) return;
      if (result.failed.length) {
        const first = result.failed[0];
        toastStore.show(`${first.class}: ${first.reason}`, 'error');
      } else if (result.swapped.length) {
        toastStore.show(`Swapped ${result.swapped.length} class${result.swapped.length === 1 ? '' : 'es'}`, 'success');
      }
    } catch (e) {
      toastStore.show(String(e), 'error');
    }
  }

  const items = $derived.by<DropdownItem[]>(() => {
    if (!status) return [];
    if (!swappable) {
      return [{ kind: 'item', id: 'note', label: status.note, disabled: true, onclick: () => {} }];
    }
    const rows: DropdownItem[] = status.changes.map((c) => ({
      kind: 'item',
      id: c.class,
      label: c.class.split('.').pop() ?? c.class,
      subtitle: c.state === 'blocked' ? c.reasons.join('; ') : c.class,
      meta: STATE_LABEL[c.state],
      metaColor: c.state === 'blocked' ? 'var(--warning)' : c.state === 'ready' ? 'var(--success)' : undefined,
      disabled: true,
      onclick: () => {},
    }));
    return [
      {
        kind: 'item',
        id: 'apply',
        label: ready ? `Swap ${ready} class${ready === 1 ? '' : 'es'} now` : 'Nothing to swap',
        icon: Zap,
        disabled: !ready || bennuHotswapStore.busy,
        onclick: () => void apply(),
      },
      ...(rows.length ? [{ kind: 'separator' } as DropdownItem, ...rows] : []),
    ];
  });
</script>

<Dropdown {items} position="fixed" direction="down" width="320px" maxHeight={320} onopen={() => void bennuHotswapStore.refresh()}>
  {#snippet trigger({ toggle })}
    <button
      class="hs-btn"
      class:ready={ready > 0}
      class:blocked={ready === 0 && blocked > 0}
      type="button"
      use:tooltip={summary}
      aria-label="Hot swap"
      onclick={toggle}
    >
      <Zap size={13} />
      {#if status?.changes.length}<span class="hs-count">{status.changes.length}</span>{/if}
    </button>
  {/snippet}
</Dropdown>

<style>
  .hs-btn {
    display: inline-flex; align-items: center; justify-content: center; gap: 2px;
    min-width: 22px; height: 20px; padding: 0 3px;
    border: 0; border-radius: var(--radius-sm); background: none;
    color: var(--text-secondary); cursor: pointer;
    transition: background var(--transition-fast), color var(--transition-fast);
  }
  .hs-btn:hover { background: var(--bg-hover); color: var(--text-primary); }
  /* State, not decoration: success = the VM will take it; warning = it will not. */
  .hs-btn.ready { color: var(--success); }
  .hs-btn.blocked { color: var(--warning); }
  .hs-count { font-size: 10px; font-variant-numeric: tabular-nums; line-height: 1; }
</style>
