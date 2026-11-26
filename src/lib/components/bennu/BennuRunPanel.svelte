<script lang="ts">
  /**
   * Run — everything you started and are now watching: a program, a debug session, a test run.
   *
   * Its own tool window, not a section of Build, because they answer different questions and
   * have different lifetimes: a build log is finished the moment you read it, a program's
   * output is a live thing you watch, type into and stop. They shared one buffer until now,
   * which meant launching an app appended the JVM's output under Maven's and the next build
   * threw both away.
   *
   * ## One panel, not three
   *
   * Debugging is not a different activity from running — it is the same launch with more to look
   * at — so it does not get a rail button and a window of its own to go and find. The panel grows
   * what the moment needs: the transport controls appear on the status row while a session is
   * attached, and the stopped program's frames and variables take the two columns to the left of
   * the transcript while it is standing still. Nothing appears when nothing is being debugged.
   *
   * **Tests joined for the same reason.** A test run is a launch: it has a command, a live
   * transcript, an exit and a Stop button, and it was getting a second copy of all four in a
   * panel next door — which is how the two came to disagree, the console having learnt to
   * interpret and virtualise its output while the test log had not. Now it is a tab in this
   * strip: {@link BennuTestView} takes the body, {@link BennuTestActions} the header, and the
   * console underneath its detail pane is this one.
   *
   * It behaves like the run tabs: it **appears when there is a run** and closes with it. What
   * does not belong here is the *catalogue* of tests the project declares — that is a property
   * of the sources rather than an event, and it lives in its own tool window
   * ({@link BennuTestsCatalogPanel}), which is also where a run starts.
   *
   * There is one test tab rather than one per run because `bennuTestStore` holds one run: its
   * tree, filters and counters are singletons. When it grows a history the strip grows with it
   * and nothing here changes.
   *
   * **Debugging a test lands here too**, which is what putting them in one panel was for: the
   * transport controls appear on the test run's status row and the stopped JVM's frames and
   * variables take the two columns to the left of the tree — the same places, the same widths, the
   * same collapse strips as beside a program's transcript. Nothing about the debugger knows that
   * the run it is looking at is a test.
   *
   * What makes it a console rather than a log view:
   *   • the **command that actually ran** is its first line — the resolved `java`, the VM
   *     args, the class — so it can be pasted into a terminal when the run misbehaves;
   *   • **you can type back**. stdin is a pipe, so a program that asks a question can be
   *     answered here instead of appearing to hang — from a strip at the bottom that is
   *     collapsed until you want it, since most programs never read a line;
   *   • the output is **read, not just printed**: the backend interprets every line
   *     (`arbor-logscan`) into its level, timestamp, thread, logger, exception and stack
   *     frames — and a frame in this project is a link to the line it names;
   *   • **Stop really stops** — the backend kills the process tree, not the handle;
   *   • it ends with an **exit code and a duration**, which is the whole answer to "how did
   *     that go" and is otherwise something you reconstruct from the last line.
   *
   * Presentation only: the buffer, the lifecycle and the process live in
   * {@link bennuRunStore}.
   */
  import { Play, Bug, CornerDownLeft, ChevronDown, Pause, Check, CircleX, Square } from 'lucide-svelte';
  import BottomPanelHeader from '$lib/components/shared/ui/BottomPanelHeader.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import CopyButton from '$lib/components/shared/ui/CopyButton.svelte';
  import Spinner from '$lib/components/shared/ui/Spinner.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import Tabs, { type TabItem } from '$lib/components/shared/ui/Tabs.svelte';
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import BennuConsole from './BennuConsole.svelte';
  import { tooltip } from '$lib/actions/tooltip';
  import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuRunStore, formatMs, type RunTab } from '$lib/stores/bennu/run.svelte';
  import { bennuDebugStore } from '$lib/stores/bennu/debug.svelte';
  import { activeTestStore } from '$lib/stores/bennu/test-runner.svelte';
  import BennuDebugControls from './BennuDebugControls.svelte';
  import AssistantDebugLease from './assistant/AssistantDebugLease.svelte';
  import BennuDebugFrames from './BennuDebugFrames.svelte';
  import BennuDebugValues from './BennuDebugValues.svelte';
  import BennuTestView from './BennuTestView.svelte';
  import BennuTestActions from './BennuTestActions.svelte';
  import BennuTestSummary from './BennuTestSummary.svelte';
  import BennuRunActions from './BennuRunActions.svelte';
  import { testIcon } from './test-icon';
  import ResizablePanel from '$lib/components/shared/ui/ResizablePanel.svelte';
  import { bennuDebugLayout } from './debug-layout.svelte';

  /** The id of the one Tests tab. Not a run id, and it cannot collide with one — a run id is
   *  minted by the backend. */
  const TESTS = 'tests';

  /** The runner for the open project — Maven's or cargo's. One tab either way: it is the same
   *  activity, and the strip has no business knowing which build system produced it. */
  const testStore = $derived(activeTestStore());

  /**
   * Whether there is a test run to show a tab for.
   *
   * The tab is an *event*, like every other tab here: it exists because you ran something. What
   * the project declares is a different question, answered by the Tests tool window, which is
   * always there and is where a run starts.
   */
  const hasTestRun = $derived(testStore.running || testStore.hasResults);

  /**
   * Which tab is showing.
   *
   * `bennuUiStore.runTab` is the explicit choice (the palette, a "run this test"); `null` means
   * "follow the runs", which is what you want after launching a program. A stale id — the tab it
   * named has since been closed, or the test run cleared — falls back the same way rather than
   * showing an empty panel.
   */
  const activeTab = $derived.by(() => {
    const wanted = bennuUiStore.runTab;
    if (wanted === TESTS && hasTestRun) return TESTS;
    if (wanted && wanted !== TESTS && bennuRunStore.tabs.some((t) => t.id === wanted)) return wanted;
    // No explicit choice, or a tab that has gone: follow the runs. With none at all that is the
    // empty string — the strip highlights nothing and the body says how to start one, which is a
    // better answer to "I opened Run" than quietly showing something else.
    return bennuRunStore.activeTabId ?? (hasTestRun ? TESTS : '');
  });
  const onTests = $derived(activeTab === TESTS);

  const lines = $derived(bennuRunStore.runLines);
  /** Whether the run you are LOOKING at is the live one — what the input strip keys off. An old
   *  tab must read as finished even while a newer run is going. */
  const isLive = $derived(bennuRunStore.activeIsLive);
  const stopping = $derived(bennuRunStore.stopping);
  const exitCode = $derived(bennuRunStore.runExitCode);
  const duration = $derived(bennuRunStore.runDurationMs);
  const command = $derived(bennuRunStore.runCommand);

  /**
   * Which project a run came from, short enough for a chip — and **only** in a workspace that has
   * more than one.
   *
   * A run configuration is named after what it launches, so three projects with a `Main` produce
   * three tabs called `Main`, and the strip stops being able to answer the first question you have
   * about it. In a single-project workspace the same chip would be on every tab saying the one
   * thing that is never in doubt, so it is not drawn at all.
   */
  const multiProject = $derived(projectStore.workspaceProjects.length > 1);
  /** The project the test run belongs to — it runs in the active one, which is the only thing a
   *  test run is tied to. */
  const activeRoot = $derived(projectStore.project?.root ?? null);

  function projectOf(root: string): string {
    const found = projectStore.workspaceProjects.find((p) => p.root === root);
    return found?.name ?? (root.split(/[\\/]/).pop() || root);
  }

  /** The chip, or nothing at all outside a multi-project workspace. */
  function projectBadge(root: string | undefined): string | undefined {
    return multiProject && root ? projectOf(root) : undefined;
  }

  /**
   * The tab strip: the test run first when there is one, then one tab per launched program,
   * newest last.
   *
   * A live tab carries a ▷ so a run still going is visible from whichever tab you happen to be
   * reading. Closing the test tab clears the run, which is what closing a run tab does too.
   *
   * The project is on the tab's title whatever the workspace holds — a tooltip costs nothing and
   * answers "which one is this" without having to compare labels — and on a chip only where there
   * is something to tell apart.
   */
  /**
   * What a run tab is doing, in the words the strip shows it in. A debug session outranks the process
   * under it: a program stopped at a breakpoint is "paused", not "running", and one with a debugger
   * attached is "debugging" even before it hits anything — which is the difference between a run and a
   * debug launch that the strip could not tell apart before.
   */
  type RunState = 'starting' | 'running' | 'debugging' | 'paused' | 'ok' | 'bad' | 'stopped';
  function runStateOf(t: RunTab): RunState {
    const dbg = bennuDebugStore.stateOf(t.runId);
    if (dbg === 'paused') return 'paused';
    if (dbg === 'running') return 'debugging';
    if (t.live) return 'running';
    if (!t.finished) return 'starting';
    if (!t.startedAt) return 'bad';
    return t.exitCode === null ? 'stopped' : t.exitCode === 0 ? 'ok' : 'bad';
  }
  /** One look per state: the glyph, its colour, the label's tint where the state is worth noticing, and the words. */
  const STATE_LOOK: Record<RunState, { icon: any; color?: string; label?: string; words: string }> = {
    starting: { icon: Spinner, words: 'Starting' },
    running: { icon: Play, color: 'var(--success)', words: 'Running' },
    debugging: { icon: Bug, color: 'var(--error)', label: 'var(--error)', words: 'Debugging' },
    paused: { icon: Pause, color: 'var(--warning)', label: 'var(--warning)', words: 'Paused at a breakpoint' },
    ok: { icon: Check, color: 'var(--success)', words: 'Finished' },
    bad: { icon: CircleX, color: 'var(--error)', label: 'var(--error)', words: 'Failed' },
    stopped: { icon: Square, words: 'Stopped' },
  };

  const tabItems = $derived<TabItem[]>([
    ...(hasTestRun
      ? [{
          id: TESTS,
          label: testStore.label || 'Tests',
          title: activeRoot ? `The test run — ${projectOf(activeRoot)}` : 'The test run',
          badge: projectBadge(activeRoot ?? undefined),
          closable: true,
          icon: testStore.running ? Play : testIcon(),
          iconColor: 'var(--info)',
          iconSize: 11,
        }]
      : []),
    ...bennuRunStore.tabs.map((t) => {
      const look = STATE_LOOK[runStateOf(t)];
      return {
        id: t.id,
        label: t.label,
        title: [look.words, projectOf(t.spec.root), t.command || t.subject].filter(Boolean).join(' — '),
        badge: projectBadge(t.spec.root),
        closable: true,
        icon: look.icon,
        iconColor: look.color,
        labelColor: look.label,
        iconSize: 11,
      };
    }),
  ]);

  /**
   * Drag-to-reorder, as on the editor's tabs. The strip's positions include the Tests tab when there
   * is one, which is not one of the run store's and stays first; only run tabs move among themselves.
   */
  function reorderTabs(from: number, to: number) {
    const offset = hasTestRun ? 1 : 0;
    if (from < offset || to < offset) return;
    bennuRunStore.moveTab(from - offset, to - offset);
  }

  /** Show a tab. A run tab also becomes the store's active run, so everything keyed off "the
   *  run you are looking at" — the transcript, ⟳, the debugger's columns — follows the strip. */
  function showTab(id: string) {
    bennuUiStore.showRunTab(id);
    if (id !== TESTS) bennuRunStore.showTab(id);
  }

  /**
   * A tab whose program is still going, held while the confirmation is on screen.
   *
   * Named apart from `stopping` above on purpose: that one is the store's "a stop has been asked
   * for and the process has not gone yet", and the status badge reads it. Two different facts, and
   * one name for both would have made the badge answer from this dialog.
   */
  let stopRequest = $state<{ id: string; label: string } | null>(null);

  /**
   * Close a tab — and ask first when there is something running in it.
   *
   * Closing a live tab kills the process, which is right: the tab *is* the program. What was wrong
   * was doing it on a click aimed at an ✕, with a server behind it and nothing said. The question is
   * asked once, names what is going to stop, and is the only thing between the click and the kill.
   */
  function closeTab(id: string) {
    const live = id === TESTS ? testStore.running : bennuRunStore.tabs.find((t) => t.id === id)?.live;
    if (live) {
      stopRequest = { id, label: tabItems.find((t) => t.id === id)?.label ?? 'this run' };
      return;
    }
    discardTab(id);
  }

  function discardTab(id: string) {
    if (id === TESTS) {
      testStore.clear();
      bennuUiStore.showRunTab(null);
      return;
    }
    void bennuRunStore.closeTab(id);
  }

  /**
   * The strip follows whichever run the store says is in front.
   *
   * That is a launch (it opens a tab and makes it active), and it is also a breakpoint firing in a
   * program you were not reading, which brings its tab forward the way the window comes forward.
   *
   * It used to watch for "the first live tab" instead, which was the same thing back when only one
   * program could be running: with a server already going, the tab it found never changed, and
   * launching anything else filled a tab you could not see.
   */
  let followed = '';
  $effect(() => {
    const id = bennuRunStore.activeTabId;
    if (!id || id === followed) return;
    followed = id;
    bennuUiStore.showRunTab(id);
  });

  /** The same, for a test run: starting one brings its tab forward. Edge-detected rather than
   *  keyed on the label, because rerunning the same suite twice is two launches. */
  let testsWereRunning = false;
  $effect(() => {
    const now = testStore.running;
    if (now && !testsWereRunning) bennuUiStore.showRunTab(TESTS);
    testsWereRunning = now;
  });

  /**
   * While the Tests tab is in front, the debugger shows the **test run's** session.
   *
   * A run tab points the store itself, inside `bennuRunStore.focusTab` — the one place that knows
   * which run a tab stands for. The test tab is not one of its tabs, so the pointing has to happen
   * here, and here is also the only place that knows the test tab exists at all.
   *
   * `view` is a no-op when the id has not changed, so this settles after one pass.
   */
  $effect(() => {
    if (onTests) bennuDebugStore.view(testStore.runId);
  });

  /**
   * A test that stops at a breakpoint brings its tab forward — the same rule programs already
   * have, where `bennuRunStore` focuses the tab the paused session belongs to.
   *
   * Edge-detected on the session id rather than on `paused`: stepping pauses again and again, and
   * re-forcing the tab on every step would drag you back from a file you had gone to read.
   */
  let surfaced = '';
  $effect(() => {
    const id = bennuDebugStore.sessionId;
    const testRun = testStore.runId;
    if (!bennuDebugStore.paused || !id || id !== testRun || id === surfaced) return;
    surfaced = id;
    bennuUiStore.showRunTab(TESTS);
  });

  /** A finished run's verdict. `null` while nothing has finished. Keyed off "did it finish"
   *  and not off the exit code, because a killed process has no code of its own. */
  const verdict = $derived.by(() => {
    const tab = bennuRunStore.activeTab;
    if (isLive || !tab?.finished) return null;
    // A tab that never got a start time never became a process — the compile failed, or the
    // spawn did. "Stopped" would be a lie about something that never ran.
    if (!tab.startedAt) return { ok: false, text: 'Did not start' };
    const label =
      exitCode === null ? 'Stopped' : exitCode === 0 ? 'Finished' : `Exited with code ${exitCode}`;
    return {
      ok: exitCode === 0,
      text: label + (duration === null ? '' : ` · ${formatMs(duration)}`),
    };
  });

  // ── the debugger, when this run is one ────────────────────────────────────────
  /**
   * The run behind whichever tab is in front — a program's, or the test run's.
   *
   * The test tab has to be asked separately because it is not one of `bennuRunStore`'s: it stands
   * for the test runner's own run, which has its own id. Reading only the run store here is what
   * left a debugged test with no transport controls and no stack — the session existed, was
   * paused, and had nothing on screen pointed at it.
   */
  const viewedRunId = $derived(
    onTests ? testStore.runId : (bennuRunStore.activeTab?.runId ?? null),
  );
  /** Whether the tab you are LOOKING at is the debugged one. A session belongs to a run, and
   *  its id is that run's — so an old transcript never wears another run's controls. */
  const debugging = $derived(
    bennuDebugStore.live && bennuDebugStore.sessionId === viewedRunId,
  );
  /** Stopped somewhere, with a stack to show. What turns the two columns on. */
  const atBreakpoint = $derived(debugging && bennuDebugStore.paused);

  /**
   * The one phrase on the right of the status row.
   *
   * Debug-aware, because while a session is stopped "Running" is true of the process and
   * useless to the reader: what they need to know is that it is standing still and why.
   */
  const status = $derived.by(() => {
    const stopped = bennuDebugStore.stopped;
    if (atBreakpoint && stopped) {
      // One short word per stop, the full sentence in the tooltip: the pill has a fixed width while
      // debugging (see `.rp-pill[data-fixed]`), so the text has to fit it.
      if (stopped.reason === 'exception') {
        return { kind: 'paused' as const, text: 'Exception', title: `Paused on ${stopped.exception ?? 'an exception'}` };
      }
      return stopped.reason === 'step'
        ? { kind: 'paused' as const, text: 'Stepped', title: 'Stopped after a step' }
        : { kind: 'paused' as const, text: 'Breakpoint', title: 'Paused at a breakpoint' };
    }
    if (isLive) {
      if (stopping) return { kind: 'busy' as const, text: 'Stopping…' };
      // A debugger is attached but the program is going: say so, or a debug launch reads as a plain run.
      return debugging ? { kind: 'debug' as const, text: 'Debugging' } : { kind: 'run' as const, text: 'Running' };
    }
    if (bennuRunStore.building && bennuRunStore.activeTab && !bennuRunStore.runFinished) {
      return { kind: 'busy' as const, text: 'Building…' };
    }
    if (verdict) return { kind: verdict.ok ? ('ok' as const) : ('bad' as const), text: verdict.text };
    // Reached when the compile failed: the program never started, and the last line of the
    // console says why. A spinner here would claim a build is still going.
    return { kind: 'bad' as const, text: 'Did not start' };
  });

  // ── stdin ────────────────────────────────────────────────────────────────────
  /**
   * Collapsed by default, because most programs never read a line: an input box open on
   * every run is permanent chrome for a rare case, and the strip it collapses to is still
   * the thing that tells you the option exists at all.
   *
   * It cannot open itself when the program needs it — from outside, a JVM blocked on
   * `System.in.read()` looks exactly like one that is working — and a bar that appeared and
   * vanished on a guess while you were reading the log would be worse than one that sits
   * still.
   */
  let inputOpen = $state(false);
  let input = $state('');
  let inputEl = $state<HTMLInputElement | null>(null);

  // A new run starts collapsed; within one run it stays open once you have opened it, since
  // a program that asks a question usually asks another.
  let wasLive = false;
  $effect(() => {
    const now = bennuRunStore.activeIsLive;
    if (now && !wasLive) inputOpen = false;
    wasLive = now;
  });

  // Focus on expand — reading `inputEl` here is what makes this re-run once the field is in
  // the DOM, which `queueMicrotask` would be racing.
  $effect(() => {
    if (inputOpen) inputEl?.focus();
  });

  function send() {
    // An empty line is a legitimate answer to a prompt (it means "the default"), so it is
    // sent rather than swallowed.
    void bennuRunStore.sendInput(input);
    input = '';
  }

  function onInputKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      send();
    } else if (e.key === 'Escape') {
      // Back to the strip. Esc is what closes things everywhere else in the app, and this is
      // a thing that opened.
      e.preventDefault();
      inputOpen = false;
    }
  }
</script>

<!-- The stopped program's two columns, in front of whatever the tab's body is — a transcript for a
     program, the test tree for a run of tests. A snippet rather than two copies: the columns
     remember their widths in one store, and a second spelling of them is a second place for a
     collapsed strip to be forgotten. -->
{#snippet debugColumns()}
  <!-- Collapsed leaves a labelled strip rather than nothing: a column dragged to zero is
       indistinguishable from a broken layout, and there is nothing left to grab. -->
  {#if bennuDebugLayout.framesOpen}
    <ResizablePanel
      initialSize={bennuDebugLayout.framesWidth}
      minSize={140}
      maxSize={640}
      onResize={(w) => bennuDebugLayout.setFramesWidth(w)}
    >
      <BennuDebugFrames />
    </ResizablePanel>
  {:else}
    <button class="rp-strip" type="button" onclick={() => bennuDebugLayout.toggleFrames()}>
      Frames
    </button>
  {/if}
  {#if bennuDebugLayout.valuesOpen}
    <ResizablePanel
      initialSize={bennuDebugLayout.valuesWidth}
      minSize={180}
      maxSize={720}
      onResize={(w) => bennuDebugLayout.setValuesWidth(w)}
    >
      <BennuDebugValues />
    </ResizablePanel>
  {:else}
    <button class="rp-strip" type="button" onclick={() => bennuDebugLayout.toggleValues()}>
      Variables
    </button>
  {/if}
{/snippet}

<div class="rp">
  <BottomPanelHeader title="Run" onClose={() => bennuUiStore.closeBottom()}>
    <!-- Green, the way every IDE marks the thing that starts a program — and red while a
         debugger is attached, which is the panel saying what it currently is. -->
    {#snippet icon()}
      <span class="rp-run-icon" class:debugging class:testing={onTests}>
        {#if debugging}<Bug size={13} />
        {:else if onTests}{@const TestIcon = testIcon()}<TestIcon size={13} />
        {:else}<Play size={13} />{/if}
      </span>
    {/snippet}
    <!-- The tabs live HERE, beside the title, rather than in a row of their own: one run per
         tab is a label, and a whole strip of chrome to carry a label is a strip that says
         nothing on the common case of having one. -->
    {#if tabItems.length}
      <div class="rp-tabs">
        <Tabs
          items={tabItems}
          value={activeTab}
          variant="panel"
          size="sm"
          closable
          overflow
          draggable
          onReorder={reorderTabs}
          ariaLabel="Runs"
          onSelect={showTab}
          onClose={closeTab}
        />
      </div>
    {/if}
    <!-- One set of actions or the other, whichever tab you are on. -->
    {#snippet actions()}
      {#if onTests}<BennuTestActions />{:else}<BennuRunActions />{/if}
    {/snippet}
  </BottomPanelHeader>

  {#if onTests}
    <!-- The test run's own status row, in the same place a program's is: the debugger's transport
         on the left while a test is stopped, the tally on the right. That day arrived — a test can
         be debugged now, and the controls belong here rather than in a panel of their own for
         exactly the reason the whole module note gives. -->
    <div class="rp-status">
      {#if debugging}<BennuDebugControls />{/if}
      <span class="rp-status-right">
        {#if atBreakpoint}
          <!-- In front of the tally, not instead of it: how many tests have passed is still true
               while one of them is standing still, and it is what you come back to. -->
          <span class="rp-dot paused"></span>
          <span class="rp-text">{status.text}</span>
        {/if}
        <BennuTestSummary />
      </span>
    </div>
    <!-- Stopped: the stack and the variables take the two columns to the left of the tree, the
         same places they take beside a program's transcript. -->
    {#if atBreakpoint}
      <div class="rp-body">
        {@render debugColumns()}
        <BennuTestView />
      </div>
    {:else}
      <BennuTestView />
    {/if}
  {:else if !bennuRunStore.tabs.length}
    <div class="rp-empty">
      <Play size={20} />
      <EmptyState message="Nothing running. Press ▷ (Shift+F10) to run the project, or Alt+5 for its tests." />
    </div>
  {:else}
    <!-- One row for what is happening and what was launched: the state as a coloured pill (green running,
         red debugging, amber paused, and the verdict once it is over), the debugger's transport beside it
         while a session is attached, and the command that actually ran filling the rest — selectable and
         copyable, because it is the line you paste into a terminal. It used to be two rows, one of them
         to say "Running" and the other to say what. -->
    <div class="rp-status">
      <span
        class="rp-pill"
        data-kind={status.kind}
        data-fixed={debugging || undefined}
        title={'title' in status ? status.title : undefined}
      >
        {#if status.kind === 'busy'}
          <Spinner size={11} />
        {:else}
          <span class="rp-dot"></span>
        {/if}
        <span class="rp-text">{status.text}</span>
      </span>
      {#if debugging}<BennuDebugControls /><AssistantDebugLease />{/if}
      {#if command}
        <span class="rp-cmd" title={command}>{command}</span>
        <CopyButton value={command} title="Copy the command" />
      {/if}
    </div>

    <!-- Stopped: the stack on the left, what is in scope beside it, the transcript keeping the
         rest. Running: the transcript is all of it. -->
    <div class="rp-body">
      {#if atBreakpoint}{@render debugColumns()}{/if}
      <BennuConsole {lines} emptyMessage="No output yet." sources />
    </div>

    <!-- Only on the tab that IS the live run: there is nothing to answer on a transcript. -->
    {#if isLive}
      {#if inputOpen}
        <div class="rp-input">
          <span class="rp-caret">&gt;</span>
          <input
            bind:this={inputEl}
            bind:value={input}
            type="text"
            spellcheck="false"
            autocomplete="off"
            placeholder="Type here to answer the program…"
            aria-label="Program input"
            onkeydown={onInputKeydown}
          />
          <IconButton tooltip="Send" shortcut="Enter" size={22} onclick={send}>
            <CornerDownLeft size={12} />
          </IconButton>
          <IconButton tooltip="Hide" shortcut="Esc" size={22} onclick={() => (inputOpen = false)}>
            <ChevronDown size={12} />
          </IconButton>
        </div>
      {:else}
        <!-- The collapsed state: one line saying the option is there, for the programs that
             ask a question. Most never do. -->
        <button
          type="button"
          class="rp-input-strip"
          onclick={() => (inputOpen = true)}
          use:tooltip={'Write to the program’s standard input'}
        >
          <span class="rp-caret">&gt;</span>
          <span>Send input</span>
        </button>
      {/if}
    {/if}
  {/if}
</div>

{#if stopRequest}
  <ConfirmModal
    title="Stop this run?"
    message={`“${stopRequest.label}” is still running.`}
    detail="Closing the tab stops the program and everything it started. Its output goes with it."
    variant="danger"
    confirmLabel="Stop and close"
    onConfirm={() => {
      const target = stopRequest;
      stopRequest = null;
      if (target) discardTab(target.id);
    }}
    onCancel={() => (stopRequest = null)}
  />
{/if}

<style>
  .rp { display: flex; flex-direction: column; height: 100%; width: 100%; min-height: 0; background: var(--bg-base); overflow: hidden; }
  .rp-run-icon { display: inline-flex; color: var(--success); }
  /* Tests is the tab you are on; debugging is what is happening on it. The blue comes first so
     the red wins when both are true — a test stopped at a breakpoint is a debug session, and the
     icon beside the title is already a bug by then. `debugging` is scoped to the tab in front, so
     this cannot pick up a session running somewhere else in the panel. */
  .rp-run-icon.testing { color: var(--info); }
  .rp-run-icon.debugging { color: var(--error); }

  /* One tab per run, in the header beside the title. */
  /* Stretched to the header's full height so the panel variant's active-tab underline lands on
     the header's own bottom border, the way a tool-window tab strip reads in IntelliJ. */
  /* It must GROW, not only be allowed to shrink. `Tabs` budgets its overflow on its parent's width,
     and a wrapper sized to its content hands it the width of the tabs already visible: it hides one,
     the wrapper narrows by that much, it hides the next — until only the active tab is left, with
     the whole header empty beside it. Growing into the free space (capped as before) is what gives
     the budget something real to measure. */
  .rp-tabs {
    display: flex; align-self: stretch;
    /* Grows ahead of the header's spacer (a factor of 1) so the tabs keep every pixel up to the
       actions before any of them collapses; `min-width: 0` is what stops a long run name from pushing
       the actions off the end, which is all the old 60% cap was guarding against. */
    flex: 1000 1 auto;
    min-width: 0; margin-left: 2px;
  }
  .rp-tabs :global(.tabs) { flex: 1; min-width: 0; }
  .rp-empty {
    flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center;
    gap: 6px; color: var(--text-disabled);
  }

  .rp-status {
    display: flex; align-items: center; gap: 7px; flex-shrink: 0;
    /* A fixed height so the row does not grow by two pixels the moment the debugger's
       controls appear in it, taking the whole console down with it. */
    min-height: 28px;
    padding: 2px 12px; font-size: var(--font-size-xs); color: var(--text-secondary);
    border-bottom: 1px solid var(--border-subtle);
  }
  .rp-status-right { display: flex; align-items: center; gap: 7px; margin-left: auto; }
  /* The state as a coloured pill. `--pill` is the one thing each state sets. */
  .rp-pill {
    --pill: var(--text-secondary);
    display: inline-flex; align-items: center; gap: 6px; flex-shrink: 0;
    padding: 1px 9px 1px 7px; border-radius: 999px;
    color: var(--pill);
    background: color-mix(in srgb, var(--pill) 14%, transparent);
  }
  /* While debugging the pill flips between Debugging / Stepped / Breakpoint / Exception on every
     step, and the transport buttons sit right of it: a width that follows the word moved them
     under the cursor. Fixed, so the buttons stay put whatever the state says. */
  .rp-pill[data-fixed] { box-sizing: border-box; width: 104px; }
  .rp-pill[data-fixed] .rp-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rp-pill .rp-dot { background: var(--pill); }
  .rp-pill[data-kind="run"], .rp-pill[data-kind="ok"] { --pill: var(--success); }
  .rp-pill[data-kind="debug"], .rp-pill[data-kind="bad"] { --pill: var(--error); }
  .rp-pill[data-kind="paused"] { --pill: var(--warning); }
  .rp-pill[data-kind="busy"] { --pill: var(--accent); }
  .rp-text { font-weight: 500; }
  .rp-dot { width: 7px; height: 7px; border-radius: 50%; flex-shrink: 0; }
  .rp-dot.paused { background: var(--warning); }

  /* The console, and — while the program is standing still — the stack and the values beside
     it. A row, so the transcript keeps whatever the two columns leave. */
  .rp-body { flex: 1; display: flex; min-height: 0; min-width: 0; }
  /* A collapsed column, as a labelled strip you can click open. Vertical text so it costs the
     width of a line of type rather than of a word. */
  .rp-strip {
    flex: 0 0 auto; width: 22px;
    display: flex; align-items: center; justify-content: center;
    padding: 0; border: 0; border-right: 1px solid var(--border-subtle);
    background: none; color: var(--text-muted); cursor: pointer;
    font-size: 10px; text-transform: uppercase; letter-spacing: 0.06em;
    writing-mode: vertical-rl; transform: rotate(180deg);
  }
  .rp-strip:hover { background: var(--bg-hover); color: var(--text-primary); }

  /* The command, on the status row: one line, cut with an ellipsis (the whole of it is the tooltip and
     the copy button), still selectable. */
  .rp-cmd {
    flex: 1 1 0; min-width: 0; margin: 0;
    font-family: var(--font-code); font-size: var(--font-size-2xs); color: var(--text-muted);
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    user-select: text;
  }

  .rp-caret { color: var(--accent); margin-right: 6px; user-select: none; }

  .rp-input {
    display: flex; align-items: center; gap: 0; flex-shrink: 0;
    padding: 5px 12px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }
  .rp-input input {
    flex: 1; min-width: 0;
    background: none; border: none; outline: none;
    color: var(--text-primary);
    font-family: var(--font-code); font-size: var(--font-size-xs);
  }
  .rp-input input::placeholder { color: var(--text-disabled); font-family: var(--font-ui-sans); }
  /* Collapsed: a third of the height of the field it opens, and quiet enough to be ignored
     by the runs that never need it. */
  .rp-input-strip {
    display: flex; align-items: center; gap: 6px; flex-shrink: 0;
    width: 100%; padding: 1px 12px;
    background: var(--bg-elevated);
    border: none; border-top: 1px solid var(--border-subtle);
    color: var(--text-disabled);
    font: var(--font-size-2xs) var(--font-ui-sans);
    text-align: left; cursor: pointer;
    transition: color var(--transition-fast), background var(--transition-fast);
  }
  .rp-input-strip:hover { background: var(--bg-hover); color: var(--text-secondary); }
  .rp-input-strip .rp-caret { margin-right: 0; }
</style>
