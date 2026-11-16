<script lang="ts">
  /**
   * Measure: replays the project's own calls as commands, with the tuning in use and with the draft, side by side.
   * Seconds on a big project, so it runs only when asked and shows a spinner meanwhile; a result older than the draft
   * says so. The calls that did not come back right are listed under a collapsible header.
   */
  import { Gauge } from 'lucide-svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import Collapsible from '$lib/components/shared/ui/Collapsible.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import { commandMeasure, type CommandMeasure, type CommandTuning } from '$lib/ipc/bennu/commands';
  import MeasureColumn from './MeasureColumn.svelte';
  import ListFilter from './ListFilter.svelte';
  import { textMatch } from './why-model';
  import { sameTuning } from './reasoning-model';

  let { root, draft }: { root: string; /** The tuning being edited; `null` measures only the one in use. */ draft: CommandTuning | null } = $props();

  let busy = $state(false);
  let failed = $state<string | null>(null);
  let result = $state<{ current: CommandMeasure; candidate: CommandMeasure | null } | null>(null);
  /** The draft the result was measured with, to tell a stale one. */
  let measured = $state<CommandTuning | null>(null);
  const stale = $derived(!!result && !sameTuning(measured, draft));
  const misses = $derived(result?.candidate?.misses ?? result?.current.misses ?? []);
  let missQuery = $state('');
  const shownMisses = $derived(misses.filter((m) => textMatch(missQuery, m.command, m.want, m.got)));

  async function measure() {
    if (busy) return;
    busy = true;
    failed = null;
    const t = draft ? $state.snapshot(draft) : null;
    try {
      result = await commandMeasure(root, t ?? undefined);
      measured = t;
    } catch (e) {
      failed = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="measure" aria-label="Measure">
  <div class="head">
    <span class="title">Measure</span>
    <span class="about">Commands are made from the project’s own calls at the moment you press Measure; nothing is stored.</span>
    <span class="spacer"></span>
    {#if busy}<Spinner size="sm" label="Measuring…" />{/if}
    <Button variant="secondary" size="sm" disabled={busy || !root} onclick={measure} tooltip={root ? 'Measure the tuning in use and this draft' : 'Needs a project open'}>
      {#snippet iconStart()}<Gauge size={13} />{/snippet}
      Measure
    </Button>
  </div>
  {#if failed}
    <Alert variant="warning" compact title="Could not measure">{failed}</Alert>
  {:else if result}
    {#if stale}<p class="stale">Measured before the last change — measure again.</p>{/if}
    <div class="cols" class:dim={stale || busy}>
      <MeasureColumn title="In use" measure={result.current} />
      {#if result.candidate}<MeasureColumn title="This draft" measure={result.candidate} />{/if}
    </div>
    {#if misses.length}
      <Collapsible chevron open>
        {#snippet header()}<span class="misses-head">{misses.length} not right{result?.candidate ? ' with this draft' : ''}</span>{/snippet}
        <ListFilter bind:query={missQuery} shown={shownMisses.length} total={misses.length} placeholder="Filter misses by command or call" />
        <div class="misses">
          {#each shownMisses as m, i (i)}
            <div class="miss">
              <code class="cmd" use:tooltip={m.command}>{m.command}</code>
              <span class="pair">want <code use:tooltip={m.want}>{m.want}</code></span>
              <span class="pair">got <code use:tooltip={m.got || null}>{m.got || '—'}</code></span>
            </div>
          {:else}
            <p class="stale">Nothing matches.</p>
          {/each}
        </div>
      </Collapsible>
    {/if}
  {:else if !busy}
    <p class="stale">Not measured yet.</p>
  {/if}
</section>

<style>
  .measure { display: flex; flex-direction: column; gap: 6px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); padding: 8px 10px; }
  .head { display: flex; align-items: center; gap: 8px; }
  .title { font-size: var(--font-size-xs); font-weight: 600; color: var(--text-primary); }
  .about { font-size: var(--font-size-2xs); color: var(--text-muted); }
  .spacer { flex: 1; }
  .stale { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); font-style: italic; }
  .cols { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; }
  .cols.dim { opacity: 0.55; }
  .misses-head { font-size: var(--font-size-2xs); color: var(--text-secondary); }
  .misses { margin-top: 6px; display: flex; flex-direction: column; max-height: 160px; overflow-y: auto; }
  .miss { display: grid; grid-template-columns: minmax(0, 1fr); padding: 3px 0; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .miss + .miss { border-top: 1px solid color-mix(in srgb, var(--border-subtle) 50%, transparent); }
  .miss code { font-family: var(--font-code); color: var(--text-secondary); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pair { display: flex; gap: 4px; min-width: 0; }
  .miss code.cmd { color: var(--text-primary); }
</style>
