<script lang="ts">
  /**
   * Inspect — the debugger of one method: what Bennu reads about it and what it makes of it, so a command that does not
   * reach it can be understood. `Type.method` or just `method`, then Enter; the other methods of that name are chips.
   *
   * Keyboard: the field takes focus; Enter inspects; Tab reaches the chips (Enter switches to one) and the probes, where
   * ↑/↓ walk and Enter opens the Why tab on the probe's command.
   */
  import { onMount, untrack } from 'svelte';
  import { Search } from 'lucide-svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import { commandInspect, type CommandInspection } from '$lib/ipc/bennu/commands';
  import InspectSection from './InspectSection.svelte';
  import InspectDeclaration from './InspectDeclaration.svelte';
  import InspectSlots from './InspectSlots.svelte';
  import InspectShape from './InspectShape.svelte';
  import InspectProbes from './InspectProbes.svelte';
  import { splitName } from './inspect-model';

  let { root, method = '', onWhy }: { root: string; /** The method to inspect on opening. */ method?: string; onWhy: (command: string) => void } = $props();

  let text = $state('');
  let info = $state<CommandInspection | null>(null);
  /** The name that came back with nothing declaring it. */
  let missing = $state<string | null>(null);
  let busy = $state(false);
  let failed = $state<string | null>(null);
  let field = $state<HTMLInputElement | undefined>();
  let seq = 0;

  async function inspect(name = text.trim()) {
    if (!name) return;
    text = name;
    const mine = ++seq;
    busy = true;
    try {
      const r = await commandInspect(root, name);
      if (mine !== seq) return;
      info = r;
      missing = r ? null : name;
      failed = null;
    } catch (e) {
      if (mine === seq) failed = String(e);
    } finally {
      if (mine === seq) busy = false;
    }
  }

  // The tab is remounted per request, so the method handed in is read once.
  $effect(() => { const m = method; untrack(() => { if (m) void inspect(m); }); });
  onMount(() => { const raf = requestAnimationFrame(() => field?.focus()); return () => cancelAnimationFrame(raf); });

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') { e.preventDefault(); void inspect(); }
  }
</script>

<div class="inspect">
  <div class="bar">
    <div class="field">
      <Input bind:element={field} bind:value={text} size="sm" block ariaLabel="Method to inspect"
             placeholder="Type.method or method — then Enter" onkeydown={onKeydown} />
    </div>
    {#if busy}<Spinner size="sm" />{/if}
    <Button variant="secondary" size="sm" disabled={!text.trim() || busy} onclick={() => inspect()} tooltip={{ content: 'Inspect the method', shortcut: 'Enter' }}>
      {#snippet iconStart()}<Search size={13} />{/snippet}
      Inspect
    </Button>
  </div>

  {#if failed}
    <Alert variant="warning" compact title="Could not inspect it">{failed}</Alert>
  {:else if missing}
    <EmptyState message={`Nothing declares ${missing}.`} description="Check the name, or give it as Type.method." />
  {:else if info}
    {@const i = info}
    <div class="title">
      <code class="name" use:tooltip={`${i.receiver}.${i.method}`}>{i.receiver}.<strong>{i.method}</strong></code>
      {#if i.also.length}
        <span class="also">
          <span class="k">also</span>
          {#each i.also as a, n (n)}
            {@const parts = splitName(a)}
            <Button variant="ghost" size="xs" onclick={() => inspect(a)} tooltip={a}>
              <span class="also-name">{parts.type ? `${parts.type.split('.').pop()}.` : ''}{parts.method}</span>
            </Button>
          {/each}
        </span>
      {/if}
    </div>
    <div class="cols">
      <div class="col">
        <InspectDeclaration info={i} />
        <InspectSlots slots={i.slots} />
      </div>
      <div class="col">
        <InspectSection title="Ways the project writes it" count={i.shapes.length}>
          {#each i.shapes as s, n (n)}
            <InspectShape shape={s} slots={i.slots} {root} />
          {:else}
            <span class="none">The project never writes it.</span>
          {/each}
        </InspectSection>
        <InspectProbes probes={i.probes} {onWhy} />
      </div>
    </div>
  {:else}
    <EmptyState message="Why does a command not reach a method?" description="Inspect it: what Bennu reads about it, how the project writes it, and which commands give it back." />
  {/if}
</div>

<style>
  .inspect { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .bar { display: flex; align-items: center; gap: 8px; }
  .field { flex: 1; min-width: 0; }
  .title { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .name {
    font-family: var(--font-code); font-size: var(--font-size-sm); color: var(--text-secondary);
    min-width: 0; flex-shrink: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .name strong { color: var(--text-primary); }
  .also { display: flex; align-items: center; gap: 2px; min-width: 0; overflow-x: auto; flex-shrink: 0; max-width: 55%; }
  .k { font-size: var(--font-size-2xs); color: var(--text-muted); margin-right: 2px; }
  .also-name { font-family: var(--font-code); font-size: var(--font-size-2xs); white-space: nowrap; }
  .cols { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.3fr); gap: 12px; }
  .col { min-height: 0; min-width: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 10px; padding-bottom: 6px; }
  .none { font-size: var(--font-size-2xs); color: var(--text-muted); font-style: italic; }
</style>
