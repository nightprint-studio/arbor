<script lang="ts">
  /**
   * Learned — the words corrections taught (a value swapped for another), each forgettable, and the commands that got
   * no answer, which say what words Bennu does not know yet.
   *
   * One filter (Ctrl+F or /) narrows both lists. ↑/↓ walk the learned words, Delete forgets one; «Why» on a command
   * not understood opens it in the Why section. The counters of what was kept or dismissed are in «What Bennu has
   * learned», which this tab opens rather than repeats.
   */
  import { Brain, MessageCircleQuestion } from 'lucide-svelte';
  import { onMount } from 'svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import SectionHeader from '$lib/components/shared/ui/SectionHeader.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import { commandUnanswered, commandWords, type CommandUnanswered, type CommandWordRow } from '$lib/ipc/bennu/commands';
  import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
  import WordRow from './WordRow.svelte';
  import ForgetWordConfirm from './ForgetWordConfirm.svelte';
  import ListFilter from './ListFilter.svelte';
  import { textMatch } from './why-model';

  let { root, onWhy }: { root: string; /** Opens Why on a command. */ onWhy: (command: string) => void } = $props();

  let query = $state('');
  let el = $state<HTMLDivElement | null>(null);
  onMount(() => {
    const raf = requestAnimationFrame(() => el?.querySelector<HTMLInputElement>('[data-section-filter] input')?.focus());
    return () => cancelAnimationFrame(raf);
  });

  let learned = $state<CommandWordRow[] | null>(null);
  let unanswered = $state<CommandUnanswered[]>([]);
  let failed = $state(false);
  let forgetting = $state<CommandWordRow | null>(null);

  async function load() {
    try {
      const [words, missed] = await Promise.all([commandWords(root), commandUnanswered(root).catch(() => [])]);
      learned = words.filter((w) => w.source === 'learned');
      unanswered = missed;
      failed = false;
    } catch {
      failed = true;
    }
  }
  $effect(() => { void root; void load(); });

  const shownLearned = $derived((learned ?? []).filter((w) => textMatch(query, w.word, w.meaning)));
  const shownUnanswered = $derived(unanswered.filter((u) => textMatch(query, u.text, u.why)));
</script>

<div class="learned" bind:this={el}>
  <ListFilter bind:query shown={shownLearned.length + shownUnanswered.length} total={(learned?.length ?? 0) + unanswered.length}
              placeholder="Filter what was learned" />
  {#if !bennuSettingsStore.flc.learn}
    <Alert variant="info" compact title="Learning is off">
      Corrections teach nothing while «Learn from corrections» is off — turn it on in the Settings tab.
    </Alert>
  {/if}

  {#if failed}
    <Alert variant="warning" title="Could not read what was learned">The backend did not answer. Try again in a moment.</Alert>
  {:else if !learned}
    <EmptyState message="Reading…" compact />
  {:else}
    <div class="cols">
      <section class="col" use:listNav={{ pageKeys: true }}>
        <SectionHeader title="Words corrections taught">
          {#snippet actions()}<Badge variant="count" label={String(shownLearned.length)} />{/snippet}
        </SectionHeader>
        <div class="list">
          {#each shownLearned as row, i (i)}
            <WordRow {row} editing={false} onEdit={() => {}} onCancelEdit={() => {}} onSave={() => {}} onForget={() => (forgetting = row)} />
          {:else}
            <EmptyState message={query && learned?.length ? 'Nothing matches.' : 'Nothing taught yet.'} description={query ? undefined : 'When you swap the value a command gave for another, the word comes to mean that one.'} compact />
          {/each}
        </div>
      </section>
      <section class="col">
        <SectionHeader title="Commands not understood">
          {#snippet actions()}<Badge variant="count" label={String(shownUnanswered.length)} />{/snippet}
        </SectionHeader>
        <div class="list">
          {#each shownUnanswered as u, i (i)}
            <div class="miss">
              <div class="what">
                <code>{u.text}</code>
                <span>{u.why}</span>
              </div>
              <Button variant="ghost" size="xs" onclick={() => onWhy(u.text)} tooltip="Explain this command in Why">
                {#snippet iconStart()}<MessageCircleQuestion size={12} />{/snippet}
                Why
              </Button>
            </div>
          {:else}
            <EmptyState message={query && unanswered.length ? 'Nothing matches.' : 'Every command got an answer.'} description={query ? undefined : 'A command left without one is listed here, with why.'} compact />
          {/each}
        </div>
      </section>
    </div>
  {/if}

  <footer class="note">
    <span>How often each kind of answer was kept or dismissed is counted in «What Bennu has learned».</span>
    <Button variant="ghost" size="sm" onclick={() => bennuUiStore.openLearned()}>
      {#snippet iconStart()}<Brain size={13} />{/snippet}
      Open it
    </Button>
  </footer>
</div>

{#if forgetting}
  <ForgetWordConfirm {root} row={forgetting} onDone={(gone) => { forgetting = null; if (gone) void load(); }} />
{/if}

<style>
  .learned { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .cols { flex: 1; min-height: 0; display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .col {
    min-height: 0; display: flex; flex-direction: column; gap: 4px;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); padding: 6px 4px;
  }
  .list { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; }
  .miss { display: flex; align-items: center; gap: 8px; padding: 4px 10px; }
  .what { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .miss + .miss { border-top: 1px solid color-mix(in srgb, var(--border-subtle) 50%, transparent); }
  .miss code { font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-primary); overflow-wrap: anywhere; }
  .miss span { font-size: var(--font-size-2xs); color: var(--text-muted); }
  .note { display: flex; align-items: center; gap: 8px; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .note span { flex: 1; }
</style>
