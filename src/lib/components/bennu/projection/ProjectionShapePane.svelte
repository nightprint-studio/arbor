<script lang="ts">
  /**
   * Column 2 — what it looks like: an interface, a record or a class; its name, package and place; the
   * projections it extends; its properties; whether a DTO with `from(…)` comes with it; and what the
   * backend says is wrong.
   */
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Select from '$lib/components/shared/ui/Select.svelte';
  import Checkbox from '$lib/components/shared/ui/Checkbox.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import PaneHeader from '$lib/components/shared/ui/PaneHeader.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import ProjectionProperties from './ProjectionProperties.svelte';
  import ProjectionChecks from './ProjectionChecks.svelte';
  import PackageField from '../packages/PackageField.svelte';
  import type { ProjectionDraft } from './projection-draft.svelte';
  import type { PreferredPackage } from '../packages/package-picker';

  /** The backend's suggestions, the entity's own package first, then its `dto` and `projection`
   *  siblings and where the existing projections live. */
  function packageNotes(packages: string[]): PreferredPackage[] {
    return packages.map((name, i) => ({ name, note: i === 0 ? 'the entity’s' : 'for projections' }));
  }
  import type { JpaLombok, JpaProjectionShape } from '$lib/ipc/bennu/jpa';

  let { draft }: { draft: ProjectionDraft } = $props();

  const name = $derived(draft.name || 'Name');
  /** The backend's complaint about the name itself — taken, a keyword, empty — shown on the field. */
  const nameError = $derived(
    draft.plan?.checks.find((c) => c.level === 'error' && /^(the projection needs a name|`[^`]*` (already exists|is not a name))/.test(c.message))?.message ?? null,
  );
  const shapes = $derived([
    { value: 'interface', label: 'Interface', description: 'closed projection — Spring proxies it' },
    { value: 'record', label: 'Record', description: 'immutable DTO, Java 16+' },
    { value: 'class', label: 'Class', description: 'classic DTO, optional Lombok' },
  ]);
  // The project's classes and records, read the first time an interface is being shaped — the picker
  // below is the only thing that needs them.
  $effect(() => { if (draft.shape === 'interface') draft.loadDtos(); });
  const dtoOptions = $derived([
    { value: '', label: `Write a new record ${draft.name || 'Name'}Dto` },
    ...draft.dtos.map((d) => ({ value: d.fqcn, label: `${d.simple} — ${d.package || '(default package)'}` })),
  ]);
  const where = $derived([
    { value: 'file', label: 'Its own file' },
    ...(draft.hasRepository ? [{ value: 'nested', label: `Nested in ${draft.repository?.simple}` }] : []),
  ]);
  const lombokOptions = [
    { value: 'none', label: 'Plain Java — fields, constructor, getters' },
    { value: 'value', label: 'Lombok @Value' },
    { value: 'getset', label: 'Lombok @Getter @AllArgsConstructor' },
  ];
  const parents = $derived(draft.sources?.projections ?? []);
  const verb = $derived(draft.shape === 'interface' ? 'Extends' : 'Implements');
  const renames = $derived(draft.source === 'query' && draft.rows.some((r) => r.include && r.column && r.column !== r.name));
</script>

<section class="sh" aria-label="What it looks like">
  <PaneHeader title="2 · What it looks like" />
  <div class="sh-body">
    <RadioGroup
      appearance="card" size="sm" block name="projection-shape" value={draft.shape}
      options={shapes.map((s) => ({ ...s, description: `${s.value} ${name} — ${s.description}` }))}
      onchange={(v) => draft.setShape(v as JpaProjectionShape)}
    />

    <div class="sh-grid">
      <label class="sh-field"><span>Name</span><Input value={draft.name} error={nameError} ariaLabel="Name" oninput={(v) => draft.setName(v)} /></label>
      <div class="sh-field"><span>Package</span><PackageField value={draft.pkg} sourceRoot={draft.sourceRoot || undefined} preferred={packageNotes(draft.sources?.packages ?? [])} onchange={(p) => draft.setPkg(p)} /></div>
      <div class="sh-field"><span>Written as</span><Select value={draft.nested ? 'nested' : 'file'} options={where} onchange={(v) => draft.setNested(v === 'nested')} /></div>
      {#if draft.shape === 'class'}
        <div class="sh-field"><span>Boilerplate</span><Select value={draft.lombok} options={lombokOptions} onchange={(v) => draft.setLombok(v as JpaLombok)} /></div>
      {/if}
    </div>

    {#if parents.length}
      <div class="sh-sec">
        <div class="sh-sec-h"><b>{verb} existing projections</b><Badge variant="count" label={String(draft.extendsList.length)} />
          <span class="sh-hint">{draft.shape === 'interface' ? 'one interface, several parents' : 'one DTO usable wherever those projections are expected'}</span></div>
        <div class="sh-parents" role="group" aria-label="Existing projections">
          {#each parents as p (p.fqcn)}
            <div class="sh-parent">
              <Checkbox checked={draft.extendsList.includes(p.simple)} onchange={(on) => draft.toggleExtends(p.simple, on)}>
                <b class="sh-mono">{p.simple}</b>
              </Checkbox>
              <span class="sh-members">{p.members.map((m) => `${m.name}: ${m.type_text}`).join(' · ')}</span>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <div class="sh-sec">
      <div class="sh-sec-h"><b>Properties</b>
        {#if renames}
          <span class="sh-end"><Checkbox checked={draft.rewrite} labelSize="xs" labelTone="muted" label={draft.shape === 'interface' ? 'Rewrite the aliases in the query to match' : 'Aliases follow the names'} onchange={(on) => draft.setRewrite(on)} /></span>
        {/if}
      </div>
      <ProjectionProperties {draft} />
    </div>

    {#if draft.shape === 'interface'}
      <div class="sh-sec">
        <div class="sh-sec-h"><b>Convert to a DTO</b><span class="sh-hint">keep the interface for the query, hand a plain value to the rest of the code</span></div>
        <Checkbox checked={draft.dto} onchange={(on) => draft.setDto(on)}>
          Also write a record <b class="sh-mono">{name}Dto</b> with <span class="sh-mono">static from({name} p)</span>
        </Checkbox>
        <div class="sh-field">
          <span>…or add <b class="sh-mono">from({name})</b> to a DTO you already have</span>
          <Select value={draft.linkDto} options={dtoOptions} searchable onchange={(v) => draft.setLinkDto(v)} />
        </div>
      </div>
    {/if}

    <div class="sh-sec">
      <div class="sh-sec-h"><b>Checks</b></div>
      <ProjectionChecks checks={draft.plan?.checks ?? []} error={draft.planError} />
    </div>
  </div>
</section>

<style>
  .sh { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .sh-body { flex: 1; min-height: 0; overflow: auto; padding: 10px 12px 14px; display: flex; flex-direction: column; gap: 12px; }
  .sh-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 8px 10px; }
  .sh-field { display: flex; flex-direction: column; gap: 3px; min-width: 0; font-size: var(--font-size-xs); color: var(--text-secondary); }
  .sh-field > span { font-weight: 600; }
  .sh-sec { display: flex; flex-direction: column; gap: 6px; }
  .sh-sec-h { display: flex; align-items: center; gap: 8px; font-size: var(--font-size-xs); color: var(--text-secondary); }
  .sh-hint { font-size: var(--font-size-2xs); color: var(--text-muted); }
  .sh-end { margin-left: auto; }
  .sh-mono { font-family: var(--font-code); font-size: var(--font-size-xs); }
  .sh-parents { display: flex; flex-direction: column; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-base); max-height: 150px; overflow: auto; }
  .sh-parent { display: flex; align-items: center; gap: 10px; padding: 3px 10px; }
  .sh-parent:hover { background: var(--bg-hover); }
  .sh-members { margin-left: auto; font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
