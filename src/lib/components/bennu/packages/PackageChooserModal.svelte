<script lang="ts">
  /**
   * PackageChooserModal — the project's packages as a tree, IntelliJ's *Choose Destination Package*.
   *
   * The keyboard stays in the filter the whole time, and the tree follows it: ↑↓ move, → opens a row
   * (or steps into it), ← closes it (or steps out), Enter picks. Typing filters to the matching
   * packages and the rows leading to them. Alt+Insert makes a new package under the selected one —
   * a name only: its folder is created when the first file is written into it, so a dialog closed
   * without generating anything leaves nothing behind.
   */
  import { tick, untrack } from 'svelte';
  import { Package, FolderPlus } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Tree, { type RowSnippetCtx, type TreeController } from '$lib/components/shared/ui/Tree.svelte';
  import Kbd from '$lib/components/shared/internal/Kbd.svelte';
  import {
    branchIds, buildPackageTree, filterTree, packageProblem, parentOf, pathTo, visibleRows,
    type PackageEntry, type PackageNode,
  } from './package-picker';

  let {
    entries,
    value,
    title = 'Choose package',
    onPick,
    onCreate,
    onClose,
  }: {
    entries: PackageEntry[];
    /** The package selected on open. */
    value: string;
    title?: string;
    onPick: (name: string) => void;
    /** A package made with Alt+Insert — the owner keeps offering it. */
    onCreate: (name: string) => void;
    onClose: () => void;
  } = $props();

  let query = $state('');
  let selected = $state(untrack(() => value));
  let expanded = $state(new Set<string>());
  /** The name being typed for a new package; `null` when not making one. */
  let creating = $state<string | null>(null);
  let tree = $state<TreeController | undefined>();
  let filterEl = $state<HTMLInputElement | undefined>();
  let createEl = $state<HTMLInputElement | undefined>();

  const nodes = $derived(buildPackageTree(entries));
  const shown = $derived(filterTree(nodes, query));
  /** While filtering every branch is open: the point is to see the matches. */
  const open = $derived(query.trim() ? new Set(branchIds(shown)) : expanded);
  const rows = $derived(visibleRows(shown, open));
  const known = $derived(new Set(entries.map((e) => e.name)));
  const createProblem = $derived.by(() => {
    if (creating === null) return null;
    const name = creating.trim();
    if (!name) return 'Type the package';
    if (known.has(name)) return `${name} already exists`;
    return packageProblem(name);
  });

  // Open the rows leading to the package the field holds, so it is on screen and selected.
  $effect(() => {
    const path = untrack(() => pathTo(nodes, value));
    if (path.length) expanded = new Set(path);
    void tick().then(() => untrack(() => tree?.scrollToId(value, 'center')));
  });

  /** A filter that hides the selected row selects the first match instead. */
  $effect(() => {
    const ids = rows.map((r) => r.id);
    untrack(() => {
      if (query.trim() && !ids.includes(selected) && ids.length) selected = firstMatch() ?? ids[0];
    });
  });

  function firstMatch(): string | undefined {
    const q = query.trim().toLowerCase();
    return rows.find((r) => r.id.toLowerCase().includes(q))?.id;
  }

  function select(id: string) {
    selected = id;
    void tick().then(() => tree?.scrollToId(id, 'nearest'));
  }

  function setExpanded(id: string, next: boolean) {
    const s = new Set(expanded);
    if (next) s.add(id); else s.delete(id);
    expanded = s;
  }

  function move(delta: number) {
    if (!rows.length) return;
    const at = rows.findIndex((r) => r.id === selected);
    const next = at < 0 ? 0 : Math.max(0, Math.min(rows.length - 1, at + delta));
    select(rows[next].id);
  }

  function current(): PackageNode | undefined {
    return rows.find((r) => r.id === selected);
  }

  function right() {
    const node = current();
    if (!node?.children.length) return;
    if (!open.has(node.id)) setExpanded(node.id, true);
    else select(node.children[0].id);
  }

  function left() {
    const node = current();
    if (!node) return;
    if (node.children.length && open.has(node.id) && !query.trim()) { setExpanded(node.id, false); return; }
    const parent = parentOf(shown, node.id);
    if (parent) select(parent.id);
  }

  function pick() {
    if (!selected) return;
    onPick(selected);
  }

  function startCreate() {
    creating = selected ? `${selected}.` : '';
    void tick().then(() => {
      createEl?.focus();
      createEl?.setSelectionRange(createEl.value.length, createEl.value.length);
    });
  }

  function confirmCreate() {
    if (creating === null || createProblem) return;
    const name = creating.trim();
    onCreate(name);
    creating = null;
    query = '';
    expanded = new Set([...expanded, ...pathTo(buildPackageTree([...entries, { name, classes: 0, created: true }]), name)]);
    select(name);
    void tick().then(() => filterEl?.focus());
  }

  function onFilterKey(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') { e.preventDefault(); move(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); move(-1); }
    else if (e.key === 'PageDown') { e.preventDefault(); move(10); }
    else if (e.key === 'PageUp') { e.preventDefault(); move(-10); }
    // ← → walk the tree only while the caret has nowhere to go in the filter.
    else if (e.key === 'ArrowRight' && (!query || filterEl?.selectionStart === query.length)) { e.preventDefault(); right(); }
    else if (e.key === 'ArrowLeft' && (!query || filterEl?.selectionStart === 0)) { e.preventDefault(); left(); }
    else if (e.key === 'Insert' && e.altKey) { e.preventDefault(); startCreate(); }
    else if (e.key === 'Enter') { e.preventDefault(); pick(); }
  }

  function onCreateKey(e: KeyboardEvent) {
    if (e.key === 'Enter') { e.preventDefault(); confirmCreate(); }
    else if (e.key === 'Escape') {
      // Esc leaves the new-package row, not the dialog.
      e.preventDefault();
      e.stopPropagation();
      creating = null;
      void tick().then(() => filterEl?.focus());
    }
  }
</script>

<Modal {onClose} width="520px" height="560px" padBody={false} ariaLabel={title}>
  {#snippet header()}
    <ModalHeader {onClose}>
      <Package size={14} />
      <span class="modal-title">{title}</span>
    </ModalHeader>
  {/snippet}

  <div class="pc">
    <div class="pc-top">
      <Input
        bind:value={query}
        bind:element={filterEl}
        block
        size="sm"
        placeholder="Filter packages"
        ariaLabel="Filter packages"
        attrs={{ 'data-modal-autofocus': '' }}
        onkeydown={onFilterKey}
      />
      {#if creating !== null}
        <div class="pc-new">
          <FolderPlus size={13} />
          <Input
            value={creating}
            bind:element={createEl}
            block
            size="sm"
            ariaLabel="New package"
            error={createProblem && creating.trim() ? createProblem : null}
            oninput={(v) => (creating = v)}
            onkeydown={onCreateKey}
          />
        </div>
      {/if}
    </div>

    <div class="pc-tree">
      <Tree
        bind:this={tree}
        nodes={shown}
        expandedIds={open}
        onExpandToggle={(id, next) => setExpanded(id, next)}
        selectedId={selected}
        selectable={() => true}
        toggleOnClick={false}
        onSelect={(n) => { selected = n.id; }}
        onActivate={(n) => { selected = n.id; pick(); }}
        rowTitle={(n) => n.id}
        guides
        ariaLabel="Packages"
      >
        {#snippet row({ node }: RowSnippetCtx<PackageNode>)}
          <span class="tree-icon pc-icon" class:pc-icon-new={node.created}><Package size={13} /></span>
          <span class="pc-label">{node.label}</span>
          {#if node.created}<span class="pc-meta pc-meta-new">new</span>
          {:else if node.classes}<span class="pc-meta">{node.classes}</span>{/if}
        {/snippet}
        {#snippet emptyState()}
          <div class="pc-empty">{query ? 'No package matches' : 'No packages yet — Alt+Insert makes one'}</div>
        {/snippet}
      </Tree>
    </div>
  </div>

  {#snippet footer()}
    <ModalFooter align="end">
      <span class="pc-keys">
        <Kbd keys={['Alt', 'Insert']} size="sm" /> new package
        <Kbd keys={["←"]} size="sm" /><Kbd keys={["→"]} size="sm" /> fold
      </span>
      <Button variant="ghost" size="sm" onclick={startCreate}>New package…</Button>
      <Button variant="ghost" size="sm" onclick={onClose}>Cancel</Button>
      <Button variant="primary" size="sm" disabled={!selected} tooltip={{ content: 'Choose', shortcut: 'Enter' }} onclick={pick}>Choose</Button>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  .pc { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .pc-top { display: flex; flex-direction: column; gap: 6px; padding: 10px 10px 6px; }
  .pc-new { display: flex; align-items: center; gap: 6px; color: var(--accent); }
  .pc-tree { flex: 1; min-height: 0; overflow-y: auto; padding: 0 4px 6px; }
  .pc-icon { color: var(--text-secondary); }
  .pc-icon-new { color: var(--accent); }
  .pc-label { font-family: var(--font-code); font-size: var(--font-size-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pc-meta { margin-left: auto; padding-right: 6px; color: var(--text-disabled); font-size: 11px; }
  .pc-meta-new { color: var(--accent); }
  .pc-empty { padding: 16px; color: var(--text-disabled); font-size: var(--font-size-sm); }
  .pc-keys { display: inline-flex; align-items: center; gap: 5px; margin-right: auto; color: var(--text-disabled); font-size: 11px; }
</style>
