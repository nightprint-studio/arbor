<script lang="ts">
  /**
   * «Short commands» — what the commands of `Alt+Shift+K` know, to read and to tune, in the shared two-pane layout
   * (SettingsShell): a nav grouped by what the user is doing — Understand (Why, Inspect), Teach (Words, Rules,
   * Templates, Learned), Tune (Reasoning, Settings) — and «How it works».
   *
   * A section is remounted on every visit, so what it says is what the files say now. It opens on what
   * `bennuUiStore.openCommands({ tab, command, context, method })` asked for and follows a new request while open.
   *
   * Keyboard, from anywhere in the window: `Alt+1…8` the sections in nav order (stopped here, so the editor's
   * Alt+digit tool windows stay put), `Ctrl/Cmd+F` or `/` the section's filter, F1 the tour. Esc clears a filter,
   * then closes the innermost panel, then the window.
   *
   * The tour opens by itself the first time the window opens, and is marked seen when finished or skipped.
   */
  import { untrack } from 'svelte';
  import {
    BookA, Compass, FileCode, GraduationCap, MessageCircleQuestion, ScanSearch, ScrollText, Settings2, SlidersHorizontal,
  } from 'lucide-svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Kbd from '$lib/components/shared/internal/Kbd.svelte';
  import SettingsShell, { type SettingsNavGroup } from '$lib/components/shared/ui/SettingsShell.svelte';
  import ShortCommandIcon from '$lib/components/bennu/commands/ShortCommandIcon.svelte';
  import type { IconComponent } from '$lib/types/icon';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
  import { bennuUiStore, type CommandContext, type CommandsTab } from '$lib/stores/bennu/ui.svelte';
  import WordsTab from './WordsTab.svelte';
  import RulesTab from './RulesTab.svelte';
  import TemplatesTab from './TemplatesTab.svelte';
  import LearnedTab from './LearnedTab.svelte';
  import SettingsTab from './SettingsTab.svelte';
  import ReasoningTab from './ReasoningTab.svelte';
  import WhyTab from './WhyTab.svelte';
  import InspectTab from './InspectTab.svelte';
  import HelpTab from './HelpTab.svelte';
  import CommandsTour from './CommandsTour.svelte';
  import { isFilterKey, SECTION_GROUPS, SECTIONS, sectionForDigit, sectionInfo, sectionShortcut } from './commands-nav';

  let { onClose }: { onClose: () => void } = $props();

  const root = $derived(projectStore.project?.root ?? '');

  const ICONS: Record<CommandsTab, IconComponent> = {
    why: MessageCircleQuestion, inspect: ScanSearch, words: BookA, rules: ScrollText, templates: FileCode,
    learned: GraduationCap, reasoning: SlidersHorizontal, settings: Settings2, help: Compass,
  };
  const groups: SettingsNavGroup[] = SECTION_GROUPS.map((g) => ({
    label: g,
    items: SECTIONS.filter((s) => s.group === g).map((s) => ({ id: s.id, label: s.label, icon: ICONS[s.id], hint: sectionShortcut(s.id) ?? undefined })),
  }));

  /** The section showing (SettingsShell binds a plain string). */
  let active = $state<string>('why');
  const tab = $derived(active as CommandsTab);
  const info = $derived(sectionInfo(tab));

  /** The command the Why section explains, and a counter that remounts it so the same command can be asked again. */
  let whyCommand = $state('');
  let whyContext = $state<CommandContext | null>(null);
  let whySeq = $state(0);
  let inspectMethod = $state('');
  let inspectSeq = $state(0);

  let host = $state<HTMLDivElement | null>(null);
  let page = $state<HTMLDivElement | null>(null);
  let why = $state<ReturnType<typeof WhyTab> | null>(null);
  let touring = $state(untrack(() => !bennuSettingsStore.commands.tourSeen));

  function show(id: CommandsTab) { active = id; }

  function showInspect(method: string) {
    inspectMethod = method;
    inspectSeq++;
    show('inspect');
  }

  function showWhy(command: string, context: CommandContext | null = null) {
    whyCommand = command;
    whyContext = context;
    whySeq++;
    show('why');
  }

  // Follows every `openCommands` request, the first included: only the request is a dependency.
  $effect(() => {
    const r = bennuUiStore.commandsRequest;
    untrack(() => {
      // A command, or the place alone (Why then waits for one to be typed there).
      if (r.command || r.context) showWhy(r.command ?? '', r.context ?? null);
      if (r.method) showInspect(r.method);
      if (r.tab) show(r.tab);
    });
  });

  function endTour() {
    touring = false;
    if (!bennuSettingsStore.commands.tourSeen) bennuSettingsStore.setCommands('tourSeen', true);
  }

  function focusFilter() {
    if (tab === 'why') { void why?.focusFilter(); return; }
    const input = page?.querySelector<HTMLInputElement>('[data-section-filter] input');
    input?.focus();
    input?.select();
  }

  function onKeydown(e: KeyboardEvent) {
    // A key the focused control already acted on (the rules editor's own Ctrl+F) is not the window's.
    if (e.defaultPrevented) return;
    const el = e.target as HTMLElement | null;
    const typing = !!el?.closest('input, textarea, select, [contenteditable="true"], .cm-editor');
    if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey) {
      const id = sectionForDigit(e.code);
      if (id) { e.preventDefault(); e.stopPropagation(); show(id); }
      return;
    }
    if (e.key === 'F1') { e.preventDefault(); e.stopPropagation(); touring = true; return; }
    if (isFilterKey(e, typing)) { e.preventDefault(); e.stopPropagation(); focusFilter(); }
  }
</script>

<Modal {onClose} width="1100px" height="720px" padBody={false} ariaLabel="Short commands">
  {#snippet header()}
    <ModalHeader {onClose}>
      <ShortCommandIcon size={14} />
      <span class="modal-title">Short commands</span>
      {#if projectStore.project?.name}<span class="sub">· {projectStore.project.name}</span>{/if}
    </ModalHeader>
  {/snippet}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="cmds" bind:this={host} onkeydown={onKeydown}>
    <SettingsShell {groups} bind:active searchable={false} inlineCode={false} navLabel="Short commands sections">
      {#snippet content()}
        <div class="section-header">
          <h2>{info.label}</h2>
          <p>{info.about}</p>
        </div>
        <div class="fills page" bind:this={page}>
          {#if tab === 'why'}
            {#key whySeq}<WhyTab bind:this={why} {root} command={whyCommand} context={whyContext} onInspect={showInspect} onTune={() => show('reasoning')} />{/key}
          {:else if tab === 'inspect'}
            {#key inspectSeq}<InspectTab {root} method={inspectMethod} onWhy={(c) => showWhy(c)} />{/key}
          {:else if tab === 'words'}
            <WordsTab {root} />
          {:else if tab === 'rules'}
            <RulesTab {root} />
          {:else if tab === 'templates'}
            <TemplatesTab {root} onWhy={(c) => showWhy(c)} onInspect={showInspect} />
          {:else if tab === 'learned'}
            <LearnedTab {root} onWhy={(c) => showWhy(c)} />
          {:else if tab === 'reasoning'}
            <ReasoningTab {root} />
          {:else if tab === 'settings'}
            <SettingsTab />
          {:else}
            <HelpTab onTour={() => (touring = true)} />
          {/if}
        </div>
      {/snippet}
    </SettingsShell>
    {#if touring && host}
      <CommandsTour {host} onSection={show} onDone={endTour} />
    {/if}
  </div>

  {#snippet footer()}
    <ModalFooter align="between">
      <span class="hints">
        {#each info.keys as [keys, what], i (i)}
          <span class="hint"><Kbd label={keys} size="sm" /> {what}</span>
        {/each}
        <span class="hint"><Kbd label="Ctrl+F" size="sm" /> filter</span>
        {#if !root}<span class="hint">No project open: only the profile's words, rules and templates can be changed.</span>{/if}
      </span>
      <Button variant="primary" size="sm" onclick={onClose} tooltip={{ content: 'Close', shortcut: 'Esc' }}>Done</Button>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  .sub { font-size: var(--font-size-xs); color: var(--text-muted); }
  .cmds { height: 100%; min-height: 0; }
  .page { display: flex; flex-direction: column; overflow-y: auto; }
  .hints { display: flex; align-items: center; gap: 14px; min-width: 0; overflow: hidden; white-space: nowrap; font-size: var(--font-size-xs); color: var(--text-secondary); }
  .hint { display: inline-flex; align-items: center; gap: 5px; }
</style>
