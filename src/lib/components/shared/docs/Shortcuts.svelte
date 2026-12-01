<script lang="ts">
  import { contributionStore } from '$lib/stores/corvus/contribution.svelte';
  import { pluginStore }       from '$lib/stores/plugin.svelte';
  import Kbd                   from '$lib/components/shared/internal/Kbd.svelte';
  import type { Keybinding }   from '$lib/utils/keybindings';

  type PluginKb = {
    plugin_name: string;
    binding:     Keybinding;
    action:      string;
    description: string;
  };

  const pluginKeybindings = $derived(
    contributionStore.forPoint('arbor:keybinding')
      .filter(c => !pluginStore.disabledPlugins.has(c.plugin_name))
      .map((c): PluginKb => {
        const p = c.payload as { key?: string; ctrl?: boolean; shift?: boolean; alt?: boolean; action?: string; description?: string };
        return {
          plugin_name: c.plugin_name,
          binding:     {
            key:         p.key   ?? '',
            ctrl:        !!p.ctrl,
            shift:       !!p.shift,
            alt:         !!p.alt,
            description: p.description ?? '',
            group:       'Plugins',
          },
          action:      p.action      ?? '',
          description: p.description ?? '',
        };
      })
      .sort((a, b) =>
        a.plugin_name.localeCompare(b.plugin_name) ||
        (a.description || a.action).localeCompare(b.description || b.action)
      )
  );
</script>

<h1>Keyboard Shortcuts</h1>

<p class="doc-lead">Arbor is designed to be fully keyboard-navigable. Most actions have a default shortcut, and every built-in binding is rebindable.</p>

<p class="hint">The <strong>Keyboard Shortcuts</strong> panel is where you both look up and rebind shortcuts — open it with <Kbd action="open_shortcuts" size="sm" />, from the gear menu, or the Command Palette. It's searchable, floats over whatever you're doing, and a click on any shortcut records a new combination. This documentation page is the full reference: it additionally covers contextual keys that can't be rebound, such as commit-graph navigation, the diff viewer and the file picker.</p>

<h2>Global shortcuts</h2>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="open_repo" size="sm" /></td><td>Open repository</td></tr>
    <tr><td><Kbd action="clone_repo" size="sm" /></td><td>Clone repository</td></tr>
    <tr><td><Kbd action="init_repo" size="sm" /></td><td>Initialize repository in folder</td></tr>
    <tr><td><Kbd action="open_recent" size="sm" /></td><td>Recent repos quick-switch</td></tr>
    <tr><td><Kbd action="repo_browser" size="sm" /></td><td>Browse remote repositories (GitHub / GitLab)</td></tr>
    <tr><td><Kbd action="command_palette" size="sm" /></td><td>Open Command Palette</td></tr>
    <tr><td><Kbd action="switch_window" size="sm" /></td><td>Switch window — jump to another open Arbor window</td></tr>
    <tr><td><Kbd action="new_surface_tab" size="sm" /></td><td>New product tab (tabbed mode) — opens the Canopy home page</td></tr>
    <tr><td><Kbd action="next_surface_tab" size="sm" /> / <Kbd action="prev_surface_tab" size="sm" /></td><td>Next / previous product tab. <kbd>Ctrl</kbd>+<kbd>1</kbd>…<kbd>9</kbd> jumps to one directly</td></tr>
    <tr><td><Kbd action="open_project" size="sm" /></td><td>Open project in active workspace</td></tr>
    <tr><td><Kbd action="open_from_workspace" size="sm" /></td><td>Open project from another workspace (cross-WS tab)</td></tr>
    <tr><td><Kbd action="workspace_manager" size="sm" /></td><td>Open Workspace Manager</td></tr>
    <tr><td><Kbd action="settings" size="sm" /></td><td>Open Settings</td></tr>
    <tr><td><Kbd action="toggle_docs" size="sm" /></td><td>Toggle Documentation</td></tr>
    <tr><td><Kbd action="open_shortcuts" size="sm" /></td><td>Open the searchable Keyboard Shortcuts cheat-sheet</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd></td><td>Open the File Explorer in a dedicated window — registered system-wide so it works even when Arbor isn't focused. Off by default and rebindable; enable / change it in Settings → File Explorer (or the explorer's own settings page)</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd></td><td>Start a Tyto capture — or stop the running recording. Registered system-wide so it works even when Arbor isn't focused. Off by default and rebindable; enable / change it in Tyto's settings. The tray icon (menu-bar extra on macOS) carries the same actions</td></tr>
    <tr><td><kbd>Escape</kbd></td><td>Close current panel / search / modal</td></tr>
  </tbody>
</table>

<h2>Tabs &amp; navigation</h2>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="next_tab" size="sm" /></td><td>Next tab</td></tr>
    <tr><td><Kbd action="prev_tab" size="sm" /></td><td>Previous tab</td></tr>
    <tr><td><Kbd action="switch_project" size="sm" /></td><td>Bennu: switch between open projects, across workspaces, Alt+Tab style — keep pressing to walk the list, release the modifier to switch</td></tr>
    <tr><td><Kbd action="goto_project" size="sm" /></td><td>Bennu: go to any project by typing — every workspace plus recents</td></tr>
    <tr><td><Kbd action="regex_tester" size="sm" /></td><td>Bennu: open the Regex Tester on the string literal under the caret, the selection, or empty</td></tr>
    <tr><td><Kbd action="console_clean_view" size="sm" /></td><td>Bennu: turn the console's clean view on or off — columns, lines and stack frames you chose not to read</td></tr>
    <tr><td><Kbd action="merula_play_toggle" size="sm" /></td><td>Bennu: play the open .merula file, or stop it if it is the one playing (Shift+F10 does the same)</td></tr>
    <tr><td><Kbd action="assistant_review_apply" size="sm" /></td><td>Bennu's Imber (focus in the panel): review the isolated copy's combined diff, then apply it to the project</td></tr>
    <tr><td><Kbd action="assistant_next_mode" size="sm" /></td><td>Bennu's Imber (focus in the panel): next permission mode — Manual, Accept edits, Autonomous</td></tr>
    <tr><td><Kbd action="command_anywhere" size="sm" /></td><td>Command field in any window — watches, sequences, questions about the project and git, the window's actions, in words</td></tr>
    <tr><td><Kbd action="voice_push_to_talk" size="sm" /></td><td>Bennu voice: hold to talk to Imber and release to send, or tap once to start and again to stop — opens the voice overlay with the selected code attached</td></tr>
    <tr><td><Kbd action="convert_case" size="sm" /></td><td>Bennu: convert the selection, or the name at the caret (each cursor), to the next naming style — camelCase, PascalCase, snake_case, SCREAMING_SNAKE_CASE, kebab-case</td></tr>
    <tr><td><Kbd action="assistant_expand" size="sm" /></td><td>Bennu's Imber (panel open): expand it over the editor area, or restore it — Esc from inside the panel restores too</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd></td><td>Bennu's Imber (message box): paste exactly what is on the clipboard, without wrapping code in a fenced block</td></tr>
    <tr><td><Kbd action="close_tab" size="sm" /></td><td>Close active tab</td></tr>
    <tr><td><Kbd action="jump_to_head" size="sm" /></td><td>Jump to HEAD commit in graph</td></tr>
    <tr><td><Kbd action="focus_graph" size="sm" /></td><td>Focus the commit graph (enables the arrow / Page / Home / End nav below)</td></tr>
    <tr><td><Kbd action="cycle_focus" size="sm" /> / <Kbd action="cycle_focus_reverse" size="sm" /></td><td>Cycle focus across layout zones — titlebar, tabs, activity bars, sidebar, graph, bottom panel, status bar (skips zones that aren't visible)</td></tr>
    <tr><td><Kbd action="search" size="sm" /></td><td>Search commits (message / author / SHA)</td></tr>
  </tbody>
</table>

<h2>Commit graph (keyboard navigation)</h2>
<p class="hint">
  These keys work while the graph viewport has focus — click it once, press <Kbd action="focus_graph" size="sm" />,
  or Tab into it. The selected commit auto-scrolls into view and drives the Detail panel.
  Arrow keys are topology-aware: vertical arrows stay on the current branch line, horizontal arrows hop to a sibling.
</p>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><kbd>↑</kbd> / <kbd>↓</kbd></td><td>Previous / next commit on the <em>same lane</em> (visual branch column); falls back to one row when the lane ends</td></tr>
    <tr><td><kbd>←</kbd> / <kbd>→</kbd></td><td>Hop to the nearest occupied lane on the left / right (closest commit by row)</td></tr>
    <tr><td><kbd>PageUp</kbd> / <kbd>PageDown</kbd></td><td>Jump one viewport up / down (linear, ignores lanes)</td></tr>
    <tr><td><kbd>Home</kbd> / <kbd>End</kbd></td><td>Select the newest / oldest loaded commit</td></tr>
    <tr><td><kbd>Shift</kbd>+<kbd>↑</kbd> / <kbd>↓</kbd></td><td>Extend the selection to multiple commits — the Detail panel shows the <em>combined</em> changes across them (also <kbd>Ctrl</kbd>+click / <kbd>Shift</kbd>+click commits with the mouse)</td></tr>
  </tbody>
</table>

<h2>Panels</h2>
<p class="hint">
  <strong><Kbd action="toggle_sidebar" size="sm" /></strong> /
  <strong><Kbd action="toggle_right_sidebar" size="sm" /></strong> /
  <strong><Kbd action="toggle_bottom_panel" size="sm" /></strong> are <em>generic</em> visibility
  toggles — they collapse whatever section is open or restore the last-used one. The
  numbered Alt+Shift shortcuts below pick a specific section directly (IntelliJ-style).
</p>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="toggle_sidebar" size="sm" /></td><td>Toggle left sidebar visibility</td></tr>
    <tr><td><Kbd action="toggle_right_sidebar" size="sm" /></td><td>Toggle right sidebar visibility</td></tr>
    <tr><td><Kbd action="toggle_bottom_panel" size="sm" /></td><td>Toggle bottom panel visibility</td></tr>
    <tr><td><Kbd action="stage_view" size="sm" /></td><td>Toggle Stage area</td></tr>
    <tr><td><Kbd action="toggle_terminal" size="sm" /></td><td>Toggle terminal panel</td></tr>
    <tr><td><Kbd action="new_terminal" size="sm" /></td><td>Open new terminal tab</td></tr>
    <tr><td><Kbd action="plugins" size="sm" /></td><td>Open Plugin Manager</td></tr>
    <tr><td><Kbd action="open_marketplace" size="sm" /></td><td>Open Plugin Marketplace</td></tr>
    <tr><td><Kbd action="plugin_logs" size="sm" /></td><td>Toggle Plugin Logs console</td></tr>
    <tr><td><Kbd action="toggle_keystrokes" size="sm" /></td><td>Toggle the <em>Keyboard Inputs</em> overlay (demos, screencasts) — works even inside modals</td></tr>
  </tbody>
</table>

<h2>Sidebar Sections</h2>
<p class="hint">
  IntelliJ-style numbered tool-window shortcuts. Each shortcut is silently a no-op when the
  matching ActivityBar button has been hidden via <strong>Settings → Customize Activity Bar</strong>.
</p>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="toggle_branches_sidebar" size="sm" /></td><td>Toggle Branches &amp; Stashes</td></tr>
    <tr><td><Kbd action="toggle_files_sidebar"    size="sm" /></td><td>Toggle Files</td></tr>
    <tr><td><Kbd action="toggle_gitflow_sidebar"  size="sm" /></td><td>Toggle Git Flow</td></tr>
    <tr><td><Kbd action="toggle_issues_sidebar"   size="sm" /></td><td>Toggle Issues (Linear / Jira)</td></tr>
    <tr><td><Kbd action="toggle_pipelines_panel"  size="sm" /></td><td>Toggle Pipelines panel</td></tr>
    <tr><td><Kbd action="toggle_reflog_sidebar"   size="sm" /></td><td>Toggle Reflog</td></tr>
    <tr><td><Kbd action="toggle_stats_sidebar"    size="sm" /></td><td>Toggle Repository Statistics</td></tr>
    <tr><td><Kbd action="toggle_security_sidebar" size="sm" /></td><td>Toggle Security / Vulnerability Dashboard</td></tr>
    <tr><td><Kbd action="toggle_mr_sidebar"       size="sm" /></td><td>Toggle Pull / Merge Requests</td></tr>
  </tbody>
</table>

<h2>Git</h2>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="fetch" size="sm" /></td><td>Fetch all remotes</td></tr>
    <tr><td><Kbd action="refresh_graph" size="sm" /></td><td>Refresh graph (same as the fetch button in the graph toolbar)</td></tr>
    <tr><td><Kbd action="pull" size="sm" /></td><td>Pull current branch</td></tr>
    <tr><td><Kbd action="push" size="sm" /></td><td>Push current branch</td></tr>
    <tr><td><Kbd action="plan_add_push" size="sm" /></td><td>Add the current branch's push to the plan instead of pushing now</td></tr>
    <tr><td><Kbd action="plan_open" size="sm" /></td><td>Open the plan</td></tr>
    <tr><td><Kbd action="imber_toggle" size="sm" /></td><td>Open or close Imber, the assistant</td></tr>
    <tr><td><Kbd action="imber_commit_message" size="sm" /></td><td>Imber: write the commit message from the staged changes (in the commit box)</td></tr>
    <tr><td><Kbd action="new_branch" size="sm" /></td><td>Create new branch</td></tr>
    <tr><td><Kbd action="stash" size="sm" /></td><td>Stash changes</td></tr>
    <tr><td><Kbd action="stage_all" size="sm" /></td><td>Stage all changes</td></tr>
    <tr><td><Kbd action="unstage_all" size="sm" /></td><td>Unstage all changes</td></tr>
  </tbody>
</table>

<h2>Stage area</h2>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="commit" size="sm" /></td><td>Commit (when focus is in message field)</td></tr>
    <tr><td><Kbd action="commit_and_push" size="sm" /></td><td>Commit and push current branch in one go</td></tr>
  </tbody>
</table>

<h2>merula (Music live-coding)</h2>
<p class="hint">
  The merula window keeps its own binding set (it's a self-contained studio, not the
  main Git UI), so these are fixed rather than rebindable. Editor-scoped keys fire
  only when the code tab pane has focus. See the <strong>merula (Music)</strong> page
  for the full window tour.
</p>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Space</kbd></td><td>Run / Stop the transport</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd></td><td>Command Palette (merula)</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>O</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd></td><td>Open / new project</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd></td><td>Open a <code>.merula</code> file</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>N</kbd></td><td>New <code>.merula</code> file (editor pane)</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>S</kbd></td><td>Save the active file</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>G</kbd></td><td>Go to line (editor pane)</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Click</kbd></td><td>Go to declaration — fn / let / import, incl. cross-file</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>F</kbd></td><td>Find in file (editor pane focused) · else search the Console / Problems</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd></td><td>Export / render to WAV</td></tr>
    <tr><td><kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd></td><td>Commit mixer gain / pan overrides to source</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd></td><td>Toggle Zen mode</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>,</kbd></td><td>Open merula Settings</td></tr>
    <tr><td><kbd>F1</kbd></td><td>Show merula keyboard shortcuts</td></tr>
  </tbody>
</table>

<h2>Diff viewer</h2>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="next_chunk" size="sm" /></td><td>Jump to next change chunk</td></tr>
    <tr><td><Kbd action="prev_chunk" size="sm" /></td><td>Jump to previous change chunk</td></tr>
    <tr><td><Kbd action="diff_split" size="sm" /></td><td>Split view</td></tr>
    <tr><td><Kbd action="diff_unified" size="sm" /></td><td>Unified view</td></tr>
    <tr><td><Kbd action="toggle_diff_fullscreen" size="sm" /></td><td>Toggle full-screen diff overlay</td></tr>
  </tbody>
</table>

<h2>File / Folder picker</h2>
<p class="hint">
  Shortcuts available inside the file/folder picker dialog (Open, Clone destination,
  Save As, plugin file fields, etc.). Most are dialog-scoped — they only fire while
  the picker is open.
</p>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><kbd>Ctrl</kbd>+<kbd>L</kbd></td><td>Edit the path directly (address bar) — type with ghost-text autocompletion</td></tr>
    <tr><td><kbd>Tab</kbd> in address bar</td><td>Accept the ghost-text autocomplete suggestion</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>N</kbd></td><td>Create a new file in the current folder</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd></td><td>Create a new folder in the current folder</td></tr>
    <tr><td><Kbd action="toggle_sidebar" size="sm" /></td><td>Collapse / expand the picker sidebar (same global shortcut)</td></tr>
    <tr><td><kbd>F6</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd></td><td>Cycle focus across the panes — sidebar → file list → right panel → right activity bar (no Tab needed)</td></tr>
    <tr><td><kbd>↑</kbd> / <kbd>↓</kbd> in sidebar</td><td>Move between section headers and locations once focus is on the sidebar</td></tr>
    <tr><td><kbd>→</kbd> / <kbd>←</kbd> in sidebar</td><td>Expand / collapse the focused section or workspace group</td></tr>
    <tr><td><kbd>Alt</kbd>+<kbd>←</kbd> / <kbd>Alt</kbd>+<kbd>→</kbd></td><td>Back / Forward through navigation history</td></tr>
    <tr><td><kbd>Backspace</kbd></td><td>Go up one folder</td></tr>
    <tr><td><kbd>↑</kbd> / <kbd>↓</kbd></td><td>Move the cursor in the file list (also <kbd>←</kbd> / <kbd>→</kbd> in icon grids)</td></tr>
    <tr><td><kbd>Home</kbd> / <kbd>End</kbd></td><td>First / last item</td></tr>
    <tr><td><kbd>PageUp</kbd> / <kbd>PageDown</kbd></td><td>Jump a page in the file list</td></tr>
    <tr><td><kbd>Shift</kbd>+ arrows</td><td>Extend the selection while moving the cursor</td></tr>
    <tr><td><kbd>F2</kbd></td><td>Rename the selected entry</td></tr>
    <tr><td><kbd>Delete</kbd> / <kbd>Shift</kbd>+<kbd>Delete</kbd></td><td>Delete to Recycle Bin / permanently (asks for confirmation)</td></tr>
    <tr><td><kbd>Enter</kbd></td><td>Open folder · open file · confirm pick · confirm delete</td></tr>
    <tr><td><kbd>Ctrl</kbd>+<kbd>Enter</kbd></td><td>Confirm the pick from anywhere (including the save-name field)</td></tr>
    <tr><td><kbd>Alt</kbd>+<kbd>Enter</kbd></td><td>Open the Properties (Info) panel for the cursor item</td></tr>
    <tr><td><Kbd action="open_context_menu" size="sm" /></td><td>Open the context menu on the cursor item</td></tr>
    <tr><td>Type any letter</td><td>Type-ahead — keystrokes route into the filter field automatically</td></tr>
    <tr><td><kbd>↓</kbd> in filter field</td><td>Step into the file list (cursor sits on the first match)</td></tr>
  </tbody>
</table>

<h2>File Explorer preview</h2>
<p class="hint">
  Available while a file preview is showing in the Explorer's right panel. Both are
  rebindable in the Keyboard Shortcuts panel.
</p>
<table class="shortcuts-table">
  <thead><tr><th>Shortcut</th><th>Action</th></tr></thead>
  <tbody>
    <tr><td><Kbd action="explorer_refresh_preview" size="sm" /></td><td>Re-read the previewed file (Refresh)</td></tr>
    <tr><td><Kbd action="explorer_toggle_live" size="sm" /></td><td>Toggle live tail — follow the file as it changes (text preview)</td></tr>
    <tr><td><kbd>PageUp</kbd> / <kbd>PageDown</kbd> / <kbd>Home</kbd> / <kbd>End</kbd></td><td>Scroll the preview viewport when it has focus</td></tr>
  </tbody>
</table>

<h2>Context menus</h2>
<table class="shortcuts-table">
  <thead><tr><th>Target</th><th>How to open</th></tr></thead>
  <tbody>
    <tr><td>Anywhere (keyboard)</td><td><Kbd action="open_context_menu" size="sm" /> — opens the context menu wherever the focus is (commit, sidebar item, worktree, File Explorer entry…); rebindable in the Keyboard Shortcuts panel</td></tr>
    <tr><td>Commit (graph)</td><td>Right-click commit row · or <Kbd action="open_context_menu" size="sm" /> on the selected commit</td></tr>
    <tr><td>Branch (sidebar)</td><td>Right-click branch item</td></tr>
    <tr><td>File (stage area / diff list)</td><td>Right-click file entry</td></tr>
    <tr><td>Tab (tab bar)</td><td>Right-click tab</td></tr>
  </tbody>
</table>
<p class="hint">
  Context menus are keyboard-operable once open: <kbd>↑</kbd> / <kbd>↓</kbd> move,
  type a letter to jump, <kbd>→</kbd> / <kbd>←</kbd> open / close a submenu,
  <kbd>Enter</kbd> activates, <kbd>Esc</kbd> closes. Focus is trapped inside the
  menu, so <kbd>Tab</kbd> cycles its items instead of leaving the menu.
</p>

<p class="hint">
  Dialogs that end in a primary button (create branch, tag, workspace, pull request, issue…)
  show <kbd>Ctrl</kbd>+<kbd>Enter</kbd> to confirm next to their buttons; <kbd>Esc</kbd> cancels.
  Lists in side panels (branches, pipeline runs, issues, changed files, problems) move with
  <kbd>↑</kbd> / <kbd>↓</kbd> / <kbd>Home</kbd> / <kbd>End</kbd>.
</p>

<h2>Where shortcuts surface in the UI</h2>
<p>Built-in shortcuts are rendered live next to the action wherever it appears:</p>
<ul>
  <li><strong>Main menu</strong> (hamburger top-left) — IntelliJ-style right-aligned hint on each row.</li>
  <li><strong>Command Palette</strong> (<Kbd action="command_palette" />) — small <kbd>kbd</kbd> badge at the right of the row.</li>
  <li><strong>Right-click context menus</strong> — branch, commit, tab, stage entries.</li>
  <li><strong>Tooltips</strong> on Activity Bar, Status Bar and TitleBar buttons (e.g. hovering the Fetch button shows <em>Fetch from remote (Ctrl+Shift+F)</em>).</li>
</ul>
<p>All bindings flow from a single source of truth, so a rebind in the <strong>Keyboard Shortcuts</strong> panel updates every hint in place — no restart required.</p>

<h2>Customizing shortcuts</h2>
<p>All built-in shortcuts are rebindable from the <strong>Keyboard Shortcuts</strong> panel (<Kbd action="open_shortcuts" size="sm" />). Click any shortcut chip to record a new key combination; press <kbd>Escape</kbd> while recording to cancel. A reset icon appears next to modified bindings, and <strong>Reset all</strong> restores every default.</p>

<h2>Plugin shortcuts</h2>
<p>Plugins can register their own keybindings using <code>arbor.keybinding.register()</code>. Plugin shortcuts also appear in a read-only <strong>Plugins</strong> section at the bottom of the <strong>Keyboard Shortcuts</strong> panel. They fire the associated Lua action directly and take priority if no built-in binding is mapped to the same combination.</p>

{#if pluginKeybindings.length > 0}
  <p>Currently registered by enabled plugins:</p>
  <table class="shortcuts-table">
    <thead><tr><th>Shortcut</th><th>Action</th><th>Plugin</th></tr></thead>
    <tbody>
      {#each pluginKeybindings as kb (kb.plugin_name + ':' + kb.action)}
        <tr>
          <td><Kbd binding={kb.binding} size="sm" /></td>
          <td>{kb.description || kb.action}</td>
          <td><code>{kb.plugin_name}</code></td>
        </tr>
      {/each}
    </tbody>
  </table>
{:else}
  <p class="hint">No plugin keybindings registered. Enable a plugin that calls <code>arbor.keybinding.register()</code> to populate this list.</p>
{/if}
