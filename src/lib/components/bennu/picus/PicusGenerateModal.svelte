<script lang="ts">
  /**
   * Generate entities from tables — the reverse of the Entities tab. Tick one table or several: each
   * becomes a file of its own, listed across the top of the preview, and what is chosen on the left
   * (where they go, how they map) holds for every one. The class name and the associations are each
   * table's, set on the one shown.
   *
   * What an entity is made of is decided here ({@link entityContext}); how it is written is the
   * project's `entity` template (Settings › Templates), rendered by the backend. The style — Lombok,
   * fluent, constructors, equality — is Settings › Java › Code Style › Entities.
   *
   * Keyboard: the table filter is focused on open; Tab walks to the checklist, the package (Shift+Enter
   * opens the tree) and the options; Ctrl+Enter creates every file.
   */
  import { untrack } from 'svelte';
  import { FilePlus, Settings2, Wand2 } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import ChipBar from '$lib/components/shared/ui/ChipBar.svelte';
  import CodePreview from '$lib/components/shared/ui/CodePreview.svelte';
  import CopyButton from '$lib/components/shared/ui/CopyButton.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import FormField from '$lib/components/shared/ui/FormField.svelte';
  import FormSection from '$lib/components/shared/ui/FormSection.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Select from '$lib/components/shared/ui/Select.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import { tableDetail } from '$lib/ipc/picus/db';
  import { createFileFromTemplate, renderTemplate, type RenderedTemplate } from '$lib/ipc/bennu/templates';
  import { bennuPicusStore } from '$lib/stores/bennu/picus.svelte';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
  import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
  import { javaKindStore } from '$lib/stores/bennu/java-kinds.svelte';
  import { packagesStore } from '$lib/stores/bennu/packages.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import type { TableInfo } from '$lib/types/picus';
  import { languageForPath } from '../languages';
  import PackageField from '../packages/PackageField.svelte';
  import { folderOfPackage, packageProblem } from '../packages/package-picker';
  import { nameKey, tableNameOf } from './entity-check';
  import { entityClassName, entityContext, foreignKeyAssociations, type JoinTweak, type PersistenceApi } from './entity-generate';
  import { openAt } from './open-at';
  import PicusJoinOptions from './PicusJoinOptions.svelte';
  import PicusTableChecklist from './PicusTableChecklist.svelte';

  let { onClose }: { onClose: () => void } = $props();

  const root = $derived(projectStore.project?.root ?? '');
  const allTables = $derived(bennuPicusStore.tables.filter((t) => t.kind === 'table'));
  const entities = $derived(bennuPicusStore.model?.entities ?? []);
  /** The project's entity for a table, so an association points at a class that exists. */
  const entityByTable = $derived(
    new Map(entities.filter((e) => e.kind === 'entity').map((e) => [nameKey(tableNameOf(e)), e.simple])),
  );
  const entityOf = (t: string) => entityByTable.get(nameKey(t)) ?? null;

  /** Where the project's entities live, most used first — offered first, each with how many. */
  const entityPackages = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const e of entities) {
      const pkg = e.fqcn.includes('.') ? e.fqcn.slice(0, e.fqcn.lastIndexOf('.')) : '';
      if (pkg) counts.set(pkg, (counts.get(pkg) ?? 0) + 1);
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]).map(([name, n]) => ({ name, note: `${n} ${n === 1 ? 'entity' : 'entities'}` }));
  });

  /** The source root an existing entity sits under — `src/main/java` is a convention, not a rule. */
  const entityRoot = $derived.by(() => {
    const sample = entities[0];
    if (!sample) return null;
    const rel = `${sample.fqcn.replace(/\./g, '/')}.java`;
    const file = sample.file.replace(/\\/g, '/');
    return file.endsWith(rel) ? file.slice(0, file.length - rel.length - 1) : null;
  });
  const mainRoots = $derived(packagesStore.roots.filter((r) => !r.test));
  let rootChoice = $state<string | null>(null);
  const sourceRoot = $derived(rootChoice ?? entityRoot ?? mainRoots[0]?.path ?? `${root.replace(/\\/g, '/')}/src/main/java`);

  /** `jakarta.persistence` from Java 17 (Spring Boot 3 / Jakarta EE 9), `javax` before. */
  const defaultApi = $derived<PersistenceApi>(
    (() => {
      const v = projectStore.project?.jdk?.version ?? '';
      const major = Number(v.startsWith('1.') ? v.slice(2) : v);
      return major >= 17 ? 'jakarta' : 'javax';
    })(),
  );

  let selected = $state<string[]>(untrack(() => (bennuPicusStore.generating?.table ? [bennuPicusStore.generating.table] : [])));
  let active = $state<string>(untrack(() => bennuPicusStore.generating?.table ?? ''));
  let pkg = $state(untrack(() => entityPackages[0]?.name ?? ''));
  let apiOverride = $state<PersistenceApi | null>(null);
  let associations = $state(true);
  let generatedIds = $state(true);
  let immutable = $state(false);
  /** Per table: the class name typed, and each foreign key's association. */
  let classNames = $state<Record<string, string>>({});
  let joins = $state<Record<string, Record<string, Partial<JoinTweak>>>>({});
  let busy = $state(false);

  const api = $derived(apiOverride ?? defaultApi);
  const problem = $derived(packageProblem(pkg));

  // The model can arrive after the dialog: the package starts where most entities are, once known.
  let pkgTouched = false;
  $effect(() => {
    const first = entityPackages[0]?.name;
    untrack(() => { if (first && !pkgTouched && !pkg) pkg = first; });
  });

  // The table shown is one of those ticked: the last ticked when it goes, the first when none was.
  $effect(() => {
    const ticked = selected;
    untrack(() => {
      if (!ticked.includes(active)) active = ticked[ticked.length - 1] ?? '';
    });
  });

  // The snapshot carries columns but no constraints; the detail adds the foreign keys the associations
  // are made from, and the column defaults the generated ids are read off. Read once per table.
  let details = $state<Record<string, TableInfo>>({});
  $effect(() => {
    const id = bennuPicusStore.selectedId;
    for (const name of selected) {
      if (!id || untrack(() => details[name])) continue;
      void tableDetail(id, name).then((d) => { details = { ...details, [name]: d }; }).catch(() => {});
    }
  });
  const tableOf = (name: string) => details[name] ?? allTables.find((t) => t.name === name) ?? null;
  const classOf = (name: string) => {
    const typed = classNames[name]?.trim();
    const t = tableOf(name);
    return typed || (t ? entityClassName(t) : name);
  };

  function contextOf(name: string) {
    const t = tableOf(name);
    if (!t) return null;
    return entityContext(t, {
      packageName: pkg.trim(),
      api, associations, generatedIds, immutable,
      joins: joins[name] ?? {},
      entityOfTable: entityOf,
      lombok: bennuSettingsStore.entityLombok,
      fluent: bennuSettingsStore.entityFluent,
      constructors: bennuSettingsStore.entityConstructors,
      builder: bennuSettingsStore.entityBuilder,
      equals: bennuSettingsStore.entityEquals,
    }, classOf(name));
  }

  function render(name: string): Promise<RenderedTemplate> | null {
    const context = contextOf(name);
    if (!context || !root) return null;
    return renderTemplate({
      root,
      kind: 'entity',
      directory: folderOfPackage(sourceRoot, pkg.trim()),
      name: context.name,
      parameters: context as unknown as Record<string, unknown>,
    });
  }

  // The table shown, rendered as its choices change.
  let preview = $state<RenderedTemplate | null>(null);
  let error = $state<string | null>(null);
  $effect(() => {
    const job = active && !problem ? () => render(active) : null;
    // Read synchronously what the render depends on, so a change renders again.
    void [pkg, api, associations, generatedIds, immutable, classNames[active], joins[active], details[active], sourceRoot];
    void [bennuSettingsStore.entityLombok, bennuSettingsStore.entityFluent, bennuSettingsStore.entityConstructors, bennuSettingsStore.entityBuilder, bennuSettingsStore.entityEquals];
    if (!job) { preview = null; return; }
    let live = true;
    const timer = setTimeout(() => {
      job()?.then((r) => { if (live) { preview = r; error = null; } })
        .catch((e) => { if (live) error = String(e); });
    }, 150);
    return () => { live = false; clearTimeout(timer); };
  });

  const foreignKeys = $derived.by(() => {
    const t = active ? tableOf(active) : null;
    return t && associations ? foreignKeyAssociations(t, entityOf) : [];
  });
  const chips = $derived(selected.map((name) => ({ id: name, label: `${classOf(name)}.java`, tone: entityOf(name) ? ('warning' as const) : undefined })));
  const styleSummary = $derived(
    [
      bennuSettingsStore.entityLombok ? 'Lombok' : 'written accessors',
      bennuSettingsStore.entityFluent ? 'fluent' : null,
      bennuSettingsStore.entityConstructors === 'all-args' ? 'all-args constructor' : null,
      bennuSettingsStore.entityLombok && bennuSettingsStore.entityBuilder ? '@Builder' : null,
      bennuSettingsStore.entityEquals === 'id' ? 'equals by id' : null,
    ].filter(Boolean).join(' · '),
  );

  async function create() {
    if (!root || busy || !selected.length || problem) return;
    busy = true;
    const created: string[] = [];
    const skipped: string[] = [];
    try {
      for (const name of selected) {
        const r = await render(name);
        if (!r?.file) continue;
        // A generator never overwrites a class that exists.
        if (r.exists) { skipped.push(classOf(name)); continue; }
        javaKindStore.observe(r.file, r.text);
        await createFileFromTemplate(root, r.file, r.text);
        created.push(r.file);
      }
      await projectStore.refreshTree();
      if (skipped.length) toastStore.show(`${skipped.join(', ')} already ${skipped.length === 1 ? 'exists' : 'exist'} — not overwritten`, 'warning');
      if (created.length) {
        if (created.length > 1) toastStore.show(`Created ${created.length} entities`, 'success');
        onClose();
        openAt(created[0], 0);
      }
    } catch (e) {
      toastStore.show(`Could not create the entities: ${e}`, 'error');
    } finally {
      busy = false;
    }
  }

  function tweakJoin(column: string, tweak: Partial<JoinTweak>) {
    const mine = joins[active] ?? {};
    joins = { ...joins, [active]: { ...mine, [column]: { ...mine[column], ...tweak } } };
  }
</script>

<Modal {onClose} width="1040px" height="680px" padBody={false} ariaLabel="Generate entities from tables" onSubmit={() => void create()}>
  {#snippet header()}
    <ModalHeader {onClose}>
      <Wand2 size={14} />
      <span class="modal-title">Generate entity</span>
      {#if bennuPicusStore.selected}<span class="from">from <code>{bennuPicusStore.selected.name}</code></span>{/if}
    </ModalHeader>
  {/snippet}

  {#if allTables.length === 0}
    <EmptyState message="No tables loaded." description="Connect and refresh to list the tables you can generate from." />
  {:else}
    <div class="gen">
      <div class="left">
        <FormSection label="Tables" first>
          <PicusTableChecklist
            tables={allTables.map((t) => ({ name: t.name, columns: t.columns.length }))}
            mapped={(t) => entityOf(t) !== null}
            bind:selected
          />
        </FormSection>

        <FormSection label={selected.length > 1 ? `Destination · for all ${selected.length}` : 'Destination'}>
          {#if mainRoots.length > 1}
            <FormField label="Module">
              <Select fill size="sm" ariaLabel="Module" value={sourceRoot}
                options={mainRoots.map((r) => ({ value: r.path, label: r.module || '(root)' }))}
                onchange={(v) => (rootChoice = v)} />
            </FormField>
          {/if}
          <FormField label="Package">
            <PackageField value={pkg} {sourceRoot} preferred={entityPackages} onchange={(p) => { pkgTouched = true; pkg = p; }} />
          </FormField>
        </FormSection>

        <FormSection label="This generation">
          <FormField label="Persistence API">
            <Select fill size="sm" ariaLabel="Persistence API" value={api}
              onchange={(v) => (apiOverride = v as PersistenceApi)}
              options={[{ value: 'jakarta', label: 'jakarta.persistence' }, { value: 'javax', label: 'javax.persistence' }]} />
          </FormField>
          <Toggle size="sm" label="Associations from foreign keys" description="@ManyToOne instead of a plain column"
            checked={associations} onchange={(v) => (associations = v)} />
          <Toggle size="sm" label="Generated ids" description="@GeneratedValue for a serial or sequence key"
            checked={generatedIds} onchange={(v) => (generatedIds = v)} />
          <Toggle size="sm" label="Immutable" description="@Immutable, and no setters"
            checked={immutable} onchange={(v) => (immutable = v)} />
        </FormSection>

        <FormSection label="Entity style">
          <div class="style">
            <span class="style-text">{styleSummary}</span>
            <Button variant="ghost" size="xs" onclick={() => bennuUiStore.openSettings('style')}>
              {#snippet iconStart()}<Settings2 size={12} />{/snippet}
              Settings…
            </Button>
          </div>
        </FormSection>
      </div>

      <div class="right">
        {#if selected.length === 0}
          <EmptyState message="Tick a table." description="One file per table; each is previewed here before anything is written." />
        {:else}
          <ChipBar items={chips} selected={active} size="sm" tintInactive ariaLabel="One file per table" onSelect={(id) => { if (typeof id === 'string') active = id; }} />
          <div class="classrow">
            <FormField label="Class">
              <Input size="sm" value={classNames[active] ?? ''} placeholder={classOf(active)} ariaLabel="Class name"
                oninput={(v) => (classNames = { ...classNames, [active]: v })} />
            </FormField>
            <span class="table">table <code>{active}</code>{#if entityOf(active)} · mapped by <code>{entityOf(active)}</code>{/if}</span>
          </div>
          <PicusJoinOptions associations={foreignKeys} joins={joins[active] ?? {}} onchange={tweakJoin} />
          {#if error}<Alert variant="error" compact text={error} />{/if}
          {#if preview?.exists}<Alert variant="warning" compact text={`${classOf(active)}.java already exists — it is skipped, never overwritten.`} />{/if}
          <div class="src">
            {#if preview}<CodePreview text={preview.text} language={languageForPath('Entity.java')} />{/if}
          </div>
          {#if preview?.file}<p class="path" use:tooltip={preview.file}>{preview.file}</p>{/if}
        {/if}
      </div>
    </div>
  {/if}

  {#snippet footer()}
    <ModalFooter align="between" hint={selected.length > 1 ? `creates ${selected.length} files` : 'creates the file'}>
      <div class="actions">
        {#if preview}<CopyButton value={preview.text} variant="inline" label="Copy" />{/if}
        <Button variant="ghost" size="sm" onclick={onClose}>Cancel</Button>
        <Button size="sm" variant="primary" loading={busy} disabled={!selected.length || !!problem} onclick={() => void create()}>
          {#snippet iconStart()}<FilePlus size={13} />{/snippet}
          {selected.length > 1 ? `Create ${selected.length} entities` : `Create${active ? ` ${classOf(active)}.java` : ''}`}
        </Button>
      </div>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  .from { font-size: var(--font-size-xs); color: var(--text-muted); }
  .gen { display: grid; grid-template-columns: 340px minmax(0, 1fr); height: 100%; min-height: 0; }
  .left {
    display: flex; flex-direction: column; gap: 4px; padding: 12px 14px; overflow-y: auto; min-width: 0;
    border-right: 1px solid var(--border-subtle);
  }
  .style { display: flex; align-items: center; gap: 8px; }
  .style-text { flex: 1; min-width: 0; font-size: var(--font-size-xs); color: var(--text-secondary); }
  .right { display: flex; flex-direction: column; gap: 8px; padding: 12px 14px; min-width: 0; min-height: 0; }
  .classrow { display: flex; align-items: flex-end; gap: 12px; }
  .table { font-size: var(--font-size-xs); color: var(--text-muted); padding-bottom: 6px; }
  .src { flex: 1; min-height: 0; overflow: hidden; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); }
  .path { margin: 0; font-size: 10.5px; color: var(--text-muted); font-family: var(--font-mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; direction: rtl; text-align: left; }
  .actions { display: flex; align-items: center; gap: 8px; }
</style>
