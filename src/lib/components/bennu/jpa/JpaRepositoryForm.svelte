<script lang="ts" module>
  /** What the form has chosen — the repository half of a `jpaGenerate` request. */
  export interface RepositoryChoice {
    package: string;
    name: string;
    base: string;
    specification: boolean;
    annotate: boolean;
    methods: string[];
  }
</script>

<script lang="ts">
  /**
   * Generate repository's form: where it goes, what it extends, and its derived methods.
   *
   * Opens on the project's answers ({@link jpaRepositoryDefaults}): the package its convention gives,
   * with why, the base most repositories extend, the id read off the entity, and the finders worth
   * having. A derived method typed in is completed from the entity's properties and checked by the
   * backend as it is typed — a name that resolves to nothing fails the application at start-up, so
   * it is refused here instead.
   *
   * Keyboard: Tab walks package → name → base → extras → methods; Enter in the method field adds it.
   */
  import { untrack } from 'svelte';
  import { X } from 'lucide-svelte';
  import FormSection from '$lib/components/shared/ui/FormSection.svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import Checkbox from '$lib/components/shared/ui/Checkbox.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import SuggestInput from '$lib/components/shared/ui/SuggestInput.svelte';
  import PackageField from '../packages/PackageField.svelte';
  import { jpaDerivedMethod, jpaRepositoryDefaults, type JpaRepositoryDefaults } from '$lib/ipc/bennu/jpa';
  import { derivedNameSuggest } from './repository-form';

  let {
    root,
    entity,
    entityName,
    hasRepository,
    first = false,
    choice = $bindable(),
  }: {
    root: string;
    /** The entity, fully qualified. */
    entity: string;
    /** Its simple name. */
    entityName: string;
    /** A repository already manages it. */
    hasRepository: boolean;
    first?: boolean;
    choice: RepositoryChoice | null;
  } = $props();

  let defaults = $state<JpaRepositoryDefaults | null>(null);
  let pkg = $state('');
  let name = $state('');
  let base = $state('');
  let specification = $state(false);
  let annotate = $state(false);
  /** Suggested methods ticked, and the ones typed — in the order they were added. */
  let ticked = $state<string[]>([]);
  let typed = $state<string[]>([]);
  let draft = $state('');
  /** What the backend says of the draft: its declaration, or why it is not a derived method. */
  let check = $state<{ ok: boolean; text: string } | null>(null);

  // Defaults per entity: a new entity starts the form over.
  $effect(() => {
    const at = entity;
    let live = true;
    defaults = null;
    void jpaRepositoryDefaults(root, at).then((d) => {
      if (!live) return;
      defaults = d;
      untrack(() => {
        pkg = d.package;
        name = '';
        base = d.base;
        ticked = [];
        typed = [];
      });
    }).catch(() => {});
    return () => { live = false; };
  });

  // The draft checked as it is typed.
  $effect(() => {
    const text = draft.trim();
    const at = entity;
    if (!text) { check = null; return; }
    let live = true;
    const timer = setTimeout(() => {
      jpaDerivedMethod(root, at, text)
        .then((declaration) => { if (live) check = { ok: true, text: declaration }; })
        .catch((e) => { if (live) check = { ok: false, text: e instanceof Error ? e.message : String(e) }; });
    }, 180);
    return () => { live = false; clearTimeout(timer); };
  });

  $effect(() => {
    choice = defaults
      ? { package: pkg.trim(), name: name.trim(), base, specification, annotate, methods: [...ticked, ...typed] }
      : null;
  });

  const BASE_NOTES: Record<string, string> = {
    JpaRepository: 'paging, sorting, flush and batch deletes',
    ListCrudRepository: 'CRUD returning lists',
    CrudRepository: 'the plain CRUD',
    PagingAndSortingRepository: 'paging and sorting, no CRUD',
  };

  const baseOptions = $derived(
    (defaults?.bases ?? []).map((b) => ({
      value: b.name,
      label: b.name,
      description: b.uses ? `${b.uses} in the project` : BASE_NOTES[b.name] ?? '',
    })),
  );

  function addDraft() {
    const text = draft.trim();
    if (!text || !check?.ok) return;
    if (!typed.includes(text) && !ticked.includes(text)) typed = [...typed, text];
    draft = '';
    check = null;
  }

  function onDraftKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.ctrlKey && !e.metaKey) { e.preventDefault(); addDraft(); }
  }
</script>

<FormSection label="Destination" {first}>
  <FormRow label="Package" description={defaults?.package_why} wideControl>
    <PackageField
      value={pkg}
      sourceRoot={defaults?.source_root}
      preferred={defaults ? [{ name: defaults.package, note: defaults.package_why }] : []}
      onchange={(p) => (pkg = p)}
      autofocus={first}
    />
  </FormRow>
  <FormRow label="Name" wideControl>
    <Input value={name} size="sm" block placeholder={`${entityName}Repository`} ariaLabel="Repository name" oninput={(v) => (name = v)} />
  </FormRow>
  {#if hasRepository}
    <Alert
      variant="info"
      compact
      text="A repository already manages this entity. A second one is legal — a read-only or projection-only repository beside the main one — but check that is what you meant."
    />
  {/if}
</FormSection>

<FormSection label="Extends">
  <RadioGroup value={base} options={baseOptions} appearance="card" size="sm" block onchange={(v) => (base = v)} />
  {#if defaults}
    <FormRow label="Id" description={defaults.id_field ? `the type of ${entityName}.${defaults.id_field}` : 'no @Id field the model could read — a guess'}>
      <code class="rf-id">{defaults.id_type}</code>
    </FormRow>
  {/if}
</FormSection>

<FormSection label="Also">
  <Toggle checked={specification} size="sm" label="JpaSpecificationExecutor — queries built from Specifications" onchange={(v) => (specification = v)} />
  <Toggle checked={annotate} size="sm" label="@Repository — Spring Data does not need it" onchange={(v) => (annotate = v)} />
</FormSection>

<FormSection label="Methods">
  {#each defaults?.suggestions ?? [] as s (s.name)}
    <Checkbox
      checked={ticked.includes(s.name)}
      labelSize="xs"
      onchange={(on) => (ticked = on ? [...ticked, s.name] : ticked.filter((m) => m !== s.name))}
      ariaLabel={s.name}
    >
      <code>{s.name}</code> <span class="rf-why">{s.why}</span>
    </Checkbox>
  {/each}
  {#each typed as m (m)}
    <div class="rf-typed">
      <code>{m}</code>
      <IconButton tooltip={`Remove ${m}`} size={20} onclick={() => (typed = typed.filter((t) => t !== m))}><X size={12} /></IconButton>
    </div>
  {/each}
  <SuggestInput
    value={draft}
    suggest={(text, caret) => derivedNameSuggest(text, caret, defaults?.properties ?? [])}
    placeholder="findByCodeAndStatus, existsByUuid…"
    ariaLabel="Add a derived method"
    error={check && !check.ok ? check.text : null}
    onkeydown={onDraftKey}
    oninput={(v) => (draft = v)}
  />
  <p class="rf-note">
    {#if check?.ok}<code>{check.text}</code> — Enter adds it
    {:else}A derived method, checked against {entityName} as you type; Enter adds it.{/if}
  </p>
</FormSection>

<style>
  .rf-id { font-family: var(--font-code); font-size: var(--font-size-sm); color: var(--text-primary); }
  .rf-why { color: var(--text-disabled); }
  .rf-typed { display: flex; align-items: center; gap: 6px; font-size: var(--font-size-xs); }
  .rf-typed code { font-family: var(--font-code); }
  .rf-note { margin: 2px 0 0; font-size: 11px; color: var(--text-disabled); }
  .rf-note code { font-family: var(--font-code); color: var(--text-secondary); }
</style>
