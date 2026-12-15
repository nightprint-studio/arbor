<script lang="ts">
  /**
   * BennuWindow — the standalone Java-editor window shell.
   *
   * Boots the theme/appearance/animation config locally (each window is its own JS
   * context, so AppShell's onMount never runs here — mirrors MerulaWindow), then
   * composes Arbor's standard IntelliJ-New-UI frame like Corvus/Merula:
   *   TitleBar (project · … · run/debug · palette · docs · settings) + a bg-elevated
   *   WorkspaceShell with left/right activity rails + floating bg-base panel cards +
   *   a BOTTOM dock (one panel per rail button) + the footer status bar.
   *
   * Tool windows (IntelliJ New UI):
   *   • LEFT rail top     — Project (tree), Structure (symbols), Dependencies — left side panels.
   *   • LEFT rail bottom  — the bottom-dock toggles (Build, Problems, TODO, Terminal). Docs &
   *                         Settings live in the titlebar's right cluster.
   *   • RIGHT rail        — Maven (top); the Forms toggle (bottom).
   *   • BOTTOM dock       — one panel per rail button, each owning its header and its actions:
   *                         Build+Problems (two views of one run, sharing a panel) · TODO ·
   *                         Forms · Terminal.
   * Find-in-project is a modal (Ctrl+Shift+F / palette), not a rail tool.
   */
  import { onMount, onDestroy, untrack } from 'svelte';
  import {
    FolderTree, ListTree,
    TerminalSquare, Hammer, 
    Library, Play, ListTodo, 
    TextCursorInput, Beaker, Bug, Braces, 
    Cog, GitBranch, Database, Sparkles, Radar, Flame, Activity,
  } from 'lucide-svelte';
  import BennuPicusPanel from './picus/BennuPicusPanel.svelte';
  import BennuHttpPanel from './http/BennuHttpPanel.svelte';
  import { NEW_HTTP_FILE } from './http/http-lang';
  import { bennuHttp, isHttpFile } from '$lib/stores/bennu/http.svelte';
  import { createFileFromTemplate } from '$lib/ipc/bennu/templates';
  import { Send as HttpIcon } from 'lucide-svelte';
  import BennuAssistantPanel from './assistant/BennuAssistantPanel.svelte';
  import BennuSkillsModal from './assistant/BennuSkillsModal.svelte';
  import AssistantContextModal from './assistant/AssistantContextModal.svelte';
  import { openUi, type UiHost } from './assistant/assistant-ui-targets';
  import { MODES } from './assistant/assistant-mode';
  import { bennuPicusStore } from '$lib/stores/bennu/picus.svelte';

  import { themeStore } from '$lib/stores/theme.svelte';
  import { appearanceStore } from '$lib/stores/appearance.svelte';
  import { animStore } from '$lib/stores/animations.svelte';
  import { diffStore } from '$lib/stores/corvus/diff.svelte';
  import { signalWindowReady } from '$lib/ipc/window';
  import { syncWindowTitle } from '$lib/utils/window-title.svelte';
  import { isKey, matchesBinding } from '$lib/utils/keybindings';
  import { keybindingsStore } from '$lib/stores/keybindings.svelte';
  import { keystrokesStore } from '$lib/stores/keystrokes.svelte';
  import KeystrokesOverlay from '../shared/KeystrokesOverlay.svelte';
  import { surfaceStore } from '$lib/stores/surfaces.svelte';
  import { profileStore } from '$lib/stores/profiles.svelte';
  import { recordRecentProject, onOpenIntent } from '$lib/ipc/recents';

  import WorkspaceShell from '$lib/components/shared/ui/WorkspaceShell.svelte';
  import EdgePeekTriggers from '$lib/components/shared/ui/EdgePeekTriggers.svelte';
  import { createEdgePeek } from '$lib/utils/edge-peek.svelte';
  import PanelCard from '$lib/components/shared/ui/PanelCard.svelte';
  import ActivityBar, { type ActivityRailButton } from '$lib/components/shared/ui/ActivityBar.svelte';
  import BennuCustomizeRailsModal from './BennuCustomizeRailsModal.svelte';
  import BennuOnboardingModal from './BennuOnboardingModal.svelte';
  import { bennuOnboardingStore } from '$lib/stores/bennu/onboarding.svelte';
  import { terminalStore } from '$lib/stores/terminal.svelte';
  import { bennuPanelSizes } from '$lib/stores/bennu/panel-sizes.svelte';
  import { bennuRailsStore, BENNU_MANDATORY, type RailSection } from '$lib/stores/bennu/rails.svelte';
  import { applyRailOrder } from '$lib/utils/rail-order';
  import { CASE_LABELS, CASE_STYLES } from '$lib/utils/case-convert';
  import Tooltip from '$lib/components/shared/Tooltip.svelte';
  import ContextMenu from '$lib/components/shared/ContextMenu.svelte';
  import FeedbackHost from '$lib/feedback/FeedbackHost.svelte';
  import FeedbackStatusButtons from '$lib/feedback/FeedbackStatusButtons.svelte';
  import CommandPaletteShell, { type PaletteSection } from '$lib/components/shared/ui/CommandPaletteShell.svelte';
  import { contributionStore } from '$lib/stores/corvus/contribution.svelte';
  import { containerStore } from '$lib/stores/corvus/container.svelte';
  import { pluginLogsStore } from '$lib/stores/pluginLogs.svelte';
  import { pluginStore } from '$lib/stores/plugin.svelte';
  import { listPluginInfo } from '$lib/ipc/plugin';
  import { pluginPaletteCommands } from '$lib/contributions/command-palette';
  import { reloadPlugins } from '$lib/ipc/plugin';
  // The icon names a PLUGIN may use — its own vocabulary, not this window's. Consulted as a
  // fallback by `iconResolver` so a contributed command or view keeps the glyph it asked for
  // instead of collapsing into the generic one.
  import { PLUGIN_ICONS, paletteIcon } from '$lib/utils/plugin-icons';
  import PluginOverlays from '$lib/components/plugins/PluginOverlays.svelte';
  import PluginViewPanel from '$lib/components/plugins/PluginViewPanel.svelte';
  import PluginPanelSurface from '$lib/components/plugins/PluginPanelSurface.svelte';
  import PluginIcon from '$lib/components/plugins/PluginIcon.svelte';
  import { VIEW_POINT, parseViewSection } from '$lib/contributions/view';
  import {
    enabledSidebarSections, findSidebarSection, parsePluginKey, sidebarKey,
  } from '$lib/contributions/sidebar';
  import type { PluginSidebarSection } from '$lib/types/plugin';
  import { setupTauriListeners } from '$lib/utils/tauri-listeners';
  import type { IconComponent } from '$lib/types/icon';

  import BennuTitleBar from './BennuTitleBar.svelte';
  import BennuStatusBar from './BennuStatusBar.svelte';
  import VoiceHost from './assistant/VoiceHost.svelte';
  import VoiceArmedIndicator from '$lib/components/shared/internal/VoiceArmedIndicator.svelte';
  import { voiceCommands } from './assistant/voice-commands';
  import BennuSidebar from './BennuSidebar.svelte';
  import BennuStructurePanel from './BennuStructurePanel.svelte';
  import BennuDependenciesPanel from './BennuDependenciesPanel.svelte';
  import BennuMavenPanel from './BennuMavenPanel.svelte';
  import BennuGradlePanel from './BennuGradlePanel.svelte';
  import BennuNodePanel from './BennuNodePanel.svelte';
  import BennuBevyPanel from './brp/BennuBevyPanel.svelte';
  import NodeIcon from './NodeIcon.svelte';
  import BennuCargoPanel from './BennuCargoPanel.svelte';
  import BennuTestsCatalogPanel from './BennuTestsCatalogPanel.svelte';
  import BennuCargoTestsPanel from './BennuCargoTestsPanel.svelte';
  import BevyIcon from './BevyIcon.svelte';
  import SyntaxTreePanel from '$lib/components/shared/internal/SyntaxTreePanel.svelte';
  import { bennuAstStore } from '$lib/stores/bennu/ast.svelte';
  import MavenIcon from './MavenIcon.svelte';
  import GradleIcon from './GradleIcon.svelte';
  import JUnitIcon from './JUnitIcon.svelte';
  import { testIcon } from './test-icon';
  import BennuBottomDock from './BennuBottomDock.svelte';
  import BennuEditorSplit from './BennuEditorSplit.svelte';
  import BennuDocsPanel, { docPages } from './BennuDocsPanel.svelte';
  import { bennuCommandsStore } from '$lib/stores/bennu/commands.svelte';
  import ShortCommandIcon from './commands/ShortCommandIcon.svelte';
  import { commandForget } from '$lib/ipc/bennu/commands';
  import { extActions } from '$lib/ipc/bennu/ext';
  import BennuSettingsModal from './BennuSettingsModal.svelte';
  import BennuFindInFilesModal from './BennuFindInFilesModal.svelte';
  import BennuProjectConfigModal from './BennuProjectConfigModal.svelte';
  import BennuAboutModal from './BennuAboutModal.svelte';
  import BennuOptimizeImportsModal from './BennuOptimizeImportsModal.svelte';
  // The plugin surface. Both halves load lazily inside `PluginTools`: a window that never
  // opens the Plugin Manager should not carry it, and the marketplace pulls the whole
  // catalogue view with it.
  import PluginTools from '$lib/components/plugins/PluginTools.svelte';
  import { notifyActiveFile, resetActiveFileNotifier } from '$lib/contributions/bennu-file-hook';
  import BennuGenerateModal from './BennuGenerateModal.svelte';
  import BennuTemplateGenerateModal from './templates/BennuTemplateGenerateModal.svelte';
  import BennuConfigClassModal from './templates/BennuConfigClassModal.svelte';
  import BennuNewTemplateModal from './templates/BennuNewTemplateModal.svelte';
  import { TEMPLATE_KIND_ICONS } from './templates/template-kinds';
  import type { TemplateKindId } from '$lib/ipc/bennu/templates';
  import BennuOverrideModal from './BennuOverrideModal.svelte';
  import BennuSafeDeleteModal from './BennuSafeDeleteModal.svelte';
  import {
    overridableMembers as ipcOverridable, generateOverrides as ipcGenerateOverrides,
    type OverridableMember,
  } from '$lib/ipc/bennu/overrides';
  import { safeDelete as ipcSafeDelete, type SafeDeletePlan } from '$lib/ipc/bennu/refactor';
  import BennuJpaGenerateModal from './BennuJpaGenerateModal.svelte';
  import GeneratorModals from './generate/GeneratorModals.svelte';
  import { generatorsStore } from '$lib/stores/bennu/generators.svelte';
  import type { GeneratorHost } from '$lib/stores/bennu/generator-session.svelte';
  import { JPA_PALETTE_ACTIONS, jpaActionSpec } from './jpa-actions';
  import BennuProjectionModal from './projection/BennuProjectionModal.svelte';
  import BennuValidationModal from './BennuValidationModal.svelte';
  import BennuWorkspaceManagerModal from './BennuWorkspaceManagerModal.svelte';
  import BennuCargoAddModal from './BennuCargoAddModal.svelte';
  import BennuIntentionsOverlay from './BennuIntentionsOverlay.svelte';
  import BennuExternalChangeModal from './BennuExternalChangeModal.svelte';
  import BennuRunConfigModal from './BennuRunConfigModal.svelte';
  import BennuBreakpointsModal from './BennuBreakpointsModal.svelte';
  import BennuSsrModal from './BennuSsrModal.svelte';
  import BennuCommandsModal from './commands-modal/BennuCommandsModal.svelte';
  import BennuNewProjectModal from './new-project/BennuNewProjectModal.svelte';
  import BennuNamingFixModal from './BennuNamingFixModal.svelte';
  import { bennuNamingStore } from '$lib/stores/bennu/naming.svelte';
  import BennuRenameModal from './BennuRenameModal.svelte';
  import BennuAddParameterModal from './BennuAddParameterModal.svelte';
  import BennuBulkEditModal from './BennuBulkEditModal.svelte';
  import { bennuBulkEditStore, BULK_EDIT_TITLES } from '$lib/stores/bennu/bulk-edit.svelte';
  import type { BulkEdit } from '$lib/ipc/bennu/bulk-edit';
  import type { RefactorWords } from './refactor-words';
  import { resolveBuildPlace, type BuildGoals } from './commands/build-goals';
  import { withOpenFile } from './ssr/ssr-model';
  import { sampleSnippet } from '$lib/stores/bennu/data-checks';
  import { bennuVoiceStore } from '$lib/stores/bennu/voice.svelte';
  import { commandBarStore } from '$lib/stores/command-bar.svelte';
  import ArborDocsPanel from '$lib/components/shared/DocsPanel.svelte';
  import BennuExtractInterfaceModal from './BennuExtractInterfaceModal.svelte';
  import BennuRegexModal from './BennuRegexModal.svelte';
  import BennuMoveTargetPicker from './BennuMoveTargetPicker.svelte';
  import type { MoveTarget, RefactorPlan } from '$lib/ipc/bennu/refactor';
  import BennuUsagesPopover from './BennuUsagesPopover.svelte';
  import BennuGotoModal from './BennuGotoModal.svelte';
  import BennuIndexInspectorModal from './BennuIndexInspectorModal.svelte';
  import BennuLocalHistoryModal from './BennuLocalHistoryModal.svelte';
  import BennuGitHistoryModal from './BennuGitHistoryModal.svelte';
  import { bennuGitStatusStore } from '$lib/stores/bennu/git-status.svelte';
  import { bennuGitHistoryStore } from '$lib/stores/bennu/git-history.svelte';
  import { bennuHistoryStore } from '$lib/stores/bennu/history.svelte';
  import { bennuBlameStore } from '$lib/stores/bennu/blame.svelte';
  import BennuModuleGraphModal from './BennuModuleGraphModal.svelte';
  import BennuMojibakeScanModal from './BennuMojibakeScanModal.svelte';
  import BennuEncodingConvertModal from './encoding/BennuEncodingConvertModal.svelte';
  import BennuReinterpretModal from './encoding/BennuReinterpretModal.svelte';
  import { undoLastEncodingConversion } from './encoding/conversion-effects';
  import BennuTomcatConfigModal from './BennuTomcatConfigModal.svelte';
  import ProfilerStartModal from './profiler/ProfilerStartModal.svelte';
  import ProfilerThresholdsModal from './profiler/ProfilerThresholdsModal.svelte';
  // The job-output bottom panel: shared chrome (lives under corvus/jobs/ but depends only on the
  // shared jobsStore + uiStore — the same one FeedbackHost's JobsOverlay uses). Mounted here so
  // "view output" from Bennu's Jobs overlay opens the panel instead of doing nothing.
  import JobOutputPanel from '$lib/components/corvus/jobs/JobOutputPanel.svelte';
  import { uiStore as sharedUiStore } from '$lib/stores/ui.svelte';
  import { jobsStore } from '$lib/feedback/stores/jobs.svelte';
  import BennuFileStructureModal from './BennuFileStructureModal.svelte';
  import BennuRecentLocationsModal from './BennuRecentLocationsModal.svelte';
  import BennuProjectSwitcher from './BennuProjectSwitcher.svelte';
  import BennuProjectGotoModal from './BennuProjectGotoModal.svelte';
  import BennuLearnedModal from './BennuLearnedModal.svelte';
  import { afterPaint } from '$lib/utils/after-paint';
  import { loadedProjects } from '$lib/ipc/bennu';
  import BennuVulnerabilitiesModal from './vulnerabilities/BennuVulnerabilitiesModal.svelte';
  import { projectSwitcherStore, type SwitcherEntry } from '$lib/stores/bennu/project-switcher.svelte';
  import { dependenciesStore } from '$lib/stores/bennu/dependencies.svelte';
  import { bennuNavStore } from '$lib/stores/bennu/nav-history.svelte';
  import type { GenerateMode } from './bennu-intentions';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { watchRoots } from '$lib/ipc/bennu/tree-watch';
  import { bennuTreeSyncStore } from '$lib/stores/bennu/tree-sync.svelte';
  import { workspacesStore } from '$lib/stores/bennu/workspaces.svelte';
  import { isJavaFile, isJspFile, isLspFile, isMarkdownFile, isSpringConfigFile, supportsCodeNav } from './file-kind';
  import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
  import { bennuLogViewStore } from '$lib/stores/bennu/log-view.svelte';
  import BennuI18nPanel from './BennuI18nPanel.svelte';
  import { isI18nBundle } from './i18n/bundle-path';
  import { bennuRunStore } from '$lib/stores/bennu/run.svelte';
  import { isPatinaPath } from '$lib/stores/bennu/patina-build';
  import { merulaPlayStore, isMerulaPath } from '$lib/stores/bennu/merula-play.svelte';
  import { bennuCargoStore } from '$lib/stores/bennu/cargo.svelte';
  import { javaLevelStore } from '$lib/stores/bennu/java-level.svelte';
  import { emptyInvocation as emptyCargoInvocation } from '$lib/ipc/bennu/cargo';
  import { bennuRunConfigStore } from '$lib/stores/bennu/run-config.svelte';
  import { bennuDebugStore } from '$lib/stores/bennu/debug.svelte';
  // Opening a stack frame's source — the same resolution the consoles' stack traces use, so a
  // frame in a dependency lands in its source view rather than nowhere.
  import { openLogLink } from './log-link';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { listen } from '@tauri-apps/api/event';
  import { bennuTestStore } from '$lib/stores/bennu/tests.svelte';
  import { bennuCargoTestStore } from '$lib/stores/bennu/cargo-tests.svelte';
  import { activeTestRoot, activeTestStore, testsAreCargo } from '$lib/stores/bennu/test-runner.svelte';
  import { moduleFocusStore } from '$lib/stores/bennu/module-focus.svelte';
  import { moduleChoice, type ModuleRef } from './project-modules';
  import type { ModuleKind } from '$lib/ipc/bennu/modules';
  import BennuModulePicker from './BennuModulePicker.svelte';
  import { bennuIndexStore } from '$lib/stores/bennu/index.svelte';
  import { projectHealthStore } from '$lib/stores/bennu/project-health.svelte';
  import { fileOwnerStore } from '$lib/stores/bennu/file-owner.svelte';
  import FileExplorerModal from '$lib/components/sitta/FileExplorerModal.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
  import { bennuDiagnosticsStore } from '$lib/stores/bennu/diagnostics.svelte';
  import { bennuSpellStore } from '$lib/stores/bennu/spell.svelte';
  import { bennuLspStore } from '$lib/stores/bennu/lsp.svelte';
  import { lspReloadWorkspace, lspWorkspaceSymbols } from '$lib/ipc/bennu/lsp';
  import { bennuSsrStore } from '$lib/stores/bennu/ssr.svelte';
  import { decompiledStore } from '$lib/stores/bennu/decompiled.svelte';
  import { bennuRefactorStore } from '$lib/stores/bennu/refactor.svelte';
  import { bennuRegexStore } from '$lib/stores/bennu/regex.svelte';
  import { bennuCommentMarkersStore } from '$lib/stores/bennu/comment-markers.svelte';
  import { bennuHierarchyStore } from '$lib/stores/bennu/hierarchy.svelte';
  import { bennuContextMenuStore } from '$lib/stores/bennu/contextmenu.svelte';
  import { bennuTomcatStore } from '$lib/stores/bennu/tomcat.svelte';
  import { springStore } from '$lib/stores/bennu/spring.svelte';
  import { availableCatalogs } from './framework-catalogs';
  import { hotswapJsp } from '$lib/ipc/bennu/tomcat';
  import { mavenDownload } from '$lib/ipc/bennu/deps';
  import { npmInstall } from '$lib/ipc/bennu/npm';
  import { gradleDownload } from '$lib/ipc/bennu/gradle';
  import { bennuGradleStore } from '$lib/stores/bennu/gradle.svelte';
  import { bennuMavenStore } from '$lib/stores/bennu/maven.svelte';
  import { discoverTests } from '$lib/ipc/bennu/tests';
  import { discoverCargoTests } from '$lib/ipc/bennu/cargo-tests';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { bennuDtoLabStore } from '$lib/stores/bennu/dtolab.svelte';
  import { bennuBrpStore } from '$lib/stores/bennu/brp.svelte';
  import { brpSavedStore } from '$lib/stores/bennu/brp-saved.svelte';
  import { brpDriveStore } from '$lib/stores/bennu/brp-drive.svelte';
  import { copyToClipboard as copyBrpText } from '$lib/utils/clipboard';
  import { entityDocument, toJson as brpJson, toRon as brpRon } from './brp/brp-format';
  import { bennuProfilerStore } from '$lib/stores/bennu/profiler.svelte';
  import { bennuLiveStore } from '$lib/stores/bennu/live.svelte';
  import { bennuAssistantStore } from '$lib/stores/bennu/assistant.svelte';
  import { bennuWorktreeStore } from '$lib/stores/bennu/assistant-worktree.svelte';
  import { bennuAgentsStore } from '$lib/stores/bennu/assistant-agents.svelte';
  import { bennuAssistantTray } from '$lib/stores/bennu/assistant-tray.svelte';
  import { latestPlan } from '$lib/components/bennu/assistant/assistant-plan';
  import { pendingProposals } from '$lib/components/bennu/assistant/assistant-proposal';
  import { assistantAttachmentsStore } from '$lib/stores/bennu/assistant-attachments.svelte';
  import { assistantLayoutStore } from '$lib/stores/bennu/assistant-layout.svelte';
  import { bennuImberSchedules } from '$lib/stores/bennu/imber-schedules.svelte';
  import { listenImberScheduleEvents } from '$lib/stores/imber-schedule-events';
  import ImberSchedulesModal from '$lib/components/shared/ImberSchedulesModal.svelte';
  import WatchesHost from '$lib/components/shared/WatchesHost.svelte';
  import BennuDataModal from './picus/BennuDataModal.svelte';
  import { bennuDataAskStore } from '$lib/stores/bennu/data-ask.svelte';
  import { bennuGitWordsStore } from '$lib/stores/bennu/git-words.svelte';
  import BennuGitWordsConfirm from './commands/BennuGitWordsConfirm.svelte';
  import { watchesStore } from '$lib/stores/watches.svelte';
  import { bennuFormatStyleStore } from '$lib/stores/bennu/format-style.svelte';

  // Which file the editor is on, announced to the plugins as `bennu:file_opened`.
  //
  // Component scope, NOT inside `onMount` — `$effect` may only be created while the component
  // initialises, and one created in a lifecycle callback throws `effect_orphan`.
  //
  // One watcher on the one value rather than a fire at each of the five places that write it:
  // opening, switching tab, restoring a session, closing the last tab and changing project all
  // go through here, and so will the sixth way somebody adds later.
  $effect(() => { notifyActiveFile(projectStore.activeFilePath); });
  // The formatter style of the project open (format-on-save reads it). Re-read when the project
  // changes; the Formatter settings page re-reads on its own when it opens.
  $effect(() => { void bennuFormatStyleStore.load(projectStore.project?.root); });
  onDestroy(() => { resetActiveFileNotifier(); });

  onMount(() => {
    themeStore.init();
    void appearanceStore.loadConfig();
    // The rail arrangement. Loaded rather than awaited: the bar draws in its natural order
    // for the first frame and reorders when this lands, which is a reorder nobody sees —
    // blocking the window on a config read to avoid it would be the visible cost.
    void bennuRailsStore.load();
    // Whether Picus ships with this install — a file check in the shell, nothing spawned. Its tool
    // window and palette entries exist only if it does.
    void bennuPicusStore.probe();
    // The integrated terminal's shell catalogue, config and detection. The same three calls
    // Arbor's shell makes, and for the same reason: Bennu's Terminal is Arbor's Terminal —
    // one store, one backend — and a window that never asked showed a shell picker with
    // nothing in it until you happened to open Arbor's settings. `ensureDetected` is a no-op
    // if this window has already looked.
    terminalStore.loadCatalogue();
    terminalStore.loadConfig();
    void terminalStore.ensureDetected().catch(() => {});
    // The welcome tour, on the first launch only. Awaited before asking, because the store
    // defaults to "already seen" until the read lands — the alternative is a tour that
    // flashes for everybody on every start.
    void bennuOnboardingStore.loadConfig().then(() => {
      if (bennuOnboardingStore.shouldAutoOpen()) bennuOnboardingStore.show();
    });
    void animStore.loadConfig();
    // The diff display preferences (unified/split, wrap, context, full file) the Changes panel's
    // shared diff viewer reads — Corvus's AppShell loads them, and this window never mounts it.
    void diffStore.loadConfig();
    // Regex detection level + the Regex Tester's saved and recent patterns.
    void bennuRegexStore.loadConfig();
    // The words coloured as markers in comments (and listed by the TODO window).
    void bennuCommentMarkersStore.loadConfig();
    // Hydrate the config-backed editor toggles (autosave / auto-import) from the persisted config.
    void bennuSettingsStore.loadConfig();
    // The profile list + which one is active, for the titlebar's switcher. Idempotent, so a Bennu
    // that shares its webview with Corvus does not subscribe twice.
    void profileStore.init();
    // ── The plugin surface ────────────────────────────────────────────────────────
    // Five subscriptions, and a window that hosts plugins needs all five. Bennu had none of
    // them, which is why a plugin here could run perfectly and be invisible: the backend
    // emitted, and nobody in this window was listening.
    //
    // What the loaded plugins contribute — the palette's plugin commands and the editor
    // toolbar's buttons read this.
    const unlistenContributions = contributionStore.setupListeners();
    contributionStore.reloadAll();
    // Combo option updates + plugin reload events.
    const unlistenCombo = pluginStore.setupListeners();
    // The container/settings models `PluginOverlays` renders.
    const unlistenContainers = containerStore.setupListeners();
    containerStore.reloadDefs();
    // `arbor.log.*`, for the Plugin Logs dock. Both halves are needed and for different
    // reasons: `load()` fetches the backend's ring buffer, which already holds everything
    // logged before this window opened, and the listener carries the lines that arrive after.
    // Without them the dock renders a store nobody feeds — permanently empty while the
    // backend records every line, which is the worst way for a panel to fail. It is also how
    // a plugin's only channel for saying what went wrong goes silent.
    const unlistenPluginLogs = pluginLogsStore.setupListeners();
    void pluginLogsStore.load();
    // Imber's schedules. The backend starts the loop that fires them on the first list call, so load now: a
    // schedule fires without the window ever being opened. The listener raises the "started" / "failed" toasts.
    void bennuImberSchedules.load();
    const unlistenImberSchedules = listenImberScheduleEvents('bennu', bennuImberSchedules);
    // Reconcile the frontend's disabled set with the backend's, before any contribution
    // filter runs off a stale one.
    listPluginInfo()
      .then((infos) => pluginStore.syncFromInfos(infos))
      .catch(() => { /* backend not up yet — the Plugin Manager syncs on open */ });
    // `arbor.ui.open_panel(id)` — a plugin revealing its own view. It knows its id, not where
    // this product decided to put it, which is the point: in Bennu that is the right split.
    const unlistenOpenPanel = setupTauriListeners([
      {
        event: 'plugin:ui-open-panel',
        handler: (e: { payload: { plugin: string; panel_id: string } }) => {
          const { plugin, panel_id } = e.payload;
          if (!plugin || !panel_id) return;
          // Unknown ids are ignored rather than opening an empty panel: a plugin asking for
          // something it never registered is a plugin bug, and a blank split is a worse way
          // to report it than its own log.
          //
          // A panel resolves to wherever the plugin asked to live; a view has only one home
          // here, the right split. Checked in that order because the two id spaces are
          // separate and a key is only ever one of them.
          const section = findSidebarSection({ plugin_name: plugin, panel_id });
          if (section) { showPluginPanel(section); return; }
          const known = pluginViews.some((v) => v.plugin_name === plugin && v.id === panel_id);
          if (!known) return;
          bennuUiStore.showRight(`plugin:${plugin}:${panel_id}`);
        },
      },
    ]);
    // Autosave on frame deactivation (the window loses OS focus) — IntelliJ-style. Guarded by the
    // setting; saves whatever has unsaved edits. `blur` on the window fires when you switch apps.
    const onWindowBlur = () => { if (bennuSettingsStore.autosave) void projectStore.saveAllDirty(); };
    window.addEventListener('blur', onWindowBlur);

    // ── External changes ──────────────────────────────────────────────────────────
    // Notice files rewritten outside Bennu — another editor, a `git checkout`, a generator.
    // A clean buffer adopts the new content silently; a dirty one raises a conflict instead
    // of being overwritten by autosave (see `checkExternalChanges`).
    //
    // On `focus` first, because coming back to the window is when an outside edit is most
    // likely to have just happened — and it must land BEFORE any editing restarts the
    // autosave timer. The tick covers the case focus can't: Bennu owns a terminal, so a
    // `git checkout` can change files while the window never loses focus. It only runs while
    // focused, so a backgrounded window costs nothing.
    const EXTERNAL_POLL_MS = 2000;
    const pollExternal = () => { void projectStore.checkExternalChanges(); };
    let externalTimer: ReturnType<typeof setInterval> | undefined;
    const startPolling = () => {
      if (externalTimer === undefined) externalTimer = setInterval(pollExternal, EXTERNAL_POLL_MS);
    };
    const stopPolling = () => {
      if (externalTimer !== undefined) { clearInterval(externalTimer); externalTimer = undefined; }
    };
    // Coming back to the window is also when a `mvn install` run elsewhere has just rewritten a library
    // another project of the workspace depends on. One toast per episode offers the reload; the check is
    // a few `stat`s per jar on the backend, so it is not a reason to delay the focus.
    const checkDependenciesStale = () => {
      if (projectStore.project && !projectStore.isDemo) {
        void dependenciesStore.checkStale(projectStore.workspaceRoots, true);
      }
    };
    const onWindowFocus = () => { pollExternal(); startPolling(); checkDependenciesStale(); };
    window.addEventListener('focus', onWindowFocus);
    window.addEventListener('blur', stopPolling);
    if (document.hasFocus()) onWindowFocus();
    // Reopen the last workspace (its projects + tabs) where the user left off — no-op on a fresh
    // install / when the BE is absent. Driven by the workspace store (owns the named-workspace
    // set). Kicks off the index build via the effect below.
    void workspacesStore.restore();
    // The last few hundred milliseconds of a session are the ones a debounce is still holding, and
    // closing the window is exactly when they are lost. Tauri AWAITS this handler before it closes,
    // so writing here is the difference between persisting them and not. No veto: whatever happens
    // to the write, the window must still close.
    const closeWin = getCurrentWindow();
    let unlistenClose: (() => void) | undefined;
    void closeWin
      .onCloseRequested(async () => {
        try {
          await workspacesStore.flush();
        } catch { /* the window closes regardless */ }
      })
      .then((un) => { unlistenClose = un; });
    // Hiding counts too: a machine that sleeps or a window sent to the background can be the last
    // thing that happens before the process goes.
    const onHidden = () => { if (document.hidden) void workspacesStore.flush(); };
    document.addEventListener('visibilitychange', onHidden);
    // `bennu-be` is spawned lazily *as* this window opens, so every load above can run before it is
    // routable — and then nothing asked again. This event is the backend saying "now I am": the
    // deterministic answer, where the workspace store's retry loop is only a fallback for a spawn
    // slower than its window. Both loads are no-ops once they have succeeded.
    let unlistenBeUp: (() => void) | undefined;
    void listen('arbor://bennu-be-up', () => {
      void workspacesStore.restore();
      void bennuRegexStore.loadConfig();
      void bennuCommentMarkersStore.loadConfig();
      void bennuSettingsStore.loadConfig();
      void bennuFormatStyleStore.load(projectStore.project?.root);
      // The dictionary status asked at mount can have lost the same race; asking again is cheap.
      if (!bennuSpellStore.statusKnown) void bennuSpellStore.loadStatus();
    }).then((un) => { unlistenBeUp = un; });
    // The Project tree's sync with the disk. Two halves and they are separate on purpose: this one
    // is the subscription (watcher events + the focus safety net), and the `$effect` below is what
    // tells the backend which roots to watch — that set changes as members are added and removed,
    // and the subscription must not be torn down and rebuilt every time it does.
    let detachTreeSync: (() => void) | undefined;
    void bennuTreeSyncStore.attach().then((d) => { detachTreeSync = d; });

    // Subscribe to the build/run + index-progress event streams for this window;
    // detach on unmount.
    let detachRun: (() => void) | undefined;
    let detachIndex: (() => void) | undefined;
    let detachSpell: (() => void) | undefined;
    let detachDecompiled: (() => void) | undefined;
    let detachTests: (() => void) | undefined;
    let detachCargoTests: (() => void) | undefined;
    let detachDebug: (() => void) | undefined;
    let detachLsp: (() => void) | undefined;
    void bennuRunStore.attach().then((d) => { detachRun = d; });
    void bennuTestStore.attach().then((d) => { detachTests = d; });
    void bennuCargoTestStore.attach().then((d) => { detachCargoTests = d; });
    // The debugger's three streams: where the session is, where the program stopped, and what
    // the VM made of each breakpoint.
    void bennuDebugStore.attach().then((d) => { detachDebug = d; });
    void bennuIndexStore.attach().then((d) => { detachIndex = d; });
    // Project roots that vanish mid-session, and reactors that lose a module.
    let detachHealth: (() => void) | undefined;
    void projectHealthStore.attach().then((d) => { detachHealth = d; });
    void bennuSpellStore.attach().then((d) => { detachSpell = d; });
    // Reload a decompiled tab when its dependency sources finish downloading.
    void decompiledStore.attach().then((d) => { detachDecompiled = d; });
    // Language servers: their catalogue (which decides what the editor even offers for a `.rs`
    // file) and their live status. `attach` also hands the backend its event sink, so without it
    // nothing about a server would ever be pushed — including the progress that explains why a
    // freshly-opened Rust project answers nothing for its first half minute.
    void bennuLspStore.attach().then((d) => { detachLsp = d; });
    // Anti-white-flash: reveal this window once the first real frame is painted.
    requestAnimationFrame(() => requestAnimationFrame(() => void signalWindowReady().catch(() => {})));
    return () => {
      window.removeEventListener('blur', onWindowBlur);
      window.removeEventListener('focus', onWindowFocus);
      window.removeEventListener('blur', stopPolling);
      stopPolling();
      detachRun?.(); detachIndex?.(); detachHealth?.(); detachSpell?.(); detachDecompiled?.(); detachTests?.();
      detachCargoTests?.();
      unlistenClose?.();
      unlistenBeUp?.();
      detachTreeSync?.();
      document.removeEventListener('visibilitychange', onHidden);
      detachDebug?.(); detachLsp?.();
      unlistenContributions();
      unlistenCombo();
      unlistenContainers();
      unlistenPluginLogs();
      unlistenImberSchedules();
      unlistenOpenPanel();
      bennuIndexStore.reset();
    };
  });

  // Name the OS window after the open project — what tells two Bennu windows
  // apart in the taskbar, Alt-Tab and the macOS Window menu.
  syncWindowTitle('Bennu', () => projectStore.project?.name, {
    active: () => surfaceStore.hasFocus('bennu'),
  });

  // Feed Canopy's cross-product recents. The demo project is excluded — it isn't
  // somewhere the user can return to.
  $effect(() => {
    const p = projectStore.project;
    if (!p?.root || projectStore.isDemo) return;
    void recordRecentProject('bennu', p.root, p.name).catch(() => {});
  });

  // Canopy asking for a specific project: open it. Once on mount for a request
  // parked before this window existed, then on every later request.
  //
  // With a project already open this ADDS to the workspace — `addProject` just switches when the
  // project is already a member — instead of `openProject`, which replaces the workspace and drops
  // every open tab: a "continue where you left off" that closed what you left off was the bug.
  onMount(() => onOpenIntent('bennu', (path) => {
    if (projectStore.project && !projectStore.isDemo) void projectStore.addProject(path);
    else void projectStore.openProject(path);
  }));

  /**
   * Follow the debugger: whenever the selected frame changes, open its file at its line.
   *
   * ONE place, and it is why the frames list only selects. Every way of arriving at a frame —
   * hitting a breakpoint, stepping into a method, stepping out of it, clicking a row — is the
   * same event as far as "show me where that is" is concerned, and a debugger that stops
   * without opening the code leaves you to find the file yourself every single time.
   *
   * Here rather than in the Frames column because that column only exists while the program is
   * stopped: an effect inside it would be mounted and torn down on every resume, and would fire
   * on the remount rather than on the stop.
   */
  let shownFrame = '';
  $effect(() => {
    const frame = bennuDebugStore.currentFrame;
    if (!frame) {
      shownFrame = '';
      return;
    }
    // Keyed by what would make it a different *place*, so a re-render or a variables refresh
    // does not re-open (and re-scroll) the file you are already reading.
    const key = `${bennuDebugStore.sessionId}:${frame.index}:${frame.class}:${frame.line ?? ''}`;
    if (key === shownFrame) return;
    shownFrame = key;
    // A project frame carries its file; a library one is resolved on the way — the same path
    // the console's stack traces take, so a step into the JDK lands in its source view.
    void openLogLink(
      frame.file
        ? { kind: 'file', path: frame.file, line: frame.line ?? undefined }
        : { kind: 'source', class: frame.class, method: frame.method, line: frame.line ?? undefined },
    );
  });

  // When a real (non-demo) **Java** project opens, kick off the indexing status + job. The BE
  // rebuilds the index on every open, so this fires each time the root changes.
  //
  // Not for a Cargo project: `bennu_open_project` returns without starting an index there (no
  // Java sources, no classpath), so arming the status here put up an "Indexing project" job
  // that watched a build nobody had started — visible work with nothing behind it, on every
  // single open. The index is a Java-model thing; Rust needs a language server, not this.
  let lastIndexedRoot: string | null = null;
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    if (!root || projectStore.isDemo || !projectStore.isJava) {
      // Switching to a Cargo, plain-folder (Angular/Node…) or demo project — or to none — has to END the previous project's
      // indexing card, and this used to just return. Nothing else ever stopped it: the card is
      // finished by a `ready` event or by the poll seeing `index_stats.ready`, and the poll's only
      // give-up is for a backend that emitted NOTHING at all (a live event stream is how it knows a
      // long reference walk is still working, so it cannot also read silence as a timeout). So the
      // poll kept asking a root nobody was building any more, for ever, and the footer kept saying
      // "Indexing" over a project that has no Java index by definition.
      //
      // Clearing `lastIndexedRoot` matters as much: without it, coming BACK to the same Java
      // project compared equal and never re-armed, so its real build ran with no card at all.
      if (lastIndexedRoot !== null) {
        lastIndexedRoot = null;
        untrack(() => bennuIndexStore.reset());
      }
      return;
    }
    if (root !== lastIndexedRoot) {
      lastIndexedRoot = root;
      bennuIndexStore.onProjectOpen(root);
      // The test tree and its results belong to the project that produced them. Carrying
      // them into the next one would show green rows for classes this project doesn't have.
      untrack(() => bennuTestStore.reset());
      untrack(() => bennuCargoTestStore.reset());
    }
  });

  // The navigation history belongs to the PROJECT: each keeps its own while another is in front, so a fast
  // switch away and back finds it as it was, and Back / Forward never leave the project. What goes is the
  // history of a project that is no longer open. It has to run for EVERY kind of project, Cargo and demo
  // included, which is why it is not folded into the effect above (that one returns early for exactly
  // those). It is session state: a restart starts with an empty history.
  let lastNavRoot: string | null = null;
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    if (root === lastNavRoot) return;
    lastNavRoot = root;
    const roots = [...projectStore.workspaceRoots];
    untrack(() => {
      bennuNavStore.activate(root);
      bennuNavStore.prune(roots);
    });
  });

  // The project's Java language level, for the editor decisions that are only correct with it —
  // today, which postfix templates may emit `var`. Cheap (it reads the build file, which the JDK
  // status resolution has already parsed) and Java-only, like everything that consults it.
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    if (root && !projectStore.isDemo && !projectStore.isCargo) {
      void javaLevelStore.load(root);
    } else {
      javaLevelStore.reset();
    }
  });

  // And the level of the MODULE the open file is in, which is what actually governs it: a reactor
  // part-way through a migration has one module on 21 and another still on 8. Re-asked on every tab
  // switch; the answer is a memoized pom read behind the seam, not a resolve.
  $effect(() => {
    const path = projectStore.activeFilePath;
    if (projectStore.isDemo || projectStore.isCargo) return;
    void javaLevelStore.loadFile(path && isJavaFile(path) ? path : null);
  });

  // Whether an indexed project owns the open Java file — the footer's "Not indexed". Asked again
  // when the set of open projects changes or an index starts/finishes, since either can turn the
  // answer around without the tab changing.
  $effect(() => {
    const path = projectStore.activeFilePath;
    const generation = `${projectStore.workspaceRoots.join('\n')}|${bennuIndexStore.indexing}`;
    if (projectStore.isDemo || projectStore.isCargo) {
      untrack(() => fileOwnerStore.reset());
      return;
    }
    void fileOwnerStore.load(path && isJavaFile(path) ? path : null, generation);
  });

  // The Cargo workspace, on opening a Rust project. Read here rather than only by the Cargo panel
  // because three other surfaces want it before that panel is ever opened: the run-configuration
  // editor's crate and target pickers, ▶ looking for the sole binary, and the palette. Cheap — it
  // reads manifests, never `cargo metadata`.
  //
  // Of the Cargo MODULE the tool windows act on — the project root for a Rust project, `src-tauri`
  // for a Tauri one. A string derived on purpose: the target object is rebuilt on every tab switch.
  const cargoRoot = $derived(moduleFocusStore.targetFor('Cargo')?.toolRoot ?? null);
  $effect(() => {
    const root = cargoRoot;
    if (root) {
      void bennuCargoStore.load(root);
    } else {
      bennuCargoStore.reset();
    }
  });

  // Project-level diagnostics (JDK status + wrong-encoding files) for the titlebar badge +
  // the Problems panel. Java-only: a Cargo project has no JDK to report on, and its encoding
  // is UTF-8 by language definition.
  //
  // Re-read when the index **stops**, exactly like the framework overview below — and for the
  // same reason, which this effect learned the hard way. It used to depend on `buildRevision`,
  // which ticks on EVERY index-progress event including the reference walk's per-file ones, and
  // `refresh()` fires two requests (JDK status + encoding report): thousands of round-trips on a
  // real project, each on its own backend thread. Worse in the case this was found in — a window
  // left in the background has its webview throttled while the backend keeps emitting at full
  // speed, so the whole backlog drains into this effect the moment focus returns.
  //
  // `indexing` going false is the "there is a new answer" signal; the encoding report is produced
  // by the project phase and is therefore in place well before it.
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    const busyIndexing = bennuIndexStore.indexing;
    if (!root || projectStore.isDemo || projectStore.isCargo) {
      bennuDiagnosticsStore.reset();
      return;
    }
    // Mid-build: keep what is on screen rather than asking again. The next settle re-reads.
    if (busyIndexing) return;
    return afterPaint(() => void bennuDiagnosticsStore.refresh(root), 250);
  });

  // ── Module-scoped palette commands ───────────────────────────────────────────
  /** The picker asking "which module?" for a palette command, while it is open. */
  let modulePick = $state<{ title: string; modules: readonly ModuleRef[]; act: (m: ModuleRef) => void } | null>(null);

  /**
   * Run `act` on a module of the given ecosystems: straight away when only one applies (a single
   * module, a pinned one, or the one holding the active file), else after the user picks from a
   * filterable list. Nothing happens when the workspace has none.
   */
  function withModule(kinds: ModuleKind[], title: string, act: (m: ModuleRef) => void) {
    const choice = moduleChoice({
      refs: projectStore.modulesOf(...kinds),
      selectedId: moduleFocusStore.selectedId,
      activeFile: projectStore.activeFilePath,
      activeRoot: projectStore.project?.root,
    });
    if (choice.ask) modulePick = { title, modules: choice.modules, act };
    else if (choice.module) act(choice.module);
  }

  // ── Build / Run triggers (mirror the titlebar; shared by keybindings + palette) ─
  /** Ctrl+F9 / palette Build — runs the preferred build type (Maven compile or validation); with a `.ptn` file active, the Patina mod's build. */
  function triggerBuild() {
    const root = projectStore.project?.root;
    if (root) void bennuRunStore.runPreferred(root, projectStore.activeFilePath);
  }
  /** Palette "Build Patina mod" — the real compiler on the whole mod of the active `.ptn` file. */
  function triggerBuildPatina() {
    const root = projectStore.project?.root;
    const file = projectStore.activeFilePath;
    if (root && isPatinaPath(file)) void bennuRunStore.buildPatinaMod(root, file!);
  }
  /** Ctrl+Shift+C / Shift+F10 / palette on a `.merula` file — play it, or stop it when it is the one playing. */
  function triggerMerulaToggle() {
    const file = projectStore.activeFilePath;
    if (isMerulaPath(file)) void merulaPlayStore.toggle(file!);
  }
  /** Palette "Merula: Stop" — whatever Merula playback this window started. */
  function triggerMerulaStop() {
    void merulaPlayStore.stop();
  }
  /** Palette "Validate project" — the whole-project validation without compiling. */
  function triggerValidate() {
    const root = projectStore.project?.root;
    if (root) void bennuRunStore.validateProject(root);
  }
  function triggerRun() {
    const root = projectStore.project?.root;
    if (!root) return;
    // A `.merula` file is not a launch target of a run configuration: its ▷ plays the file (and stops it).
    if (isMerulaPath(projectStore.activeFilePath)) {
      triggerMerulaToggle();
      return;
    }
    // Honour the ACTIVE run configuration — all of it, VM args and environment included.
    // With none, the store looks for the project's entry points and runs the one it finds;
    // the editor opens only when there is a real question to answer (several, or none).
    void bennuRunStore.runActive(root).then((ran) => { if (!ran) bennuUiStore.openRunConfig(); });
  }
  /**
   * Shift+F9 / palette Debug — the same launch, under the debugger.
   *
   * The panel opens with it, because a debug launch you cannot see the state of is just a
   * slower run: whether it attached, whether the breakpoints took, and where it stopped are
   * all in there.
   */
  function triggerDebug() {
    const root = projectStore.project?.root;
    if (!root) return;
    bennuUiStore.showBottom('run');
    void bennuRunStore.runActive(root, true).then((ran) => {
      if (!ran) bennuUiStore.openRunConfig();
    });
  }
  /** Palette "Attach to JVM…" — see `attachToJvm`. */
  function triggerAttach() {
    const root = projectStore.project?.root;
    if (!root) return;
    bennuUiStore.showBottom('run');
    void bennuRunStore.attachToJvm(root);
  }
  /**
   * Shift+F11 / palette Profile — record the selected run configuration under the profiler, or stop the
   * recording in progress. A configuration that cannot be profiled says why in a toast.
   */
  function triggerProfile() {
    if (!projectStore.project) return;
    if (bennuProfilerStore.phase === 'recording') { void bennuProfilerStore.stop(); return; }
    if (bennuRunStore.active || bennuProfilerStore.phase !== 'idle') return;
    void bennuProfilerStore.recordActive();
  }
  /**
   * Ctrl+F8 — set or clear a breakpoint on the caret's line, without reaching for the gutter.
   *
   * The editor answers, because *where a breakpoint may go* is a property of the buffer: only a
   * line that compiles to bytecode can hold one, and asking the store directly would be a
   * second answer to a question the gutter already answers. `false` means the caret is not on
   * such a line — the key then does nothing, exactly as the gutter offers nothing there.
   */
  function toggleBreakpointAtCaret() {
    editor?.toggleBreakpointAtCaret();
  }

  // ── Tests ─────────────────────────────────────────────────────────────────────
  /** Run every test in the project (Ctrl+Shift+F5 / palette). */
  function triggerRunAllTests() {
    const root = activeTestRoot();
    if (root) void activeTestStore().runAll(root);
  }

  /**
   * Run the Rust test at the caret.
   *
   * The same rule as the Java path — the last declaration at or above the caret — with cargo's
   * extra fact: an `#[rstest]` produces several libtest cases named after it, so it is asked for
   * by prefix rather than exactly (`caseRefOf` decides). With the caret above every test, the
   * whole file's target runs, which is the nearest thing cargo can express to "this file".
   */
  async function runRustTestAtCaret(root: string, file: string, line: number) {
    const tests = await discoverCargoTests(root, { file }).catch(() => []);
    if (!tests.length) {
      toastStore.show('This file declares no tests', 'info');
      return;
    }
    const owner = tests.filter((t) => t.line <= line).sort((a, b) => a.line - b.line).pop();
    if (owner) {
      void bennuCargoTestStore.runCases(root, [bennuCargoTestStore.caseRefOf(owner)]);
      return;
    }
    // Above the first test: run the target the file belongs to.
    const first = tests[0];
    void bennuCargoTestStore.run(root, {
      kind: 'target',
      package: first.package,
      target: first.target,
    });
  }

  /**
   * Run the test **at the caret** (Ctrl+Shift+F10 — IntelliJ's "run context configuration").
   *
   * Resolves against a fresh scan of the file on disk rather than the cached project-wide
   * discovery: this is the one path where being one save out of date means running the wrong
   * thing. The method chosen is the last one declared at or above the caret — which is what
   * "the test I am inside" means, since a method's body follows its signature. With the
   * caret above the first test (in the imports, in a field) there is no method to mean, so
   * the whole class runs.
   */
  async function triggerRunTestAtCaret() {
    const root = activeTestRoot();
    const file = projectStore.activeFilePath;
    if (!root || !file) return;
    const line = editor?.getCaretLine() ?? 1;
    if (testsAreCargo()) {
      await runRustTestAtCaret(root, file, line);
      return;
    }
    const classes = await discoverTests(root, { file }).catch(() => []);
    // A file may declare several test classes (a nested `@Nested`, a helper beside the main
    // one); the one that owns the caret is the last one that starts at or above it.
    const owner = classes
      .filter((c) => c.line <= line && !c.is_abstract)
      .sort((a, b) => a.line - b.line)
      .pop();
    if (!owner) {
      if (classes.length) toastStore.show('No runnable test class at the caret', 'info');
      else toastStore.show('This file declares no tests', 'info');
      return;
    }
    const method = owner.methods
      .filter((m) => m.line <= line)
      .sort((a, b) => a.line - b.line)
      .pop();
    if (method) void bennuTestStore.runCase(root, owner.selector, method.name);
    else void bennuTestStore.runClass(root, owner.selector);
  }

  /** Whether the active file declares any test — gates the caret-run verb + its shortcut, so
   *  the key is silent on a file where it could only ever say "nothing here". */
  const activeFileHasTests = $derived.by(() => {
    const file = projectStore.activeFilePath;
    if (!file) return false;
    return testsAreCargo()
      ? bennuCargoTestStore.testsInFile(file).length > 0
      : bennuTestStore.classesInFile(file).length > 0;
  });

  let editorFirst = $state<{
    openGoto: () => void;
    gotoLine: (line: number) => void;
    /** Walk the lines changed since the last commit. */
    gotoChange: (direction: 1 | -1, fromLine?: number) => void;
    expandSelection: () => Promise<boolean>;
    shrinkSelection: () => Promise<boolean>;
    getCaretLine: () => number;
    openSearch: (query?: string) => void;
    /** Fold or unfold: the block at the caret, or every block in the file. */
    runFold: (action: 'fold' | 'unfold' | 'foldAll' | 'unfoldAll') => void;
    focusEditor: () => void;
    requestCompletion: () => void;
    openIntentions: () => void;
    toggleParameterInfo: () => void;
    goToDefinition: () => void;
    goToImplementation: () => Promise<void>;
    openRename: (suggested?: string) => void;
    openAddParameter: () => void;
    openExtractInterface: () => void;
    applyExtractInterface: (plan: RefactorPlan) => Promise<void>;
    /** Runs the Alt+Enter intention `id` at the caret; `notHere` is said when it does not apply. */
    runIntention: (id: string, notHere: string) => Promise<boolean>;
    findUsages: () => void;
    findComponentUsages: () => void;
    showCallHierarchy: () => void;
    showTypeHierarchy: () => void;
    expandMacro: () => void;
    askAssistantHere: () => void;
    insertAtCursor: (text: string) => void;
    getSelectedText: () => string;
    checkMojibake: () => void;
    createValidationFile: () => void;
    toggleBreakpointAtCaret: () => void;
    formatDocument: () => Promise<void>;
    formatSelection: () => Promise<void>;
    optimizeImportsInBuffer: () => Promise<void>;
    navBack: () => void;
    navForward: () => void;
    navLastEdit: () => void;
    navToPlace: (place: { file: string; line: number; col: number }) => void;
    caretContext: () => { source: string; offset: number } | null;
    showSelectionHistory: () => void;
    showLocalHistoryForSelection: () => void;
    insertGeneratedSnippet: (
      offset: number,
      text: string,
      stops: readonly { start: number; end: number; group?: number }[],
    ) => void;
    selectionBytes: () => { start: number; end: number } | null;
    applyMoveTarget: (target: MoveTarget) => Promise<void>;
    applyGeneratedEdits: (
      edits: readonly { start: number; end: number; replacement: string }[],
    ) => void;
  } | null>(null);
  // The second pane's editor, while the editor is split — the same component, so the same API.
  let editorSecond = $state<typeof editorFirst>(null);
  /** The editor that has the focus: what every command below talks to. With one pane that is the only
   *  editor; with two, the pane the caret is in. */
  const editor = $derived(projectStore.focusedPane === 1 && editorSecond ? editorSecond : editorFirst);

  // The DTO Lab reads the caret and writes into an open test file through the editor. Bound once:
  // both closures read `editor` when called, so a remounted editor is picked up without re-binding.
  // The assistant sends the text selected in the editor along with the message.
  /** Open the assistant panel (the palette entries below need it on screen: it owns the review window). */
  function showAssistant() {
    if (bennuUiStore.rightPanel !== 'assistant') bennuUiStore.toggleRight('assistant');
  }

  /** Cover the editor area with the assistant (opening it first if it is closed), or give it back. */
  function expandAssistant() {
    showAssistant();
    assistantLayoutStore.expand();
  }

  /** A fresh agent conversation whose first message will be made in an isolated copy of the given kind. */
  function startCopyConversation(kind: 'copy' | 'git') {
    showAssistant();
    bennuAssistantStore.setChatOnly(false);
    bennuAssistantStore.newChat();
    bennuWorktreeStore.setKind(kind);
  }

  bennuAssistantStore.bindEditor({ selectedText: () => editor?.getSelectedText() ?? '' });
  bennuAssistantStore.bindUiOpener((target, query) => openUi(bennuUiStore as unknown as UiHost, target, query));
  bennuDtoLabStore.bindEditor({
    caretContext: () => editor?.caretContext() ?? null,
    applyEdits: (edits) => editor?.applyGeneratedEdits(edits),
  });

  /**
   * Rebuild the language server's model of the project — re-read the manifests, re-resolve the crate
   * graph.
   *
   * rust-analyzer reloads on its own when a `Cargo.toml` it knows about changes, so this is for the
   * cases it cannot see: a `.cargo/config.toml` edit, a patched or vendored dependency changing
   * underneath, a `cargo add` run in a terminal, a git dependency that has moved. Which is also why
   * it is a command and not something Bennu fires after every manifest save — a second
   * `cargo metadata` plus a build-script rebuild is seconds of work for an answer the server already
   * had.
   */
  async function reloadLanguageServerWorkspace() {
    const scope = projectStore.project?.root;
    if (!scope) return;
    const ok = await lspReloadWorkspace(scope).catch(() => false);
    toastStore.show(
      ok ? 'Reloading the workspace…' : 'No language server to reload for this project',
      ok ? 'info' : 'warning',
    );
  }

  /** Restart the language server serving the open file — the way out of a failed slot (failures
   *  are sticky on purpose) and the fix for "I just installed it". */
  async function restartActiveLanguageServer() {
    const status = bennuLspStore.statusFor(projectStore.activeFilePath);
    if (!status) { toastStore.show('No language server for this file', 'info'); return; }
    await bennuLspStore.restart(status.root, status.language);
    toastStore.show(`Restarting ${status.name}…`, 'info');
  }

  /** Ctrl+S — save the active file to disk. */
  function saveActive() {
    void projectStore.saveActive().then((ok) => { if (ok) toastStore.show('Saved', 'success'); });
  }

  // Alt+Enter "Generate…" intention → open the Generate modal in that mode.
  // ── Implement / override methods ───────────────────────────────────────────────
  // The picker is hosted here because it is a window-level dialog, and the caret it was opened
  // AT is remembered: the user may click around the list for a while, and the methods have to be
  // written where the class was, not where the caret ended up.
  // ── recent locations (Ctrl+Shift+E) ─────────────────────────────────────────
  // The window owns the popup, the editor owns the history and the jump — the same split as the
  // two modals below.
  let recentLocationsOpen = $state(false);

  // ── safe delete ─────────────────────────────────────────────────────────────
  // The same shape as the override pair below: the window owns the dialog, the editor owns the
  // caret. One pattern for "a caret action that opens a modal", not two.
  let safeDeleteOpen = $state(false);
  let safeDeleteLoading = $state(false);
  let safeDeletePlan = $state<SafeDeletePlan | null>(null);

  async function openSafeDelete() {
    const path = projectStore.activeFilePath;
    const ctx = editor?.caretContext();
    if (!path || !ctx) { toastStore.show('Open a Java file first', 'info'); return; }
    safeDeletePlan = null;
    safeDeleteLoading = true;
    safeDeleteOpen = true;
    try {
      safeDeletePlan = await ipcSafeDelete(path, ctx.source, ctx.offset);
    } catch (e) {
      toastStore.show(`Couldn't work out what uses it: ${e}`, 'error');
      safeDeleteOpen = false;
    } finally {
      safeDeleteLoading = false;
    }
  }

  /** Apply the removal. Only ever called from the modal's confirm, which only exists when safe. */
  async function applySafeDelete() {
    const plan = safeDeletePlan;
    safeDeleteOpen = false;
    if (!plan?.safe) return;
    try {
      // The declaration need not be in the open file — you can delete a method from one of its
      // call sites — so the file it lives in is opened before its bytes are touched.
      if (plan.file !== projectStore.activeFilePath) {
        await projectStore.openFile(plan.file);
      }
      editor?.applyGeneratedEdits([{ start: plan.start, end: plan.end, replacement: '' }]);
      editor?.focusEditor();
      toastStore.show(`Deleted ${plan.label}`, 'success');
      if (plan.file_delete) {
        // The type was the file's reason to exist. Saying so rather than deleting it: removing a
        // file is the one step here that no undo in the editor can take back.
        toastStore.show('The file now declares nothing — delete it from the project tree', 'info');
      }
    } catch (e) {
      toastStore.show(`Delete failed: ${e}`, 'error');
    }
  }

  let overrideOpen = $state(false);
  let overrideLoading = $state(false);
  let overrideMembers = $state<OverridableMember[]>([]);
  let overrideAt: { file: string; source: string; offset: number } | null = null;

  async function openOverrides() {
    const path = projectStore.activeFilePath;
    const ctx = editor?.caretContext();
    if (!path || !ctx) { toastStore.show('Open a Java file first', 'info'); return; }
    overrideAt = { file: path, ...ctx };
    overrideMembers = [];
    overrideLoading = true;
    overrideOpen = true;
    try {
      overrideMembers = await ipcOverridable(path, ctx.source, ctx.offset);
    } catch (e) {
      toastStore.show(`Couldn't read the hierarchy: ${e}`, 'error');
      overrideOpen = false;
    } finally {
      overrideLoading = false;
    }
  }

  async function writeOverrides(selected: OverridableMember[]) {
    const at = overrideAt;
    overrideOpen = false;
    if (!at || selected.length === 0) return;
    try {
      const edits = await ipcGenerateOverrides(at.file, at.source, at.offset, selected);
      if (!edits.length) { toastStore.show('Nothing to write here', 'info'); return; }
      editor?.applyGeneratedEdits(edits);
      editor?.focusEditor();
      const n = selected.length;
      toastStore.show(`Generated ${n} method${n === 1 ? '' : 's'}`, 'success');
    } catch (e) {
      toastStore.show(`Generate failed: ${e}`, 'error');
    }
  }

  function openGenerateFromIntention(mode: GenerateMode) {
    bennuUiStore.openGenerate(mode);
  }

  // ── Tomcat JSP hot-swap ───────────────────────────────────────────────────────
  /** Deploy the current JSP (`all=false`) or every project JSP (`all=true`) into the linked
   *  Tomcat's exploded webapp. Opens the Tomcat settings modal when no server is linked yet.
   *  The BE fires the success/failure toast; the current buffer is saved first so fresh bytes ship. */
  async function deployToTomcat(all: boolean) {
    const root = projectStore.project?.root;
    if (!root) return;
    if (!bennuTomcatStore.isLoaded(root)) await bennuTomcatStore.load(root);
    if (!bennuTomcatStore.isLinked(root)) {
      toastStore.show('Link a Tomcat to hot-swap JSPs', 'info');
      bennuUiStore.openTomcatConfig();
      return;
    }
    const path = projectStore.activeFilePath;
    if (!all && !isJspFile(path)) { toastStore.show('Open a JSP to deploy it', 'info'); return; }
    // Save the active JSP first so the copy ships the latest edits (byte-for-byte off disk).
    if (!all) await projectStore.saveActive();
    try {
      await hotswapJsp(root, all ? undefined : path ?? undefined);
      // The BE emits the success toast (with the count / target); nothing else to do here.
    } catch {
      // The BE also emits the failure toast; swallow to avoid a duplicate.
    }
  }

  // ── Left/right rail items ────────────────────────────────────────────────────
  //
  // Java-only tools are absent — not disabled — on a Cargo project. Structure, Maven,
  // Dependencies and Forms are each backed by the Java symbol index or by the
  // Struts/Spring config graph, and neither exists for a Rust root (see
  // `bennu_open_project`): a rail icon that always opens an empty panel teaches the wrong
  // thing about the tool. Project, Build, Problems, TODO and Terminal all mean something
  // for both and stay.
  const javaTools = $derived(!projectStore.isCargo && !projectStore.isPlain);
  // Build tool, Tests and Dependencies exist for Maven and Cargo roots only: a plain folder
  // (Node/Angular…) has no manifest behind them, so their rail buttons would open empty panels.
  //
  // Which build tools the WORKSPACE carries, not what the active project's primary kind is: a Tauri
  // project is Node-first and has a Cargo module in `src-tauri`, and a workspace may hold a Rust
  // project beside a Java one. Answered from the project and manifest sets only — never the active
  // file or tab — so a button does not come and go as you edit. With no project open the Maven chrome
  // keeps its disabled shape, as it always has.
  const hasMaven = $derived(!projectStore.project || projectStore.hasModule('Maven'));
  const hasGradle = $derived(projectStore.hasModule('Gradle'));
  const hasCargo = $derived(projectStore.hasModule('Cargo'));
  const hasProjectTooling = $derived(hasMaven || hasGradle || hasCargo);
  /** A `package.json` anywhere in the workspace. Not part of {@link hasProjectTooling}: that gates
   *  Tests and the Alt+8 build-tool slot, which have nothing to show for Node — but it does open the
   *  Dependencies window (a lockfile answers it) and the Node tool window. */
  const hasNode = $derived(projectStore.hasModule('Node'));
  const hasDependencyTooling = $derived(hasProjectTooling || hasNode);
  /** What Alt+8 opens: the primary kind's tool when the workspace has it, else whichever exists. */
  const buildToolKey = $derived<'maven' | 'gradle' | 'cargo'>(
    projectStore.isCargo && hasCargo
      ? 'cargo'
      : projectStore.kind === 'gradle' && hasGradle
        ? 'gradle'
        : hasMaven
          ? 'maven'
          : hasGradle
            ? 'gradle'
            : 'cargo',
  );
  /** The dependency download of whichever Java build tool the project uses. */
  function downloadDependencies(root: string): Promise<string> {
    return projectStore.kind === 'gradle' ? gradleDownload(root) : mavenDownload(root);
  }
  /** Picus ships with this install (see `bennuPicusStore.probe`). */
  const picusTools = $derived(bennuPicusStore.available);
  // Each project has its own database: switching project drops the previous one's connection from
  // the checks and brings back the one this project was last paired with.
  $effect(() => {
    void bennuPicusStore.followProject(projectStore.project?.root ?? '', picusTools);
  });
  // Forms reads a JSP's `<form>`s across the include graph, so a project with no pages —
  // a service module, a library, a Cargo root — has nothing it could ever show. Same reasoning
  // as `javaTools`, one notch narrower: the capability set says whether pages exist at all.
  const jspTools = $derived(javaTools && projectStore.capabilities?.jsp_views === true);
  /** The DTO Lab needs something to try a class with: Bean Validation, Jackson, or both. */
  const dtoLabTools = $derived(
    javaTools && (projectStore.capabilities?.bean_validation === true || projectStore.capabilities?.jackson === true),
  );
  /** The live Bevy inspector needs a Bevy project to be inspecting a game of. */
  const bevyTools = $derived(projectStore.capabilities?.bevy === true);
  // The saved games are palette entries ("connect to …"), so they are read as soon as the project is a Bevy one.
  $effect(() => { if (bevyTools) void brpSavedStore.load(); });
  // The profiler records a JVM, Node or a native program — whatever the project holds — so it only
  // needs a project. Whether THIS machine can profile (a JDK with Flight Recorder, samply…) is the
  // panel's to explain, not a reason to hide the door.
  const profilerTools = $derived(!!projectStore.project);
  // Live runs start and watch whatever the project runs (a Spring service, `npm run dev`, a Cargo binary),
  // so like the profiler they only need a project.
  const liveTools = $derived(!!projectStore.project);
  // The Struts `*-validation.xml` tooling — meaningless on a project that doesn't use Struts.
  const hasStruts = $derived(
    projectStore.capabilities?.struts_xml_config === true
      || projectStore.capabilities?.struts_convention === true,
  );
  // Framework tooling (Beans / Endpoints / Config / JPA): which panels this project gets.
  //
  // Answered by the backend rather than re-derived from the capability bitset here — it owns both
  // the capability gate and the models built behind it, so this is one round-trip per project.
  //
  // A notch narrower than `javaTools`, for the same reason `jspTools` is: an extension applying
  // says the tooling is *relevant*, its counts say whether any of it found anything. A Spring
  // service with no REST controllers should not carry an Endpoints button that can only ever open
  // an empty list — and the rail is the one piece of chrome on screen all the time, so it is the
  // worst place to keep a promise the project can't fulfil.
  //
  // This is also why "does any extension apply" is not the gate it once was: XML applies to every
  // project, so that question has answered yes for everything since the XML extension landed.
  // Not gated on `javaTools`: which catalogs a project gets is decided by what the extensions
  // actually found (`availableCatalogs` filters on the counts), and gating on the ecosystem was
  // what hid the fulcrum i18n one on the projects that have it.
  const catalogs = $derived(availableCatalogs(springStore.stats));
  const catalogIds = $derived(catalogs.map((c) => c.id));
  // Every JPA generator writes into an existing entity or repository, so the verbs are worth
  // offering exactly when the project has some.
  const hasJpa = $derived(
    catalogIds.includes('jpaentities') || catalogIds.includes('jparepositories'),
  );
  // *Check projections* is a verb of a repository, offered when the open file is one. The backend says
  // so — its toolbar for a file offers the query methods only on a repository — rather than a file name
  // being guessed at. The text is read untracked: a keystroke must not ask again.
  let activeIsRepository = $state(false);
  $effect(() => {
    const path = projectStore.activeFilePath;
    if (!hasJpa || !path || !/\.java$/i.test(path)) { activeIsRepository = false; return; }
    let cancelled = false;
    const source = untrack(() => projectStore.sourceOf(path) ?? '');
    void extActions(path, source)
      .then((a) => { if (!cancelled) activeIsRepository = a.some((x) => x.id === 'jpa.query'); })
      .catch(() => { if (!cancelled) activeIsRepository = false; });
    return () => { cancelled = true; };
  });
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    // Re-read when the index **stops**: that is exactly when new beans, new endpoints and new
    // property files appear.
    //
    // NOT on `buildRevision`, which ticks on every index-progress event — including the per-file
    // ones of the reference walk. Depending on that meant one `bennu_ext_overview` per file
    // indexed: thousands of requests on a real project, each on its own backend thread, and the
    // backend stops answering anything at all. The log for it reads as unanswered calls piling
    // up across every unrelated domain, which is what makes it hard to attribute.
    const busyIndexing = bennuIndexStore.indexing;
    if (!root || projectStore.isDemo) {
      springStore.reset();
      return;
    }
    // A Cargo root asks too, and does not wait: the framework seam is no longer Java's alone — the
    // fulcrum i18n extension applies to a project whose only Java is none — and there is no Java
    // semantic index building on one, so there is nothing to race. A project the extensions all
    // decline costs one capability check and no walk at all.
    if (!projectStore.isCargo && busyIndexing) return;
    // After the swap has painted, and cancelled by a quicker second swap (see `afterPaint`).
    return afterPaint(() => void springStore.loadOverview(root, true), 350);
  });

  /**
   * Load the project's test classes once the index has settled.
   *
   * At the window level rather than inside the Tests panel, because the tree's "Run tests
   * in…" entry has to know whether a folder contains any *before* it is clicked — and the
   * panel may never have been opened. Deferred until indexing stops for the same reason the
   * framework overview is: the walk parses every source file in the tree, and racing it against
   * the indexer buys nothing.
   *
   * A Cargo workspace does discover too, and does not wait: the Java semantic index is not
   * building on one, so there is nothing to race.
   */
  const testsRoot = $derived(activeTestRoot());
  const testsCargo = $derived(testsAreCargo());
  $effect(() => {
    const root = testsRoot;
    const cargo = testsCargo;
    const busyIndexing = bennuIndexStore.indexing;
    if (!root || projectStore.isDemo || (!cargo && busyIndexing)) return;
    // The walk parses every source file: the heaviest thing a switch starts, so it goes last.
    return afterPaint(() => void activeTestStore().discover(root), 600);
  });

  /**
   * Hydrate the project's run configurations from its `.arbor/bennu/config.toml`. Cheap (one small
   * file) and needed before the titlebar ▶ can mean anything, so it does not wait for the
   * index the way test discovery does. The store makes it idempotent per root — this effect
   * re-runs on more than "a different project", and a re-read would discard edits.
   */
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    if (!root || projectStore.isDemo) return;
    return afterPaint(() => {
      void bennuRunConfigStore.load(root);
      // The breakpoints live beside them, in the same file and for the same reason: the gutter
      // has to draw them the moment a file opens, long before anything is launched.
      void bennuDebugStore.load(root);
    });
  });

  /**
   * Drop the hierarchy when the project changes.
   *
   * The tree is an answer about one file of one project, and its nodes are handles a *particular*
   * language server issued. After a switch those handles belong to a session that no longer answers
   * for anything on screen — so the tree would look current and expand into nothing.
   */
  let hierarchyRoot: string | null = null;
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    if (root === hierarchyRoot) return;
    hierarchyRoot = root;
    // `untrack`: clearing touches store state this effect must not then react to.
    untrack(() => bennuHierarchyStore.clear());
  });

  /**
   * Tell the backend which roots to watch, whenever the set changes.
   *
   * A `$effect` on the roots themselves, so adding or removing a workspace member re-registers the
   * watcher without anybody having to remember to. The call is idempotent for an unchanged set —
   * the backend compares before restarting its thread — so this being reactive costs nothing when
   * the roots have not moved.
   */
  $effect(() => {
    const roots = projectStore.workspaceRoots;
    if (projectStore.isDemo) return;
    void watchRoots([...roots]).catch(() => { /* no live updates; the tree still refreshes by hand */ });
  });

  // ── Plugin panels (arbor.ui.add_sidebar) ───────────────────────────────────
  //
  // A plugin says where it wants to live — left or right rail, top or bottom cluster — and
  // this window puts it there, the same way Corvus does. Bennu could already host a plugin's
  // VIEW (the right split); a panel had nowhere to go, so a package that drew a sidebar was
  // simply invisible here, with nothing saying why.
  //
  // The rail is Bennu's own tools plus these: they go through `applyRailOrder` like every
  // other button, so the user can reorder or hide them in Customize rails.
  const pluginSidebars = $derived(enabledSidebarSections());

  /** Which dock a section belongs in, as this window arranges them. */
  function panelOf(s: PluginSidebarSection): 'left' | 'right' | 'bottom' {
    if (s.position === 'bottom') return 'bottom';
    return s.side === 'left' ? 'left' : 'right';
  }

  /** The rail buttons for one cluster. `iconName` rather than a component: what a plugin asks
   *  for is a string (a Lucide name, an emoji, or an SVG it registered), and only
   *  `PluginIcon` knows how to read all three — the rail renders it through `iconFor`. */
  function pluginRail(side: 'left' | 'right', position: 'top' | 'bottom'): ActivityRailButton[] {
    return pluginSidebars
      .filter((s) => (s.side === 'left' ? 'left' : 'right') === side && s.position === position)
      .map((s) => {
        const key = sidebarKey(s);
        const dock = panelOf(s);
        const active = dock === 'bottom'
          ? bennuUiStore.bottomPanel === key
          : dock === 'left'
            ? bennuUiStore.leftPanel === key
            : bennuUiStore.rightPanel === key;
        return {
          id: key,
          tooltip: s.tooltip ?? s.label,
          iconName: s.icon,
          active,
          onclick: () => togglePluginPanel(s),
        } satisfies ActivityRailButton;
      });
  }

  function togglePluginPanel(s: PluginSidebarSection) {
    const key = sidebarKey(s);
    switch (panelOf(s)) {
      case 'bottom': bennuUiStore.toggleBottom(key); break;
      case 'left':   bennuUiStore.toggleLeft(key); break;
      default:       bennuUiStore.toggleRight(key); break;
    }
  }

  function showPluginPanel(s: PluginSidebarSection) {
    const key = sidebarKey(s);
    switch (panelOf(s)) {
      case 'bottom': bennuUiStore.showBottom(key); break;
      case 'left':   bennuUiStore.showLeft(key); break;
      default:       bennuUiStore.showRight(key); break;
    }
  }

  /** The plugin panel showing in each dock, if the open one is a plugin's. */
  const leftPluginKey   = $derived(parsePluginKey(bennuUiStore.leftPanel));
  const rightPluginKey  = $derived(parsePluginKey(bennuUiStore.rightPanel));

  const leftTopRaw = $derived<ActivityRailButton[]>([
    { id: 'project',   tooltip: 'Project',   shortcut: 'Alt+1', icon: FolderTree, active: bennuUiStore.leftPanel === 'project',   onclick: () => bennuUiStore.toggleLeft('project') },
    // Every project kind. The panel answers for a `.java` from Bennu's own scan, for a JSP or an
    // XML from the markup one, and for anything a **language server** owns from its
    // `documentSymbol` — Rust, TypeScript, JavaScript, Svelte. It was gated on the project being
    // Java from when the outline was the Java scanner and nothing else, and the gate outlived the
    // reason: a Cargo project had a working Structure panel and no way to open it.
    { id: 'structure', tooltip: 'Structure', shortcut: 'Alt+2', icon: ListTree,   active: bennuUiStore.leftPanel === 'structure', onclick: () => bennuUiStore.toggleLeft('structure') },
    // Every ecosystem: the panel answers for a Maven reactor, a Cargo workspace and a Node project,
    // from one report shape.
    ...(hasDependencyTooling
      ? [{ id: 'dependencies', tooltip: 'Dependencies', shortcut: 'Alt+N', icon: Library, active: bennuUiStore.leftPanel === 'dependencies', onclick: () => bennuUiStore.toggleLeft('dependencies') }]
      : []),
    ...pluginRail('left', 'top'),
  ]);
  // Left rail bottom cluster: only the bottom-dock toggles (Terminal, Problems).
  // Docs/Settings moved to the titlebar's right cluster (IntelliJ/Corvus layout).
  // These drive the BOTTOM dock (BennuBottomDock), not a side panel — the active
  // state mirrors the dock's open tab.
  /** Distinct files with a change — what a commit could still carry. */
  const changedFileCount = $derived.by(() => {
    const s = bennuGitStatusStore.summary;
    return s ? s.staged + s.unstaged + s.untracked + s.conflicted : 0;
  });
  const leftBottomRaw = $derived<ActivityRailButton[]>([
    { id: 'build',    tooltip: 'Build', shortcut: 'Alt+0',      icon: Hammer,         active: bennuUiStore.bottomPanel === 'build',    onclick: () => bennuUiStore.toggleBottom('build') },
    // ONE button for running and debugging, because they are one activity: the same launch with
    // more to look at. The icon says which it currently is, and the dot is a WARNING while the
    // program is stopped — a suspended VM holds its locks and its port, and a debug session you
    // forgot about looks exactly like a hang.
    //
    // Not Java-only any more: a cargo command streams into the same console through the same
    // registry, so Stop, ⟳ and the tab strip all mean the same thing on a Rust project.
    {
      id: 'run',
      tooltip: bennuDebugStore.anyLive ? 'Run / Debug' : 'Run',
      shortcut: 'Alt+R',
      icon: bennuDebugStore.anyLive ? Bug : Play,
      dot: bennuDebugStore.anyPaused
        ? ('warning' as const)
        : bennuRunStore.running
          ? ('accent' as const)
          : undefined,
      active: bennuUiStore.bottomPanel === 'run',
      onclick: () => bennuUiStore.toggleBottom('run'),
    },
    { id: 'todos',    tooltip: 'TODO', shortcut: 'Alt+7',       icon: ListTodo,       active: bennuUiStore.bottomPanel === 'todos',    onclick: () => bennuUiStore.toggleBottom('todos') },
    // Only inside a git repository: outside one the panel could only say so. The dot is the
    // "something to commit" cue; the count is in the tooltip, where a number has room to be read.
    ...(bennuGitStatusStore.inRepo
      ? [{
          id: 'changes',
          tooltip: changedFileCount > 0 ? `Changes — ${changedFileCount} file${changedFileCount === 1 ? '' : 's'}` : 'Changes',
          shortcut: 'Alt+Shift+C',
          icon: GitBranch,
          dot: changedFileCount > 0 ? ('accent' as const) : undefined,
          active: bennuUiStore.bottomPanel === 'changes',
          onclick: () => bennuUiStore.toggleBottom('changes'),
        }]
      : []),
    { id: 'terminal', tooltip: 'Terminal', shortcut: 'Alt+F12', icon: TerminalSquare, active: bennuUiStore.bottomPanel === 'terminal', onclick: () => bennuUiStore.toggleBottom('terminal') },
    ...pluginRail('left', 'bottom'),
  ]);
  /** The build tools' own windows — one button per ecosystem the workspace carries, always first on the
   *  right rail in the order Maven, Gradle, Cargo, Node, then Tests. Alt+8 means "the build tool" and
   *  goes to the primary kind's (see {@link buildToolKey}). */
  const buildToolRails = $derived<ActivityRailButton[]>([
    ...(hasMaven
      ? [{ id: 'maven', tooltip: 'Maven', shortcut: buildToolKey === 'maven' ? 'Alt+8' : undefined, icon: MavenIcon, active: bennuUiStore.rightPanel === 'maven', onclick: () => bennuUiStore.toggleRight('maven') }]
      : []),
    ...(hasGradle
      ? [{ id: 'gradle', tooltip: 'Gradle', shortcut: buildToolKey === 'gradle' ? 'Alt+8' : undefined, icon: GradleIcon, active: bennuUiStore.rightPanel === 'gradle', onclick: () => bennuUiStore.toggleRight('gradle') }]
      : []),
    ...(hasCargo
      ? [{ id: 'cargo', tooltip: 'Cargo — the crates, and what you can run on them', shortcut: buildToolKey === 'cargo' ? 'Alt+8' : undefined, icon: Cog, active: bennuUiStore.rightPanel === 'cargo', onclick: () => bennuUiStore.toggleRight('cargo') }]
      : []),
    // Node has its own chord (Alt+8 is the one build tool of a Java or Rust project, and a frontend
    // beside it should not take the slot from it).
    ...(hasNode
      ? [{ id: 'node', tooltip: 'Node — the packages, and the scripts you can run on them', shortcut: 'Alt+Shift+9', icon: NodeIcon, active: bennuUiStore.rightPanel === 'node', onclick: () => bennuUiStore.toggleRight('node') }]
      : []),
  ]);
  const rightTopRaw = $derived<ActivityRailButton[]>([
    ...(hasProjectTooling
      ? [
          ...buildToolRails,
          // The CATALOGUE of tests, not the runs — those are tabs of the Run console. Present on both
          // ecosystems: a Cargo workspace enumerates its `#[test]`s exactly as a Maven project does, and
          // the panel behind this button is the per-ecosystem one.
          {
            id: 'tests',
            tooltip: 'Tests',
            shortcut: 'Alt+5',
            icon: testIcon(),
            active: bennuUiStore.rightPanel === 'tests',
            onclick: () => bennuUiStore.toggleRight('tests'),
          },
        ]
      // A frontend-only project: no Tests catalogue, no Alt+8 slot, but its own Node window.
      : buildToolRails),
    // The running Bevy game: its entities, resources and states as one tree; the detail opens at the bottom.
    ...(bevyTools
      ? [{ id: 'bevy', tooltip: 'Bevy Remote — the running game: entities, resources, states', shortcut: 'Ctrl+Shift+A', icon: Radar, active: bennuUiStore.rightPanel === 'bevy', onclick: () => bennuUiStore.toggleRight('bevy') }]
      : []),
    ...(javaTools
      ? [
          // The parse, and the model Bennu derives from it. Both views are about Bennu's OWN
          // engines — the tree-sitter grammars are Java and JSP, and the model is Java's — so on a
          // Cargo root the panel can only ever say "no grammar for Rust". It used to be offered
          // there on the grounds that naming a language it cannot read is an honest answer, and
          // that stopped being true the moment rust-analyzer started serving those files richly:
          // the message then reads as "Bennu does not understand Rust", which is the opposite of
          // the case. An absence is only worth reporting when nothing else is answering.
          { id: 'ast', tooltip: 'Trees — the parse, and the model Bennu derives from it', shortcut: 'Alt+9', icon: Braces, active: bennuUiStore.rightPanel === 'ast', onclick: () => bennuUiStore.toggleRight('ast') },
        ]
      : []),
    // Entities and native queries checked against a database. Java-only (it reads JPA), and only
    // when the Picus backend exists to answer: without it the window could only say "no Picus".
    ...(javaTools && picusTools
      ? [{ id: 'picus', tooltip: 'Database — check entities and native queries against a Picus connection', shortcut: 'Alt+D', icon: Database, active: bennuUiStore.rightPanel === 'picus', onclick: () => bennuUiStore.toggleRight('picus') }]
      : []),
    // HTTP files: the answer to the request run from a .http file. Offered everywhere — a .http file
    // can sit in any project, and the panel is only mounted while shown.
    { id: 'http', tooltip: 'HTTP — the answer to a request run from a .http file, the environment, the history', icon: HttpIcon, active: bennuUiStore.rightPanel === 'http', onclick: () => bennuUiStore.toggleRight('http') },
    // The assistant. A design preview for now — it needs nothing from the project, so it is offered
    // wherever the right dock is.
    { id: 'assistant', tooltip: 'Imber — chat and agent', shortcut: 'Alt+A', icon: Sparkles, active: bennuUiStore.rightPanel === 'assistant', onclick: () => bennuUiStore.toggleRight('assistant') },
    ...pluginRail('right', 'top'),
  ]);
  // Forms drives the BOTTOM dock (wide, horizontal data), not a side panel — its toggle sits
  // in the right rail's bottom cluster; the active state mirrors the dock's open tab.
  const rightBottomRaw = $derived<ActivityRailButton[]>([
    ...(jspTools
      ? [{ id: 'forms', tooltip: 'Forms', shortcut: 'Alt+3', icon: TextCursorInput, active: bennuUiStore.bottomPanel === 'forms', onclick: () => bennuUiStore.toggleBottom('forms') }]
      : []),
    ...(dtoLabTools
      ? [{ id: 'dtolab', tooltip: 'DTO Lab', shortcut: 'Alt+Shift+J', icon: Beaker, active: bennuUiStore.bottomPanel === 'dtolab', onclick: () => bennuUiStore.toggleBottom('dtolab') }]
      : []),
    ...(profilerTools
      ? [{ id: 'profiler', tooltip: 'Profiler — CPU, memory and locks of a run', shortcut: 'Ctrl+Shift+F9', icon: Flame, active: bennuUiStore.bottomPanel === 'profiler', onclick: () => bennuUiStore.toggleBottom('profiler') }]
      : []),
    ...(liveTools
      ? [{ id: 'live', tooltip: 'Live — running services, recipes, scenarios and the timeline', shortcut: 'Ctrl+Shift+F11', icon: Activity, active: bennuUiStore.bottomPanel === 'live', onclick: () => bennuUiStore.toggleBottom('live') }]
      : []),
    // The framework catalogs that asked for a rail button — a list you keep open while working
    // rather than one you go and fetch: Endpoints on a web project, Components on a Bevy one. The
    // rest stay palette-only so the rail doesn't grow a row per framework. `catalogs` has already
    // dropped the ones this project found nothing for.
    //
    // The icon comes from the spec through the same resolver the palette uses, so a catalog is
    // described in ONE place: two rail buttons with the same glyph say the rail is decorative.
    ...catalogs
      .filter((c) => c.rail)
      .map((c) => ({
        id: c.id,
        tooltip: c.title,
        shortcut: c.shortcut,
        icon: iconResolver(c.icon),
        active: bennuUiStore.bottomPanel === c.id,
        onclick: () => bennuUiStore.toggleBottom(c.id),
      })),
    ...pluginRail('right', 'bottom'),
  ]);

  // ── The user's arrangement ───────────────────────────────────────────────────
  //
  // The four arrays above are what this project OFFERS; these four are what the bar SHOWS.
  // Keeping the two apart is what lets the arrangement survive a project switch: a saved
  // order names ids, and the ids a Cargo root has nothing to say about are simply not in the
  // list it is applied to — they come back, in place, on the next Maven project.
  const rails = $derived<Record<RailSection, ActivityRailButton[]>>({
    leftTop: leftTopRaw,
    leftBottom: leftBottomRaw,
    rightTop: rightTopRaw,
    rightBottom: rightBottomRaw,
  });
  const leftTop     = $derived(applyRailOrder(leftTopRaw,     bennuRailsStore.saved('leftTop'),     BENNU_MANDATORY));
  const leftBottom  = $derived(applyRailOrder(leftBottomRaw,  bennuRailsStore.saved('leftBottom'),  BENNU_MANDATORY));
  const rightTop    = $derived(applyRailOrder(rightTopRaw,    bennuRailsStore.saved('rightTop'),    BENNU_MANDATORY));
  const rightBottom = $derived(applyRailOrder(rightBottomRaw, bennuRailsStore.saved('rightBottom'), BENNU_MANDATORY));

  // Switching projects can take rail icons away — a Cargo root loses the Java tools, a
  // project with no JSP loses Forms, a project whose Spring model has no routes loses Endpoints.
  // A panel left open from the previous project would then have no toggle anywhere. Close those.
  $effect(() => {
    const java = javaTools;
    const maven = hasMaven;
    const gradle = hasGradle;
    const cargo = hasCargo;
    const tooling = hasProjectTooling;
    const depTooling = hasDependencyTooling;
    const node = hasNode;
    const jsp = jspTools;
    const dtoLab = dtoLabTools;
    const bevy = bevyTools;
    const picus = picusTools;
    const available = catalogIds;
    // `untrack`: the call reads the very panel state it writes, and an effect that depends
    // on what it assigns is the shape that loops (CLAUDE.md · "Runes — trap da evitare").
    // The only dependencies that should re-run this are the three values read above.
    untrack(() =>
      bennuUiStore.dropUnavailablePanels({
        left: depTooling ? ['project', 'structure', 'dependencies'] : ['project', 'structure'],
        // `i18n` is in both branches and needs no capability gate: it has no rail icon to lose, and
        // whether it applies is a question about the open FILE rather than about the project — a
        // fulcrum content tree can sit in a Maven repo as easily as in a Cargo one.
        right: [
          'i18n', 'assistant',
          ...(maven ? ['maven' as const] : []),
          ...(gradle ? ['gradle' as const] : []),
          ...(cargo ? ['cargo' as const] : []),
          ...(node ? ['node' as const] : []),
          ...(bevy ? ['bevy' as const] : []),
          ...(tooling ? ['tests' as const] : []),
          ...(java ? ['ast' as const] : []),
          ...(java && picus ? ['picus' as const] : []),
          'http' as const,
        ],
        bottom: [
          // `hierarchy` survives every switch: it is opened by an action about the caret rather than
          // by a rail button, so there is no icon that could disappear from under it, and its own
          // header closes it.
          'problems', 'terminal', 'build', 'todos', 'run', 'hierarchy', 'changes',
          ...(jsp ? ['forms' as const] : []),
          ...(dtoLab ? ['dtolab' as const] : []),
          ...(bevy ? ['bevyremote' as const] : []),
          ...(profilerTools ? ['profiler' as const] : []),
          ...(liveTools ? ['live' as const] : []),
          // Most framework catalogs have no rail button, so one left open after switching to a
          // project that doesn't offer it would be unclosable from the rail.
          ...available,
        ],
      }),
    );
  });

  // Distraction-free mode hides the tool windows without closing them (see `bennuUiStore.zen`).
  const showLeft   = $derived(!bennuUiStore.zen && bennuUiStore.leftPanel !== null);
  const showRight  = $derived(!bennuUiStore.zen && bennuUiStore.rightPanel !== null);
  /** Whether the open right panel wants the wider column — see the card below. */
  /** The views the loaded plugins registered, as `plugin:<plugin>:<id>` panel keys. */
  const pluginViews = $derived(
    contributionStore.forPoint(VIEW_POINT)
      .filter((c) => pluginStore.isEnabled(c.plugin_name))
      .map(parseViewSection),
  );
  /** The one showing in the right split, if the active panel is a plugin's. */
  const activePluginView = $derived.by(() => {
    const key = bennuUiStore.rightPanel;
    if (!key || !key.startsWith('plugin:')) return null;
    return pluginViews.find((v) => `plugin:${v.plugin_name}:${v.id}` === key) ?? null;
  });

  /** The plugin PANEL showing in the right split, if the open key is one.
   *
   *  A panel and a view are both `plugin:` keys in the same slot; the view wins, because a
   *  key is only ever registered as one of the two and resolving both would render twice. */
  const rightPluginPanel = $derived(
    rightPluginKey && !activePluginView ? findSidebarSection(rightPluginKey) : null,
  );

  // A plugin view gets the wide default too: whatever it renders (a viewport, a chart, a
  // rendered document) is the kind of thing 200px cannot show, or the plugin would have
  // written a list.
  const wideRight  = $derived(
    bennuUiStore.rightPanel === 'i18n' || bennuUiStore.rightPanel === 'assistant'
      || activePluginView !== null || rightPluginPanel !== null,
  );
  // The assistant, expanded: its content is lifted over the editor column (and the bottom dock under
  // it) instead of resizing the card, so the editors keep their width, scroll and caret — they are
  // covered, not re-laid-out — and the docked width is untouched for when it is restored.
  let mainColWidth = $state(0);
  const assistantLift = $derived(
    assistantLayoutStore.expanded && bennuUiStore.rightPanel === 'assistant' && mainColWidth > 0
      ? bennuPanelSizes.rightFor(wideRight) + 4 + mainColWidth
      : null,
  );
  const showBottom = $derived(!bennuUiStore.zen && bennuUiStore.bottomPanel !== null);
  // A job's output was opened from the (shared) Jobs overlay — the shared uiStore drives it, exactly
  // like corvus. It takes the bottom slot while shown; closing it (its back/close button clears the
  // shared section) falls back to Bennu's own bottom dock.
  const showJobOutput = $derived(
    !bennuUiStore.zen && sharedUiStore.activeBottomSection === 'jobs' && jobsStore.activeJobId !== null,
  );

  // ── Command palette ────────────────────────────────────────────────────────
  let paletteQuery = $state('');

  // Reset the query every time the palette OPENS, so reopening never re-shows the
  // previous command's text (the query survives a close otherwise — it's `bind:`-ed).
  let paletteWasOpen = false;
  $effect(() => {
    const open = bennuUiStore.paletteOpen;
    if (open && !paletteWasOpen) paletteQuery = '';
    paletteWasOpen = open;
  });

  /**
   * Bennu's brand marks — the three icons that are components of this product rather than names in a
   * vocabulary, so they cannot live in `PLUGIN_ICONS` (`utils/` does not import product components).
   * Everything else a palette entry or a catalog names is a lucide name, resolved by `paletteIcon`.
   */
  const BRAND_ICONS: Record<string, IconComponent> = {
    Maven: MavenIcon as unknown as IconComponent,
    Gradle: GradleIcon as unknown as IconComponent,
    Node: NodeIcon as unknown as IconComponent,
    JUnit: JUnitIcon as unknown as IconComponent,
    Bevy: BevyIcon as unknown as IconComponent,
    ShortCommand: ShortCommandIcon as unknown as IconComponent,
  };

  /** A template kind names its glyph as `template:<kind>`, so a palette entry about a kind wears the
   *  icon the settings tree gives it — one table, `template-kinds.ts`. */
  const TEMPLATE_ICON_PREFIX = 'template:';

  /** A brand mark first, then a template kind, then the one palette vocabulary every product
   *  shares. A plugin's contributed command names a lucide icon too, so it resolves on the same path. */
  function iconResolver(name: string): IconComponent {
    if (name.startsWith(TEMPLATE_ICON_PREFIX)) {
      const kindIcon = TEMPLATE_KIND_ICONS[name.slice(TEMPLATE_ICON_PREFIX.length) as TemplateKindId];
      if (kindIcon) return kindIcon;
    }
    return BRAND_ICONS[name] ?? paletteIcon(name);
  }

  function run(fn: () => void) { bennuUiStore.closePalette(); queueMicrotask(fn); }

  /** A starter `.http` file at the root of the project, opened in the editor. */
  async function newHttpFile() {
    const root = projectStore.project?.root;
    if (!root) return;
    const file = `${root.replace(/[\\/]+$/, '')}/requests.http`;
    try {
      await createFileFromTemplate(root, file, NEW_HTTP_FILE);
      await projectStore.openFile(file);
    } catch (e) {
      toastStore.show(String(e), 'error');
    }
  }

  // Read both naming documents when a project opens, so the continuous check and the review's
  // "configured" choice are right before anyone has been near Settings or Project Configuration — the
  // profile counts, because a project that states nothing is judged by it. The bulk fix itself does
  // NOT wait on this: with no convention configured it uses what the project's code does, or the
  // language's standard. Untracked because `load` writes the state it reads.
  $effect(() => {
    const root = projectStore.project?.root;
    if (!root) return;
    return afterPaint(() => {
      untrack(() => {
        void bennuNamingStore.load(root);
        void bennuNamingStore.profile.load();
      });
    }, 300);
  });

  /**
   * Start a bulk naming fix. The review opens immediately and fills in as the plan is built.
   *
   * The "nothing to do" case closes it again with a toast: a dialog whose only content is "no
   * results" is a dialog you have to dismiss to learn nothing.
   */
  async function planNamingFix(scope: 'file' | 'project') {
    const root = projectStore.project?.root;
    if (!root) return;
    const file = scope === 'file' ? projectStore.activeFilePath ?? undefined : undefined;
    if (scope === 'file' && !file) return;
    const source = file ? projectStore.sourceOf(file) : undefined;
    const plan = await bennuNamingStore.planFix(root, file, source);
    if (plan && plan.renamed.length === 0 && plan.refused.length === 0) {
      bennuNamingStore.dismissFix();
      toastStore.show(
        scope === 'file' ? 'No naming issues in this file' : 'No naming issues in this project',
        'success',
      );
    }
  }

  /** Re-scan the plugin directories and reload what is there, reporting either way.
   *
   *  Silence would be the wrong answer for both outcomes: a reload that worked looks identical
   *  to one that never ran, and a reload that failed is exactly the moment you are already
   *  suspicious that something is not loading. */
  async function reloadAllPlugins() {
    try {
      await reloadPlugins();
      toastStore.show('Plugins reloaded', 'success');
    } catch (e) {
      toastStore.show(`Plugin reload failed: ${e}`, 'error');
    }
  }

  /** Palette: flip the local model's ghost text. Needs a model folder, which it says rather than silently doing nothing. */
  function toggleModelSuggestions() {
    const on = !bennuSettingsStore.flc.enabled;
    if (on && !bennuSettingsStore.flc.modelDir.trim()) {
      toastStore.show('Model suggestions: choose a model folder in Settings › Completion first.', 'info');
      return;
    }
    bennuSettingsStore.setFlc('enabled', on);
    toastStore.show(on ? 'Model suggestions are on.' : 'Model suggestions are off.', 'info');
  }

  // The code generators (Spring Security, converters, HTTP clients, …) — listed by the backend's registry,
  // so a new one reaches the palette without an edit here. Loaded once per project.
  $effect(() => {
    const root = projectStore.project?.root;
    if (root) void generatorsStore.load(root);
  });

  /** What a generator dialog reads from this window: where the caret is, how an edit lands, how a new file opens. */
  const generatorHost: GeneratorHost = {
    site: () => {
      const root = projectStore.project?.root;
      if (!root) return null;
      const directory = bennuUiStore.codeGeneratorDirectory;
      if (directory) return { root, directory };
      const ctx = editor?.caretContext() ?? null;
      return { root, file: projectStore.activeFilePath, source: ctx?.source ?? null, offset: ctx?.offset ?? null };
    },
    applyEdits: (edits) => editor?.applyGeneratedEdits(edits),
    openFile: (path) => projectStore.openFile(path),
  };

  /** One palette entry per generator the open file can take. */
  function generatorEntries(path: string | null | undefined, isJava: boolean) {
    const kind = isJava ? 'java' : path?.toLowerCase().endsWith('.rs') ? 'rust' : 'none';
    return generatorsStore.offeredFor(kind).map((g) => ({
      id: `generate-${g.id}`,
      title: g.title,
      icon: g.icon,
      action: () => run(() => bennuUiStore.openCodeGenerator(g.id)),
      when: !!projectStore.project,
    }));
  }

  /** The palette's sections, the entries filtered by `q` (empty: every entry that applies now). */
  function buildPalette(q: string): PaletteSection[] {
    // File-kind gates — hide actions that don't apply to the open file (no Generate /
    // Java intentions off a `.java`, no go-to / rename / usages off a navigable file).
    const path = projectStore.activeFilePath;
    const canNav = supportsCodeNav(path);
    const isJava = isJavaFile(path);
    const editorItems = [
      { id: 'short-command', title: 'Short command at caret…', icon: 'ShortCommand', shortcut: 'Alt+Shift+K',
        action: () => run(() => { editor?.focusEditor(); requestAnimationFrame(() => bennuCommandsStore.open()); }), when: isJava },
      { id: 'short-command-dictate', title: 'Short command: dictate it', icon: 'Mic',
        action: () => run(() => { editor?.focusEditor(); void bennuVoiceStore.dictateCommand(); }), when: isJava },
      { id: 'short-command-examples', title: 'Short command: what can I ask? (examples)', icon: 'ShortCommand',
        action: () => run(() => { editor?.focusEditor(); requestAnimationFrame(() => bennuCommandsStore.open('cosa puoi fare?')); }), when: isJava },
      { id: 'short-command-forget', title: 'Short commands: forget the remembered answers', icon: 'RotateCw',
        action: () => run(() => void commandForget().then(() => toastStore.show('Bennu: remembered answers forgotten', 'success'))), when: true },
      { id: 'short-command-settings', title: 'Short commands: words, rules and templates…', icon: 'ShortCommand',
        action: () => run(() => bennuUiStore.openCommands()), when: true },
      { id: 'goto', title: 'Go to line', icon: 'Hash', shortcut: 'Ctrl+G',
        action: () => run(() => editor?.openGoto()), when: !!projectStore.activeFilePath },
      // Walk the lines changed since the last commit. Only offered while the gutter has something
      // to walk: with the setting off there is nothing marked and nothing to jump to.
      { id: 'nextchange', title: 'Git: next change', icon: 'ArrowDown', shortcut: 'Alt+F3',
        action: () => run(() => editor?.gotoChange(1)), when: bennuGitStatusStore.inRepo && bennuSettingsStore.showChangeMarkers },
      { id: 'prevchange', title: 'Git: previous change', icon: 'ArrowUp', shortcut: 'Ctrl+Shift+F3',
        action: () => run(() => editor?.gotoChange(-1)), when: bennuGitStatusStore.inRepo && bennuSettingsStore.showChangeMarkers },
      // Local history. Three entries and not one, because the three answer different
      // questions and only one of them has a file to be about — an entry that opens on
      // nothing is the same lie as a panel that can only say "not here".
      { id: 'history', title: 'Local history: this file', icon: 'History', shortcut: 'Alt+Shift+H',
        action: () => run(() => bennuHistoryStore.show(projectStore.project!.root, projectStore.activeFilePath!)),
        when: !!projectStore.project && !!projectStore.activeFilePath },
      // Git, answered by Corvus: the file's commits, the commits of the highlighted lines, and
      // blame in the margin. All three need a file to be about.
      { id: 'githistory', title: 'Git: show history', icon: 'GitCommit',
        action: () => run(() => bennuGitHistoryStore.showFile(projectStore.activeFilePath!)),
        when: !!projectStore.activeFilePath },
      { id: 'githistorysel', title: 'Git: show history for selection', icon: 'GitCommit',
        action: () => run(() => editor?.showSelectionHistory()),
        when: !!projectStore.activeFilePath },
      { id: 'blame', title: 'Git: annotate with blame', icon: 'GitCommit',
        action: () => run(() => bennuBlameStore.toggle(projectStore.activeFilePath)),
        when: !!projectStore.activeFilePath },
      { id: 'historysel', title: 'Local history: selection', icon: 'History',
        action: () => run(() => editor?.showLocalHistoryForSelection()),
        when: !!projectStore.project && !!projectStore.activeFilePath },
      { id: 'historyproject', title: 'Local history: project', icon: 'History',
        action: () => run(() => bennuHistoryStore.showProject(projectStore.project!.root)),
        when: !!projectStore.project },
      { id: 'historydeleted', title: 'Local history: deleted files…', icon: 'History',
        action: () => run(() => bennuHistoryStore.showDeleted(projectStore.project!.root)),
        when: !!projectStore.project },
      { id: 'gotodef', title: 'Go to declaration', icon: 'Target', shortcut: 'Ctrl+B',
        action: () => run(() => editor?.goToDefinition()), when: canNav },
      { id: 'gotoimpl', title: 'Go to implementation', icon: 'Target', shortcut: 'Ctrl+Shift+B',
        action: () => run(() => void editor?.goToImplementation()), when: canNav },
      // The navigation history, findable by name. Back and Forward are muscle memory once you
      // know them, and unfindable until you do.
      { id: 'navback', title: 'Back', icon: 'History', shortcut: 'Ctrl+Alt+Left',
        action: () => run(() => editor?.navBack()), when: !!projectStore.activeFilePath },
      { id: 'navforward', title: 'Forward', icon: 'History', shortcut: 'Ctrl+Alt+Right',
        action: () => run(() => editor?.navForward()), when: !!projectStore.activeFilePath },
      { id: 'navlastedit', title: 'Last edit location', icon: 'History', shortcut: 'Ctrl+Shift+Backspace',
        action: () => run(() => editor?.navLastEdit()), when: bennuNavStore.hasEdits },
      // What the completion has learned from the project, to read and to take back; the settings only hold a button to it.
      { id: 'learned', title: 'What Bennu has learned…', icon: 'Brain',
        action: () => run(() => bennuUiStore.openLearned()), when: true },
      // The table / dictionary preview of a .tsv, .csv or .df — also the toolbar button, findable by name.
      { id: 'togglepreview', title: 'Toggle table / dictionary preview', icon: 'Table2',
        action: () => run(() => editor?.togglePreview()), when: !!editor?.hasTogglablePreview() },
      { id: 'gotoproject', title: 'Go to project…', icon: 'FolderOpen', shortcut: 'Ctrl+Shift+D',
        action: () => run(() => (gotoProjectOpen = true)), when: true },
      { id: 'switchproject', title: 'Switch project…', icon: 'FolderOpen', shortcut: 'Ctrl+Tab',
        action: () => run(() => openProjectSwitcher(1)), when: workspacesStore.allProjects().length > 1 },
      { id: 'recentlocations', title: 'Recent locations…', icon: 'History', shortcut: 'Ctrl+Shift+E',
        action: () => run(() => (recentLocationsOpen = true)),
        when: bennuNavStore.recent.length > 0 },
      // Not gated on the ecosystem: the navigator has two engines behind it. A Java project's
      // types and members come from the symbol index; a Cargo project's come from the language
      // server, and the tab reads **Types** there because what it finds are structs, enums and
      // traits. Which engine answers is the modal's business — see `BennuGotoModal.lspBacked`.
      { id: 'gotoclass', title: javaTools ? 'Go to class…' : 'Go to type…', icon: 'Box', shortcut: 'Ctrl+N',
        action: () => run(() => bennuUiStore.openNav('class', editor?.getSelectedText() ?? '')),
        when: !!projectStore.project },
      { id: 'gotofile', title: 'Go to file…', icon: 'FileCode2', shortcut: 'Ctrl+Shift+N',
        action: () => run(() => bennuUiStore.openNav('file', editor?.getSelectedText() ?? '')), when: !!projectStore.project },
      { id: 'gotosymbol', title: 'Go to symbol…', icon: 'Search', shortcut: 'Ctrl+Shift+Y',
        action: () => run(() => bennuUiStore.openNav('symbol', editor?.getSelectedText() ?? '')),
        when: !!projectStore.project },
      { id: 'expandsel', title: 'Expand selection', icon: 'Braces', shortcut: 'Alt+Shift+Right',
        action: () => run(() => void editor?.expandSelection()), when: canNav },
      { id: 'shrinksel', title: 'Shrink selection', icon: 'Braces', shortcut: 'Alt+Shift+Left',
        action: () => run(() => void editor?.shrinkSelection()), when: canNav },
      { id: 'filestructure', title: 'File structure…', icon: 'ListTree', shortcut: 'Ctrl+F12',
        action: () => run(() => bennuUiStore.openFileStructure()), when: canNav },
      { id: 'usages', title: 'Find usages', icon: 'Search', shortcut: 'Alt+F7',
        action: () => run(() => void editor?.findUsages()), when: canNav },
      // A verb of its own, and only where it means something. A `.svelte` file has no
      // declaration inside it to put the caret on — the file IS the component — so Alt+F7 can
      // never be asked about it. See `findComponentUsages`.
      { id: 'componentusages', title: 'Find usages of this component', icon: 'Search',
        shortcut: 'Alt+Shift+F7',
        action: () => run(() => void editor?.findComponentUsages()),
        when: (path ?? '').toLowerCase().endsWith('.svelte') },
      // Both engines answer these now — a `.java` buffer over the whole-project reference index,
      // everything else over its language server. The backend routes on the file.
      { id: 'callhierarchy', title: 'Call hierarchy', icon: 'Network', shortcut: 'Ctrl+Shift+H',
        action: () => run(() => editor?.showCallHierarchy()), when: isJava || isLspFile(path) },
      { id: 'typehierarchy', title: 'Type hierarchy', icon: 'Network', shortcut: 'Ctrl+H',
        action: () => run(() => editor?.showTypeHierarchy()), when: isJava || isLspFile(path) },
      { id: 'rename', title: 'Rename…', icon: 'Target', shortcut: 'Shift+F6',
        action: () => run(() => editor?.openRename()), when: canNav },
      // The editor in two panes. A tab moves with drag too — onto the other pane, or onto the zone at
      // the right edge of a lone editor — these are the same moves without the mouse.
      { id: 'split-right', title: 'Editor: move tab to the other pane', icon: 'PanelRight',
        action: () => run(() => {
          const file = projectStore.activeFilePath;
          if (file) projectStore.moveTab(file, projectStore.focusedPane === 0 ? 1 : 0);
        }),
        when: !!projectStore.activeFilePath && (projectStore.isSplit || projectStore.openFilePaths.length > 1) },
      { id: 'focus-other-pane', title: 'Editor: focus the other pane', icon: 'ArrowLeftRight',
        action: () => run(() => {
          projectStore.focusPane(projectStore.focusedPane === 0 ? 1 : 0);
          queueMicrotask(() => editor?.focusEditor());
        }),
        when: projectStore.isSplit },
      { id: 'unsplit', title: 'Editor: close split', icon: 'PanelRightClose',
        action: () => run(() => projectStore.unsplit()), when: projectStore.isSplit },
      // Always available: on a string literal it opens that pattern (and writes edits back), anywhere
      // else it opens empty. Also reachable from the editor's context menu on a literal.
      { id: 'regex-tester', title: 'Regex Tester…', icon: 'Regex', shortcut: 'Ctrl+Shift+X',
        action: () => run(() => editor?.openRegexTester()), when: true },
      { id: 'add-parameter', title: 'Add parameter…', icon: 'ListPlus', shortcut: 'Ctrl+F6',
        action: () => run(() => editor?.openAddParameter()), when: isJava },
      { id: 'extract-interface', title: 'Extract interface…', icon: 'Layers',
        action: () => run(() => editor?.openExtractInterface()), when: isJava },
      { id: 'safedelete', title: 'Safe delete…', icon: 'Trash2', shortcut: 'Alt+Delete',
        action: () => run(() => void openSafeDelete()), when: isJava },
      // The bulk half of the naming check — always on offer, whether or not the project switched the
      // continuous check on: the review says which convention it is using and lets you change it.
      // Two entries and not one: "this file" is the answer to a
      // screen full of squiggles, "the project" is a deliberate sweep, and they cost very
      // different amounts. Both open the same review before anything is written.
      // No keybinding on purpose: a bulk fix is something you run once after adopting a
      // convention, not something you reach for while typing, and every free Ctrl+Shift+<letter>
      // is worth more to an action that is.
      { id: 'namingfixfile', title: 'Fix naming in file', icon: 'Wand2',
        action: () => run(() => void planNamingFix('file')),
        when: !!projectStore.activeFilePath && !!projectStore.project },
      { id: 'namingfixproject', title: 'Fix naming in project', icon: 'Wand2',
        action: () => run(() => void planNamingFix('project')), when: !!projectStore.project },
      // No keybinding on purpose: it is a switch you flip when you want to compare, and a free
      // Ctrl+Shift+<letter> is worth more to an action you reach for while typing.
      { id: 'flc-toggle',
        title: bennuSettingsStore.flc.enabled ? 'Model suggestions: turn off' : 'Model suggestions: turn on',
        icon: 'Wand2', action: () => run(toggleModelSuggestions), when: isJava },
      { id: 'save', title: 'Save file', icon: 'FileCode2', shortcut: 'Ctrl+S',
        action: () => run(saveActive), when: !!projectStore.activeFilePath },
      { id: 'find', title: 'Find in file', icon: 'Search', shortcut: 'Ctrl+F',
        action: () => run(() => editor?.openSearch()), when: !!projectStore.activeFilePath },
      // CodeMirror's own fold keys; the entries are for finding them by name.
      ...([
        ['fold', 'Fold this block', 'Ctrl+Shift+[', 'Minimize2'],
        ['unfold', 'Unfold this block', 'Ctrl+Shift+]', 'Maximize2'],
        ['foldAll', 'Fold all blocks', 'Ctrl+Alt+[', 'Minimize2'],
        ['unfoldAll', 'Unfold all blocks', 'Ctrl+Alt+]', 'Maximize2'],
      ] as const).map(([action, title, shortcut, icon]) => ({
        id: `fold-${action}`, title, icon, shortcut,
        action: () => run(() => editor?.runFold(action)), when: !!projectStore.activeFilePath,
      })),
      { id: 'findproj', title: 'Find in project', icon: 'Search', shortcut: 'Ctrl+Shift+F',
        action: () => run(() => bennuUiStore.openFind(editor?.getSelectedText() ?? '')), when: true },
      { id: 'reveal', title: 'Select opened file in tree', icon: 'FolderTree',
        action: () => run(() => bennuUiStore.revealActiveInTree()), when: !!projectStore.activeFilePath },
      // The two the project tree could only be right-clicked for. WHERE they create is the
      // tree's answer — the directory it is sitting on — so these only open the dialog.
      { id: 'newfile', title: 'New file…', icon: 'FilePlus2',
        action: () => run(() => bennuUiStore.newInTree('file')), when: !!projectStore.project },
      { id: 'newfolder', title: 'New folder or package…', icon: 'FolderPlus',
        action: () => run(() => bennuUiStore.newInTree('folder')), when: !!projectStore.project },
      // Maven only — on a Cargo workspace a new member crate is a different operation, and an
      // entry that opens a dialog with nothing to put in it is worse than no entry.
      { id: 'newmodule', title: 'New module…', icon: 'FolderPlus',
        action: () => run(() => bennuUiStore.newInTree('module')),
        when: !!projectStore.project && !projectStore.isCargo },
      { id: 'generate', title: 'Generate…', icon: 'Wand2', shortcut: 'Alt+Insert',
        action: () => run(() => bennuUiStore.openGenerate()), when: isJava },
      { id: 'generate-template', title: 'Generate from a template…', icon: 'Wand2',
        action: () => run(() => bennuUiStore.openTemplateGenerate('class')), when: isJava },
      { id: 'generate-config-properties', title: 'Generate configuration properties for the class at the caret', icon: 'Wand2',
        action: () => run(() => bennuUiStore.openTemplateGenerate('config-properties')), when: isJava },
      { id: 'generate-config-class', title: 'Generate a @ConfigurationProperties class from these keys', icon: 'Wand2',
        action: () => run(() => bennuUiStore.openConfigClass()), when: isSpringConfigFile(path) },
      ...generatorEntries(path, isJava),
      { id: 'code-templates', title: 'Code templates…', icon: 'Command',
        action: () => run(() => bennuUiStore.openSettings('templates')), when: true },
      // Postfix templates are Java-only, gated like the Java-only kinds in Settings: absent on a
      // Cargo workspace rather than a dialog for a kind that project never offers.
      { id: 'newpostfixtemplate', title: 'New postfix template…', icon: `${TEMPLATE_ICON_PREFIX}postfix`,
        action: () => run(() => bennuUiStore.openNewTemplate('postfix')), when: !projectStore.isCargo },
      { id: 'test-values', title: 'Test values for the DTO Lab…', icon: 'Command',
        action: () => run(() => bennuUiStore.openSettings('test-values')), when: !projectStore.isCargo },
      { id: 'override', title: 'Implement / override methods…', icon: 'Wand2', shortcut: 'Ctrl+I',
        action: () => run(() => void openOverrides()), when: isJava },
      // The same request the shortcut makes, from a list instead. Worth an entry beyond the usual
      // discoverability argument: `Ctrl+Space` is a chord the operating system can take away
      // (macOS binds it to switching input source), and this is then the only way left to ask.
      { id: 'completions', title: 'Suggest completions', icon: 'Lightbulb', shortcut: 'Ctrl+Shift+Space',
        action: () => run(() => editor?.requestCompletion()), when: !!projectStore.activeFilePath },
      { id: 'intentions', title: 'Show intentions', icon: 'Lightbulb', shortcut: 'Alt+Enter',
        // Also the language-server quick-fix list for a server-backed buffer — the user's gesture
        // is "what can you do here", and which engine answers is not their problem.
        action: () => run(() => editor?.openIntentions()), when: isJava || isLspFile(path) || isPatinaPath(path) },
      // The signature of the call at the caret. Never opens by itself; Esc closes it.
      { id: 'paraminfo', title: 'Parameter info', icon: 'Info', shortcut: 'Ctrl+P',
        action: () => run(() => editor?.toggleParameterInfo()), when: isJava || isLspFile(path) },
      // NOT IntelliJ's Ctrl+Alt+L: on IT/DE/FR/ES layouts Chromium drops Ctrl+Alt+<letter> to
      // preserve AltGr, so the binding would simply never fire. Alt+Shift+F is VS Code's and is
      // in the safe family.
      { id: 'format', title: 'Format file', icon: 'Wand2', shortcut: 'Alt+Shift+F',
        action: () => run(() => void editor?.formatDocument()), when: isJava || isLspFile(path) || isPatinaPath(path) },
      // The same key does this when there is a selection; the entry is for finding it by name.
      { id: 'format-selection', title: 'Format selection', icon: 'Wand2',
        action: () => run(() => void editor?.formatSelection()), when: isJava || isPatinaPath(path) },
      { id: 'format-detect', title: 'Detect code style…', icon: 'Wand2',
        action: () => run(() => {
          bennuFormatStyleStore.setScope('project');
          void bennuFormatStyleStore.detect();
          bennuUiStore.openSettings('formatter');
        }), when: !!projectStore.project && !projectStore.isCargo },
      { id: 'format-settings', title: 'Formatter settings…', icon: 'Wand2',
        action: () => run(() => bennuUiStore.openSettings('formatter')), when: !projectStore.isCargo },
      // Eclipse's own binding for this, and it is the one people reach for: IntelliJ's Ctrl+Alt+O
      // is unusable here (Chromium drops Ctrl+Alt+<letter> on IT/DE/FR/ES layouts to preserve
      // AltGr).
      { id: 'optimizeimports', title: 'Optimize imports', icon: 'Wand2', shortcut: 'Ctrl+Shift+O',
        action: () => run(() => void editor?.optimizeImportsInBuffer()), when: isJava },
      // The same rule over every Java file of the project; the dialog's folder picker narrows it to a module.
      { id: 'optimizeimportsproject', title: 'Optimize imports in project…', icon: 'Wand2',
        action: () => run(() => bennuUiStore.openOptimizeImports(projectStore.project!.root)),
        when: !!projectStore.project },
      // What a macro expands to. Recursive — the server has no single-step form — and read-only,
      // because what comes back is text rather than a file it knows.
      // The assistant's margin mark, from the keyboard: what it offers depends on the selection, a problem
      // on the line, or the declaration the caret is on.
      { id: 'assistant-here', title: 'Ask Imber about this…', icon: 'Sparkles',
        action: () => run(() => editor?.askAssistantHere()), when: !!path },
      { id: 'expandmacro', title: 'Expand macro', icon: 'Wand2', shortcut: 'Alt+Shift+M',
        action: () => run(() => editor?.expandMacro()), when: isLspFile(path) },
      { id: 'lsp-restart', title: 'Restart language server', icon: 'RotateCw',
        action: () => run(() => void restartActiveLanguageServer()),
        when: !!bennuLspStore.statusFor(path) },
      // Not the same thing as a restart: this re-reads the manifests in the SAME session, keeping
      // everything the server has already indexed.
      { id: 'lsp-reload', title: 'Reload workspace (re-read the manifests)', icon: 'RotateCw',
        action: () => run(() => void reloadLanguageServerWorkspace()),
        when: !!projectStore.project && !!bennuLspStore.statusFor(path) },
      { id: 'lsp-settings', title: 'Language server settings…', icon: 'SlidersHorizontal',
        action: () => run(() => bennuUiStore.openSettings('languages')), when: true },
      { id: 'mojibake', title: 'Check file for mojibake', icon: 'ShieldCheck',
        action: () => run(() => void editor?.checkMojibake()), when: !!path },
      { id: 'mojibakeproject', title: 'Scan project for mojibake…', icon: 'ShieldCheck',
        action: () => run(() => bennuUiStore.openMojibakeScan()), when: !!projectStore.project },
      // Two different verbs on purpose. Reinterpret changes how a file is READ and writes nothing;
      // Convert rewrites its bytes (preview, backup and a one-step undo included).
      { id: 'encoding-reinterpret', title: 'Reinterpret file as encoding…', icon: 'RefreshCw',
        action: () => run(() => bennuUiStore.openReinterpret()), when: !!path },
      { id: 'encoding-convert-file', title: 'Convert file encoding…', icon: 'Languages',
        action: () => run(() => bennuUiStore.openEncodingConvert()), when: !!path },
      { id: 'encoding-convert-project', title: 'Convert project encoding…', icon: 'Languages',
        action: () => run(() => bennuUiStore.openEncodingConvert([projectStore.project!.root])),
        when: !!projectStore.project },
      { id: 'encoding-convert-undo', title: 'Undo last encoding conversion', icon: 'Undo2',
        action: () => run(() => void undoLastEncodingConversion()), when: !!projectStore.project },
      { id: 'newvalidator', title: 'Add Struts validators…', icon: 'ShieldCheck',
        action: () => run(() => bennuUiStore.openValidationCreator()),
        when: projectStore.activeFilePath?.toLowerCase().endsWith('-validation.xml') ?? false },
      { id: 'createvalidation', title: 'Create Struts validation file', icon: 'ShieldCheck',
        action: () => run(() => void editor?.createValidationFile()), when: isJava && hasStruts },
      { id: 'hotswap-jsp', title: 'Deploy current JSP to Tomcat', icon: 'Server', shortcut: 'Ctrl+Shift+F10',
        action: () => run(() => void deployToTomcat(false)), when: isJspFile(path) },
      // Indentation — mirrors the footer control (BennuIndentStatus). Gated to the
      // alternatives only (the active style / width is hidden), so at most 3 entries show.
      { id: 'indent-spaces', title: 'Indent using spaces', icon: 'IndentIncrease',
        action: () => run(() => bennuSettingsStore.setIndentStyle('spaces')),
        when: bennuSettingsStore.indentStyle !== 'spaces' },
      { id: 'indent-tabs', title: 'Indent using tabs', icon: 'IndentIncrease',
        action: () => run(() => bennuSettingsStore.setIndentStyle('tabs')),
        when: bennuSettingsStore.indentStyle !== 'tabs' },
      { id: 'tabwidth-2', title: 'Tab width: 2', icon: 'IndentIncrease',
        action: () => run(() => bennuSettingsStore.setTabSize(2)), when: bennuSettingsStore.tabSize !== 2 },
      { id: 'tabwidth-4', title: 'Tab width: 4', icon: 'IndentIncrease',
        action: () => run(() => bennuSettingsStore.setTabSize(4)), when: bennuSettingsStore.tabSize !== 4 },
      { id: 'tabwidth-8', title: 'Tab width: 8', icon: 'IndentIncrease',
        action: () => run(() => bennuSettingsStore.setTabSize(8)), when: bennuSettingsStore.tabSize !== 8 },
      // Markdown: rendered or raw. Offered only on a `.md`, and phrased as the thing it would
      // switch TO — a palette entry is read as a verb, not as a status.
      { id: 'md-source', title: 'Markdown: edit the source', icon: 'FileCode2',
        action: () => run(() => bennuSettingsStore.setMarkdownLivePreview(false)),
        when: isMarkdownFile(path) && bennuSettingsStore.markdownLivePreview },
      { id: 'md-preview', title: 'Markdown: live preview', icon: 'Eye',
        action: () => run(() => bennuSettingsStore.setMarkdownLivePreview(true)),
        when: isMarkdownFile(path) && !bennuSettingsStore.markdownLivePreview },
    ];
    const viewItems = [
      { id: 'project',   title: 'Toggle Project',   icon: 'FolderTree', shortcut: 'Alt+1', action: () => run(() => bennuUiStore.toggleLeft('project')), when: true },
      // The Java-only tools are gated on `javaTools`, exactly like their rail icons — a
      // palette entry that opens a permanently-empty panel is the same lie in a different
      // place.
      { id: 'structure', title: 'Toggle Structure', icon: 'ListTree',   shortcut: 'Alt+2', action: () => run(() => bennuUiStore.toggleLeft('structure')), when: !!projectStore.project },
      { id: 'forms',     title: 'Toggle Forms',     icon: 'TextCursorInput',        shortcut: 'Alt+3', action: () => run(() => bennuUiStore.toggleBottom('forms')), when: jspTools },
      // The DTO Lab. The panel toggle everywhere it applies; the two verbs about the class at the caret
      // only on a Java file, where there is a class to be at.
      { id: 'dtolab',    title: 'Toggle DTO Lab',   icon: 'Beaker', action: () => run(() => bennuUiStore.toggleBottom('dtolab')), when: dtoLabTools },
      { id: 'dtolab-try', title: 'DTO Lab: try the class at the caret', icon: 'Beaker', shortcut: 'Alt+Shift+J',
        action: () => run(() => bennuDtoLabStore.openAtCaret('payload')), when: dtoLabTools && !!path?.toLowerCase().endsWith('.java') },
      { id: 'dtolab-tests', title: 'DTO Lab: generate validation tests for the class at the caret', icon: 'Beaker',
        action: () => run(() => bennuDtoLabStore.openAtCaret('tests')), when: dtoLabTools && !!path?.toLowerCase().endsWith('.java') },
      // The profiler. Starting, stopping and the in-editor hints are things done with the editor focused.
      { id: 'profiler', title: 'Toggle Profiler', icon: 'Flame', shortcut: 'Ctrl+Shift+F9',
        action: () => run(() => { if (bennuUiStore.bottomPanel === 'profiler') bennuUiStore.closeBottom(); else void bennuProfilerStore.open(); }), when: profilerTools },
      { id: 'profiler-record', title: 'Profile the selected run configuration', icon: 'Gauge', shortcut: 'Shift+F11',
        action: () => run(triggerProfile), when: profilerTools && bennuProfilerStore.phase === 'idle' },
      // The profiler's filter and colours — the panel is open or opens with them, so a command never acts on something unseen.
      { id: 'profiler-search', title: 'Profiler: filter by name', icon: 'Search', shortcut: 'Ctrl+F',
        action: () => run(() => { void bennuProfilerStore.open(); bennuProfilerStore.requestSearchFocus(); }),
        when: profilerTools && bennuProfilerStore.hasRecordings },
      { id: 'profiler-project-only',
        title: bennuProfilerStore.filter.project_only ? 'Profiler: show all classes' : 'Profiler: only this project’s classes', icon: 'Filter',
        action: () => run(() => { void bennuProfilerStore.open(); bennuProfilerStore.setFilter({ ...bennuProfilerStore.filter, project_only: !bennuProfilerStore.filter.project_only }); }),
        when: profilerTools && bennuProfilerStore.hasRecordings },
      { id: 'profiler-filter-clear', title: 'Profiler: clear the class filter', icon: 'ListFilter',
        action: () => run(() => bennuProfilerStore.setFilter({ project_only: false, include: [], exclude: [] })),
        when: profilerTools && bennuProfilerStore.filterActive },
      { id: 'profiler-thresholds', title: 'Profiler: colour thresholds…', icon: 'SlidersHorizontal',
        action: () => run(() => bennuProfilerStore.openThresholds()), when: profilerTools },
      { id: 'profiler-stop', title: 'Profiler: stop recording', icon: 'StopCircle',
        action: () => run(() => void bennuProfilerStore.stop()), when: profilerTools && bennuProfilerStore.phase === 'recording' },
      // One toggle, titled for what pressing it does now.
      { id: 'profiler-hints', title: bennuSettingsStore.profilerHints ? 'Profiler: hide the numbers in the editor' : 'Profiler: show the numbers in the editor', icon: bennuSettingsStore.profilerHints ? 'EyeOff' : 'Eye',
        action: () => run(() => bennuSettingsStore.setProfilerHints(!bennuSettingsStore.profilerHints)), when: profilerTools },
      // Live runs: the services the assistant or a recipe started, and the checks over them.
      { id: 'live', title: 'Toggle Live (running services)', icon: 'Activity', shortcut: 'Ctrl+Shift+F11',
        action: () => run(() => bennuUiStore.toggleBottom('live')), when: liveTools },
      { id: 'live-recipes', title: 'Live: recipes (start a stack of services)', icon: 'Activity',
        action: () => run(() => { bennuUiStore.showBottom('live'); void bennuLiveStore.setTab('recipes'); }), when: liveTools },
      { id: 'live-scenarios', title: 'Live: scenarios (run and review)', icon: 'Activity',
        action: () => run(() => { bennuUiStore.showBottom('live'); void bennuLiveStore.setTab('scenarios'); }), when: liveTools },
      { id: 'live-timeline', title: 'Live: timeline (logs and requests of every service)', icon: 'Activity',
        action: () => run(() => { bennuUiStore.showBottom('live'); void bennuLiveStore.setTab('timeline'); }), when: liveTools },
      { id: 'live-stop-all', title: 'Live: stop all processes', icon: 'StopCircle',
        action: () => run(() => void bennuLiveStore.stopAll()), when: liveTools },
      // The live Bevy inspector. Every verb a palette entry, because attaching to a game, refreshing
      // and spawning are things you do while the editor has focus, not while the panel does.
      { id: 'bevyremote', title: 'Toggle Bevy Remote (sidebar)', icon: 'Plug', shortcut: 'Ctrl+Shift+A',
        action: () => run(() => bennuUiStore.toggleRight('bevy')), when: bevyTools },
      { id: 'bevyremote-connect', title: 'Bevy Remote: connect to the running game', icon: 'Plug',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); if (!bennuBrpStore.connected) void bennuBrpStore.connect(); }),
        when: bevyTools && !bennuBrpStore.connected },
      { id: 'bevyremote-disconnect', title: 'Bevy Remote: disconnect', icon: 'Unplug',
        action: () => run(() => void bennuBrpStore.disconnect()), when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-refresh', title: 'Bevy Remote: refresh the world', icon: 'RefreshCw',
        action: () => run(() => void bennuBrpStore.reload()), when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-spawn', title: 'Bevy Remote: spawn an empty entity', icon: 'Plus',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); void bennuBrpStore.spawn(); }),
        when: bevyTools && bennuBrpStore.connected && bennuBrpStore.status.can.spawn },
      { id: 'bevyremote-console', title: 'Bevy Remote: console (call any method)', icon: 'Terminal',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); bennuBrpStore.setTab('console'); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-screen', title: 'Bevy Remote: screen (screenshot, click through)', icon: 'Eye',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); bennuBrpStore.setTab('screen'); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-input', title: 'Bevy Remote: input (keyboard, mouse, gamepad, record and replay)', icon: 'Keyboard',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); bennuBrpStore.setTab('input'); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-stats', title: 'Bevy Remote: statistics (frame time, FPS)', icon: 'Activity',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); bennuBrpStore.setTab('stats'); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-indicator-on', title: 'Bevy Remote: show the indicator border in the game', icon: 'Eye',
        action: () => run(() => void brpDriveStore.setPresence({ enabled: true, state: 'connected', label: 'Arbor' }).catch(() => {})),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-indicator-off', title: 'Bevy Remote: hide the indicator border in the game', icon: 'EyeOff',
        action: () => run(() => void brpDriveStore.setPresence({ enabled: false }).catch(() => {})),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-entities', title: 'Bevy Remote: entities', icon: 'Box',
        action: () => run(() => { bennuUiStore.showRight('bevy'); bennuBrpStore.openRoot('entities', true); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-resources', title: 'Bevy Remote: resources', icon: 'Database',
        action: () => run(() => { bennuUiStore.showRight('bevy'); bennuBrpStore.openRoot('resources', true); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-states', title: 'Bevy Remote: states (the game modes)', icon: 'Workflow',
        action: () => run(() => { bennuUiStore.showRight('bevy'); bennuBrpStore.openRoot('states', true); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-detail', title: 'Bevy Remote: detail of the selection', icon: 'PanelBottom',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); bennuBrpStore.setTab('detail'); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-types', title: 'Bevy Remote: type registry', icon: 'Braces',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); bennuBrpStore.setTab('types'); }),
        when: bevyTools && bennuBrpStore.connected },
      { id: 'bevyremote-copy-json', title: 'Bevy Remote: copy the selected entity as JSON', icon: 'Copy',
        action: () => run(() => void copyBrpText(brpJson(entityDocument(bennuBrpStore.entity?.components ?? {})), { successToast: 'Copied the entity as JSON', errorToast: true })),
        when: bevyTools && bennuBrpStore.connected && bennuBrpStore.entity !== null },
      { id: 'bevyremote-copy-ron', title: 'Bevy Remote: copy the selected entity as RON', icon: 'Copy',
        action: () => run(() => void copyBrpText(brpRon(entityDocument(bennuBrpStore.entity?.components ?? {})), { successToast: 'Copied the entity as RON', errorToast: true })),
        when: bevyTools && bennuBrpStore.connected && bennuBrpStore.entity !== null },
      // One entry per saved game: switching is a verb, not a menu you have to reach for.
      ...brpSavedStore.endpoints.map((e) => ({
        id: `bevyremote-go:${e.endpoint}`,
        title: `Bevy Remote: connect to ${e.name} (${e.endpoint})`,
        icon: 'Plug',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); void bennuBrpStore.connect(e.endpoint); }),
        when: bevyTools && !(bennuBrpStore.connected && bennuBrpStore.status.endpoint === e.endpoint),
      })),
      // Saved searches run in the entity list.
      ...brpSavedStore.queries.map((q) => ({
        id: `bevyremote-query:${q.name}`,
        title: `Bevy Remote: search “${q.name}”`,
        icon: 'Bookmark',
        action: () => run(() => { bennuUiStore.showBottom('bevyremote'); bennuUiStore.showRight('bevy'); bennuBrpStore.setSearch(q.search); }),
        when: bevyTools && bennuBrpStore.connected,
      })),
      { id: 'zen', title: bennuUiStore.zen ? 'Leave distraction-free mode' : 'Distraction-free mode', icon: 'Focus', shortcut: 'Alt+Z', action: () => run(toggleZenMode) },
      { id: 'dependencies', title: 'Dependencies',  icon: 'Library',    shortcut: 'Alt+N', action: () => run(() => bennuUiStore.toggleLeft('dependencies')), when: hasDependencyTooling },
      // The same subject from the other angle: the list says what each module needs, the graph says
      // who needs *it*, what a change to it rebuilds, and whether the project has a cycle. Named for
      // the ecosystem's own word so a Rust workspace is not offered a "module" graph.
      { id: 'resolvedeptree', title: 'Resolve dependency tree', icon: 'Workflow',
        action: () => run(() => {
          // The module the Dependencies window is on, so a Node package gets its lockfile read and not
          // a Maven run on its folder.
          const t = moduleFocusStore.targetFor('Maven', 'Gradle', 'Cargo', 'Node');
          const root = t?.toolRoot ?? projectStore.project?.root;
          if (root) void dependenciesStore.loadTree(root, true, t?.kind === 'Node');
        }),
        when: !!projectStore.project },
      { id: 'vulnerabilities', title: 'Vulnerabilities…', icon: 'ShieldAlert',
        action: () => run(() => bennuUiStore.openVulnerabilities()),
        when: !!projectStore.project && !projectStore.isCargo },
      { id: 'modulegraph', title: projectStore.isCargo ? 'Crate graph' : 'Module graph', icon: 'Network',
        shortcut: 'Alt+Shift+D', action: () => run(() => bennuUiStore.openModuleGraph()), when: !!projectStore.project },
      // Offered only on a translation bundle: everywhere else the panel could only say "not here",
      // and a palette that lists what cannot work is a palette you stop trusting.
      { id: 'i18npanel', title: 'Toggle i18n panel', icon: 'Languages', shortcut: 'Alt+Shift+I',
        action: () => run(() => bennuUiStore.toggleRight('i18n')), when: isI18nBundle(path) },
      { id: 'runpanel',  title: 'Toggle Run',       icon: 'Play',        shortcut: 'Alt+R', action: () => run(() => bennuUiStore.toggleBottom('run')), when: true },
      { id: 'tests',     title: 'Toggle Tests',     icon: 'JUnit',       shortcut: 'Alt+5', action: () => run(() => bennuUiStore.toggleRight('tests')), when: hasProjectTooling },
      { id: 'problems',  title: 'Toggle Problems',  icon: 'AlertTriangle',       shortcut: 'Alt+6', action: () => run(() => bennuUiStore.toggleBottom('problems')), when: true },
      { id: 'todos',     title: 'Toggle TODO',      icon: 'ListTodo',        shortcut: 'Alt+7', action: () => run(() => bennuUiStore.toggleBottom('todos')), when: true },
      { id: 'changes',   title: 'Git: show changes', icon: 'GitBranch', shortcut: 'Alt+Shift+C', action: () => run(() => bennuUiStore.toggleBottom('changes')), when: bennuGitStatusStore.inRepo },
      { id: 'terminal',  title: 'Toggle Terminal',  icon: 'TerminalSquare',    shortcut: 'Alt+F12', action: () => run(() => bennuUiStore.toggleBottom('terminal')), when: true },
      // Why a plugin did nothing. Docked rather than modal, so it belongs beside the other
      // panel toggles — and in the palette, because it is opened exactly when something is
      // wrong and the hamburger is one more thing to remember.
      { id: 'pluginlogs', title: 'Toggle Plugin Logs', icon: 'ScrollText',    action: () => run(() => bennuUiStore.togglePluginLogs()), when: true },
      { id: 'maven',     title: 'Toggle Maven',     icon: 'Maven',       shortcut: buildToolKey === 'maven' ? 'Alt+8' : undefined, action: () => run(() => bennuUiStore.toggleRight('maven')), when: hasMaven },
      { id: 'http',      title: 'Toggle HTTP (.http requests)', icon: 'Send', action: () => run(() => bennuUiStore.toggleRight('http')), when: true },
      { id: 'http-run',  title: 'HTTP: Run the request at the cursor', icon: 'Play', shortcut: 'Ctrl+Enter', action: () => run(() => bennuHttp.requestRunAtCaret()), when: isHttpFile(projectStore.activeFilePath) },
      { id: 'http-from-endpoint', title: 'HTTP: Write a request from a Spring endpoint', icon: 'Plus', action: () => run(() => bennuHttp.openImport()), when: isHttpFile(projectStore.activeFilePath) },
      { id: 'http-all',  title: 'HTTP: Run every request in this file', icon: 'Play', action: () => run(() => { const f = projectStore.activeFilePath; if (f) void bennuHttp.runAll(f, projectStore.sourceOf(f)); }), when: isHttpFile(projectStore.activeFilePath) },
      { id: 'http-new',  title: 'HTTP: New .http file', subtitle: 'requests.http at the project root, with a few requests to start from', icon: 'Send', action: () => run(() => void newHttpFile()), when: !!projectStore.project },
      { id: 'picus',     title: 'Toggle Database (Picus)', icon: 'Database', shortcut: 'Alt+D', action: () => run(() => bennuUiStore.toggleRight('picus')), when: javaTools && picusTools },
      { id: 'gradle',    title: 'Toggle Gradle',    icon: 'Gradle',      shortcut: buildToolKey === 'gradle' ? 'Alt+8' : undefined, action: () => run(() => bennuUiStore.toggleRight('gradle')), when: hasGradle },
      { id: 'cargo',     title: 'Toggle Cargo',    icon: 'Cog',         shortcut: buildToolKey === 'cargo' ? 'Alt+8' : undefined, action: () => run(() => bennuUiStore.toggleRight('cargo')), when: hasCargo },
      { id: 'node',      title: 'Toggle Node (packages and scripts)', icon: 'Node', shortcut: 'Alt+Shift+9', action: () => run(() => bennuUiStore.toggleRight('node')), when: hasNode },
      { id: 'node-install', title: 'Node: install dependencies', icon: 'Download',
        action: () => run(() => withModule(['Node'], 'Install dependencies', (m) => {
          void npmInstall(m.toolRoot, `${m.toolRoot}/package.json`)
            .then(() => bennuUiStore.showBottom('run'))
            .catch((e) => toastStore.show(`install: ${e}`, 'error'));
        })), when: hasNode },
      // Runs the real `cargo add`. In the View section beside the Cargo window because that is where
      // it is otherwise reached from, and gated on the ecosystem: there is nothing to add to a pom.
      { id: 'cargoadd',  title: 'Add dependency… (cargo add)', icon: 'Library',
        action: () => run(() => withModule(['Cargo'], 'Add dependency', (m) => { moduleFocusStore.select(m.id); bennuUiStore.openCargoAdd(); })), when: hasCargo },
      { id: 'assistant', title: 'Toggle Imber', icon: 'Sparkles', shortcut: 'Alt+A', action: () => run(() => bennuUiStore.toggleRight('assistant')), when: true },
      ...voiceCommands(run, () => bennuUiStore.openSettings('voice')),
      { id: 'assistant-expand', title: 'Imber:Expand panel', icon: 'Maximize2', shortcut: 'Ctrl+Shift+U', action: () => run(expandAssistant), when: !assistantLayoutStore.expanded || bennuUiStore.rightPanel !== 'assistant' },
      { id: 'assistant-restore', title: 'Imber:Restore panel', icon: 'Minimize2', shortcut: 'Ctrl+Shift+U', action: () => run(() => assistantLayoutStore.restore()), when: assistantLayoutStore.expanded && bennuUiStore.rightPanel === 'assistant' },
      // A failed request is sent again as it stood; while one waits to retry, "now" skips the wait.
      { id: 'assistant-attach', title: 'Imber:Attach files to the message…', icon: 'Sparkles', action: () => run(() => { showAssistant(); setTimeout(() => assistantAttachmentsStore.requestPicker(), 0); }), when: true },
      { id: 'assistant-retry', title: 'Imber:Retry the failed request', icon: 'RotateCw', action: () => run(() => { showAssistant(); void bennuAssistantStore.retry(); }), when: bennuAssistantStore.canRetry },
      { id: 'assistant-retry-now', title: 'Imber:Retry now (skip the wait)', icon: 'RotateCw', action: () => run(() => void bennuAssistantStore.retryNow()), when: bennuAssistantStore.retrying !== null },
      { id: 'assistant-schedules', title: 'Imber: Schedules…', icon: 'Calendar', action: () => run(() => bennuImberSchedules.show()), when: true },
      { id: 'watches', title: 'Watches…', icon: 'Bell', action: () => run(() => watchesStore.show()), when: true },
      // Only offered with something typed in the composer: that text becomes the schedule's prompt.
      { id: 'assistant-schedule-prompt', title: 'Imber: Schedule this prompt…', icon: 'CalendarDays', action: () => run(() => bennuImberSchedules.show({ create: true, seed: { action: 'prompt', prompt: bennuAssistantStore.draft.trim() } })), when: !!bennuAssistantStore.draft.trim() && !!projectStore.project },
      { id: 'assistant-skills', title: 'Imber:Manage skills…', icon: 'Wand2', action: () => run(() => bennuAssistantStore.openSkills()), when: true },
      // How much the agent decides for itself. One verb per mode, so the choice is a few keystrokes from anywhere.
      ...MODES.map((m) => ({
        id: `assistant-mode-${m.id}`, title: `Imber: Mode —${m.label}`, icon: m.id === 'manual' ? 'ShieldCheck' : m.id === 'autonomous' ? 'Bot' : 'Zap',
        action: () => run(() => bennuAssistantStore.setMode(m.id)), when: bennuAssistantStore.mode !== m.id,
      })),
      // How much it decides alone, for the conversation in front of you; the text is edited in the same window.
      { id: 'assistant-context', title: 'Imber:General context…', icon: 'SlidersHorizontal', action: () => run(() => { showAssistant(); bennuAssistantStore.openContext(); }), when: true },
      { id: 'assistant-decisions', title: 'Imber:Decisions in this conversation…', icon: 'SlidersHorizontal', action: () => run(() => { showAssistant(); bennuAssistantStore.openDecision(); }), when: true },
      // Sub-agents: helpers with a clean context. The verbs are the panel's, for the conversation in front of you.
      { id: 'assistant-agents-cycle', title: 'Imber:Sub-agents in this conversation — next (follow settings → on → off)', icon: 'Network', action: () => run(() => { showAssistant(); bennuAssistantStore.cycleChatSubagents(); }), when: !bennuAssistantStore.chatOnly },
      // The tray over the composer: what the conversation has going on, each in its own panel.
      { id: 'assistant-tray-plan', title: 'Imber:Show the plan', icon: 'ListTodo', action: () => run(() => { showAssistant(); bennuAssistantTray.show('plan'); }), when: !!bennuAssistantStore.active && latestPlan(bennuAssistantStore.active.messages) !== null },
      { id: 'assistant-tray-agents', title: 'Imber:Show the sub-agents', icon: 'Bot', action: () => run(() => { showAssistant(); bennuAssistantTray.show('agents'); }), when: bennuAgentsStore.list(bennuAssistantStore.activeId).length > 0 },
      { id: 'assistant-tray-edits', title: 'Imber:Show the edits to review', icon: 'FilePen', action: () => run(() => { showAssistant(); bennuAssistantTray.show('edits'); }), when: !!bennuAssistantStore.active && pendingProposals(bennuAssistantStore.active.messages).length > 0 },
      { id: 'assistant-non-stop', title: `Imber:Non-stop in this conversation — ${bennuAssistantStore.chatNonStop ? 'turn off' : 'turn on (no step limit)'}`, icon: 'Repeat', action: () => run(() => { showAssistant(); bennuAssistantStore.setChatNonStop(!bennuAssistantStore.chatNonStop); }), when: !bennuAssistantStore.chatOnly && !!bennuAssistantStore.activeId },
      { id: 'assistant-agents-open', title: 'Imber:Open the latest sub-agent’s thread…', icon: 'Bot', action: () => run(() => { showAssistant(); void bennuAgentsStore.openLatest(bennuAssistantStore.activeId); }), when: bennuAgentsStore.list(bennuAssistantStore.activeId).length > 0 },
      { id: 'assistant-agents-stop', title: 'Imber:Stop all sub-agents', icon: 'Square', action: () => run(() => void bennuAgentsStore.stopAll(bennuAssistantStore.activeId)), when: bennuAgentsStore.running(bennuAssistantStore.activeId) > 0 },
      { id: 'assistant-mode-cycle', title: 'Imber:Next mode (Manual → Accept edits → Autonomous)', icon: 'Repeat', shortcut: 'Ctrl+Shift+Q', action: () => run(() => bennuAssistantStore.cycleMode()), when: true },
      // An isolated copy of the project for one conversation: nothing reaches the real files until it is applied.
      { id: 'assistant-review-apply', title: 'Imber:Review and apply the isolated copy', icon: 'Check', shortcut: 'Ctrl+Shift+Enter', action: () => run(() => void bennuWorktreeStore.openDiff()), when: bennuWorktreeStore.active },
      { id: 'assistant-copy-text', title: 'Imber:New conversation in an isolated copy (text only)', icon: 'Copy', action: () => run(() => startCopyConversation('copy')), when: true },
      { id: 'assistant-copy-git', title: 'Imber:New conversation in a git worktree (indexed)', icon: 'GitBranch', action: () => run(() => startCopyConversation('git')), when: true },
      { id: 'assistant-copy-apply', title: 'Imber:Review and apply the isolated copy…', icon: 'GitBranch', action: () => run(() => { showAssistant(); void bennuWorktreeStore.openDiff(); }), when: bennuWorktreeStore.active },
      { id: 'assistant-copy-discard', title: 'Imber:Discard the isolated copy…', icon: 'Trash2', action: () => run(() => { showAssistant(); bennuWorktreeStore.askDiscard(); }), when: bennuWorktreeStore.active },
      { id: 'ast',       title: 'Toggle Trees — syntax and model', icon: 'Braces',    shortcut: 'Alt+9', action: () => run(() => bennuUiStore.toggleRight('ast')), when: javaTools },
      { id: 'ssr',       title: 'Structural search / replace…', icon: 'Search', shortcut: 'Ctrl+Shift+M', action: () => run(() => bennuUiStore.openSsr()), when: javaTools },
      // The framework catalogs. Palette-only by design (see `framework-catalogs.ts`) and gated
      // on the project having something in them, so they are absent — not empty — everywhere
      // else. Same list the rail is built from: a verb the palette offers must have somewhere to
      // go, and a panel the palette can open must be closable from the rail.
      ...catalogs.map((c) => ({
        id: `cat:${c.id}`,
        title: c.command,
        icon: c.icon,
        shortcut: c.shortcut as string | undefined,
        action: () => run(() => bennuUiStore.toggleBottom(c.id)),
        when: true,
      })),
      // JPA generation. Gated on the project having entities or repositories — on a project with
      // no persistence the verb is absent rather than opening a form with nothing to build against.
      // One entry per generator, so every one is reachable by name from the keyboard. The
      // toolbar's list is per-file and comes from the backend; this one is per-project and
      // cannot be, so it is the whole table.
      // One entry per view a loaded plugin registered. A view has no rail button of its own —
      // the rail is Bennu's tools — so without this the only way to open one is a plugin
      // calling `arbor.ui.open_panel` on its own behalf, which is the plugin deciding, not you.
      ...pluginViews.map((v) => ({
        id: `pview:${v.plugin_name}:${v.id}`,
        title: `Open View: ${v.label}`,
        icon: v.icon ?? 'layout',
        shortcut: undefined as string | undefined,
        action: () => run(() => bennuUiStore.showRight(`plugin:${v.plugin_name}:${v.id}`)),
        when: true,
      })),
      // The same for a plugin's PANEL. A rail button can be hidden from Customize rails, and
      // an entry here is what keeps the panel reachable when it is — the palette is the one
      // route that never disappears.
      ...pluginSidebars.map((s) => ({
        id: `ppanel:${s.plugin_name}:${s.id}`,
        title: `Open Panel: ${s.label}`,
        icon: s.icon ?? 'layout',
        shortcut: undefined as string | undefined,
        action: () => run(() => showPluginPanel(s)),
        when: true,
      })),
      ...JPA_PALETTE_ACTIONS.map((a) => ({
        id: `jpa:${a.id}`,
        title: `JPA: ${a.title.toLowerCase()}…`,
        icon: 'Wand2',
        action: () => run(() => bennuUiStore.openJpaGenerate(a.id, projectStore.activeFilePath)),
        when: hasJpa,
      })),
      // Not on a toolbar: a repository's toolbar is for writing, and this one reads. Opens the projection
      // window on its "Check existing" tab, for the repository in front.
      {
        id: 'jpa:projection-check',
        title: 'Check projections',
        icon: 'ListChecks',
        action: () => run(() => bennuUiStore.openJpaGenerate('jpa.projection.audit', projectStore.activeFilePath)),
        when: hasJpa && activeIsRepository,
      },
    ];
    const idle = !!projectStore.project && !bennuRunStore.active;
    // A test run shares the backend's single-run lock with the build, so a test verb offered
    // while either is in flight would only be refused. Not gated on `javaTools` any more: a Cargo
    // project has a runner of its own, and gating on the ecosystem was what hid all of it.
    const testStore = activeTestStore();
    const testsIdle = idle && !testStore.running;
    const runItems = [
      { id: 'build', title: javaTools ? 'Build project' : 'Check project (cargo check)', icon: 'Hammer', shortcut: 'Ctrl+F9',
        action: () => run(triggerBuild), when: idle },
      { id: 'build-patina', title: 'Build Patina mod', icon: 'Hammer',
        action: () => run(triggerBuildPatina), when: idle && isPatinaPath(projectStore.activeFilePath) },
      // Merula playback is not a project run, so it ignores `idle` (no build lock involved).
      { id: 'merula-play', title: 'Merula: Play this file', icon: 'Play', shortcut: 'Ctrl+Shift+C',
        action: () => run(() => { const f = projectStore.activeFilePath; if (isMerulaPath(f)) void merulaPlayStore.play(f!); }),
        when: isMerulaPath(projectStore.activeFilePath) },
      { id: 'merula-stop', title: 'Merula: Stop', icon: 'Square',
        action: () => run(triggerMerulaStop), when: !!merulaPlayStore.playing },
      { id: 'validate', title: 'Validate project (no compile)', icon: 'ListChecks',
        action: () => run(triggerValidate), when: idle && javaTools },
      { id: 'run', title: 'Run', icon: 'Play', shortcut: 'Shift+F10',
        action: () => run(triggerRun), when: idle },
      // Both ecosystems: JDWP attaches to the JVM `bennu_run` spawned, a Cargo target is built and
      // then launched under a debug adapter.
      { id: 'debug', title: 'Debug', icon: 'Bug', shortcut: 'Shift+F9',
        action: () => run(triggerDebug), when: idle },
      // A JVM that is already running with a JDWP agent: the active Attach configuration, or the
      // first one, or a new one opened in the editor so the port can be confirmed.
      { id: 'attach', title: 'Attach to JVM…', icon: 'Plug',
        action: () => run(triggerAttach), when: idle && javaTools },
      // The profiler's other door: a command, or a JVM that is already running.
      { id: 'profiledlg', title: 'Profile a command or running JVM…', icon: 'Activity',
        action: () => run(() => bennuProfilerStore.openStart()), when: profilerTools },
      // The three that only mean anything while the program is standing still. Offered from
      // the palette as well as the panel because the panel has to be open to press one, and
      // reaching a verb from wherever you are is what the palette is for.
      { id: 'dbgresume', title: 'Resume the program', icon: 'Play', shortcut: 'F9',
        action: () => run(() => void bennuDebugStore.resume()), when: bennuDebugStore.paused },
      { id: 'dbgstepover', title: 'Step over', icon: 'Play', shortcut: 'F8',
        action: () => run(() => void bennuDebugStore.step('over')), when: bennuDebugStore.paused },
      { id: 'dbgstepinto', title: 'Step into', icon: 'Play', shortcut: 'F7',
        action: () => run(() => void bennuDebugStore.step('into')), when: bennuDebugStore.paused },
      { id: 'dbgstepout', title: 'Step out', icon: 'Play', shortcut: 'Shift+F8',
        action: () => run(() => void bennuDebugStore.step('out')), when: bennuDebugStore.paused },
      { id: 'dbgbreak', title: 'Toggle breakpoint', icon: 'Bug', shortcut: 'Ctrl+F8',
        action: () => run(toggleBreakpointAtCaret),
        when: javaTools && supportsCodeNav(projectStore.activeFilePath) },
      { id: 'dbglist', title: 'Breakpoints…', icon: 'Bug', shortcut: 'Ctrl+Shift+F8',
        action: () => run(() => bennuUiStore.openBreakpoints()),
        when: javaTools && !!projectStore.project },
      { id: 'dbgmute', title: bennuDebugStore.muted ? 'Arm breakpoints' : 'Mute breakpoints',
        icon: 'Bug',
        action: () => run(() => void bennuDebugStore.toggleMute()), when: bennuDebugStore.live },
      { id: 'dbgdetach', title: 'Detach the debugger', icon: 'Bug',
        action: () => run(() => void bennuDebugStore.detachSession()), when: bennuDebugStore.live },
      { id: 'rerun', title: 'Rerun', icon: 'ListRestart',
        action: () => run(() => void bennuRunStore.rerunApp()), when: idle && bennuRunStore.canRerun },
      { id: 'stoprun', title: 'Stop the program', icon: 'Hammer',
        action: () => run(() => void bennuRunStore.stop()), when: bennuRunStore.canStop },
      { id: 'clearconsole', title: 'Clear the console', icon: 'Eraser',
        action: () => run(() => bennuRunStore.clearTabOutput()), when: (bennuRunStore.activeTab?.lines.length ?? 0) > 0 },
      { id: 'runcfg', title: 'Edit run configuration…', icon: 'SlidersHorizontal',
        action: () => run(() => bennuUiStore.openRunConfig()), when: !!projectStore.project },
      // One entry per cargo command, so every one is reachable by name from the keyboard rather
      // than only by clicking a row in the panel — which has to be open to click. Aimed at the
      // whole workspace, since that is what "run cargo clippy" means with no crate in hand; a
      // single crate is the panel's row or a saved configuration.
      ...bennuCargoStore.commonCommands.map((c) => ({
        id: `cargo:${c.id}`,
        title: `Cargo: ${c.label} the workspace`,
        icon: 'Cog',
        action: () =>
          run(() =>
            withModule(['Cargo'], `Cargo: ${c.label}`, (m) => {
              moduleFocusStore.select(m.id);
              void bennuRunStore.runCargoCommand(
                m.toolRoot,
                { ...emptyCargoInvocation(c.id), workspace: true },
                `${c.id} workspace`,
              );
            })),
        when: idle && hasCargo,
      })),
      // Tests. Every one of these is also a button in the panel — but the panel has to be
      // open to press one, and the point of the palette is to reach a verb from wherever you
      // are. The caret verb is gated on the file actually declaring a test, so it is absent
      // rather than present-and-useless everywhere else.
      { id: 'test-all', title: 'Run all tests', icon: 'FlaskConical', shortcut: 'Ctrl+Shift+F5',
        action: () => run(triggerRunAllTests), when: testsIdle },
      { id: 'test-caret', title: 'Run test at caret', icon: 'Play', shortcut: 'Ctrl+Shift+F10',
        action: () => run(() => void triggerRunTestAtCaret()), when: testsIdle && activeFileHasTests },
      { id: 'test-rerun', title: 'Rerun tests', icon: 'RotateCw', shortcut: 'Ctrl+F5',
        action: () => run(() => void testStore.rerun()), when: testsIdle && testStore.hasResults },
      { id: 'test-rerun-failed', title: 'Rerun failed tests', icon: 'ListRestart',
        action: () => run(() => void testStore.rerunFailed()), when: testsIdle && testStore.hasFailures },
      { id: 'test-stop', title: 'Stop the test run', icon: 'Hammer',
        action: () => run(() => void testStore.stop()), when: testStore.running },
      { id: 'hotswap-all', title: 'Deploy all JSPs to Tomcat', icon: 'Server',
        action: () => run(() => void deployToTomcat(true)), when: !!projectStore.project && javaTools },
    ];
    // Switch project — one entry per other project in the ACTIVE workspace (keyboard-first).
    const projectSwitchItems = projectStore.hasWorkspace
      ? projectStore.workspaceProjects
          .filter((p) => p.root !== projectStore.project?.root)
          .map((p) => ({
            id: `psw:${p.root}`, title: `Switch to project ${p.name}`, icon: 'FolderTree',
            shortcut: undefined as string | undefined,
            action: () => run(() => void projectStore.switchProject(p.root)), when: true,
          }))
      : [];
    // Switch workspace — one entry per non-active workspace. Manage / New live in Application below.
    const workspaceItems = workspacesStore.hasMany
      ? workspacesStore.workspaces
          .filter((w) => w.id !== workspacesStore.activeId)
          .map((w) => ({
            id: `wss:${w.id}`, title: `Switch to workspace ${w.name || 'Workspace'}`, icon: 'FolderTree',
            shortcut: undefined as string | undefined,
            action: () => run(() => void workspacesStore.switchTo(w.id)), when: true,
          }))
      : [];
    const appItems = [
      { id: 'newproject', title: 'New Project…', icon: 'FolderPlus', shortcut: 'Ctrl+Shift+P', action: () => run(() => bennuUiStore.openNewProject()), when: true },
      { id: 'workspaces', title: 'Manage workspaces…', icon: 'FolderTree', action: () => run(() => bennuUiStore.openWorkspaceManager()), when: true },
      { id: 'newworkspace', title: 'New workspace…', icon: 'FolderTree',
        action: () => run(async () => { await workspacesStore.create('New workspace'); bennuUiStore.openWorkspaceManager(); }), when: true },
      { id: 'projectcfg', title: 'Project Configuration…', icon: 'SlidersHorizontal', action: () => run(() => bennuUiStore.openProjectConfig()), when: !!projectStore.project },
      { id: 'logclean', title: 'Console: toggle clean view', icon: 'Eye', shortcut: 'Ctrl+Shift+L',
        action: () => run(() => bennuLogViewStore.setClean(!bennuLogViewStore.settings.clean)), when: true },
      { id: 'loglevelall', title: 'Console: show all levels', icon: 'Eye',
        action: () => run(() => bennuLogViewStore.patch({ min_level: 'trace' })), when: bennuLogViewStore.settings.min_level !== 'trace' },
      { id: 'loglevelwarn', title: 'Console: show only warnings and errors', icon: 'AlertTriangle',
        action: () => run(() => bennuLogViewStore.patch({ min_level: 'warn' })), when: bennuLogViewStore.settings.min_level !== 'warn' },
      { id: 'tomcatcfg', title: 'Tomcat hot-swap…', icon: 'Server', action: () => run(() => bennuUiStore.openTomcatConfig()), when: !!projectStore.project && javaTools },
      { id: 'indexinspector', title: 'Index inspector…', icon: 'Box', action: () => run(() => bennuUiStore.openIndexInspector()), when: !!projectStore.project && javaTools },
      { id: 'reindex', title: 'Rebuild index', icon: 'RotateCw',
        action: () => run(() => { const r = projectStore.project?.root; if (r) void bennuIndexStore.rebuild(r); }),
        when: !!projectStore.project && javaTools && !bennuIndexStore.indexing },
      // Maven and Gradle only: the verb of the Dependencies panel's reload button, for a project whose
      // libraries changed under the editor (`mvn install` of a sibling module) when the toast is gone.
      // One verb per style, on the selection or the name at the caret. Ctrl+Shift+W is the cycle.
      ...CASE_STYLES.map((style) => ({
        id: `convert-case:${style}`, title: `Convert Case: ${CASE_LABELS[style]}`, icon: 'CaseSensitive',
        action: () => run(() => editor?.convertCase(style)), when: !!path,
      })),
      { id: 'convert-case:cycle', title: 'Convert Case: next style', icon: 'CaseSensitive', shortcut: 'Ctrl+Shift+W',
        action: () => run(() => editor?.convertCase('cycle')), when: !!path },
      { id: 'reloaddeps', title: 'Reload dependencies', icon: 'RotateCw',
        action: () => run(() => {
          const t = moduleFocusStore.targetFor('Maven', 'Gradle');
          if (!t) return;
          void dependenciesStore.reload([
            dependenciesStore.staleFor(t.toolRoot) ?? { root: t.toolRoot, tool: t.kind === 'Gradle' ? 'gradle' : 'maven' },
          ]);
        }),
        when: !!projectStore.project && !!moduleFocusStore.targetFor('Maven', 'Gradle') },
      // The watcher and the focus check keep the tree in step on their own; this is the hand
      // override for the change both missed.
      { id: 'reloadtree', title: 'Reload project tree', icon: 'FolderTree',
        action: () => run(() => void projectStore.refreshTree()), when: !!projectStore.project },
      // The file on screen is outside every indexed project — the footer's "Not indexed", by name.
      { id: 'open-enclosing-project',
        title: `${fileOwnerStore.suggestionIsMember ? 'Switch to' : 'Open'} project ${fileOwnerStore.suggestedName ?? ''}`,
        icon: 'FolderTree',
        action: () => run(() => void fileOwnerStore.openSuggested()),
        when: fileOwnerStore.notIndexed && !!fileOwnerStore.suggestedRoot },
      // A workspace project whose directory is gone: the toast's two verbs, for when it has faded.
      ...projectHealthStore.missing.flatMap((m) => [
        { id: `locate-missing:${m.root}`, title: `Locate missing project ${m.name}…`, icon: 'FolderTree',
          action: () => run(() => projectHealthStore.startLocate(m.root)), when: true },
        { id: `remove-missing:${m.root}`, title: `Remove missing project ${m.name} from workspace`, icon: 'FolderTree',
          action: () => run(() => projectHealthStore.remove(m.root)), when: true },
      ]),
      // The one action in the dependency story that uses the network. Reachable by name because
      // the state it fixes — a jar that was never downloaded — announces itself as unresolvable
      // types in files that are fine, which is the least searchable symptom there is.
      { id: 'mavendownload', title: 'Download dependencies', icon: 'Download',
        shortcut: 'Alt+Shift+U',
        action: () => run(async () => {
          const r = projectStore.project?.root;
          if (r) await downloadDependencies(r).catch(() => undefined);
        }),
        when: !!projectStore.project && javaTools },
      // The two builds people actually type out, by name. Every other goal is a row in the Maven
      // tool window — a palette entry per phase per module would be a palette of nothing else.
      { id: 'mvncleaninstall', title: 'Maven: clean install', icon: 'Play',
        action: () => run(() => {
          const r = projectStore.project?.root;
          if (r) void bennuRunStore.runMavenGoals(r, ['clean', 'install']);
        }),
        when: !!projectStore.project && projectStore.kind === 'maven' },
      { id: 'mvntest', title: 'Maven: test', icon: 'Play',
        action: () => run(() => {
          const r = projectStore.project?.root;
          if (r) void bennuRunStore.runMavenGoals(r, ['test']);
        }),
        when: !!projectStore.project && projectStore.kind === 'maven' },
      // Gradle's two, for the same reason — and `-x test` / `--offline` follow the Gradle window's toggles.
      { id: 'gradlecleanbuild', title: 'Gradle: clean build', icon: 'Play',
        action: () => run(() => {
          const r = projectStore.project?.root;
          if (r) void bennuRunStore.runGradleTasks(r, ['clean', 'build'], { skipTests: bennuGradleStore.skipTests, offline: bennuGradleStore.offline });
        }),
        when: !!projectStore.project && projectStore.kind === 'gradle' },
      { id: 'gradletest', title: 'Gradle: test', icon: 'Play',
        action: () => run(() => {
          const r = projectStore.project?.root;
          if (r) void bennuRunStore.runGradleTasks(r, ['test'], { offline: bennuGradleStore.offline });
        }),
        when: !!projectStore.project && projectStore.kind === 'gradle' },
      { id: 'docs', title: 'Documentation', icon: 'Command', shortcut: 'F1', action: () => run(() => bennuUiStore.toggleDocs()), when: true },
      { id: 'tour', title: 'Welcome tour', icon: 'BookOpen',
        action: () => run(() => bennuOnboardingStore.show()), when: true },
      { id: 'settings', title: 'Settings', icon: 'Command', shortcut: 'Ctrl+,', action: () => run(() => bennuUiStore.openSettings()), when: true },
      // Not only for screencasts: it is the one way to see whether a chord reaches this window,
      // which is what a shortcut that "does nothing" is really asking.
      { id: 'keystrokes', title: 'Show keyboard inputs', icon: 'Command',
        shortcut: 'Alt+Shift+O', action: () => run(() => keystrokesStore.toggle()), when: true },
      { id: 'customizerails', title: 'Customize Activity Bar…', icon: 'SlidersHorizontal',
        action: () => run(() => bennuUiStore.openCustomizeRails()), when: true },
      // The three doors of the plugin host. They were in the hamburger only — which is the
      // menu you go to when you already know what you are looking for, and the palette is
      // the one you go to when you do not.
      { id: 'plugins', title: 'Plugin Manager', icon: 'Plug',
        action: () => run(() => bennuUiStore.togglePlugins()), when: true },
      { id: 'marketplace', title: 'Plugin Marketplace', icon: 'Store',
        action: () => run(() => sharedUiStore.openMarketplace()), when: true },
      // Picks up a plugin edited on disk without restarting Bennu — the loop anyone writing
      // one is in all day. Routed through `host()`, so it reloads **bennu-be's** host and not
      // whichever backend happened to be named first.
      { id: 'reloadplugins', title: 'Reload plugins', icon: 'RotateCw',
        action: () => run(() => void reloadAllPlugins()), when: true },
      { id: 'processes', title: 'Process monitor…', icon: 'Gauge',
        action: () => run(() => window.dispatchEvent(new CustomEvent('arbor:open-processes'))), when: true },
      { id: 'command-bar', title: 'Command field (outside the editor)…', icon: 'Terminal', shortcut: 'Ctrl+Shift+8',
        action: () => run(() => window.dispatchEvent(new CustomEvent('arbor:open-command-bar'))), when: true },
      { id: 'mcpactivity', title: 'AI activity…', icon: 'Activity',
        action: () => run(() => window.dispatchEvent(new CustomEvent('arbor:open-mcp-activity'))), when: true },
      { id: 'mcptools', title: 'AI tools…', icon: 'Bot',
        action: () => run(() => window.dispatchEvent(new CustomEvent('arbor:open-mcp-tools'))), when: true },
      { id: 'about', title: 'About Bennu', icon: 'Info', action: () => run(() => bennuUiStore.openAbout()), when: true },
    ];
    const pack = (items: { id: string; title: string; icon: string; shortcut?: string; action: () => void; when?: boolean }[]) =>
      items.filter((c) => c.when && (!q || c.title.toLowerCase().includes(q)))
        .map((c) => ({ id: c.id, title: c.title, icon: c.icon, shortcut: c.shortcut, action: c.action }));
    const out: PaletteSection[] = [];
    const ed = pack(editorItems); if (ed.length) out.push({ id: 'editor', label: 'Editor', items: ed });
    const rn = pack(runItems);    if (rn.length) out.push({ id: 'run', label: 'Run', items: rn });
    const vw = pack(viewItems);   if (vw.length) out.push({ id: 'view', label: 'View', items: vw });
    const ps = pack(projectSwitchItems); if (ps.length) out.push({ id: 'switch-project', label: 'Switch project', items: ps });
    const ws = pack(workspaceItems); if (ws.length) out.push({ id: 'switch-workspace', label: 'Switch workspace', items: ws });
    const ap = pack(appItems);    if (ap.length) out.push({ id: 'app', label: 'Application', items: ap });

    // Whatever the loaded plugins registered with `arbor.command.register`. Last, because a
    // plugin's verbs should not push Bennu's own out of reach — but present, which they were
    // not: the commands registered in the backend and had no door in this window.
    const pluginItems = pluginPaletteCommands()
      .filter((c) => !q || c.haystack.toLowerCase().includes(q))
      .map((c) => ({
        id:       c.id,
        title:    c.title,
        subtitle: c.subtitle,
        icon:     c.icon,
        action:   () => run(c.run),
      }));
    if (pluginItems.length) out.push({ id: 'plugins', label: 'Plugin Commands', items: pluginItems });

    return out;
  }
  const paletteSections = $derived.by(() => buildPalette(paletteQuery.trim().toLowerCase()));
  /** Every action the window has now, unfiltered: what a short command (`apri vulnerabilità`) can name. */
  const paletteAll = $derived.by(() => buildPalette(''));

  // the short commands name the palette's entries and the manual's pages; the backend matches the words, the window runs them
  $effect(() => {
    const items = paletteAll.flatMap((sec) => sec.items.map((i) => ({ id: i.id, title: i.title, keywords: [sec.label] })));
    const docs = docPages().map((p) => ({ id: `docs:${p.id}`, title: `Docs: ${p.label}`, keywords: p.group ? [p.group, 'documentation'] : ['documentation'] }));
    bennuCommandsStore.setActions([...items, ...docs]);
  });
  // the command field outside the editor (Ctrl+Shift+8): Bennu is its host in this window — the same actions, the
  // same runner as the short command at the caret
  $effect(() => {
    commandBarStore.bindHost({
      product: 'bennu',
      root: () => projectStore.project?.root ?? '',
      actions: () => untrack(() => paletteAll).flatMap((sec) => sec.items.map((i) => ({ id: i.id, title: i.title, keywords: [sec.label] }))),
      run: (id, arg) => bennuCommandsStore.run(id, arg),
      openFile: (file, line) => {
        void projectStore.openFile(file).then(() => { if (line) bennuUiStore.requestGoto(line, 1); });
      },
    });
    return () => commandBarStore.bindHost(null);
  });

  /** The topic of Arbor's own documentation open over the window, when a short command answered with one of its pages. */
  let arborDocsTopic = $state<string | null>(null);

  /** Runs a palette entry by id: `false` when the window has none now. */
  function runPalette(id: string): boolean {
    const item = untrack(() => paletteAll).flatMap((sec) => sec.items).find((i) => i.id === id);
    if (!item) return false;
    item.action();
    return true;
  }

  /** An action a short command named with what it acts on — a new name, a line, a class, a replacement. `false` for an
   *  action that takes nothing: the palette's own entry runs it. A replacement only opens the structural replace, with its
   *  preview: nothing changes until it is applied there. */
  function runWithArg(id: string, arg: string): boolean {
    switch (id) {
      case 'rename': editor?.openRename(arg); return true;
      // `? clienti di Milano`: Picus reads it on the project's connection, the rows open in a grid
      case 'picus-ask': void bennuDataAskStore.ask(arg); return true;
      // an example of `cosa puoi fare?`, picked: typed into the field again, to send or to change
      case 'prefill-command': setTimeout(() => bennuCommandsStore.open(arg), 0); return true;
      // `valori di STATO nel db che non esistono nell'enum StatoOrdine`: the values, in the data grid
      case 'data-vs-enum': {
        const req = JSON.parse(arg) as { enum: string; table?: string; column?: string };
        void bennuDataAskStore.checkEnum(projectStore.project?.root ?? '', req.enum, req.table, req.column);
        return true;
      }
      // `dammi un ordine di esempio`: a real row, written at the caret as a builder (Java) or JSON
      case 'data-sample':
        void bennuDataAskStore
          .sampleRow(arg)
          .then(({ columns, row }) => editor?.insertAtCursor(sampleSnippet(columns, row, arg, (projectStore.activeFilePath ?? '').endsWith('.java'))))
          .catch((e) => toastStore.show(`Bennu: ${e instanceof Error ? e.message : e}`, 'info'));
        return true;
      // `genera il metodo repository per questa domanda`: the last request, read again at the caret — in a repository
      // the reader writes it as a query method
      case 'repository-from-question': {
        const last = bennuDataAskStore.lastAsked;
        if (!last) {
          toastStore.show('Bennu: nessuna domanda ai dati in questa sessione — prima «? …»', 'info');
          return true;
        }
        setTimeout(() => bennuCommandsStore.open(last), 0);
        return true;
      }
      // `perché questa riga è così`: the commits of the caret's line (or the selected ones)
      case 'git-line-history': editor?.showLineHistory(); return true;
      // `cosa è cambiato in questo file da ieri`: Bennu's own record of the file
      case 'local-history': return runPalette('history');
      // `confronta questo file con develop`: the saved file against its version there
      case 'git-compare-branch': {
        const file = projectStore.activeFilePath;
        if (!file) {
          toastStore.show('Bennu: open the file to compare first', 'info');
          return true;
        }
        bennuGitHistoryStore.showCompare(file, arg);
        return true;
      }
      // git in words (`crea il branch …`, `passa al branch …`, `stash`, `cherry-pick …`): confirmed before it runs
      case 'git-create-branch':
      case 'git-checkout':
      case 'git-stash':
      case 'git-cherry-pick':
        bennuGitWordsStore.ask({ id, args: JSON.parse(arg) });
        return true;
      // `rinomina OrderService in OrdineService`: there, unless the caret is already on it
      case 'rename-symbol': {
        const [from, to] = arg.split('\u0001');
        void atSymbol('rename', from, () => editor?.openRename(to));
        return true;
      }
      case 'goto': editor?.gotoLine(parseInt(arg, 10)); return true;
      case 'gotoclass': bennuUiStore.openNav('class', arg); return true;
      case 'gotosymbol': bennuUiStore.openNav('symbol', arg); return true;
      case 'find': editor?.openSearch(arg); return true;
      case 'findproj': bennuUiStore.openFind(arg); return true;
      case 'ssr':
        bennuSsrStore.setReplacing(false);
        bennuSsrStore.setQuery(arg);
        bennuUiStore.openSsr();
        return true;
      // `String note` or `note`, then what the callers pass: the dialog opens filled in
      case 'add-parameter': {
        const [param, value] = arg.split('\u0001');
        const parts = param.trim().split(/\s+/).filter(Boolean);
        const name = parts.pop();
        editor?.openAddParameter({ type: parts.length > 0 ? parts.join(' ') : undefined, name, value });
        return true;
      }
      case 'extract-interface': editor?.openExtractInterface(); return true;
      // the interface's fields turned into its getters: the Alt+Enter intention, run at the caret
      case 'interface-getters':
        void editor?.runIntention(
          arg === 'default' ? 'interface-fields-to-default-getters' : 'interface-fields-to-getters',
          'Bennu: il cursore non è in un’interfaccia con dei campi',
        );
        return true;
      // the database's entity generator, on the table the command named (empty: the generator asks)
      case 'entity-from-table':
        if (!picusTools) {
          toastStore.show('Bennu: per generare un’entity serve una connessione Picus al database', 'info');
          return true;
        }
        if (bennuUiStore.rightPanel !== 'picus') bennuUiStore.toggleRight('picus');
        bennuPicusStore.openGenerate(arg);
        return true;
      case 'generate-members': bennuUiStore.openGenerate(arg === 'constructor' ? 'constructor' : 'getters-setters'); return true;
      case 'usages':
      case 'callhierarchy':
      case 'implementations':
      case 'test-class': void atSymbol(id, arg); return true;
      // the commits of a file, or of a method's own lines (`trova i commit dove è stato modificato calcolaTotale`)
      // `{ file, start?, end?, author?, days?, text? }`: a file's commits, a method's lines', one author's, the last
      // days', or the commits that added a name
      case 'git-history-file':
      case 'git-history-lines':
      case 'git-pickaxe': {
        const a = JSON.parse(arg) as { file: string; start?: number; end?: number; author?: string | null; days?: number | null; text?: string };
        const filter = { author: a.author ?? undefined, days: a.days ?? undefined };
        if (id === 'git-pickaxe') bennuGitHistoryStore.showSearch(a.file, a.text ?? '', filter);
        else if (id === 'git-history-lines' && a.start && a.end) bennuGitHistoryStore.showSelection(a.file, a.start, a.end, filter);
        else bennuGitHistoryStore.showFile(a.file, filter);
        return true;
      }
      // a change to many declarations (`aggiungi @Transactional ai metodi find dei service`): planned, then previewed
      case 'bulk-edit': {
        const root = projectStore.project?.root;
        if (!root) return true;
        const edit = JSON.parse(arg) as BulkEdit;
        void bennuBulkEditStore.open(root, projectStore.activeFilePath ?? '', edit, BULK_EDIT_TITLES[edit.kind] ?? 'Bulk edit');
        return true;
      }
      // `estrai le righe 40-60 in un metodo calcolaSconto`, `sposta il metodo calcola in PrezzoService`
      // `clean install di geneweb-repo`: the goals, on a project of the workspace or a module of the open one
      case 'build-goals': {
        const words = JSON.parse(arg) as BuildGoals;
        const active = projectStore.project?.root;
        const place = resolveBuildPlace(words, {
          active: active ? { root: active, kind: projectStore.kind } : null,
          projects: projectStore.workspaceProjects,
          modules: projectStore.workspaceModules,
        });
        if (!place) {
          toastStore.show(words.target ? `Bennu: no project or module is called “${words.target}”` : 'Bennu: open a project first', 'info');
          return true;
        }
        const label = `${words.goals.join(' ')} · ${place.label}`;
        if (place.tool === 'gradle') {
          // Gradle names a subproject by its path (`:services:api`), which follows its folder unless settings.gradle renames it
          const module = place.module ? `:${place.module.replace(/\//g, ':')}` : '';
          void bennuRunStore.runGradleTasks(place.root, words.goals, { module, skipTests: bennuGradleStore.skipTests, offline: bennuGradleStore.offline, label });
        } else {
          void bennuRunStore.runMavenGoals(place.root, words.goals, { module: place.module, profiles: place.root === active ? bennuMavenStore.activeProfiles : [], skipTests: bennuMavenStore.skipTests, offline: bennuMavenStore.offline, label });
        }
        return true;
      }
      case 'refactor-words': {
        const words = JSON.parse(arg) as RefactorWords;
        if (words.symbol) void atSymbol('gotosymbol', words.symbol, () => void editor?.runRefactorWords(words));
        else void editor?.runRefactorWords(words);
        return true;
      }
      case 'ssr-replace': {
        const [scoped, replacement] = arg.split('\u0001');
        // `… in questo file` / `… in questo package`: the open file, said as the query's `in` clause
        const query = withOpenFile(scoped, projectStore.project?.root ?? '', projectStore.activeFilePath);
        bennuSsrStore.setQuery(query);
        bennuSsrStore.setReplacing(true);
        bennuSsrStore.setReplacement(replacement ?? '');
        bennuUiStore.openSsr();
        return true;
      }
    }
    return false;
  }

  /** Opens the declaration a command named and acts on it there: its usages, its callers, its tests. */
  async function atSymbol(id: string, name: string, then?: () => void) {
    const root = projectStore.project?.root;
    if (!root) return;
    // already on it: act here, without a jump
    if (then && editor?.wordAtCaret() === name.split('.').pop()) {
      then();
      return;
    }
    const wanted = id === 'test-class' && !name.endsWith('Test') ? `${name}Test` : name;
    const simple = wanted.split('.').pop() ?? wanted;
    const hits = await lspWorkspaceSymbols(root, simple).catch(() => []);
    const hit = hits.find((s) => s.name === simple) ?? hits[0];
    if (!hit) {
      toastStore.show(`Bennu: ${simple} non è nel progetto`, 'info');
      return;
    }
    await projectStore.openFile(hit.file);
    bennuUiStore.requestGoto(hit.line, hit.col);
    // the editor puts the caret on the name before it can act on it
    setTimeout(() => {
      if (then) then();
      else if (id === 'usages') void editor?.findUsages();
      else if (id === 'callhierarchy') editor?.showCallHierarchy();
      else if (id === 'implementations') void editor?.goToImplementation();
      else runPalette('test-caret');
    }, 250);
  }

  bennuCommandsStore.bindRunner((id, arg) => {
    if (id.startsWith('docs:')) {
      // a page by its id, or — from a docs index that does not know the id — by its title
      const key = id.slice(5);
      // one of Arbor's own pages, shared by every window: Arbor's documentation, on that topic
      if (key.startsWith('arbor:') || key.startsWith('Arbor › ')) {
        arborDocsTopic = key.startsWith('arbor:') ? key.slice(6) : 'getting-started';
        return true;
      }
      const page = docPages().find((p) => p.id === key || p.label.toLowerCase() === key.toLowerCase());
      bennuUiStore.openDocs(page?.id ?? key);
      return true;
    }
    // an empty argument is still one (`genera entity da una tabella`: the generator opens on no table)
    if (arg !== undefined && runWithArg(id, arg)) return true;
    return runPalette(id);
  });

  // ── Window-level keybindings ─────────────────────────────────────────────────
  // ── project switcher (Ctrl+Tab, Alt+Tab-style) ──────────────────────────────────
  //
  // Ctrl+Tab (`switch_project`) opens the overlay on the previous project, more Tab presses walk it, and RELEASING
  // Ctrl commits — so toggling between two projects is one chord. Handled before every other key
  // while open, because the overlay owns the keyboard for as long as Ctrl is held.
  let gotoProjectOpen = $state(false);

  function pickProject(entry: SwitcherEntry) {
    projectSwitcherStore.cancel();
    // Across workspaces: `switchToProject` changes workspace first when the project is in another.
    void workspacesStore.switchToProject(entry.workspaceId, entry.root);
  }
  function openProjectSwitcher(dir: 1 | -1) {
    // Only projects that are loaded — the one on screen, ones you have been in this session, or
    // ones the backend holds an index / language server for — in any workspace. A workspace member
    // that was merely restored in the background would have to start up first, and a project in a
    // workspace you have not opened is not loaded at all: both are for "Go to project…"
    // (Ctrl+Shift+D), which searches.
    const live = workspacesStore.allProjects().filter((p) => projectSwitcherStore.isOpen(p));
    if (!projectSwitcherStore.begin(live, dir)) {
      toastStore.show('Only one project is open — use "Go to project…" to find any other', 'info');
    }
    // Ask again for next time (an index may have finished since); never waits for the answer.
    refreshLoadedProjects();
  }

  /** Keep the switcher's idea of "loaded" current without ever making the overlay wait for it. */
  function refreshLoadedProjects() {
    void loadedProjects().then((roots) => projectSwitcherStore.setLoaded(roots)).catch(() => {});
  }
  /** @returns true when the key was consumed by the switcher. */
  function handleSwitcherKey(e: KeyboardEvent): boolean {
    // The console's clean view, from wherever focus is.
    if (matchesBinding(e, keybindingsStore.getBinding('console_clean_view'))) {
      e.preventDefault();
      bennuLogViewStore.setClean(!bennuLogViewStore.settings.clean);
      return true;
    }
    // Play / stop the open `.merula` file, from wherever focus is.
    if (isMerulaPath(projectStore.activeFilePath) && matchesBinding(e, keybindingsStore.getBinding('merula_play_toggle'))) {
      e.preventDefault();
      triggerMerulaToggle();
      return true;
    }
    // The Regex Tester, from wherever focus is (the editor included — it opens off the literal under the caret).
    if (matchesBinding(e, keybindingsStore.getBinding('regex_tester'))) {
      e.preventDefault();
      editor?.openRegexTester();
      return true;
    }
    // "Go to project…" — a modal with its own input, so it opens from here and not mid-switch.
    if (!projectSwitcherStore.open && matchesBinding(e, keybindingsStore.getBinding('goto_project'))) {
      e.preventDefault();
      gotoProjectOpen = true;
      return true;
    }
    const forward = matchesBinding(e, keybindingsStore.getBinding('switch_project'));
    const backward = matchesBinding(e, keybindingsStore.getBinding('switch_project_prev'));
    if (forward || backward) {
      const dir = forward ? 1 : -1;
      e.preventDefault();
      if (projectSwitcherStore.open) projectSwitcherStore.step(dir);
      else if (projectStore.project) openProjectSwitcher(dir);
      return true;
    }
    if (!projectSwitcherStore.open) return false;
    e.preventDefault();
    if (e.key === 'Escape') projectSwitcherStore.cancel();
    else if (e.key === 'ArrowDown' || e.key === 'ArrowRight') projectSwitcherStore.step(1);
    else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') projectSwitcherStore.step(-1);
    else if (e.key === 'Enter') { const picked = projectSwitcherStore.commit(); if (picked) pickProject(picked); }
    return true;
  }
  function onKeyUp(e: KeyboardEvent) {
    if (!projectSwitcherStore.open) return;
    // Releasing the chord's modifier commits — whichever one the (possibly rebound) binding holds.
    const b = keybindingsStore.getBinding('switch_project');
    const released = (b.ctrl && (e.key === 'Control' || e.key === 'Meta')) || (b.alt && e.key === 'Alt');
    if (!released) return;
    const entry = projectSwitcherStore.commit();
    if (entry) pickProject(entry);
  }

  // Which projects are loaded changes when an index finishes and when you switch; refresh then,
  // after the paint, so the next Ctrl+Tab already knows.
  $effect(() => {
    void projectStore.project?.root;
    void bennuIndexStore.indexing;
    return afterPaint(refreshLoadedProjects, 500);
  });

  // Keep the most-recently-used order current, and play the swap animation on a real switch.
  let swapping = $state(false);
  let lastRoot: string | null = null;
  $effect(() => {
    const root = projectStore.project?.root ?? null;
    // Tracked on purpose: the same folder in two workspaces is two places to come back to.
    const workspaceId = workspacesStore.activeId;
    // `untrack`: these write state of their own, and an effect that reads what it writes loops.
    untrack(() => {
      if (root) projectSwitcherStore.touch(workspaceId, root);
      if (root && lastRoot && root !== lastRoot) {
        swapping = false;
        requestAnimationFrame(() => (swapping = true));
      }
      lastRoot = root;
    });
  });

  // In distraction-free mode the rails are away, but resting the pointer on a window edge brings that
  // side's rail back (the same peek Corvus's "hidden" bar position uses). Picking a tool from it
  // opens its window and ends the mode — see the effect below.
  const edgePeek = createEdgePeek();
  $effect(() => { if (!bennuUiStore.zen) edgePeek.reset(); });

  // A tool window opening while the mode is on means the rail was used (or a build wanted its output
  // seen): the mode steps aside rather than hiding what was just asked for.
  let seenPanels = { left: bennuUiStore.leftPanel, right: bennuUiStore.rightPanel, bottom: bennuUiStore.bottomPanel };
  $effect(() => {
    const now = { left: bennuUiStore.leftPanel, right: bennuUiStore.rightPanel, bottom: bennuUiStore.bottomPanel };
    untrack(() => {
      const opened = (now.left && now.left !== seenPanels.left)
        || (now.right && now.right !== seenPanels.right)
        || (now.bottom && now.bottom !== seenPanels.bottom);
      seenPanels = now;
      if (opened && bennuUiStore.zen) bennuUiStore.setZen(false);
    });
  });

  function toggleZenMode() {
    bennuUiStore.toggleZen();
    if (bennuUiStore.zen) toastStore.show('Distraction-free mode — Alt+Z to leave; the pointer on a side edge brings the rail back', 'info');
    else editor?.focusEditor();
  }

  function onKeyDown(e: KeyboardEvent) {
    // In the tabbed container this shell stays mounted (and subscribed) while
    // its tab is in the background — ignore keys unless we're the tab on
    // screen. No-op in a standalone Bennu window.
    if (!surfaceStore.hasFocus('bennu')) return;
    if (handleSwitcherKey(e)) return;
    const mod = e.ctrlKey || e.metaKey;
    if (mod && isKey(e, 'k')) { e.preventDefault(); bennuUiStore.togglePalette(); return; }
    // The keyboard-inputs overlay, on the same binding as everywhere else. Handled BEFORE the
    // palette guard — like the shell does — because the moment you want it is the moment
    // something else is in the way: it is how you find out whether a chord reaches the window at
    // all, and a chord that does not arrive is indistinguishable from a feature that ignores it.
    if (matchesBinding(e, keybindingsStore.getBinding('toggle_keystrokes'))) {
      e.preventDefault();
      keystrokesStore.toggle();
      return;
    }
    if (bennuUiStore.paletteOpen) return; // the palette owns the keyboard while open

    // Plugin Logs — the same rebindable action as in Corvus (default Alt+Shift+L). Bennu reads its
    // chords by hand, so a binding registered only in Corvus's shell never reached this window.
    if (matchesBinding(e, keybindingsStore.getBinding('plugin_logs'))) {
      e.preventDefault();
      bennuUiStore.togglePluginLogs();
      return;
    }

    // F1 toggles docs from anywhere; Docs/Settings/Find modals own Esc themselves.
    if (e.key === 'F1') { e.preventDefault(); bennuUiStore.toggleDocs(); return; }
    // Distraction-free mode (Z for Zen): the editor alone. Same chord in and out, and the way out
    // is also said once on entering, since a window with no chrome gives nothing to click.
    if (e.altKey && !mod && !e.shiftKey && isKey(e, 'z')) { e.preventDefault(); toggleZenMode(); return; }
    if (mod && e.key === ',' && !e.shiftKey) { e.preventDefault(); bennuUiStore.openSettings(); return; }
    // The project's own settings, one modifier away from yours: the two dialogs answer "how do I
    // work" and "what is this project", and which one you want is never in doubt once you know
    // both are on the same key.
    if (mod && e.shiftKey && e.key === '<') { e.preventDefault(); bennuUiStore.openProjectConfig(); return; }
    if (mod && e.shiftKey && e.key === ',') { e.preventDefault(); bennuUiStore.openProjectConfig(); return; }

    // The Go-to navigator. One overlay over classes / files / symbols — the shortcut only
    // decides which tab it lands on, and Tab moves between them without reopening.
    // Ctrl+Shift+Y for symbols because IntelliJ's Ctrl+Alt+Shift+N is off-limits here:
    // Ctrl+Alt+<letter> is dropped by Chromium on IT/DE/FR/ES keyboards (AltGr).
    if (mod && e.shiftKey && !e.altKey && isKey(e, 'y')) {
      if (!projectStore.project) return;
      e.preventDefault();
      bennuUiStore.openNav('symbol', editor?.getSelectedText() ?? '');
      return;
    }
    // Expand / shrink the selection by one syntactic step, on the server's own idea of structure.
    // Alt+Shift+arrow matches VS Code; IntelliJ's Ctrl+W is not available here, because a WebView
    // may take it as "close the window" and losing the window is not a selection gesture.
    if (e.altKey && e.shiftKey && !mod && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
      if (!supportsCodeNav(projectStore.activeFilePath)) return;
      e.preventDefault();
      void (e.key === 'ArrowRight' ? editor?.expandSelection() : editor?.shrinkSelection());
      return;
    }
    if (mod && !e.altKey && isKey(e, 'n')) {
      if (!projectStore.project) return;
      e.preventDefault();
      // Seed the navigator from the editor selection (IntelliJ) — a highlighted word.
      bennuUiStore.openNav(e.shiftKey ? 'file' : 'class', editor?.getSelectedText() ?? '');
      return;
    }

    // Save the active file (Ctrl/Cmd+S).
    if (mod && !e.shiftKey && !e.altKey && isKey(e, 's')) {
      if (!projectStore.activeFilePath) return;
      e.preventDefault(); saveActive(); return;
    }
    // Rename (Shift+F6) — refactor the symbol under the caret with a preview.
    if (e.shiftKey && !mod && !e.altKey && e.key === 'F6') {
      if (!supportsCodeNav(projectStore.activeFilePath)) return;
      e.preventDefault(); editor?.openRename(); return;
    }
    // Add parameter (Ctrl+F6) — IntelliJ's Change Signature key; the method under the caret, with a preview.
    if (mod && !e.shiftKey && !e.altKey && e.key === 'F6') {
      if (!isJavaFile(projectStore.activeFilePath)) return;
      e.preventDefault(); editor?.openAddParameter(); return;
    }
    // Safe delete (Alt+Delete) — IntelliJ's own. Never deletes on the keystroke: it opens the
    // dialog, which either confirms or shows what is in the way.
    if (e.altKey && !mod && !e.shiftKey && e.key === 'Delete') {
      if (!isJavaFile(projectStore.activeFilePath)) return;
      e.preventDefault(); void openSafeDelete(); return;
    }

    // Build (Ctrl+F9) / Run (Shift+F10) — IntelliJ. Project-scoped; no-op while busy.
    if (mod && !e.shiftKey && !e.altKey && e.key === 'F9') {
      if (!projectStore.project || bennuRunStore.active) return;
      e.preventDefault(); triggerBuild(); return;
    }
    if (!mod && e.shiftKey && !e.altKey && e.key === 'F10' && isMerulaPath(projectStore.activeFilePath)) {
      // On a `.merula` file Run means play it.
      e.preventDefault(); triggerMerulaToggle(); return;
    }
    if (!mod && e.shiftKey && !e.altKey && e.key === 'F10') {
      // Run launches a run configuration — a Java main class. A Cargo project has none.
      if (!projectStore.project || !javaTools || bennuRunStore.active) return;
      e.preventDefault(); triggerRun(); return;
    }

    /*
     * The debugger, on IntelliJ's keys.
     *
     * F9 is two verbs one modifier apart, and deliberately so: Ctrl+F9 builds, plain F9
     * resumes. They can never be ambiguous because resume only exists while the program is
     * stopped, and the build guard above already took Ctrl+F9.
     */
    if (!mod && e.shiftKey && !e.altKey && e.key === 'F11') {
      if (!projectStore.project) return;
      e.preventDefault(); triggerProfile(); return;
    }
    if (!mod && e.shiftKey && !e.altKey && e.key === 'F9') {
      if (!projectStore.project || !javaTools || bennuRunStore.active) return;
      e.preventDefault(); triggerDebug(); return;
    }
    if (!mod && !e.shiftKey && !e.altKey && e.key === 'F9' && bennuDebugStore.paused) {
      e.preventDefault(); void bennuDebugStore.resume(); return;
    }
    // Ctrl+Shift+F8 — the breakpoint list, IntelliJ's key. Before the step handlers, which
    // also claim F8 but never with Ctrl.
    if (mod && e.shiftKey && !e.altKey && e.key === 'F8') {
      if (!javaTools || !projectStore.project) return;
      e.preventDefault(); bennuUiStore.openBreakpoints(); return;
    }
    if (!mod && !e.altKey && e.key === 'F8' && bennuDebugStore.paused) {
      e.preventDefault(); void bennuDebugStore.step(e.shiftKey ? 'out' : 'over'); return;
    }
    if (!mod && !e.shiftKey && !e.altKey && e.key === 'F7' && bennuDebugStore.paused) {
      e.preventDefault(); void bennuDebugStore.step('into'); return;
    }
    // Ctrl+F8 works whether or not anything is running: a breakpoint is a property of the
    // project, and setting one before you launch is the ordinary case.
    if (mod && !e.shiftKey && !e.altKey && e.key === 'F8') {
      if (!javaTools || !supportsCodeNav(projectStore.activeFilePath)) return;
      e.preventDefault(); toggleBreakpointAtCaret(); return;
    }
    /*
     * Ctrl+Shift+F10 — IntelliJ's "run the thing in front of me". Which thing depends on
     * what is open, and the two readings are disjoint: on a JSP it deploys the page, on a
     * Java file that declares tests it runs the test at the caret. Anywhere else the key
     * stays silent rather than picking one of the two at random.
     */
    if (mod && e.shiftKey && !e.altKey && e.key === 'F10') {
      if (!projectStore.project) return;
      if (javaTools && isJspFile(projectStore.activeFilePath)) {
        e.preventDefault(); void deployToTomcat(false); return;
      }
      if (activeFileHasTests && !activeTestStore().running && !bennuRunStore.active) {
        e.preventDefault(); void triggerRunTestAtCaret(); return;
      }
      // A Cargo project has no deploy to fall back on: the key means the test at the caret, and
      // on a file with none it stays silent rather than doing something else.
      if (!javaTools) return;
      // A Java file with no tests: keep the historical behaviour (deploy) so the key still
      // does its old job everywhere it used to.
      e.preventDefault(); void deployToTomcat(false); return;
    }
    // Rerun the last test run (Ctrl+F5) / run them all (Ctrl+Shift+F5) — IntelliJ's Rerun.
    if (mod && !e.altKey && e.key === 'F5') {
      if (!projectStore.project || activeTestStore().running || bennuRunStore.active) return;
      e.preventDefault();
      if (e.shiftKey) triggerRunAllTests();
      else void activeTestStore().rerun();
      return;
    }

    /*
     * The hierarchies. IntelliJ's Ctrl+H for the type hierarchy, and Ctrl+Shift+H for the call
     * hierarchy rather than its Ctrl+Alt+H — Ctrl+Alt+<letter> is dropped by Chromium on IT/DE/FR/ES
     * layouts to preserve AltGr, so that binding would never fire here.
     *
     * Both engines answer: a `.java` buffer over the whole-project reference index (the same one
     * find-usages reads), everything else over its language server.
     */
    if (mod && !e.altKey && isKey(e, 'h')) {
      const path = projectStore.activeFilePath;
      if (!isLspFile(path) && !isJavaFile(path)) return;
      e.preventDefault();
      if (e.shiftKey) editor?.showCallHierarchy();
      else editor?.showTypeHierarchy();
      return;
    }

    // Find in project (Ctrl+Shift+F) — a modal, replacing the old Search rail.
    if (mod && e.shiftKey && e.key === 'F3') {
      if (!bennuSettingsStore.showChangeMarkers) return;
      e.preventDefault(); editor?.gotoChange(-1); return;
    }
    if (mod && e.shiftKey && isKey(e, 'f')) { e.preventDefault(); bennuUiStore.openFind(editor?.getSelectedText() ?? ''); return; }

    // Structural search (Ctrl+Shift+M) — the shape-aware sibling of the one above. Java-only:
    // it needs a grammar, and on a Cargo project there is none to point it at.
    if (mod && e.shiftKey && !e.altKey && isKey(e, 'm') && javaTools) {
      e.preventDefault(); bennuUiStore.openSsr(); return;
    }

    // New Project wizard (Ctrl+Shift+P) — available with or without a project open.
    if (mod && e.shiftKey && !e.altKey && isKey(e, 'p')) { e.preventDefault(); bennuUiStore.openNewProject(); return; }

    // Workspace manager (Ctrl+Shift+W) — create / switch / manage named workspaces.
    if (mod && e.shiftKey && !e.altKey && isKey(e, 'w')) { e.preventDefault(); bennuUiStore.openWorkspaceManager(); return; }

    // Local history of the open file (Alt+Shift+H). Not Ctrl+Alt+<letter>, which Chromium
    // drops on IT/DE/FR/ES layouts to preserve AltGr — so IntelliJ's own binding is out.
    // Alt+Shift+F7 — usages of the component this file IS. Beside Alt+F7 because it is the same
    // question about the one subject Alt+F7 cannot reach: a `.svelte` file has no declaration
    // inside it to put a caret on.
    if (e.altKey && e.shiftKey && !mod && e.key === 'F7') {
      if (!(projectStore.activeFilePath ?? '').toLowerCase().endsWith('.svelte')) return;
      e.preventDefault();
      void editor?.findComponentUsages();
      return;
    }
    // DTO Lab (Alt+Shift+J) — the class at the caret, tried out. Anywhere but a Java file there is no
    // class to be at, so the key just toggles the panel.
    if (e.altKey && e.shiftKey && !mod && isKey(e, 'j')) {
      if (!dtoLabTools) return;
      e.preventDefault();
      if (projectStore.activeFilePath?.toLowerCase().endsWith('.java')) bennuDtoLabStore.openAtCaret();
      else bennuUiStore.toggleBottom('dtolab');
      return;
    }
    if (e.altKey && e.shiftKey && !mod && isKey(e, 'h')) {
      const root = projectStore.project?.root;
      const file = projectStore.activeFilePath;
      if (!root || !file) return;
      e.preventDefault();
      bennuHistoryStore.show(root, file);
      return;
    }

    // Bevy components (Alt+Shift+B) — the ECS catalog, which on a Bevy project is the thing you
    // read code beside. Same shape as the Spring beans door below: silent when the project has
    // no declarations, because there would be no panel to open.
    if (e.altKey && e.shiftKey && !mod && isKey(e, 'b')) {
      if (!catalogIds.includes('bevycomponents')) return;
      e.preventDefault(); bennuUiStore.toggleBottom('bevycomponents'); return;
    }

    // Profiler (Ctrl+Shift+F9) — toggles the tool window; opening it also refreshes what the machine
    // can profile with and the recordings list.
    if (mod && e.shiftKey && !e.altKey && e.key === 'F9') {
      if (!profilerTools) return;
      e.preventDefault();
      if (bennuUiStore.bottomPanel === 'profiler') bennuUiStore.closeBottom(); else void bennuProfilerStore.open();
      return;
    }

    // Live (Ctrl+Shift+F11) — toggles the tool window of running services, recipes, scenarios and the timeline.
    // Not Ctrl+Shift+L: the editor owns that one (select every occurrence).
    if (mod && e.shiftKey && !e.altKey && e.key === 'F11') {
      if (!liveTools) return;
      e.preventDefault(); bennuUiStore.toggleBottom('live'); return;
    }

    // Bevy Remote inspector (Ctrl+Shift+A, "attach") — silent on a project that is not a Bevy one.
    if (mod && e.shiftKey && !e.altKey && isKey(e, 'a')) {
      if (!bevyTools) return;
      e.preventDefault(); bennuUiStore.toggleRight('bevy'); return;
    }

    // Spring beans (Ctrl+Shift+F12) — the framework catalog with a keyboard door, since it
    // is the one you reach for while reading code. Its siblings (Endpoints, Config) stay
    // palette-only. Silent on a project that declares none: no panel to open.
    if (mod && e.shiftKey && !e.altKey && e.key === 'F12') {
      if (!catalogIds.includes('beans')) return;
      e.preventDefault(); bennuUiStore.toggleBottom('beans'); return;
    }

    // File Structure popup (Ctrl+F12, IntelliJ) — a searchable quick-outline of the
    // active file (methods/fields for Java, element names for XML/JSP/HTML).
    if (mod && !e.shiftKey && !e.altKey && e.key === 'F12') {
      if (!supportsCodeNav(projectStore.activeFilePath)) return;
      e.preventDefault(); bennuUiStore.openFileStructure(); return;
    }

    // Terminal (Alt+F12, IntelliJ). Alt+digit tool toggles. Alt+Enter intentions,
    // Alt+Insert generate — both IntelliJ-consistent, editor-scoped (no-op with no
    // file open, guarded inside the editor's imperative methods).
    // Navigation history — IntelliJ's Ctrl+Alt+←/→ (back / forward through recent jumps).
    if (e.ctrlKey && e.altKey && !e.shiftKey) {
      if (e.key === 'ArrowLeft')  { e.preventDefault(); editor?.navBack(); return; }
      if (e.key === 'ArrowRight') { e.preventDefault(); editor?.navForward(); return; }
    }
    // The other two halves of the same history, both IntelliJ's own bindings: back to where you
    // were TYPING (a different question from where you were reading), and the whole list of
    // recent places, which is what you reach for instead of pressing Back five times.
    if (e.ctrlKey && e.shiftKey && !e.altKey) {
      if (e.key === 'Backspace') { e.preventDefault(); editor?.navLastEdit(); return; }
      if (e.key === 'E' || e.key === 'e') { e.preventDefault(); recentLocationsOpen = true; return; }
    }

    // Format with whichever engine knows the file: its language server (rustfmt for Rust), or
    // Bennu's own formatter for Java. Alt+Shift+F rather than IntelliJ's Ctrl+Alt+L: Chromium
    // drops Ctrl+Alt+<letter> on IT/DE/FR/ES layouts to preserve AltGr, so that binding would
    // never fire on this machine.
    //
    // ⚠️ The Java half of the guard is load-bearing: `isLspFile` is false for a `.java` — Bennu
    // *is* that engine and runs no server for it — so gating on it alone left the one language
    // the product exists for reachable only from the palette.
    //
    // Every letter and digit below is matched with `isKey` rather than against `e.key`, and that is
    // load-bearing for exactly these Alt chords: macOS composes Option+<key> into another character
    // (Option+Shift+F is `Ï`, Option+Shift+M is `Â`, Option+1 is `¡`), so comparing the character
    // silently unbinds the whole Alt family on a Mac.
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && isKey(e, 'f')) {
      const path = projectStore.activeFilePath;
      if (!isLspFile(path) && !isJavaFile(path) && !isPatinaPath(path)) return;
      e.preventDefault(); void editor?.formatDocument(); return;
    }

    // The module graph — who depends on whom inside the project. Alt+Shift+D ("dependency diagram")
    // rather than the obvious Ctrl+Shift+G: that one is `switch_window`, bound in EVERY window, and
    // taking it here would break escaping the window from inside Bennu. A dialog, so the chord only
    // has to open it — Esc closes it like every other one.
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && isKey(e, 'd')) {
      if (!projectStore.project) return;
      e.preventDefault(); bennuUiStore.openModuleGraph(); return;
    }

    // The i18n panel — the translation under the caret, rendered. Alt+Shift+I, in the same safe
    // family as the two above, and gated on the file: on anything but a translation bundle the panel
    // has nothing to say, and opening an empty one is worse than the key doing nothing.
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && isKey(e, 'i')) {
      if (!isI18nBundle(projectStore.activeFilePath)) return;
      e.preventDefault(); bennuUiStore.toggleRight('i18n'); return;
    }

    // Changes panel. Alt+Shift+C, in the same safe family as the chords around it; only inside a
    // repository, like its rail button.
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && isKey(e, 'c')) {
      if (!bennuGitStatusStore.inRepo) return;
      e.preventDefault(); bennuUiStore.toggleBottom('changes'); return;
    }

    // Download whatever this project's dependencies need. Alt+Shift+U ("update"), in the same safe
    // family as the chords above — and NOT the mnemonic Alt+Shift+M, which is the macro expansion
    // below. Maven only: on a Cargo project there is nothing for it to do, and a chord that
    // silently does nothing is worse than one that is not bound.
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && isKey(e, 'u')) {
      const r = projectStore.project?.root;
      if (!r || !javaTools) return;
      e.preventDefault(); void downloadDependencies(r).catch(() => undefined); return;
    }

    // The Node window. Alt+Shift+9: Alt+8 is the one build tool of a Java or Rust project, and the
    // Alt+Shift+1..8 chords are Corvus's sidebar sections (never a Ctrl+Alt+letter: it is AltGr).
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && isKey(e, '9')) {
      if (!hasNode) return;
      e.preventDefault(); bennuUiStore.toggleRight('node'); return;
    }

    // Expand the macro at the caret. Alt+Shift+M, in the same safe family as the format binding
    // above and beside Ctrl+Shift+M (structural search) without colliding with it.
    if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && isKey(e, 'm')) {
      if (!isLspFile(projectStore.activeFilePath)) return;
      e.preventDefault(); editor?.expandMacro(); return;
    }

    if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey) {
      if (e.key === 'F12') { e.preventDefault(); bennuUiStore.toggleBottom('terminal'); return; }
      if (e.key === 'F3') {
        if (!bennuSettingsStore.showChangeMarkers) return;
        e.preventDefault(); editor?.gotoChange(1); return;
      }
      if (e.key === 'F7') {
        if (!supportsCodeNav(projectStore.activeFilePath)) return;
        e.preventDefault(); void editor?.findUsages(); return;
      }
      if (isKey(e, '1')) { e.preventDefault(); bennuUiStore.toggleLeft('project'); return; }
      // Endpoints — the one framework catalog with a rail button, so it gets the rail's
      // digit like every other tool there, and only when the rail has it.
      if (isKey(e, '4') && catalogIds.includes('endpoints')) { e.preventDefault(); bennuUiStore.toggleBottom('endpoints'); return; }
      if (isKey(e, '6')) { e.preventDefault(); bennuUiStore.toggleBottom('problems'); return; }
      // Tests (Alt+5) — the CATALOGUE, on the right rail. A test RUN is a tab of the Run
      // console; this is where you go to start one. Java-only, like its rail icon.
      if (isKey(e, '5') && hasProjectTooling) { e.preventDefault(); bennuUiStore.toggleRight('tests'); return; }
      if (isKey(e, '7')) { e.preventDefault(); bennuUiStore.toggleBottom('todos'); return; }
      if (isKey(e, '0')) { e.preventDefault(); bennuUiStore.toggleBottom('build'); return; }
      // Both ecosystems, matching their rail icons: the Dependencies panel answers for a Cargo
      // workspace as well as a Maven reactor, and a cargo command streams into the same console.
      if (isKey(e, 'n') && hasDependencyTooling) { e.preventDefault(); bennuUiStore.toggleLeft('dependencies'); return; }
      // The Run console. A letter and not a digit because IntelliJ's Alt+4 is already Endpoints
      // here, and moving an existing tool's shortcut to make room would cost more than it buys.
      if (isKey(e, 'r')) { e.preventDefault(); bennuUiStore.toggleBottom('run'); return; }
      // The assistant — a letter for the same reason as Run: the digits are taken.
      if (isKey(e, 'a')) { e.preventDefault(); bennuUiStore.toggleRight('assistant'); return; }
      // The Java-only tools. Gated on `javaTools` for the same reason their rail icons and
      // palette entries are: on a Cargo project the shortcut would open a panel that can
      // only be empty, and whose toggle is nowhere on screen to close it again.
      if (javaTools) {
        if (isKey(e, '2')) { e.preventDefault(); bennuUiStore.toggleLeft('structure'); return; }
        // Forms needs pages, not just Java — same gate as its rail icon.
        if (isKey(e, '3') && jspTools) { e.preventDefault(); bennuUiStore.toggleBottom('forms'); return; }
        // Both views read Bennu's own engines, which have nothing to say about a Rust file —
        // see the rail item.
        if (isKey(e, '9')) { e.preventDefault(); bennuUiStore.toggleRight('ast'); return; }
        // Database — only with Picus installed, like its rail icon.
        if (isKey(e, 'd') && picusTools) { e.preventDefault(); bennuUiStore.toggleRight('picus'); return; }
      }
      // The build tool's window — Maven's goals or Cargo's crates, one slot. Outside the Java gate
      // because a Cargo project has one too.
      if (isKey(e, '8') && hasProjectTooling) {
        e.preventDefault();
        bennuUiStore.toggleRight(buildToolKey);
        return;
      }
      /*
       * Intentions. Consumed **whatever the buffer is**, and that is the load-bearing part: with the
       * key left to fall through, the WebView's contenteditable takes Alt+Enter as a line break and
       * the gesture *edits the file* instead of doing nothing. A key that means "what can you do
       * here" must never insert anything.
       *
       * Both engines answer: Bennu's own intentions on a `.java`, a language server's code actions on
       * a file it owns — the same list, because the user's question is not "which engine".
       */
      if (e.key === 'Enter') {
        e.preventDefault();
        const path = projectStore.activeFilePath;
        if (isJavaFile(path) || isLspFile(path) || isPatinaPath(path)) editor?.openIntentions();
        return;
      }
      if (e.key === 'Insert') {
        if (!isJavaFile(projectStore.activeFilePath)) return;
        e.preventDefault(); bennuUiStore.openGenerate(); return;
      }
    }

    if (mod && isKey(e, 'g')) { e.preventDefault(); editor?.openGoto(); return; }
    // Go to definition (Ctrl/Cmd+B, IntelliJ) — resolves the action reference under
    // the caret to its config/class/view. Editor-scoped; no-op with no file open.
    if (mod && !e.shiftKey && isKey(e, 'b')) {
      if (!supportsCodeNav(projectStore.activeFilePath)) return;
      e.preventDefault(); editor?.goToDefinition(); return;
    }
    // Go to implementation (Ctrl+Shift+B) — IntelliJ's Ctrl+Alt+B, moved off the Ctrl+Alt family
    // that AltGr keyboards lose. Subtypes / overrides, or the XML statement of a mapper method.
    if (mod && e.shiftKey && !e.altKey && isKey(e, 'b')) {
      if (!supportsCodeNav(projectStore.activeFilePath)) return;
      e.preventDefault(); void editor?.goToImplementation(); return;
    }
    if (mod && isKey(e, 'f')) { e.preventDefault(); editor?.openSearch(); return; }
    /*
     * Explicit completions — one gesture, spelled per platform.
     *
     * `Ctrl+Space` (IntelliJ's key) and `Ctrl+Shift+Space` where they can be pressed. **On macOS
     * neither can**: the whole Control+Space family is claimed by the system for switching input
     * source, above the application — the keyboard-inputs overlay, a capture-phase listener that
     * draws every key the window receives, draws nothing for them. There is no event to bind.
     * `Cmd+Shift+Space` does arrive, and is the Mac spelling.
     *
     * `Cmd+Space` is deliberately NOT matched: it is Spotlight, and the Shift is the whole of what
     * keeps this gesture out of its way. `e.code` and not `e.key`, so no layout can move it.
     *
     * The editor's own keymap binds the same chords. That is not redundancy: this handler answers
     * wherever focus is (a panel, the tree), the keymap answers inside the buffer.
     */
    const spaceKey = e.code === 'Space' || e.key === ' ';
    const completionChord = !e.altKey && spaceKey
      && (e.ctrlKey ? !e.metaKey : e.metaKey && e.shiftKey);
    if (completionChord) {
      // …but not out of somebody else's text field. The terminal, a search box and a rename input
      // each have their own idea of the chord, and none of them is the buffer. The editor is
      // recognised by its CodeMirror root rather than by "is it editable", because it is editable
      // too — it is a `contenteditable`, which is exactly what this test would otherwise exclude.
      const target = e.target instanceof HTMLElement ? e.target : null;
      const inForeignField = !!target?.closest('input, textarea, [contenteditable="true"]')
        && !target.closest('.cm-editor');
      // the short command's field sits inside the editor but is a field of its own: it answers the chord with its words
      const inShortCommand = !!target?.closest('.cm-sc-field');
      if (inForeignField || inShortCommand) return;
      e.preventDefault(); editor?.requestCompletion(); return;
    }
    // Implement / override methods (IntelliJ's Ctrl+I). Java-only: the picker reads a supertype
    // hierarchy, which is a question only the Java index can answer. `!e.shiftKey` because
    // Ctrl+Shift+I is Corvus's "Initialize repository" and the two windows share a vocabulary.
    if (mod && !e.shiftKey && isKey(e, 'i')) {
      if (!isJavaFile(projectStore.activeFilePath)) return;
      e.preventDefault(); void openOverrides(); return;
    }
    // Optimize imports — Eclipse's Ctrl+Shift+O, not IntelliJ's Ctrl+Alt+O: Ctrl+Alt+<letter> is
    // dropped by Chromium on IT/DE/FR/ES layouts to preserve AltGr, so that binding would never
    // fire. Java-only, because the unused-import judgement behind it is.
    if (mod && e.shiftKey && !e.altKey && isKey(e, 'o')) {
      if (!isJavaFile(projectStore.activeFilePath)) return;
      e.preventDefault(); void editor?.optimizeImportsInBuffer(); return;
    }
    // `!e.shiftKey` because of the binding above: without it, Ctrl+Shift+O opened the project
    // picker as well.
    if (mod && !e.shiftKey && isKey(e, 'o')) {
      e.preventDefault();
      window.dispatchEvent(new CustomEvent('bennu:open-project'));
      return;
    }
  }
</script>

<!-- What a plugin asked for, drawn: a Lucide name, an emoji, or an SVG it registered. The rail
     stays app-agnostic and hands the string back here, which is the side that knows. -->
{#snippet iconFor(name: string, size: number)}
  <PluginIcon {name} {size} />
{/snippet}

<svelte:window onkeydown={onKeyDown} onkeyup={onKeyUp} onblur={() => projectSwitcherStore.cancel()} />

<div class="shell">
  <BennuTitleBar />

  <div class="content-area" class:swap={swapping} onanimationend={() => (swapping = false)}>
    <WorkspaceShell
      showLeftRail={!bennuUiStore.zen || edgePeek.left}
      showRightRail={!bennuUiStore.zen || edgePeek.right}
    >
      {#snippet beforeRails()}
        {#if bennuUiStore.zen}<EdgePeekTriggers onLeft={edgePeek.startLeft} onRight={edgePeek.startRight} />{/if}
      {/snippet}
      {#snippet leftRail()}
        <ActivityBar side="left" ariaLabel="Tool windows" topItems={leftTop} bottomItems={leftBottom} {iconFor} />
      {/snippet}
      {#snippet rightRail()}
        <ActivityBar side="right" ariaLabel="Inspection rail" topItems={rightTop} bottomItems={rightBottom} {iconFor} />
      {/snippet}

      {#snippet panels()}
        {#if showLeft}
          <PanelCard
            orientation="left"
            initialSize={bennuPanelSizes.left}
            minSize={180}
            maxSize={460}
            onResize={bennuPanelSizes.setLeft}
          >
            {#if bennuUiStore.leftPanel === 'project'}<BennuSidebar />
            {:else if bennuUiStore.leftPanel === 'structure'}<BennuStructurePanel />
            {:else if bennuUiStore.leftPanel === 'dependencies'}<BennuDependenciesPanel />
            {:else if leftPluginKey}
              <PluginPanelSurface
                pluginName={leftPluginKey.plugin_name}
                panelId={leftPluginKey.panel_id}
              />
            {/if}
          </PanelCard>
        {/if}

        <div class="main-col" bind:clientWidth={mainColWidth}>
          <div class="card grow">
            <BennuEditorSplit
              bind:first={editorFirst}
              bind:second={editorSecond}
              onGenerate={openGenerateFromIntention}
              onOverride={() => void openOverrides()}
            />
          </div>
          {#if showJobOutput}
            <PanelCard
              orientation="bottom"
              initialSize={bennuPanelSizes.bottom}
              minSize={120}
              maxSize={560}
              onResize={bennuPanelSizes.setBottom}
            >
              <JobOutputPanel />
            </PanelCard>
          {:else if showBottom}
            <PanelCard
              orientation="bottom"
              initialSize={bennuPanelSizes.bottom}
              minSize={120}
              maxSize={560}
              onResize={bennuPanelSizes.setBottom}
            >
              <BennuBottomDock />
            </PanelCard>
          {/if}
        </div>

        {#if showRight}
          <!-- The i18n panel gets a wider default and a higher ceiling than the tool windows beside
               it. Those show lists of names; this one shows a SENTENCE, and at 280px a translation
               wraps into six lines — losing the one thing a preview is for. `{#key}` on the size so
               the card re-reads it when the active panel changes: `initialSize` is, by design, only
               read once. -->
          {#key wideRight}
          <PanelCard
            orientation="right"
            initialSize={bennuPanelSizes.rightFor(wideRight)}
            minSize={wideRight ? 280 : 200}
            maxSize={wideRight ? 760 : 520}
            onResize={(px) => bennuPanelSizes.setRight(px, wideRight)}
            liftWidth={assistantLift}
          >
            {#if bennuUiStore.rightPanel === 'maven'}<BennuMavenPanel />{/if}
            {#if bennuUiStore.rightPanel === 'gradle'}<BennuGradlePanel />{/if}
            {#if bennuUiStore.rightPanel === 'cargo'}<BennuCargoPanel />{/if}
            {#if bennuUiStore.rightPanel === 'node'}<BennuNodePanel />{/if}
            {#if bennuUiStore.rightPanel === 'bevy'}<BennuBevyPanel />{/if}
            <!-- The catalogue is per-ecosystem: a Rust test is identified by crate + target +
                 module + name, which is four levels the Java panel has no columns for. -->
            {#if bennuUiStore.rightPanel === 'tests'}
              {#if testsCargo}<BennuCargoTestsPanel />{:else}<BennuTestsCatalogPanel />{/if}
            {/if}
            {#if bennuUiStore.rightPanel === 'ast'}
              <SyntaxTreePanel
                title="Trees"
                source={bennuAstStore.source}
                tabs={bennuAstStore.views}
                activeTab={bennuAstStore.activeView}
                onTab={(id) => bennuAstStore.setActiveView(id)}
                emptyMessage="Open a file and its trees appear here."
              />
            {/if}
            <!-- Mounted only while shown, like Forms: it is scoped to the caret and re-read on every
                 move, so there is nothing to preserve — and while hidden it would keep asking the
                 backend about a panel nobody is looking at. -->
            {#if bennuUiStore.rightPanel === 'i18n'}<BennuI18nPanel />{/if}
            <!-- Mounted only while shown: it brings Picus's backend up and reads a schema, which is
                 work for someone looking at it. -->
            {#if bennuUiStore.rightPanel === 'picus' && picusTools}<BennuPicusPanel />{/if}
            {#if bennuUiStore.rightPanel === 'http'}<BennuHttpPanel />{/if}
            {#if bennuUiStore.rightPanel === 'assistant'}<BennuAssistantPanel />{/if}
            <!-- A plugin's own view, mounted with the FULL form renderer — so an `embed`
                 viewport, a split layout and live parameter fields all work here exactly as
                 they do in a modal, minus the modal. -->
            {#if activePluginView}
              {@const v = activePluginView}
              <PluginViewPanel
                pluginName={v.plugin_name}
                viewId={v.id}
                label={v.label}
                icon={v.icon}
                placement={v.placement}
                onClose={() => bennuUiStore.closeRight()}
              />
            {:else if rightPluginPanel && rightPluginKey}
              <!-- A plugin's own panel — a tree or a form-DSL surface, rendered by the same
                   component Corvus uses, so a package draws the same panel in both. -->
              <PluginPanelSurface
                pluginName={rightPluginKey.plugin_name}
                panelId={rightPluginKey.panel_id}
              />
            {/if}
          </PanelCard>
          {/key}
        {/if}
      {/snippet}
    </WorkspaceShell>
  </div>

  {#if !bennuUiStore.zen}
  <BennuStatusBar>
    {#snippet footerExtra()}
      <!-- Keep the relevant status badges (jobs · notifications); the transfers
           (download/export) badge is dropped — Bennu never registers transfers,
           so without the `transfers` flag it stays hidden. -->
      <VoiceArmedIndicator />
      <FeedbackStatusButtons />
    {/snippet}
  </BennuStatusBar>
  {/if}
</div>

<!-- Voice: the push-to-talk / toggle shortcuts and the voice overlay. Idle until asked. -->
<VoiceHost />

<!-- The keyboard-inputs overlay. Pure presentation: the store owns the capture listener and only
     attaches it while the overlay is on. It lives in every window and not only in Corvus, because
     "did that chord even reach me?" is a question you ask wherever you are. -->
<KeystrokesOverlay />

{#if bennuUiStore.paletteOpen}
  <CommandPaletteShell
    onClose={() => bennuUiStore.closePalette()}
    {iconResolver}
    sections={paletteSections}
    bind:query={paletteQuery}
    placeholder="Type a command…"
  />
{/if}

{#if bennuUiStore.findOpen}
  <BennuFindInFilesModal onClose={() => bennuUiStore.closeFind()} />
{/if}

{#if bennuUiStore.settingsOpen}
  <BennuSettingsModal onClose={() => bennuUiStore.closeSettings()} />
{/if}

<!-- The skills manager opens from the palette, the assistant panel and Settings, so it lives here. -->
<BennuSkillsModal />
{#if bennuImberSchedules.open}
  <ImberSchedulesModal store={bennuImberSchedules} onClose={() => bennuImberSchedules.hide()} />
{/if}
<WatchesHost product="bennu" run={(id, arg) => bennuCommandsStore.run(id, arg)} />
<BennuGitWordsConfirm />
{#if bennuDataAskStore.open}
  <BennuDataModal onClose={() => bennuDataAskStore.close()} />
{/if}
<AssistantContextModal />

{#if bennuUiStore.projectConfigOpen}
  <BennuProjectConfigModal onClose={() => bennuUiStore.closeProjectConfig()} />
{/if}

{#if bennuUiStore.runConfigOpen}
  <BennuRunConfigModal onClose={() => bennuUiStore.closeRunConfig()} />
{/if}

{#if bennuUiStore.breakpointsOpen}
  <BennuBreakpointsModal onClose={() => bennuUiStore.closeBreakpoints()} />
{/if}

{#if bennuUiStore.ssrOpen}
  <BennuSsrModal onClose={() => bennuUiStore.closeSsr()} />
{/if}

{#if bennuUiStore.commandsOpen}
  <BennuCommandsModal onClose={() => bennuUiStore.closeCommands()} />
{/if}

{#if bennuUiStore.newProjectOpen}
  <BennuNewProjectModal onClose={() => bennuUiStore.closeNewProject()} />
{/if}

<!-- Open from the moment the fix is asked for, not from the moment it finishes: on a real project
     the planning phase runs for a while, and that is exactly when the user needs to see something
     — including a way to stop it. -->
{#if bennuNamingStore.fixOpen}
  <BennuNamingFixModal onClose={() => bennuNamingStore.dismissFix()} />
{/if}

{#if bennuUiStore.navOpen}
  <BennuGotoModal onClose={() => bennuUiStore.closeNav()} />
{/if}

<BennuProjectSwitcher onPick={pickProject} />

{#if gotoProjectOpen}
  <BennuProjectGotoModal onClose={() => (gotoProjectOpen = false)} />
{/if}

{#if bennuUiStore.learnedOpen}
  <BennuLearnedModal onClose={() => bennuUiStore.closeLearned()} />
{/if}

{#if recentLocationsOpen}
  <BennuRecentLocationsModal
    onClose={() => (recentLocationsOpen = false)}
    onPick={(place) => editor?.navToPlace(place)}
  />
{/if}

{#if bennuUiStore.fileStructureOpen}
  <BennuFileStructureModal onClose={() => bennuUiStore.closeFileStructure()} />
{/if}

{#if bennuUiStore.indexInspectorOpen}
  <BennuIndexInspectorModal onClose={() => bennuUiStore.closeIndexInspector()} />
{/if}

<!-- Owns its own visibility: it is opened from three different places (the tree, the
     editor's context menu, the palette) and each of them opens it AT something, so the
     open flag and the subject belong together in the store. -->
<BennuLocalHistoryModal />
<!-- Git's own history of a file or a selection, answered by Corvus. Same ownership as above:
     opened from the editor's menu and the palette, each AT a file, so the store holds both. -->
<BennuGitHistoryModal />

{#if bennuUiStore.vulnerabilitiesOpen}
  <BennuVulnerabilitiesModal onClose={() => bennuUiStore.closeVulnerabilities()} />
{/if}

{#if bennuUiStore.moduleGraphOpen}
  <BennuModuleGraphModal onClose={() => bennuUiStore.closeModuleGraph()} />
{/if}

{#if bennuUiStore.mojibakeScanOpen}
  <BennuMojibakeScanModal onClose={() => bennuUiStore.closeMojibakeScan()} />
{/if}

{#if bennuUiStore.reinterpretOpen}
  <BennuReinterpretModal onClose={() => bennuUiStore.closeReinterpret()} />
{/if}

{#if bennuUiStore.encodingConvert}
  <BennuEncodingConvertModal
    targets={bennuUiStore.encodingConvert.targets}
    onClose={() => bennuUiStore.closeEncodingConvert()} />
{/if}

{#if bennuUiStore.tomcatConfigOpen}
  <BennuTomcatConfigModal onClose={() => bennuUiStore.closeTomcatConfig()} />
{/if}

{#if bennuProfilerStore.thresholdsOpen}
  <ProfilerThresholdsModal onClose={() => bennuProfilerStore.closeThresholds()} />
{/if}

{#if bennuProfilerStore.startOpen}
  <ProfilerStartModal onClose={() => bennuProfilerStore.closeStart()} />
{/if}

<!-- The plugin host's two modal doors. `PluginTools` owns the order they mount in, which is
     load-bearing and easy to get wrong — see its header. The third door, Plugin Logs, is a
     docked panel and lives in `BennuBottomDock`. -->
<PluginTools
  managerOpen={bennuUiStore.pluginsOpen}
  onCloseManager={() => bennuUiStore.closePlugins()}
/>

<!-- Every surface a plugin uses to talk to the user: the form it opens, the file picker it
     asks for, its settings container. Without this a plugin's action fires, the backend
     emits, and nothing happens anywhere. AFTER `PluginTools` — see its header for why the
     order matters. -->
<PluginOverlays />
{#if bennuUiStore.aboutOpen}
  <BennuAboutModal onClose={() => bennuUiStore.closeAbout()} />
{/if}
{#if bennuUiStore.optimizeImportsScope}
  <BennuOptimizeImportsModal
    scope={bennuUiStore.optimizeImportsScope}
    onClose={() => bennuUiStore.closeOptimizeImports()}
  />
{/if}

{#if bennuUiStore.generateOpen}
  <BennuGenerateModal
    mode={bennuUiStore.generateMode}
    onClose={() => bennuUiStore.closeGenerate()}
    onInsert={(text) => { editor?.insertAtCursor(text); editor?.focusEditor(); }}
    onTemplates={() => { bennuUiStore.closeGenerate(); bennuUiStore.openTemplateGenerate('class'); }}
  />
{/if}

{#if bennuUiStore.templateGenerateKind}
  <BennuTemplateGenerateModal
    kind={bennuUiStore.templateGenerateKind}
    caretContext={() => editor?.caretContext() ?? null}
    applyEdits={(edits) => editor?.applyGeneratedEdits(edits)}
    insertSnippet={(offset, text, stops) => editor?.insertGeneratedSnippet(offset, text, stops)}
    onClose={() => { bennuUiStore.closeTemplateGenerate(); editor?.focusEditor(); }}
  />
{/if}

{#if bennuUiStore.newTemplateKind}
  <!-- Created templates open in the editor (the store does it), which takes the focus there. -->
  <BennuNewTemplateModal
    kind={bennuUiStore.newTemplateKind}
    onClose={() => bennuUiStore.closeNewTemplate()}
  />
{/if}

{#if bennuUiStore.configClassOpen}
  <BennuConfigClassModal
    caretContext={() => editor?.caretContext() ?? null}
    selection={() => editor?.selectionBytes() ?? null}
    onClose={() => { bennuUiStore.closeConfigClass(); editor?.focusEditor(); }}
  />
{/if}

{#if safeDeleteOpen}
  <BennuSafeDeleteModal
    plan={safeDeletePlan}
    loading={safeDeleteLoading}
    onConfirm={() => void applySafeDelete()}
    onClose={() => { safeDeleteOpen = false; editor?.focusEditor(); }}
    onOpenUsage={(hit) => {
      safeDeleteOpen = false;
      void projectStore.openFile(hit.file).then(() => bennuUiStore.requestGoto(hit.line));
    }}
  />
{/if}
{#if overrideOpen}
  <BennuOverrideModal
    members={overrideMembers}
    loading={overrideLoading}
    onClose={() => { overrideOpen = false; editor?.focusEditor(); }}
    onGenerate={(sel) => void writeOverrides(sel)}
  />
{/if}

{#if bennuUiStore.codeGeneratorId}
  <GeneratorModals
    id={bennuUiStore.codeGeneratorId}
    host={generatorHost}
    onClose={() => { bennuUiStore.closeCodeGenerator(); editor?.focusEditor(); }}
  />
{/if}

{#if bennuUiStore.jpaGenerateOpen}
  {#if jpaActionSpec(bennuUiStore.jpaGenerateAction)?.form === 'projection'}
    <BennuProjectionModal onClose={() => { bennuUiStore.closeJpaGenerate(); editor?.focusEditor(); }} />
  {:else}
    <BennuJpaGenerateModal
      action={bennuUiStore.jpaGenerateAction}
      onClose={() => { bennuUiStore.closeJpaGenerate(); editor?.focusEditor(); }}
    />
  {/if}
{/if}

{#if bennuUiStore.validationCreatorOpen}
  <BennuValidationModal onClose={() => bennuUiStore.closeValidationCreator()} />
{/if}

{#if projectHealthStore.locating}
  {@const target = projectHealthStore.locating}
  <FileExplorerModal
    mode="folder"
    title={`Locate project ${target.name}`}
    initialPath={target.nearestExisting ?? undefined}
    onConfirm={(dir) => void projectHealthStore.confirmLocate(dir)}
    onCancel={() => projectHealthStore.cancelLocate()}
    onClose={() => projectHealthStore.cancelLocate()}
  />
{/if}

{#if bennuUiStore.workspaceManagerOpen}
  <BennuWorkspaceManagerModal onClose={() => bennuUiStore.closeWorkspaceManager()} />
{/if}

<!-- Mounted by the window rather than by the Cargo panel: it is reachable from the palette, and the
     panel it is launched from need not be open for that. -->
{#if bennuUiStore.cargoAddOpen && cargoRoot}
  <BennuCargoAddModal
    root={cargoRoot}
    onClose={() => bennuUiStore.closeCargoAdd()}
  />
{/if}

<!-- Which module a palette command acts on, when more than one could (see `withModule`). -->
{#if modulePick}
  <BennuModulePicker
    title={modulePick.title}
    modules={modulePick.modules}
    onPick={(m) => { const act = modulePick?.act; modulePick = null; act?.(m); }}
    onClose={() => (modulePick = null)}
  />
{/if}

<!-- Alt+Enter intentions popup. Owns its own visibility via bennuIntentionsStore;
     mounted unconditionally. On close it returns focus to the editor. -->
<BennuIntentionsOverlay onClose={() => editor?.focusEditor()} />

<!-- "This file changed on disk while you had unsaved edits" — the one interruption Bennu
     owes the user, since neither version can be discarded silently. Owns its visibility from
     the project store's conflict set; mounted unconditionally. -->
<BennuExternalChangeModal />

<!-- Alt+F7 find-usages popover — owns its visibility via bennuRefactorStore. -->
<BennuUsagesPopover />

<!-- Which type a member is moving into, when the file the caret is in cannot say. Owns its
     visibility via bennuRefactorStore, like the popover above; the apply goes back through the
     editor, which owns the buffer. -->
{#if bennuRefactorStore.moveReq}
  <BennuMoveTargetPicker
    title={bennuRefactorStore.moveReq.title}
    member={bennuRefactorStore.moveReq.member}
    targets={bennuRefactorStore.moveTargets}
    loading={bennuRefactorStore.moveLoading}
    onPick={(target) => { void editor?.applyMoveTarget(target); }}
    onClose={() => { bennuRefactorStore.closeMove(); editor?.focusEditor(); }}
  />
{/if}

{#if bennuRegexStore.request}
  <BennuRegexModal onClose={() => { bennuRegexStore.close(); editor?.focusEditor(); }} />
{/if}

{#if arborDocsTopic}
  <!-- a page of Arbor's own manual a short command answered with (Git, settings, plugins…) -->
  <ArborDocsPanel onClose={() => { arborDocsTopic = null; editor?.focusEditor(); }} initialSection={arborDocsTopic} />
{/if}

{#if bennuBulkEditStore.edit}
  <BennuBulkEditModal onClose={() => { bennuBulkEditStore.close(); editor?.focusEditor(); }} />
{/if}

{#if bennuRefactorStore.addParameterCtx}
  <BennuAddParameterModal onClose={() => { bennuRefactorStore.closeAddParameter(); editor?.focusEditor(); }} />
{/if}
{#if bennuRefactorStore.extractInterfaceCtx}
  <BennuExtractInterfaceModal
    onApply={(plan) => { void editor?.applyExtractInterface(plan).then(() => editor?.focusEditor()); }}
    onClose={() => { bennuRefactorStore.closeExtractInterface(); editor?.focusEditor(); }}
  />
{/if}
{#if bennuRefactorStore.renameOpen}
  <BennuRenameModal onClose={() => { bennuRefactorStore.closeRename(); editor?.focusEditor(); }} />
{/if}

{#if bennuUiStore.docsOpen}
  {#key bennuUiStore.docsSection}
    <BennuDocsPanel onClose={() => bennuUiStore.closeDocs()} initialSection={bennuUiStore.docsSection ?? undefined} />
  {/key}
{/if}

{#if bennuUiStore.customizeRailsOpen}
  <BennuCustomizeRailsModal {rails} onClose={() => bennuUiStore.closeCustomizeRails()} />
{/if}

{#if bennuOnboardingStore.open}
  <BennuOnboardingModal />
{/if}

<Tooltip />

{#if bennuContextMenuStore.open}
  <ContextMenu
    items={bennuContextMenuStore.items}
    x={bennuContextMenuStore.x}
    y={bennuContextMenuStore.y}
    above={bennuContextMenuStore.above}
    actions={bennuContextMenuStore.actions}
    onSelect={(id) => bennuContextMenuStore.select(id)}
    onClose={() => bennuContextMenuStore.close()}
  />
{/if}

<!-- Feedback surface for the Bennu window: toasts + notifications + progress
     addressed to this window via target="bennu". -->
<FeedbackHost id="bennu" />

<style>

  .shell {
    position: fixed; inset: 0;
    display: flex; flex-direction: column;
    background: var(--bg-base);
    overflow: hidden;
    /* The veil between the title bar and the panels; the title bar centres itself on bar + gap. */
    --chrome-gap: 5px;
  }
  /* A few px of bg-elevated between the titlebar and the tabbed editor pane, so
     the floating panel cards read as detached from the chrome (IntelliJ New UI
     floating look). WorkspaceShell intentionally has no top padding; we add it
     here at the window level, painted with the same `--chrome-fill` veil as the rail/titlebar so it is the "gap". */
  .content-area {
    flex: 1; min-height: 0; display: flex; flex-direction: column; overflow: hidden;
    padding-top: var(--chrome-gap);
    background: var(--chrome-fill);
  }
  /* A project swap: the panels settle in rather than snapping. Opacity + a few px only. */
  .content-area.swap { animation: project-swap var(--anim-dur-base, 160ms) cubic-bezier(0.2, 0, 0, 1); }
  @keyframes project-swap {
    from { opacity: 0.55; transform: translateX(10px); }
    to   { opacity: 1; transform: none; }
  }
  @media (prefers-reduced-motion: reduce) { .content-area.swap { animation: none; } }

  /* The bg-elevated .workspace + inset .panels live in the shared WorkspaceShell;
     this owns only Bennu's arrangement inside the panels snippet. */
  .main-col { display: flex; flex-direction: column; flex: 1; min-width: 0; overflow: hidden; gap: 4px; }
  .card {
    display: flex; flex-shrink: 0;
    min-width: 0; min-height: 0;
    background: var(--bg-base);
    border-radius: var(--radius-lg);
    overflow: hidden;
  }
  .card.grow { flex: 1; }
  .card.grow > :global(*) { flex: 1; min-width: 0; min-height: 0; }
</style>
