<script lang="ts">
  /**
   * "Implement / override methods" — pick which inherited methods to write.
   *
   * The list comes from the backend (it needs the whole supertype hierarchy) grouped by the type
   * that declares each method, which is how you actually think about it: *these* come from the
   * interface I just implemented, *those* from the abstract class above it.
   *
   * ## What is ticked when it opens
   *
   * Everything abstract, and nothing else. Abstract methods are the ones the compiler will demand —
   * opening with them selected makes "implement this interface" a single gesture. A concrete method
   * is a choice: overriding it changes behaviour that already works, so it is never pre-ticked.
   *
   * ## Keyboard
   *
   * The focus never leaves the filter (the combobox pattern): typing narrows the list, ↑↓ / PgUp
   * PgDn move a cursor over the methods AND the group headers, Space ticks the row under it (on a
   * header, the whole type), Ctrl/Cmd+A ticks every visible method or clears them, Enter writes,
   * Esc clears the filter and then cancels. The boxes are out of the Tab order, so Tab goes filter →
   * Cancel → Generate and nothing else. The common case — "implement this interface" — is Ctrl+I,
   * Enter.
   *
   * Composed of shared widgets only — Modal/Header/Footer, FilterInput, Checkbox, Button, Badge,
   * EmptyState, Spinner, Kbd.
   */
  import { untrack } from 'svelte';
  import { Check, Wand2 } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Checkbox from '$lib/components/shared/ui/Checkbox.svelte';
  import FilterInput from '$lib/components/shared/ui/FilterInput.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Kbd from '$lib/components/shared/internal/Kbd.svelte';
  import type { OverridableMember } from '$lib/ipc/bennu/overrides';

  let {
    members,
    loading = false,
    onClose,
    onGenerate,
  }: {
    /** The candidates, abstract first (the backend's order). */
    members: OverridableMember[];
    loading?: boolean;
    onClose: () => void;
    /** Called with the ticked methods, in the order they were offered. */
    onGenerate: (selected: OverridableMember[]) => void;
  } = $props();

  /** A row's identity: the signature is unique within a declaring type, and two types may both
   *  declare `toString()`. */
  const keyOf = (m: OverridableMember) => `${m.declaring_type}#${m.signature}`;

  // Abstract ones start ticked — see the component docs. Re-seeded once when the answer arrives:
  // the dialog opens while the hierarchy is still being read, with no members yet.
  let picked = $state(new Set<string>());
  let seeded = false;
  $effect(() => {
    const ms = members;
    if (seeded || ms.length === 0) return;
    seeded = true;
    untrack(() => { picked = new Set(ms.filter((m) => m.is_abstract).map(keyOf)); });
  });

  let filter = $state('');
  let cursor = $state(0);

  const visible = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return members;
    return members.filter(
      (m) => m.signature.toLowerCase().includes(q) || m.declaring_type.toLowerCase().includes(q),
    );
  });

  /** The visible rows, grouped by declaring type in the order the backend returned them. */
  const groups = $derived.by(() => {
    const out: { type: string; rows: OverridableMember[] }[] = [];
    for (const m of visible) {
      const last = out[out.length - 1];
      if (last && last.type === m.declaring_type) last.rows.push(m);
      else out.push({ type: m.declaring_type, rows: [m] });
    }
    return out;
  });

  /** What the cursor walks over, top to bottom: each group's header, then its methods. */
  type Stop = { kind: 'group'; type: string; rows: OverridableMember[] } | { kind: 'method'; m: OverridableMember };
  const stops = $derived<Stop[]>(
    groups.flatMap((g) => [{ kind: 'group', type: g.type, rows: g.rows } as Stop, ...g.rows.map((m) => ({ kind: 'method', m }) as Stop)]),
  );
  const stopIndex = $derived(new Map(stops.map((s, i) => [s.kind === 'group' ? `g:${s.type}` : `m:${keyOf(s.m)}`, i])));

  const selected = $derived(members.filter((m) => picked.has(keyOf(m))));

  function toggle(m: OverridableMember) {
    const k = keyOf(m);
    const next = new Set(picked);
    if (next.has(k)) next.delete(k);
    else next.add(k);
    picked = next;
  }

  function setAll(rows: OverridableMember[], on: boolean) {
    const next = new Set(picked);
    for (const m of rows) {
      if (on) next.add(keyOf(m));
      else next.delete(keyOf(m));
    }
    picked = next;
  }

  const groupState = (rows: OverridableMember[]) => {
    const on = rows.filter((m) => picked.has(keyOf(m))).length;
    return { on, all: on === rows.length && on > 0, some: on > 0 && on < rows.length };
  };

  /** A header ticks its whole type, or clears it once every method is ticked. */
  const toggleGroup = (rows: OverridableMember[]) => setAll(rows, !groupState(rows).all);

  /** The simple name of a dotted FQCN — the group header reads `Comparable`, not the package. */
  const simple = (fqcn: string) => fqcn.split('.').pop() ?? fqcn;
  /** The package alone, shown quieter beside the simple name. */
  const pkg = (fqcn: string) => fqcn.slice(0, Math.max(0, fqcn.lastIndexOf('.')));

  function generate() {
    if (selected.length) onGenerate(selected);
  }

  function move(to: number) {
    cursor = Math.max(0, Math.min(stops.length - 1, to));
  }

  function onKeydown(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (e.key === 'Enter') { e.preventDefault(); generate(); return; }
    if (e.key === 'ArrowDown') { e.preventDefault(); move(cursor + 1); return; }
    if (e.key === 'ArrowUp') { e.preventDefault(); move(cursor - 1); return; }
    if (e.key === 'PageDown') { e.preventDefault(); move(cursor + 8); return; }
    if (e.key === 'PageUp') { e.preventDefault(); move(cursor - 8); return; }
    if (mod && (e.key === 'Home' || e.key === 'End')) { e.preventDefault(); move(e.key === 'Home' ? 0 : stops.length - 1); return; }
    if (mod && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      setAll(visible, !visible.every((m) => picked.has(keyOf(m))));
      return;
    }
    if (e.key === ' ' && !mod) {
      const s = stops[cursor];
      if (!s) return;
      e.preventDefault();
      if (s.kind === 'group') toggleGroup(s.rows);
      else toggle(s.m);
    }
  }

  // The cursor starts on the first method rather than on the first header, and goes back there
  // when the filter changes what is listed.
  $effect(() => {
    void filter; void members.length;
    untrack(() => { cursor = stops.length > 1 ? 1 : 0; });
  });

  // Keep the row under the cursor in view while the arrows walk past the edge of the list.
  $effect(() => {
    const id = rowId(cursor);
    queueMicrotask(() => document.getElementById(id)?.scrollIntoView({ block: 'nearest' }));
  });

  // The caret belongs in the filter — on open, and again when the hierarchy arrives, because the
  // dialog opens before it does and nothing must have moved the focus elsewhere in between.
  let filterEl = $state<HTMLInputElement | null>(null);
  $effect(() => {
    void loading;
    filterEl?.focus();
  });

  const LIST_ID = 'ov-list';
  const rowId = (i: number) => `ov-row-${i}`;
</script>

<Modal width="620px" height="520px" padBody={false} {onClose}>
  {#snippet header()}
    <ModalHeader {onClose}>
      <Wand2 size={14} />
      <span class="modal-title">Implement / override methods</span>
    </ModalHeader>
  {/snippet}

  <div class="ov-body">
    <div class="ov-filter">
      <FilterInput
        bind:value={filter}
        bind:element={filterEl}
        placeholder="Filter by name or declaring type…"
        ariaLabel="Filter methods"
        shown={visible.length}
        total={members.length}
        controls={LIST_ID}
        activeDescendant={stops.length ? rowId(cursor) : undefined}
        onkeydown={onKeydown}
      />
    </div>

    {#if loading}
      <div class="ov-state"><Spinner size={14} /> <span>Reading the hierarchy…</span></div>
    {:else if members.length === 0}
      <EmptyState
        message="Nothing to override"
        description="This class inherits no method it is allowed to override — or its index is still building."
      />
    {:else if visible.length === 0}
      <EmptyState message="No match" description="No inherited method matches that filter." />
    {:else}
      <!-- The keys live on the filter, which keeps the focus; a click here only ticks. -->
      <div class="ov-list" id={LIST_ID} role="listbox" aria-multiselectable="true" aria-label="Inherited methods">
        {#each groups as g (g.type)}
          {@const state = groupState(g.rows)}
          {@const gi = stopIndex.get(`g:${g.type}`) ?? -1}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="ov-group-head"
            class:at={gi === cursor}
            id={rowId(gi)}
            role="option"
            aria-selected={state.all}
            tabindex="-1"
            onclick={() => { cursor = gi; toggleGroup(g.rows); }}
          >
            <Checkbox
              checked={state.all}
              indeterminate={state.some}
              tabindex={-1}
              stopPropagation
              ariaLabel={`Select every method from ${simple(g.type)}`}
              onchange={() => { cursor = gi; toggleGroup(g.rows); }}
            />
            <span class="ov-group-name">{simple(g.type)}</span>
            <span class="ov-group-pkg">{pkg(g.type)}</span>
            <span class="ov-group-count">{state.on}/{g.rows.length}</span>
          </div>
          {#each g.rows as m (keyOf(m))}
            {@const i = stopIndex.get(`m:${keyOf(m)}`) ?? -1}
            {@const on = picked.has(keyOf(m))}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div
              class="ov-row"
              class:at={i === cursor}
              class:on
              id={rowId(i)}
              role="option"
              aria-selected={on}
              tabindex="-1"
              onclick={() => { cursor = i; toggle(m); }}
            >
              <Checkbox
                checked={on}
                tabindex={-1}
                stopPropagation
                ariaLabel={m.signature}
                onchange={() => { cursor = i; toggle(m); }}
              />
              <span class="ov-sig">
                <span class="ov-name">{m.name}</span><span class="ov-punct">(</span>{#each m.params as [type, name], pi (pi)}{#if pi > 0}<span class="ov-punct">, </span>{/if}<span class="ov-ptype">{type}</span> <span class="ov-pname">{name}</span>{/each}<span class="ov-punct">)</span>
              </span>
              {#if m.is_abstract}
                <Badge variant="tone" tone="warning" size="sm" label="abstract" />
              {/if}
              <span class="ov-ret">{m.return_type}</span>
            </div>
          {/each}
        {/each}
      </div>
    {/if}
  </div>

  <ModalFooter>
    <span class="ov-hints">
      <span class="ov-hint"><Kbd keys={['↑']} size="sm" /><Kbd keys={['↓']} size="sm" /> move</span>
      <span class="ov-hint"><Kbd keys={['Space']} size="sm" /> tick</span>
      <span class="ov-hint"><Kbd keys={['Ctrl', 'A']} size="sm" /> all</span>
    </span>
    <span class="ov-count">{selected.length} selected</span>
    <Button variant="ghost" onclick={onClose}>Cancel</Button>
    <Button variant="primary" disabled={selected.length === 0} onclick={generate}>
      {#snippet iconStart()}<Check size={13} />{/snippet}
      Generate
    </Button>
  </ModalFooter>
</Modal>

<style>
  .ov-body {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .ov-filter {
    display: flex;
    padding: 10px 12px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .ov-state {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-muted);
    font-size: var(--font-size-sm);
    padding: 20px 14px;
  }
  .ov-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: 6px;
  }

  /* A type: sticky while its methods scroll under it, so a long list never loses which type a row
     comes from. Clicking it ticks the whole type. */
  .ov-group-head {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 12px;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border-subtle);
    cursor: pointer;
    user-select: none;
  }
  .ov-group-head:not(:first-child) { border-top: 1px solid var(--border-subtle); }
  .ov-group-name {
    font-weight: 600;
    font-size: var(--font-size-sm);
    color: var(--text-primary);
  }
  .ov-group-pkg {
    flex: 1;
    min-width: 0;
    font-size: var(--font-size-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ov-group-count {
    font-size: var(--font-size-2xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .ov-row {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    padding: 0 12px 0 32px;
    cursor: pointer;
    user-select: none;
    /* The sticky header must not cover a row scrolled into view from below it. */
    scroll-margin-top: 30px;
  }
  .ov-row:hover, .ov-group-head:hover { background: var(--bg-hover); }
  /* The cursor: the row the keys act on. An accent bar on the left, so it reads apart from hover. */
  .ov-row.at, .ov-group-head.at {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    box-shadow: inset 2px 0 0 var(--accent);
  }

  .ov-sig {
    flex: 1;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: var(--font-size-sm);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ov-row.on .ov-name { color: var(--text-primary); }
  .ov-name { color: var(--text-secondary); font-weight: 600; }
  .ov-punct { color: var(--text-muted); }
  .ov-ptype { color: var(--syntax-type, var(--info)); }
  .ov-pname { color: var(--text-muted); }
  .ov-ret {
    flex-shrink: 0;
    max-width: 38%;
    font-family: var(--font-mono);
    font-size: var(--font-size-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ov-hints {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-right: auto;
    font-size: var(--font-size-xs);
    color: var(--text-muted);
  }
  .ov-hint { display: inline-flex; align-items: center; gap: 3px; }
  .ov-count {
    font-size: var(--font-size-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    margin-right: 4px;
  }
</style>
