<script lang="ts">
  /**
   * Rules — the sentences that tell the commands what the project's words mean and which names they lead to, in the
   * project's file or the profile's, with what each line was read as.
   *
   * The text is a real editor (line numbers, so a line beside it can be found in it); what was read is only true of
   * the saved text, so after an edit the column says it is stale until `Ctrl/Cmd+S`. A line read as nothing is
   * underlined in the editor and marked in the column. The examples append their sentence to the text.
   *
   * The filter (Ctrl+F or /) narrows the «Read as» column by text and by kind; the editor always shows the whole file.
   */
  import { onMount } from 'svelte';
  import { Save, CircleAlert } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import Tabs, { type TabItem } from '$lib/components/shared/ui/Tabs.svelte';
  import EmptyState from '$lib/components/shared/ui/EmptyState.svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { commandRules, commandRulesSave, type CommandRuleLine } from '$lib/ipc/bennu/commands';
  import { languageForPath } from '../languages';
  import { appendRule } from './reasoning-model';
  import type { ChipItem } from '$lib/components/shared/ui/ChipBar.svelte';
  import ListFilter from './ListFilter.svelte';
  import { countByKind, RULE_EXAMPLES, RULE_KINDS, ruleDiagnostics, ruleLineMatches, splitRuleLines } from './commands-model';

  let { root }: { root: string } = $props();

  // The text is where this tab starts — a frame after mounting, so it lands after the modal's own initial focus.
  let editor = $state<ReturnType<typeof CodeEditor> | null>(null);
  onMount(() => { const raf = requestAnimationFrame(() => editor?.focus()); return () => cancelAnimationFrame(raf); });

  type Scope = 'project' | 'profile';
  const language = languageForPath(null);

  let scope = $state<Scope>('project');
  const effective = $derived<Scope>(root ? scope : 'profile');
  let saved = $state<Record<Scope, string>>({ project: '', profile: '' });
  let text = $state<Record<Scope, string>>({ project: '', profile: '' });
  let read = $state<Record<Scope, CommandRuleLine[]>>({ project: [], profile: [] });
  let loaded = $state(false);
  let failed = $state(false);
  let busy = $state(false);

  async function load() {
    try {
      const r = await commandRules(root);
      const split = splitRuleLines(r.lines, r.project);
      saved = { project: r.project, profile: r.profile };
      text = { project: r.project, profile: r.profile };
      read = split;
      loaded = true;
      failed = false;
    } catch {
      failed = true;
    }
  }
  $effect(() => { void root; void load(); });

  const scopes = $derived<TabItem[]>([
    { id: 'project', label: 'Project', disabled: !root, badge: dirtyOf('project') ? '●' : undefined,
      tooltip: root ? 'This project’s rules, .arbor/bennu/rules.txt — shared through the repository' : 'No project open' },
    { id: 'profile', label: 'Profile', badge: dirtyOf('profile') ? '●' : undefined, tooltip: 'Your profile’s rules — yours in every project' },
  ]);
  function dirtyOf(s: Scope) { return text[s] !== saved[s]; }
  const dirty = $derived(dirtyOf(effective));
  const lines = $derived(read[effective]);
  const diagnostics = $derived(dirty ? [] : ruleDiagnostics(text[effective], lines));
  const unknown = $derived(lines.filter((l) => l.kind === 'unknown').length);

  let query = $state('');
  let kinds = $state<string[]>([]);
  const kindCounts = $derived(countByKind(lines));
  const chips = $derived<ChipItem[]>((Object.keys(RULE_KINDS) as CommandRuleLine['kind'][])
    .filter((k) => kindCounts[k])
    .map((k) => ({ id: k, label: RULE_KINDS[k].label, count: kindCounts[k], tone: RULE_KINDS[k].tone === 'neutral' ? 'muted' : RULE_KINDS[k].tone })));
  const shownLines = $derived(lines.map((l, i) => ({ l, i })).filter(({ l }) => ruleLineMatches(l, query, kinds)));

  async function save() {
    if (busy || !dirty) return;
    busy = true;
    const s = effective;
    const body = text[s];
    try {
      read[s] = await commandRulesSave(root, s === 'project', body);
      saved[s] = body;
      toastStore.show(`Bennu: ${s} rules saved`, 'success');
    } catch (e) {
      toastStore.show(`Could not save the rules: ${e}`, 'error');
    } finally {
      busy = false;
    }
  }

  function addExample(sentence: string) {
    text[effective] = appendRule(text[effective], sentence);
  }

  function onKeydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 's') {
      e.preventDefault();
      e.stopPropagation();
      void save();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="rules" onkeydown={onKeydown}>
  <div class="bar">
    <Tabs items={scopes} value={effective} onSelect={(id) => (scope = id as Scope)} variant="segmented" size="sm" ariaLabel="Whose rules" />
    <span class="state">{dirty ? 'Unsaved changes' : loaded ? 'Saved' : ''}</span>
    <Button variant="primary" size="sm" disabled={!dirty || busy} loading={busy} onclick={save} tooltip={{ content: 'Save the rules', shortcut: 'Ctrl+S' }}>
      {#snippet iconStart()}<Save size={13} />{/snippet}
      Save
    </Button>
  </div>

  {#if failed}
    <Alert variant="warning" title="Could not read the rules">The backend did not answer. Try again in a moment.</Alert>
  {:else}
    <ListFilter bind:query bind:selected={kinds} {chips} shown={shownLines.length} total={lines.length}
                placeholder="Filter rules by word, name or reading" chipsLabel="Filter by kind" />
    <div class="split">
      <div class="editor">
        <CodeEditor
          bind:this={editor}
          {language}
          value={text[effective]}
          oninput={(t) => (text[effective] = t)}
          {diagnostics}
          placeholder="One sentence per line. # starts a comment."
          wrap
        />
      </div>
      <aside class="read" aria-label="What each line was read as">
        <header class="read-head">
          <span>Read as</span>
          {#if dirty}<span class="stale">as of the last save</span>{:else if unknown}<span class="warn"><CircleAlert size={11} /> {unknown} not understood</span>{/if}
        </header>
        <div class="read-list" class:stale={dirty}>
          {#each shownLines as { l, i } (i)}
            <div class="line" class:unknown={l.kind === 'unknown'}>
              <Badge variant="tone" size="sm" tone={RULE_KINDS[l.kind].tone} label={RULE_KINDS[l.kind].label} />
              <code class="src">{l.line}</code>
              {#if l.read}<span class="what">{l.read}</span>{/if}
            </div>
          {:else}
            {#if lines.length}
              <EmptyState message="No rule matches." compact />
            {:else}
              <EmptyState message="No rules yet." description="Write a sentence, or start from an example below." compact />
            {/if}
          {/each}
        </div>
      </aside>
    </div>

    <div class="examples">
      <span class="ex-label">Examples</span>
      {#each RULE_EXAMPLES as ex (ex.text)}
        <Button variant="ghost" size="xs" onclick={() => addExample(ex.text)} tooltip={{ content: `Add it: ${ex.about}`, description: RULE_KINDS[ex.kind].label }}>
          <code>{ex.text}</code>
        </Button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .rules { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .bar { display: flex; align-items: center; gap: 10px; }
  .state { margin-left: auto; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .split { flex: 1; min-height: 0; display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .editor {
    min-height: 0; overflow: hidden; display: flex; flex-direction: column;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); background: var(--bg-base);
  }
  .editor:focus-within { border-color: var(--accent); }
  .editor :global(.cm-editor) { flex: 1; min-height: 0; }
  .read {
    min-height: 0; display: flex; flex-direction: column;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); overflow: hidden;
  }
  .read-head {
    display: flex; align-items: center; gap: 8px; padding: 5px 10px;
    background: var(--bg-elevated); border-bottom: 1px solid var(--border-subtle);
    font-size: var(--font-size-2xs); font-weight: 600; color: var(--text-secondary);
  }
  .stale { margin-left: auto; font-weight: 400; color: var(--text-muted); font-style: italic; }
  .warn { margin-left: auto; display: inline-flex; align-items: center; gap: 4px; font-weight: 500; color: var(--warning); }
  .read-list { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 0; }
  .read-list.stale { opacity: 0.6; }
  .line {
    display: grid; grid-template-columns: 92px 1fr; column-gap: 8px; row-gap: 2px; align-items: baseline;
    padding: 4px 10px;
  }
  .line + .line { border-top: 1px solid color-mix(in srgb, var(--border-subtle) 50%, transparent); }
  .line.unknown { background: color-mix(in srgb, var(--warning) 8%, transparent); }
  .src { font-family: var(--font-code); font-size: var(--font-size-xs); color: var(--text-primary); overflow-wrap: anywhere; }
  .line.unknown .src { color: var(--warning); }
  .what { grid-column: 2; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .examples { display: flex; align-items: center; gap: 4px; flex-wrap: wrap; }
  .ex-label { font-size: var(--font-size-2xs); color: var(--text-muted); margin-right: 4px; }
  .examples code { font-family: var(--font-code); font-size: var(--font-size-2xs); }
</style>
