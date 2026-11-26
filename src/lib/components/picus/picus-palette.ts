/**
 * The Picus command palette, as data.
 *
 * Lives apart from `PicusShell` because it is the one part of the shell that
 * grows every time the product gains a verb, and a window shell that doubles in
 * length each release stops being readable as a layout. The shell keeps the
 * layout and the keyboard; this file keeps the catalogue of what can be done.
 *
 * Two rules the entries follow:
 *  • **everything actionable is here**, by name — a feature only reachable by
 *    clicking the right panel does not exist for someone working at the keyboard;
 *  • **every object is addressable**: connections, schema objects and script files
 *    are enumerated individually, so "I know what it's called" turns into "it's
 *    open" without a detour through a tree.
 *
 * The shell passes the actions rather than having them defined here: opening a
 * dialog, confirming a write and running a query are the shell's business, and
 * this file only decides how they are found and what they are called.
 */


import type { IconComponent } from '$lib/types/icon';
import { connectionsStore } from '$lib/stores/picus/connections.svelte';
import { consistencyStore } from '$lib/stores/picus/consistency.svelte';
import { destinationSetsStore } from '$lib/stores/picus/destination-sets.svelte';
import { dmlStore } from '$lib/stores/picus/dml.svelte';
import { picusProjectStore } from '$lib/stores/picus/project.svelte';
import { picusTabsStore } from '$lib/stores/picus/tabs.svelte';
import { queryStore } from '$lib/stores/picus/query.svelte';
import { picusUiStore, type SidebarSection } from '$lib/stores/picus/ui.svelte';
import { formatActiveDocument, formatSelectionOrDocument } from './format-document';
import { picusEditorStore } from '$lib/stores/picus/editor.svelte';
import { schemaStore } from '$lib/stores/picus/schema.svelte';
import { engineLabel } from '$lib/types/picus';
import {
  exclusionAction,
  fileTarget,
  folderTarget,
  setExcluded,
  type ExclusionTarget,
} from './exclude';


/** The editor's own fold bindings (CodeMirror's fold keymap), shown as hints on the palette entries. */
const FOLD_SHORTCUTS = {
  fold: 'Ctrl+Shift+[',
  unfold: 'Ctrl+Shift+]',
  foldAll: 'Ctrl+Alt+[',
  unfoldAll: 'Ctrl+Alt+]',
} as const;

const FOLD_TITLES = {
  fold: 'Fold this block',
  unfold: 'Unfold this block',
  foldAll: 'Fold all blocks',
  unfoldAll: 'Unfold all blocks',
} as const;

/** The rail's sections, shared by the palette and the shell that draws them. */
export const PICUS_SECTIONS: { id: SidebarSection; label: string; shortcut: string }[] = [
  { id: 'connections', label: 'Connections', shortcut: 'Ctrl+1' },
  { id: 'scripts', label: 'Scripts on disk', shortcut: 'Ctrl+2' },
  { id: 'generate', label: 'Generate DML', shortcut: 'Ctrl+3' },
  { id: 'inventory', label: 'Inventory', shortcut: 'Ctrl+4' },
];

/** What the shell owns and the palette borrows. */
export interface PicusPaletteActions {
  /** Close the palette, then perform — every entry goes through it. */
  run: (fn: () => void) => void;
  generate: () => void;
  requestWrite: () => void;
  /** `'statement'` is the selection or the statement at the caret; `'buffer'` is
   *  every statement in the tab, in order. */
  runQuery: (scope: 'statement' | 'buffer') => void;
  /** Step to the next / previous finding and open it. */
  stepFinding: (delta: number) => void;
  /** Put the findings currently shown on the clipboard. */
  copyFindings: () => Promise<void>;
}

type Raw = {
  id: string;
  title: string;
  subtitle?: string;
  icon: string;
  shortcut?: string;
  /** Whether the entry applies at all right now — filtered out, never greyed. */
  when: boolean;
  action: () => void;
};

/** One rendered section, structurally `PaletteSection` from `CommandPaletteShell`. */
interface Section {
  id: string;
  label: string;
  items: Omit<Raw, 'when'>[];
}

/**
 * The sections for the current query.
 *
 * Returns the shell's `PaletteSection[]` structurally rather than by importing the
 * type out of a `.svelte` module into a `.ts` one — the shell annotates the call
 * site, so any drift in the shape is still a type error, at the place that
 * actually feeds the component.
 */
export function buildPicusPalette(query: string, a: PicusPaletteActions): Section[] {
  const q = query.trim().toLowerCase();
  const tab = picusTabsStore.active;
  const activeConnectionId = connectionsStore.activeId;
  const attached = picusProjectStore.attached;
  /** The script in front of the user, when a script is what is in front of them. */
  const currentFile =
    tab?.kind === 'file' && tab.file ? picusProjectStore.fileByPath(tab.file) : null;

  /**
   * One palette entry for the exclusion switch of a row.
   *
   * Built from {@link exclusionAction} rather than worded here, so the palette
   * and the tree's row menu say the same thing about the same row — including
   * "keep this one", which is a rescue and not a put-back.
   */
  const exclusionEntry = (id: string, target: ExclusionTarget, subtitle: string): Raw => {
    const action = exclusionAction(target);
    return {
      id,
      title: action.label(target.name),
      subtitle: action.detail ? `${subtitle} · ${action.detail}` : subtitle,
      icon: action.excluded ? 'PackageMinus' : 'PackagePlus',
      when: true,
      action: () => a.run(() => void setExcluded(target, action.excluded)),
    };
  };

  const generateItems: Raw[] = [
    { id: 'gen', title: 'Generate DML', icon: 'FormInput', shortcut: 'Ctrl+G', when: true, action: () => a.run(a.generate) },
    { id: 'write', title: 'Write the generated SQL to the scripts', icon: 'Check', shortcut: 'Ctrl+Shift+W', when: dmlStore.generated && !dmlStore.applied, action: () => a.run(a.requestWrite) },
    { id: 'preview', title: 'Show what would change on disk', icon: 'Wrench', when: dmlStore.generated, action: () => a.run(() => { picusUiStore.showBottom('changes'); void dmlStore.ensurePreview(); }) },
    { id: 'dest', title: 'Add a destination…', icon: 'Plus', when: attached, action: () => a.run(() => picusUiStore.openAddDestination()) },
    {
      id: 'restructure',
      title: 'Structural search and replace across the repository',
      subtitle: 'A pattern is the statement with holes in it — $name$ for one node, $name...$ for a list',
      icon: 'Replace',
      shortcut: 'Ctrl+Shift+R',
      when: attached,
      action: () => a.run(() => picusTabsStore.openRestructure()),
    },
    { id: 'set-save', title: 'Save these destinations as a set…', subtitle: 'Kept with the repository; update files are stored as their folder', icon: 'BookmarkPlus', when: attached && dmlStore.targets.length > 0, action: () => a.run(() => picusUiStore.openDestinationSetSave()) },
    // Every saved set is addressable by name — arming one is the shortest path
    // there is from "a new datum" to "every file that expects it".
    ...destinationSetsStore.sets.map((set): Raw => {
      const unusable = set.destinations.filter((d) => d.problem).length;
      return {
        id: `set:${set.name}`,
        title: `Destinations: ${set.name}`,
        subtitle: unusable
          ? `${set.destinations.length - unusable} of ${set.destinations.length} usable — replaces what is armed`
          : `${set.destinations.length} destination${set.destinations.length === 1 ? '' : 's'} — replaces what is armed`,
        icon: 'Bookmark',
        when: true,
        action: () => a.run(() => {
          destinationSetsStore.apply(set.name);
          picusTabsStore.openGenerate();
        }),
      };
    }),
    { id: 'src-form', title: 'Source: guided form', icon: 'FormInput', shortcut: 'Alt+1', when: true, action: () => a.run(() => { dmlStore.setSource('form'); picusTabsStore.openGenerate(); }) },
    { id: 'src-paste', title: 'Source: paste SQL', icon: 'FormInput', shortcut: 'Alt+2', when: true, action: () => a.run(() => { dmlStore.setSource('paste'); picusTabsStore.openGenerate(); }) },
    { id: 'src-csv', title: 'Source: CSV', icon: 'FormInput', shortcut: 'Alt+3', when: true, action: () => a.run(() => { dmlStore.setSource('csv'); picusTabsStore.openGenerate(); }) },
  ];

  const databaseItems: Raw[] = [
    // Discoverable here as well as on its key, and worth the entry: the
    // directives are the half nobody finds by pressing the shortcut.
    {
      id: 'navigate',
      title: 'Go to a script, an object or a connection…',
      subtitle: 'Type part of the name — sort:new, ext:sql and in:FOLDER narrow it',
      icon: 'Search',
      shortcut: 'Ctrl+Shift+O',
      when: true,
      action: () => a.run(() => picusUiStore.openNavigate()),
    },
    { id: 'newquery', title: 'New query', icon: 'Play', shortcut: 'Ctrl+T', when: true, action: () => a.run(() => picusTabsStore.openQuery()) },
    {
      id: 'ast',
      title: 'Syntax tree — how the parser reads the open document',
      subtitle: 'Click a node to select its text; move the caret and the tree follows',
      icon: 'Braces',
      shortcut: 'Ctrl+Shift+Y',
      when: tab?.kind === 'file' || tab?.kind === 'query',
      action: () => a.run(() => picusUiStore.showTool('ast')),
    },
    {
      id: 'reshape',
      title: 'Structural replace in this document',
      subtitle:
        'The same $name$ patterns as the repository-wide one, applied to the open buffer — one edit, undone with Ctrl+Z',
      icon: 'Replace',
      shortcut: 'Ctrl+Shift+M',
      when: tab?.kind === 'file' || tab?.kind === 'query',
      action: () => a.run(() => picusUiStore.showTool('restructure')),
    },
    // The formatter works on the editor in front, so it is offered only where there is one.
    {
      id: 'format',
      title: 'Format the selection, or the whole document',
      subtitle: 'Lays out SELECT, INSERT, UPDATE, DELETE and MERGE in the style from Settings — a statement it cannot read is left exactly as written',
      icon: 'AlignLeft',
      shortcut: 'Ctrl+Shift+L',
      when: tab?.kind === 'file' || tab?.kind === 'query',
      action: () => a.run(() => void formatSelectionOrDocument()),
    },
    {
      id: 'format-statement',
      title: 'Format the statement under the cursor',
      icon: 'AlignLeft',
      when: tab?.kind === 'file' || tab?.kind === 'query',
      action: () => a.run(() => void formatActiveDocument('statement')),
    },
    // Folding works on the editor in front, so these are offered only where there is one.
    ...(['fold', 'unfold', 'foldAll', 'unfoldAll'] as const).map((action) => ({
      id: `fold-${action}`,
      title: FOLD_TITLES[action],
      subtitle: action === 'foldAll' ? 'Collapses every block — functions, views, triggers, DO blocks, BEGIN … END' : undefined,
      icon: action === 'fold' || action === 'foldAll' ? 'Minimize2' : 'Maximize2',
      shortcut: FOLD_SHORTCUTS[action],
      when: tab?.kind === 'file' || tab?.kind === 'query' || tab?.kind === 'table',
      action: () => a.run(() => picusEditorStore.active?.fold(action)),
    })),
    {
      id: 'format-settings',
      title: 'Formatter settings…',
      subtitle: 'Case, layout, lists and blocks — with a live preview',
      icon: 'SlidersHorizontal',
      when: true,
      action: () => a.run(() => picusUiStore.openSettings('formatter')),
    },
    // `picusTabsStore.activeConnection`, NOT `connectionsStore.active`: the tab's
    // own binding, falling back to the sidebar only when it has none. They differ
    // the moment a tab is rebound to another database, and using the sidebar
    // highlight here would run the statement against a different server than the
    // one named above the editor.
    { id: 'runquery', title: 'Run the selection, or the statement under the cursor', icon: 'Play', shortcut: 'Ctrl+Enter', when: tab?.kind === 'query', action: () => a.run(() => a.runQuery('statement')) },
    { id: 'runall', title: 'Run every statement in this tab', subtitle: 'In order, stopping at the first failure', icon: 'Play', shortcut: 'Ctrl+Shift+Enter', when: tab?.kind === 'query', action: () => a.run(() => a.runQuery('buffer')) },
    // A verb nobody would find by looking: the panel's icon says nothing on its own,
    // and "where does this column come from" is a question people ask in words long
    // before they think to look for a button. The subtitle names the situation it is
    // for rather than restating the title.
    // Reveals the dock as well as the pane: an entry that switched a pane inside a
    // panel nobody has open does nothing visible, and reads as broken.
    { id: 'lineage', title: 'Trace where these columns come from', subtitle: 'Follows each column of the result through the views to the table it is read from', icon: 'GitBranch', when: tab?.kind === 'query', action: () => a.run(() => { if (!tab) return; queryStore.setPane(tab.id, 'lineage'); picusUiStore.showBottom('results'); }) },
    { id: 'newconn', title: 'Add a connection…', icon: 'Plus', shortcut: 'Ctrl+Shift+N', when: true, action: () => a.run(() => picusUiStore.openConnectionEditor(null)) },
    { id: 'cycleconn', title: 'Switch to the next connection', icon: 'Database', shortcut: 'Ctrl+Shift+D', when: connectionsStore.connections.length > 1, action: () => a.run(() => connectionsStore.cycle(1)) },
    { id: 'editconn', title: 'Edit the active connection…', icon: 'Pencil', shortcut: 'F4', when: !!connectionsStore.active, action: () => a.run(() => picusUiStore.openConnectionEditor(activeConnectionId)) },
    // Nobody discovers a shorthand by typing into an editor and hoping. The entry
    // carries the example rather than a name, because the example *is* the
    // explanation — and it is here rather than under Application because it only
    // works against a live schema, which is what makes it more than a snippet.
    {
      id: 'abbrev',
      title: 'SQL abbreviations — expand s#table(cols)[filter] into a statement',
      subtitle: "s#localstrings(keycode,value)[keycode='ita'] → SELECT … FROM LOCALSTRINGS WHERE KEYCODE = 'ita'. Type it in a query, press Tab.",
      icon: 'Zap',
      when: true,
      action: () => a.run(() => picusUiStore.openDocs('abbreviations')),
    },
    // Every connection is addressable by name for each of the things you can do to
    // it — the keyboard path to what the sidebar row's menu offers to the mouse.
    ...connectionsStore.connections.flatMap((c): Raw[] => {
      const subtitle = `${c.alias} · ${c.schema}@${c.host}`;
      const root = connectionsStore.scriptRootFor(c.id);
      return [
        { id: `conn:${c.id}`, title: `Switch to ${c.name}`, subtitle, icon: 'Database', when: true, action: () => a.run(() => connectionsStore.setActive(c.id)) },
        { id: `conn-edit:${c.id}`, title: `Edit connection ${c.name}…`, subtitle, icon: 'Pencil', when: true, action: () => a.run(() => picusUiStore.openConnectionEditor(c.id)) },
        { id: `conn-info:${c.id}`, title: `Connection details: ${c.name}`, subtitle, icon: 'Info', when: true, action: () => a.run(() => picusUiStore.openConnectionDetails(c.id)) },
        {
          id: `conn-root:${c.id}`,
          title: root ? `Change the scripts of ${c.name}…` : `Attach scripts to ${c.name}…`,
          subtitle: root || 'No script repository attached',
          icon: 'FolderOpen',
          when: true,
          action: () => a.run(() => picusUiStore.openScriptRootPicker(c.id)),
        },
        { id: `conn-del:${c.id}`, title: `Delete connection ${c.name}…`, subtitle, icon: 'Trash2', when: true, action: () => a.run(() => picusUiStore.requestConnectionDelete(c.id)) },
      ];
    }),
    // Every schema object is reachable by name, whatever kind it is: the palette is
    // where "I know what it's called" turns into "it's open".
    ...schemaStore.relations.map((t): Raw => ({
      id: `object:${t.name}`,
      title: `Open ${t.kind} ${t.name}`,
      icon: 'Table2',
      when: true,
      action: () => a.run(() => picusTabsStore.openObject(t.name, t.kind)),
    })),
    ...schemaStore.sequences.map((s): Raw => ({
      id: `sequence:${s.name}`,
      title: `Open sequence ${s.name}`,
      icon: 'Table2',
      when: true,
      action: () => a.run(() => picusTabsStore.openObject(s.name, 'sequence')),
    })),
    ...schemaStore.triggers.map((t): Raw => ({
      id: `trigger:${t.name}`,
      title: `Open trigger ${t.name}`,
      subtitle: `on ${t.table}`,
      icon: 'Table2',
      when: true,
      action: () => a.run(() => picusTabsStore.openObject(t.name, 'trigger')),
    })),
  ];

  const scriptItems: Raw[] = [
    ...picusProjectStore.allFiles.map((f): Raw => ({
      id: `file:${f.path}`,
      title: `Open ${f.name}`,
      subtitle: f.path,
      icon: 'FileCode2',
      when: true,
      action: () => a.run(() => picusTabsStore.openFile(f.path, f.name, picusProjectStore.dialectOfFile(f.path))),
    })),
    {
      id: 'attach',
      title: attached ? 'Point this connection at another script folder…' : 'Attach a script repository to this connection…',
      subtitle: picusProjectStore.root || undefined,
      icon: 'FolderOpen',
      when: !!activeConnectionId,
      action: () => a.run(() => picusUiStore.openScriptRootPicker(activeConnectionId)),
    },
    {
      id: 'rescan',
      title: 'Re-read the scripts from disk',
      icon: 'RefreshCw',
      shortcut: 'F5',
      when: attached,
      action: () => a.run(() => void picusProjectStore.refresh()),
    },
    {
      id: 'classify',
      title: 'Classify a folder — set its engine and its role…',
      subtitle: picusProjectStore.unclassifiedFolders.length
        ? `${picusProjectStore.unclassifiedFolders.length} folder(s) of scripts have no engine`
        : 'Every folder holding scripts has an engine',
      icon: 'FolderCog',
      shortcut: 'Ctrl+Shift+F',
      when: attached && picusProjectStore.folderCount > 0,
      action: () => a.run(() => picusUiStore.openFolderClassify()),
    },
    {
      // The exception the folder dialog cannot express: a directory holding
      // `4_12_ORA.sql` beside `4_12_POS.sql` can say nothing true about either,
      // so the answer goes on the file.
      id: 'classify-file',
      title: 'Classify a script — set the engine of one file…',
      subtitle: picusProjectStore.declaredFiles.length
        ? `${picusProjectStore.declaredFiles.length} script(s) declare their own engine`
        : 'Every script takes its engine from its folder',
      icon: 'FileCog',
      shortcut: 'F6',
      when: attached && picusProjectStore.fileCount > 0,
      action: () => a.run(() => picusUiStore.openFileClassify()),
    },
    {
      // The other half of classifying, and the half that scales: this one is
      // about a NAME, and answers for every folder that has it — including the
      // ones the next release will add. Addressable by name because a rule
      // nobody can find later is a rule nobody trusts.
      id: 'aliases',
      title: 'Folder names in this project — what POS, MSQ, CONSEGNE mean…',
      subtitle: picusProjectStore.aliases.length
        ? `${picusProjectStore.aliases.length} name(s) declared for this repository`
        : 'This repository declares no names of its own yet',
      icon: 'Tags',
      when: attached,
      action: () => a.run(() => picusUiStore.openSettings('aliases')),
    },
    // The folders nobody could classify are addressable one by one, because they
    // are the ones that stop the repository working and they are a short list by
    // construction. Every other folder is reachable through the dialog's filter,
    // which is where an entry per folder would only have been noise.
    //
    // Folders in an engine Picus does not support are NOT in this list: they have
    // an answer, and the palette offering to fix them would be the same question
    // the tree and the banner have already stopped asking.
    ...picusProjectStore.unclassifiedFolders.map((e): Raw => ({
      id: `classify:${e.node.path}`,
      title: `Set the engine of ${e.node.name}…`,
      subtitle: `${e.node.path} · ${e.node.files.length} file(s) generated into nothing`,
      icon: 'FolderCog',
      when: true,
      action: () => a.run(() => picusUiStore.openFolderClassify(e.node.path)),
    })),
    // The script in front of you, taken out of the project or put back. Deliberately
    // without a shortcut: excluding is a once-per-repository decision, and the free
    // chords left in this window are worth more to something done daily.
    //
    // The wording is not fixed here — a script inside an excluded folder is being
    // *rescued* rather than put back, and it says so.
    ...(currentFile
      ? [exclusionEntry('exclude-current', fileTarget(currentFile), currentFile.path)]
      : []),
    // Everything declared out of the project, addressable one by one — the way
    // back for a decision whose row is, by design, inside a collapsed folder.
    // Only the rows that *declared* it: a whole excluded subtree enumerated here
    // would bury the one entry that can undo it.
    ...picusProjectStore.excludedFolders.map((e): Raw =>
      exclusionEntry(`include:${e.node.path}`, folderTarget(e.node), e.node.path)),
    ...picusProjectStore.excludedFiles
      // The open script already has its own entry above; two rows offering the
      // same write would read as a bug.
      .filter((f) => f.path !== currentFile?.path)
      .map((f): Raw => exclusionEntry(`include-file:${f.path}`, fileTarget(f), f.path)),
    // Scripts that answer for themselves are addressable one by one, for the
    // same reason: a short list by construction, and the only files carrying an
    // answer their folder does not — so the only ones worth revisiting or
    // clearing without going through a filter first.
    ...picusProjectStore.declaredFiles.map((f): Raw => ({
      id: `classify-file:${f.path}`,
      title: `Set the engine of ${f.name}…`,
      subtitle: f.engine ? `${f.path} · declares ${engineLabel(f.engine)} of its own` : f.path,
      icon: 'FileCog',
      when: true,
      action: () => a.run(() => picusUiStore.openFileClassify(f.path)),
    })),
  ];

  const checkItems: Raw[] = [
    { id: 'check', title: 'Run the consistency check', icon: 'AlertTriangle', shortcut: 'Ctrl+Shift+K', when: attached, action: () => a.run(() => { picusUiStore.showBottom('consistency'); void picusProjectStore.analyze(); }) },
    { id: 'findings', title: 'Show the consistency report', icon: 'AlertTriangle', when: true, action: () => a.run(() => picusUiStore.showBottom('consistency')) },
    // Discoverable by verb, because "copy the report" is what somebody about to
    // paste it into a ticket goes looking for — not a button in a panel header.
    {
      id: 'copyfindings',
      title: 'Copy the consistency report',
      subtitle: 'The findings currently shown, as text',
      icon: 'AlertTriangle',
      when: consistencyStore.visible.length > 0,
      action: () => a.run(() => void a.copyFindings()),
    },
    { id: 'next-finding', title: 'Go to the next finding', icon: 'AlertTriangle', shortcut: 'F8', when: consistencyStore.visible.length > 0, action: () => a.run(() => a.stepFinding(1)) },
    { id: 'prev-finding', title: 'Go to the previous finding', icon: 'AlertTriangle', shortcut: 'Shift+F8', when: consistencyStore.visible.length > 0, action: () => a.run(() => a.stepFinding(-1)) },
    {
      id: 'suppressed',
      title: consistencyStore.showSuppressed ? 'Hide silenced findings' : 'Show silenced findings',
      subtitle: consistencyStore.suppressedCount
        ? `${consistencyStore.suppressedCount} silenced by a declared suppression`
        : 'Nothing is silenced in this repository',
      icon: 'AlertTriangle',
      when: true,
      action: () => a.run(() => { picusUiStore.showBottom('consistency'); consistencyStore.toggleSuppressed(); }),
    },
    { id: 'changes', title: 'Show pending changes', icon: 'Wrench', when: true, action: () => a.run(() => picusUiStore.showBottom('changes')) },
    { id: 'inventory', title: 'Open the inventory', icon: 'Layers', shortcut: 'Ctrl+4', when: true, action: () => a.run(() => picusTabsStore.openInventory()) },
  ];

  const viewItems: Raw[] = [
    { id: 'sidebar', title: 'Toggle the sidebar', icon: 'PanelLeft', shortcut: 'Ctrl+B', when: true, action: () => a.run(() => picusUiStore.toggleSidebar()) },
    { id: 'bottom', title: 'Toggle the bottom panel', icon: 'PanelBottom', shortcut: 'Ctrl+J', when: true, action: () => a.run(() => picusUiStore.toggleBottom()) },
    ...PICUS_SECTIONS.map((s): Raw => ({
      id: `sec:${s.id}`,
      title: `Show ${s.label}`,
      icon: 'FolderTree',
      shortcut: s.shortcut,
      when: true,
      action: () => a.run(() => picusUiStore.showSection(s.id)),
    })),
  ];

  const appItems: Raw[] = [
    { id: 'settings', title: 'Settings…', icon: 'Settings', shortcut: 'Ctrl+,', when: true, action: () => a.run(() => picusUiStore.openSettings()) },
    { id: 'shortcuts', title: 'Keyboard shortcuts…', icon: 'Keyboard', shortcut: 'Shift+F1', when: true, action: () => a.run(() => picusUiStore.openShortcuts()) },
    { id: 'docs', title: 'Documentation', icon: 'BookOpen', shortcut: 'F1', when: true, action: () => a.run(() => picusUiStore.toggleDocs()) },
    { id: 'processes', title: 'Process monitor…', subtitle: "What Arbor is costing this machine — every backend, language server and run", icon: 'Gauge', when: true, action: () => a.run(() => window.dispatchEvent(new CustomEvent('arbor:open-processes'))) },
    { id: 'ai-activity', title: 'AI activity…', subtitle: 'What an AI client is doing right now, and what it has done', icon: 'Activity', when: true, action: () => a.run(() => window.dispatchEvent(new CustomEvent('arbor:open-mcp-activity'))) },
    { id: 'about', title: 'About Picus', icon: 'Command', when: true, action: () => a.run(() => picusUiStore.openAbout()) },
  ];

  const pack = (items: Raw[]) =>
    items
      .filter((c) => c.when && (!q || c.title.toLowerCase().includes(q) || (c.subtitle ?? '').toLowerCase().includes(q)))
      .map((c) => ({ id: c.id, title: c.title, subtitle: c.subtitle, icon: c.icon, shortcut: c.shortcut, action: c.action }));

  const out: Section[] = [];
  const gen = pack(generateItems); if (gen.length) out.push({ id: 'generate', label: 'Generate', items: gen });
  const db = pack(databaseItems); if (db.length) out.push({ id: 'database', label: 'Database', items: db });
  const sc = pack(scriptItems); if (sc.length) out.push({ id: 'scripts', label: 'Scripts', items: sc });
  const ck = pack(checkItems); if (ck.length) out.push({ id: 'consistency', label: 'Consistency', items: ck });
  const vw = pack(viewItems); if (vw.length) out.push({ id: 'view', label: 'View', items: vw });
  const ap = pack(appItems); if (ap.length) out.push({ id: 'app', label: 'Application', items: ap });
  return out;
}
