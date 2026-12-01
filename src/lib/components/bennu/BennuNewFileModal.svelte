<script lang="ts">
  /**
   * BennuNewFileModal — scaffold a new file in a project directory (the tree "New…" action).
   *
   * Pick a kind and a name; the backend resolves the content and the final path. We write it
   * (encoding-aware), open it, refresh the tree and reveal it. Refuses to overwrite an existing file.
   *
   * **The kinds follow the project.** A Cargo root is offered Rust shapes — file, struct, enum,
   * trait, module, test module — and a Maven one the Java shapes. Offering "Java Class" on a
   * workspace of crates is offering a template that produces a file the toolchain will not
   * compile, which is worse than offering nothing.
   *
   * The two families also ask for different things, and the field label says so: a Java file is
   * named by the **type** it declares, a Rust one names its own **module** and derives the type
   * from it (`atlas_player` → `AtlasPlayer`).
   *
   * Keyboard-first: the name auto-focuses; Esc cancels (Modal owns it); Enter / Ctrl+Enter create.
   */
  import { onMount, untrack } from 'svelte';
  import { FilePlus2 } from 'lucide-svelte';
  import IconifyIconView from '@iconify/svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import SymbolKindIcon from './SymbolKindIcon.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
  import { javaKindStore } from '$lib/stores/bennu/java-kinds.svelte';
  import { newFile, newFileFromTemplate, type NewFileKind } from '$lib/ipc/bennu/scaffold';
  import { getFileIcon } from '$lib/utils/file-icons';
  import { tooltip } from '$lib/actions/tooltip';
  import { bennuTemplatesStore } from '$lib/stores/bennu/templates.svelte';
  import { createFileFromTemplate } from '$lib/ipc/bennu/templates';
  import { NEW_HTTP_FILE } from './http/http-lang';

  let {
    dir,
    initialKind = 'class',
    http = false,
    onClose,
  }: { dir: string; initialKind?: NewFileKind; http?: boolean; onClose: () => void } = $props();

  /** The Java shapes, in IntelliJ's order — the frequent ones first, not alphabetical.
   *  `iconKind` is what {@link SymbolKindIcon} draws; an exception is a class and wears a
   *  class's ring, because that is what it is. */
  interface KindOption { value: NewFileKind; label: string; iconKind: string }

  const JAVA_KINDS: KindOption[] = [
    { value: 'class',      label: 'Class',      iconKind: 'class' },
    { value: 'interface',  label: 'Interface',  iconKind: 'interface' },
    { value: 'record',     label: 'Record',     iconKind: 'record' },
    { value: 'enum',       label: 'Enum',       iconKind: 'enum' },
    { value: 'annotation', label: 'Annotation', iconKind: 'annotation' },
    { value: 'exception',  label: 'Exception',  iconKind: 'class' },
  ];

  /** The Rust shapes. `Module` is the one that creates a directory (`name/mod.rs`) — a kind
   *  of its own rather than a checkbox, because `foo.rs` and `foo/mod.rs` are two different
   *  decisions about how the module is going to grow. */
  const RUST_KINDS: KindOption[] = [
    { value: 'rust_file',   label: 'Empty file',  iconKind: 'file' },
    { value: 'rust_struct', label: 'Struct',      iconKind: 'class' },
    { value: 'rust_enum',   label: 'Enum',        iconKind: 'enum' },
    { value: 'rust_trait',  label: 'Trait',       iconKind: 'interface' },
    { value: 'rust_module', label: 'Module',      iconKind: 'record' },
    { value: 'rust_tests',  label: 'Test module', iconKind: 'annotation' },
  ];

  const KINDS = $derived(projectStore.isCargo ? RUST_KINDS : JAVA_KINDS);

  /** The user's own New file templates, under the built-in shapes. Starters are left out: they are
   *  there to be copied from in Settings, not to make files with. */
  const templates = $derived(bennuTemplatesStore.of('new-file')?.templates.filter((t) => !t.starter && !t.unmet) ?? []);
  onMount(() => { void bennuTemplatesStore.load('new-file'); });

  // The caller decides which shape this opens in: "New › Java Class" (or "New › Rust File")
  // lands on a typed template, "New › File" on a plain one. Read once, at mount — it is the
  // starting point, not a binding.
  let kind = $state<NewFileKind>(untrack(() => initialKind));
  /** One of the user's templates, chosen instead of a kind. */
  let template = $state<string | null>(null);
  /** "New › HTTP File" starts from a name that is already a good one — Enter takes it. */
  let name = $state(untrack(() => (http ? 'requests' : '')));
  let busy = $state(false);

  const dirLabel = $derived(dir.split(/[\\/]/).filter(Boolean).slice(-2).join('/'));
  const canCreate = $derived(name.trim().length > 0 && !busy);

  /** A `.http` file with a starter request, opened in the editor. The extension is added when the
   *  name has none, so `requests` and `requests.http` are the same answer. */
  async function createHttpFile() {
    const base = name.trim();
    const file = /\.(http|rest)$/i.test(base) ? base : `${base}.http`;
    const path = `${dir.replace(/[\\/]+$/, '')}/${file}`;
    try {
      await createFileFromTemplate(projectStore.project?.root ?? dir, path, NEW_HTTP_FILE);
    } catch {
      toastStore.show(`Could not create “${file}” — it may already exist`, 'warning');
      return;
    }
    await projectStore.openFile(path);
    projectStore.refreshTree();
    bennuUiStore.revealActiveInTree();
    onClose();
  }

  async function create() {
    if (!canCreate) return;
    busy = true;
    try {
      if (http) { await createHttpFile(); return; }
      const res = template
        ? await newFileFromTemplate(projectStore.project?.root ?? dir, dir, name.trim(), template)
        : await newFile(dir, name.trim(), kind);
      if (!res) { toastStore.show('Could not create the file', 'error'); return; }
      if (res.exists) {
        toastStore.show(`A file named “${res.path.split('/').pop()}” already exists`, 'warning');
        return;
      }
      await projectStore.saveText(res.path, res.content);
      // The dialog knows what it just made; the index will not say so until it next settles.
      if (!template && !projectStore.isCargo && res.path.endsWith('.java')) {
        javaKindStore.announce(res.path, JAVA_KINDS.find((k) => k.value === kind)?.iconKind ?? 'class');
      }
      await projectStore.openFile(res.path);
      projectStore.refreshTree();
      bennuUiStore.revealActiveInTree();
      onClose();
    } catch {
      toastStore.show('Could not create the file', 'error');
    } finally {
      busy = false;
    }
  }

  /** Whether this dialog is choosing a Java type at all. `false` for "New › File", where the
   *  only question is the name — showing a kind list there would be offering a choice that
   *  was already made by the menu leaf you clicked. */
  const isTyped = $derived(kind !== 'file');

  /** What the dialog is called, and what the field is asking for. Both follow the family,
   *  because "Name" means the type in Java and the module in Rust — and a Rust user typing
   *  `AtlasPlayer` into a field asking for a file name would be right to expect
   *  `AtlasPlayer.rs`, which is not what a Rust project wants. */
  const title = $derived(
    http ? 'New HTTP File' : !isTyped ? 'New File' : projectStore.isCargo ? 'New Rust File' : 'New Java Class',
  );
  const namePlaceholder = $derived(
    http ? 'File name (.http)' : !isTyped
      ? 'File name (with extension)'
      : projectStore.isCargo
        ? 'Module name (snake_case)'
        : 'Name',
  );

  /**
   * The whole dialog is driven from the name field: it holds focus the entire time, and the
   * kind list is steered from there with ↑/↓. This is IntelliJ's behaviour and it is the
   * reason the dialog needs no tabbing — you type the name, and if it isn't a class you
   * arrow down to what it is. Enter creates from wherever you are. The kind buttons are out of the
   * Tab order for the same reason: they are for the mouse, the arrows are for the keyboard — and an
   * Enter on a tabbed-to kind would create with the kind that was picked before it.
   */
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter') { e.preventDefault(); void create(); return; }
    if (!isTyped || (e.key !== 'ArrowDown' && e.key !== 'ArrowUp')) return;
    e.preventDefault();
    // One list: the built-in shapes, then the user's templates.
    const choices = [
      ...KINDS.map((k) => ({ kind: k.value, template: null as string | null })),
      ...templates.map((t) => ({ kind, template: t.name as string | null })),
    ];
    const at = choices.findIndex((c) => (template ? c.template === template : !c.template && c.kind === kind));
    const next = choices[(at + (e.key === 'ArrowDown' ? 1 : -1) + choices.length) % choices.length];
    kind = next.kind;
    template = next.template;
  }

  let nameEl = $state<HTMLInputElement | undefined>();
  $effect(() => {
    nameEl?.focus();
    if (http) nameEl?.select();
  });
</script>

<!-- `height: auto` rather than a number: the content is a name field and a fixed list of six,
     so the dialog knows its own size better than any figure written here — and one written
     here is only ever right at one font scale. `max-height: 100%` on the modal box still caps
     it, and the list keeps its own `overflow-y` for the day a kind is added.

     The body carries no padding of its own (`padBody={false}`) — the field and the list bring
     theirs, and a second inset around them pushed the dialog wider than its content. -->
<Modal {onClose} width="420px" height="auto" padBody={false} ariaLabel="New file">
  {#snippet header()}
    <ModalHeader {onClose}>
      <FilePlus2 size={14} />
      <span class="modal-title">{title}</span>
      <span class="nf-dir">in <code>{dirLabel}</code></span>
    </ModalHeader>
  {/snippet}

  <div class="nf" onkeydown={onKey} role="presentation">
    <!-- The name first, and unlabelled: the dialog's title already says what is being made,
         and a field with one obvious purpose does not need a word above it repeating the
         placeholder. The icon marks which kind the name will become, live. -->
    <div class="nf-name">
      {#if isTyped && template}
        <IconifyIconView icon={getFileIcon(`${template}.${templates.find((t) => t.name === template)?.extension ?? 'txt'}`)} width="1em" height="1em" />
      {:else if isTyped}
        <SymbolKindIcon kind={KINDS.find((k) => k.value === kind)?.iconKind ?? 'class'} />
      {/if}
      <input
        class="nf-input"
        bind:this={nameEl}
        bind:value={name}
        placeholder={namePlaceholder}
        spellcheck="false"
        autocomplete="off"
        aria-label="Name"
      />
    </div>

    {#if isTyped}
      <ul class="nf-kinds" role="listbox" aria-label="Kind" tabindex="-1">
        {#each KINDS as k (k.value)}
          <li>
            <button
              type="button"
              tabindex="-1"
              class="nf-kind"
              class:nf-kind-on={!template && kind === k.value}
              role="option"
              aria-selected={!template && kind === k.value}
              onclick={() => { kind = k.value; template = null; nameEl?.focus(); }}
            >
              <SymbolKindIcon kind={k.iconKind} />
              <span>{k.label}</span>
            </button>
          </li>
        {/each}
        {#if templates.length > 0}
          <li class="nf-group" role="presentation">Your templates</li>
          {#each templates as t (t.name)}
            <li>
              <button
                type="button"
                tabindex="-1"
                class="nf-kind"
                class:nf-kind-on={template === t.name}
                role="option"
                aria-selected={template === t.name}
                use:tooltip={t.path ?? ''}
                onclick={() => { template = t.name; nameEl?.focus(); }}
              >
                <IconifyIconView icon={getFileIcon(`${t.name}.${t.extension}`)} width="1em" height="1em" />
                <span>{t.name}</span>
                {#if t.description}<span class="nf-kind-desc">{t.description}</span>{/if}
              </button>
            </li>
          {/each}
        {/if}
      </ul>
    {/if}
  </div>

  {#snippet footer()}
    <ModalFooter align="end">
      <Button variant="ghost" size="sm" onclick={onClose}>Cancel</Button>
      <Button variant="primary" size="sm" disabled={!canCreate} loading={busy}
        tooltip={{ content: 'Create', shortcut: 'Enter' }} onclick={create}>Create</Button>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  /* The dialog's own inset — one, here, rather than the body card's plus this one. */
  .nf { display: flex; flex-direction: column; gap: 8px; padding: 10px; min-height: 0; }
  /* The name row: the live kind icon sits inside the field's box, so the mark and the name
     read as one thing rather than as a field with a decoration beside it. */
  .nf-name {
    display: flex; align-items: center; gap: 8px;
    padding: 0 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: calc(var(--font-size-md) * 1.15);
  }
  /* A quiet focus state: the field is focused for the dialog's whole life, so a loud ring would
     be a permanent glow. The border alone says it. */
  .nf-name:focus-within { border-color: var(--accent); }

  /* No border of its own: with the body card's outline right around it, a second one read as
     a box inside a box. The list is the dialog's main surface — it can just be it. */
  .nf-kinds {
    list-style: none; margin: 0; padding: 0;
    overflow-y: auto; min-height: 0;
  }
  .nf-kind {
    display: flex; align-items: center; gap: 8px;
    width: 100%;
    padding: 5px 8px;
    background: none; border: none; cursor: pointer;
    color: var(--text-primary);
    font-size: var(--font-size-md);
    text-align: left;
    border-radius: var(--radius-sm);
    /* The icon is sized from the row's own font, like everywhere else in the app, so the
       Appearance setting moves the list as one. */
  }
  .nf-kind:hover { background: var(--bg-hover); }
  /* The selected row is a raised neutral surface with an accent edge, not an accent fill. This
     list is steered with the arrow keys while focus is in the NAME field, so the row still has
     to read as "this is what Enter makes" — but a solid blue slab under a blue-ringed field and
     blue kind icons was blue on blue, and the icon hues (the whole point of the list) vanished
     into it. The tint keeps every icon in its own colour. */
  .nf-kind { position: relative; }
  .nf-kind-on, .nf-kind-on:hover {
    background: var(--bg-overlay);
    font-weight: 600;
  }
  .nf-kind-on::before {
    content: ''; position: absolute; left: 0; top: 5px; bottom: 5px; width: 3px;
    border-radius: 2px; background: var(--accent);
  }
  .nf-group {
    padding: 8px 8px 3px;
    font-size: var(--font-size-xs); color: var(--text-muted);
    text-transform: uppercase; letter-spacing: 0.04em;
  }
  /* A template's own description, pushed right and cut rather than wrapped: the row is picked by its
     name, and the description is there to tell two similar names apart. */
  .nf-kind-desc {
    margin-left: auto; min-width: 0; padding-left: 12px;
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    font-size: var(--font-size-xs); color: var(--text-muted);
  }
  .nf-dir { font-size: var(--font-size-xs); color: var(--text-muted); }
  .nf-dir code { font-family: var(--font-code); color: var(--text-secondary); font-size: var(--font-size-xs); }
  /* The border and focus ring live on `.nf-name` (the row) now, so the input is bare. */
  .nf-input { flex: 1; min-width: 0; padding: 8px 0; background: none; border: none; color: var(--text-primary); font-family: var(--font-code); font-size: var(--font-size-md); outline: none; }
  .nf-input::placeholder { color: var(--text-disabled); }
</style>
