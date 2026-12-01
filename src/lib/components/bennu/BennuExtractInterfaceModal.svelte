<script lang="ts">
  /**
   * BennuExtractInterfaceModal — *Extract interface* from the class or record under the caret.
   *
   * Opens off the caret context the editor captured (`bennuRefactorStore.extractInterfaceCtx`): the
   * backend finds the type from it and answers with its public instance methods (a record's
   * components as their accessors), the project's packages and the source root a package is
   * relative to. The user names the interface, picks its package and ticks the methods; on confirm
   * the backend plans the new file, the `implements` clause, the `@Override`s and the import, and
   * the plan goes to the editor (`onApply`), which owns the buffer and writes it as one undo.
   *
   * Keyboard-first: the name field is focused once the class is read, Tab walks name → package →
   * "all" → the method list (one stop: ↑↓ walk it, Space ticks, Ctrl/Cmd+A all), Ctrl/Cmd+Enter
   * applies, Esc cancels.
   */
  import { Layers } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import FormField from '$lib/components/shared/ui/FormField.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Checkbox from '$lib/components/shared/ui/Checkbox.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import { listNav } from '$lib/components/shared/ui/list-nav';
  import PackageField from './packages/PackageField.svelte';
  import { bennuRefactorStore } from '$lib/stores/bennu/refactor.svelte';
  import {
    extractInterfaceModel,
    extractInterfacePlan,
    type InterfaceModel,
    type RefactorPlan,
  } from '$lib/ipc/bennu/refactor';

  let { onApply, onClose }: { onApply: (plan: RefactorPlan) => void; onClose: () => void } = $props();

  const ctx = $derived(bennuRefactorStore.extractInterfaceCtx);

  let model = $state<InterfaceModel | null>(null);
  let loading = $state(true);
  let loadError = $state('');
  let name = $state('');
  let pkg = $state('');
  let ticked = $state<Set<string>>(new Set());
  let planError = $state('');
  let applying = $state(false);

  // The model is read once per opening: the dialog is modal, so the buffer cannot change under it.
  $effect(() => {
    const c = ctx;
    if (!c) return;
    loading = true;
    void extractInterfaceModel(c.file, c.source, c.offset)
      .then((m) => {
        model = m;
        loadError = m ? '' : 'Place the caret inside a class or a record, then run Extract interface.';
        if (m) {
          name = m.default_name;
          pkg = m.package;
          ticked = new Set(m.methods.filter((x) => x.selected && !x.blocked).map((x) => x.id));
        }
      })
      .catch((e) => { loadError = String(e); })
      .finally(() => { loading = false; });
  });

  const JAVA_IDENT = /^[A-Za-z_$][A-Za-z0-9_$]*$/;
  const usable = $derived((model?.methods ?? []).filter((m) => !m.blocked));
  const nameError = $derived(
    !name.trim() ? null
      : !JAVA_IDENT.test(name.trim()) ? 'Not a valid Java name'
      : name.trim() === model?.type_name ? 'Pick a name other than the class’s own'
      : null,
  );
  const allTicked = $derived(usable.length > 0 && usable.every((m) => ticked.has(m.id)));
  const someTicked = $derived(usable.some((m) => ticked.has(m.id)));
  const canApply = $derived(
    !!model && !!model.source_root && JAVA_IDENT.test(name.trim()) && !nameError && ticked.size > 0 && !applying,
  );

  function toggle(id: string, on: boolean) {
    const next = new Set(ticked);
    if (on) next.add(id); else next.delete(id);
    ticked = next;
    planError = '';
  }

  function toggleAll(on: boolean) {
    ticked = new Set(on ? usable.map((m) => m.id) : []);
    planError = '';
  }

  async function apply() {
    const c = ctx;
    const m = model;
    if (!c || !m || !canApply) return;
    applying = true;
    planError = '';
    try {
      const plan = await extractInterfacePlan(c.file, c.source, c.offset, {
        name: name.trim(),
        package: pkg,
        source_root: m.source_root,
        // Source order, whatever order they were ticked in.
        methods: m.methods.filter((x) => ticked.has(x.id)).map((x) => x.id),
      });
      onApply(plan);
    } catch (e) {
      planError = String(e);
    } finally {
      applying = false;
    }
  }

</script>

<!-- Ctrl+Enter through the Modal, which answers only while it is on top: the package chooser it opens
     handles its own and never reaches this one. -->
<Modal {onClose} width="680px" height="580px" padBody={false} ariaLabel="Extract interface" onSubmit={() => void apply()}>
  {#snippet header()}
    <ModalHeader {onClose}>
      <Layers size={14} />
      <span class="modal-title">Extract interface</span>
      {#if model}<span class="hdr-type">{model.type_name}</span>{/if}
    </ModalHeader>
  {/snippet}

  <div class="body">
    {#if loadError}
      <EmptyState message={loadError} />
    {:else if loading || !model}
      <EmptyState message="Reading the class…" />
    {:else}
      <div class="fields">
        <FormField label="Interface name" error={nameError}>
          <Input bind:value={name} placeholder={model.default_name} error={nameError} ariaLabel="Interface name" autofocus />
        </FormField>
        <FormField label="Package" hint={model.source_root ? undefined : 'The source folder could not be worked out from this file’s package.'}>
          <PackageField value={pkg} sourceRoot={model.source_root || undefined} preferred={model.package ? [{ name: model.package, note: 'beside ' + model.type_name }] : []} onchange={(p) => (pkg = p)} />
        </FormField>
      </div>

      <div class="list-head">
        <Checkbox
          checked={allTicked}
          indeterminate={someTicked && !allTicked}
          label="Methods to extract"
          disabled={usable.length === 0}
          onchange={toggleAll}
        />
        <span class="count">{ticked.size} of {model.methods.length}</span>
      </div>

      {#if model.methods.length === 0}
        <EmptyState message={`${model.type_name} has no public instance methods to extract.`} />
      {:else}
        <ul class="methods" aria-label="Methods" use:listNav={{ selector: 'input[type=checkbox]', roving: true, toggleAll: true, pageKeys: true }}>
          {#each model.methods as m (m.id)}
            <li class="row" class:blocked={!!m.blocked} title={m.blocked || undefined}>
              <Checkbox
                checked={ticked.has(m.id)}
                disabled={!!m.blocked}
                ariaLabel={m.signature}
                onchange={(on) => toggle(m.id, on)}
              >
                <span class="sig">{m.signature}</span>
              </Checkbox>
              {#if m.kind === 'component'}<span class="tag">component</span>{/if}
              {#if m.blocked}<span class="why">{m.blocked}</span>{/if}
            </li>
          {/each}
        </ul>
      {/if}

      {#if planError}
        <div class="err"><Alert variant="error" text={planError} /></div>
      {/if}
    {/if}
  </div>

  {#snippet footer()}
    <ModalFooter align="end">
      <Button variant="secondary" size="sm" onclick={onClose}>Cancel</Button>
      <Button
        variant="primary"
        size="sm"
        onclick={apply}
        disabled={!canApply}
        tooltip={{ content: 'Create the interface and implement it', shortcut: 'Ctrl+Enter' }}
      >
        {applying ? 'Extracting…' : 'Extract interface'}
      </Button>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  .modal-title { font-size: var(--font-size-md); font-weight: 600; color: var(--text-primary); }
  .hdr-type { font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-muted); }

  .body { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .fields {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px 14px;
    padding: 14px 16px 8px;
    flex-shrink: 0;
  }
  .list-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 16px;
    border-top: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }
  .count { font-size: var(--font-size-xs); color: var(--text-muted); }
  .methods { list-style: none; margin: 0; padding: 4px 8px; overflow-y: auto; min-height: 0; flex: 1; }
  .row { display: flex; align-items: center; gap: 8px; padding: 3px 8px; border-radius: var(--radius-sm); }
  .row:hover { background: var(--bg-hover); }
  .row.blocked { opacity: 0.55; }
  .sig { font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-primary); }
  .tag { font-size: var(--font-size-2xs); color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.04em; }
  .why { font-size: var(--font-size-2xs); color: var(--text-muted); font-style: italic; }
  .err { padding: 8px 16px; flex-shrink: 0; }
</style>
