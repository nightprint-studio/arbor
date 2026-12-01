<script lang="ts">
  /**
   * Watches — everything Arbor is waiting for on the user's behalf ("avvisami quando finisce la clean install",
   * "quando la MR 12 è chiusa fai il merge della 13", "alle 18 ricordami il push"): the sentence, what it waits for,
   * what it will do, and a way to cancel it. Shared by every window: the list is the shell's, one for the app.
   *
   * Keyboard: ↑↓ move between the watches, Enter cancels the one focused, Esc closes.
   */
  import { Bell, BellRing, Clock, FileText, GitBranch, GitMerge, Globe, MessageSquare, Play, Rocket, ScrollText, Square, Timer, X } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import RowList from '$lib/components/shared/ui/RowList.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import { focusRow } from '$lib/components/shared/ui/row-focus';
  import { watchesStore } from '$lib/stores/watches.svelte';
  import type { Watch } from '$lib/ipc/watches';

  let { onClose }: { onClose: () => void } = $props();

  const watches = $derived(watchesStore.watches);
  let list = $state<HTMLElement | undefined>(undefined);

  $effect(() => {
    void watchesStore.start();
  });
  // the first watch takes the focus, so ↑↓ and Enter work from the start
  $effect(() => {
    if (list && watches.length > 0) void focusRow(list, '.rl-row', 0);
  });

  function waitsFor(w: Watch): { icon: typeof Bell; text: string } {
    const t = w.trigger;
    switch (t.kind) {
      case 'run_ended': {
        const how = t.outcome === 'failure' ? 'fails' : t.outcome === 'success' ? 'succeeds' : 'ends';
        return { icon: Square, text: t.words ? `“${t.words}” ${how}` : `a run ${how}` };
      }
      case 'service_ready':
        return { icon: Rocket, text: t.words ? `“${t.words}” is up` : 'a service is up' };
      case 'mr': {
        const goal = t.goal === 'merged' ? 'is merged' : t.goal === 'checks_done' ? 'pipeline ends' : 'is closed';
        return { icon: GitMerge, text: `MR !${t.number} ${goal}` };
      }
      case 'at':
        return { icon: Clock, text: w.next_ms ? `at ${new Date(w.next_ms).toLocaleString()}` : 'at a time' };
      case 'pipeline': {
        const how = t.outcome === 'failure' ? 'fails' : t.outcome === 'success' ? 'passes' : 'ends';
        return { icon: GitMerge, text: `pipeline of ${t.branch} ${how}` };
      }
      case 'mr_comment':
        return { icon: MessageSquare, text: `a comment on MR !${t.number}` };
      case 'branch_moved':
        return { icon: GitBranch, text: `a push on ${t.branch}` };
      case 'log_line':
        return { icon: ScrollText, text: `“${t.pattern}” in ${t.words ? `${t.words}’s log` : 'a log'}` };
      case 'url':
        return { icon: Globe, text: `${t.url} answers${t.status ? ` ${t.status}` : ''}` };
      case 'file_changed':
        return { icon: FileText, text: `${t.path.split(/[\\/]/).pop()} changes` };
      case 'overdue':
        return { icon: Timer, text: `${t.words || 'a run'} still going after ${t.minutes} min` };
    }
  }

  function does(w: Watch): { icon: typeof Bell; text: string } {
    const a = w.action;
    switch (a.kind) {
      case 'notify': return { icon: BellRing, text: a.title };
      case 'call': return { icon: GitMerge, text: a.what };
      case 'ide': return { icon: Play, text: a.what };
    }
  }

  async function cancel(w: Watch, index: number) {
    await watchesStore.cancel(w.id);
    void focusRow(list, '.rl-row', index);
  }
</script>

<Modal {onClose} width="640px" height="min(520px, 88vh)" ariaLabel="Watches">
  {#snippet header()}
    <ModalHeader onClose={onClose}>
      <Bell size={14} />
      <span class="modal-title">Watches</span>
      {#if watches.length > 0}
        <Badge label={String(watches.length)} size="sm" />
      {/if}
    </ModalHeader>
  {/snippet}

  {#if watches.length === 0}
    <EmptyState
      message="Nothing is being watched"
      description="Ask from the short command: “avvisami quando finisce la clean install”, “quando la MR 12 è chiusa fai il merge della 13”, “alle 18 ricordami il push”."
    />
  {:else}
    <div bind:this={list} use:listNav={{ selector: '.watch-cancel' }}>
      <RowList items={watches} key={(w) => w.id}>
        {#snippet row(w, index)}
          {@const wait = waitsFor(w)}
          {@const act = does(w)}
          {#snippet waitIcon()}<wait.icon size={11} />{/snippet}
          {#snippet actIcon()}<act.icon size={11} />{/snippet}
          <div class="watch">
            <span class="said">{w.said}</span>
            <span class="plan">
              <Badge variant="tone" tone="info" size="sm" icon={waitIcon} label={wait.text} />
              <span class="arrow">→</span>
              <Badge variant="tone" tone="success" size="sm" icon={actIcon} label={act.text} />
            </span>
          </div>
          <IconButton class="watch-cancel" variant="danger" tooltip="Cancel this watch" onclick={() => cancel(w, index)}>
            <X size={13} />
          </IconButton>
        {/snippet}
      </RowList>
    </div>
  {/if}
</Modal>

<style>
  .watch { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .said {
    font-size: var(--font-size-sm);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .plan { display: flex; align-items: center; gap: 6px; min-width: 0; flex-wrap: wrap; }
  .arrow { color: var(--text-disabled); font-size: var(--font-size-xs); }
</style>
