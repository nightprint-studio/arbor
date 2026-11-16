<script lang="ts">
  /**
   * Try a command: it is read inside a small Java class, the way the editor would read it with the caret in a
   * method, and what comes back is shown — the code, or why there was none. Read as you type, after a short pause;
   * Enter reads it at once; Ctrl/Cmd+Enter (or «Why?») opens the Why tab on it, with every candidate and its score.
   * Only the latest answer is shown: an older one arriving late is dropped.
   */
  import { FlaskConical, HelpCircle } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import { CodeEditor } from '$lib/components/shared/ui/code-editor';
  import { commandRun } from '$lib/ipc/bennu/commands';
  import { javaLanguage } from '../java-lang';
  import { describeReply, tryStub, type TryView } from './commands-model';

  let { root, onWhy }: { root: string; /** Explains the command in the Why tab. */ onWhy: (command: string) => void } = $props();

  const DEBOUNCE_MS = 250;
  const stub = tryStub();

  let command = $state('');
  let view = $state<TryView | null>(null);
  let failed = $state<string | null>(null);
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function run(text: string) {
    const mine = ++seq;
    if (!text.trim()) { view = null; failed = null; return; }
    try {
      const file = root ? `${root}/Try.java` : 'Try.java';
      const reply = await commandRun(root, file, stub.source, stub.offset, text);
      if (mine !== seq) return;
      view = describeReply(reply);
      failed = null;
    } catch (e) {
      if (mine === seq) failed = String(e);
    }
  }

  function schedule(text: string) {
    clearTimeout(timer);
    timer = setTimeout(() => void run(text), DEBOUNCE_MS);
  }
  $effect(() => () => clearTimeout(timer));

  let field = $state<HTMLInputElement | undefined>();

  /** Puts a command in the box and reads it at once — a template's «Try». */
  export function tryCommand(text: string) {
    command = text;
    clearTimeout(timer);
    void run(text);
    field?.focus();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    if ((e.ctrlKey || e.metaKey) && command.trim()) { onWhy(command.trim()); return; }
    clearTimeout(timer);
    void run(command);
  }
</script>

<section class="try" aria-label="Try a command">
  <div class="row">
    <span class="label"><FlaskConical size={12} /> Try</span>
    <Input
      bind:value={command}
      bind:element={field}
      size="sm"
      block
      placeholder="A command, as typed after Alt+Shift+K — cerca ordini in stato bozza, svuota items…"
      ariaLabel="Command to try"
      oninput={schedule}
      onkeydown={onKeydown}
    />
    <Button variant="ghost" size="sm" disabled={!command.trim()} onclick={() => onWhy(command.trim())} tooltip={{ content: 'Every candidate, and why this one', shortcut: 'Ctrl+Enter' }}>
      {#snippet iconStart()}<HelpCircle size={13} />{/snippet}
      Why?
    </Button>
  </div>
  {#if failed}
    <p class="msg error">{failed}</p>
  {:else if view}
    <div class="answer">
      <div class="title">
        <Badge variant="tone" size="sm" tone={view.tone} label={view.code ? 'code' : view.tone === 'warning' ? 'silence' : 'answer'} />
        <span>{view.title}</span>
      </div>
      {#if view.code}
        <div class="code"><CodeEditor value={view.code} language={javaLanguage} readOnly lineNumbers={false} /></div>
      {/if}
      {#each view.lines as l, i (i)}<p class="msg">{l}</p>{/each}
    </div>
  {:else}
    <p class="msg">Read in a class with a <code>List&lt;String&gt; items</code> field, the caret inside a method.</p>
  {/if}
</section>

<style>
  .try {
    display: flex; flex-direction: column; gap: 6px; padding: 8px 10px; max-height: 190px; overflow-y: auto;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md, 8px); background: var(--bg-elevated);
  }
  .row { display: flex; align-items: center; gap: 8px; }
  .label { display: inline-flex; align-items: center; gap: 4px; font-size: var(--font-size-xs); font-weight: 600; color: var(--text-secondary); }
  .answer { display: flex; flex-direction: column; gap: 4px; }
  .title { display: flex; align-items: center; gap: 6px; font-size: var(--font-size-xs); color: var(--text-primary); }
  .code {
    display: flex; flex-direction: column; max-height: 110px; overflow: hidden;
    border: 1px solid var(--border-subtle); border-radius: var(--radius-sm, 4px); background: var(--bg-base);
  }
  .code :global(.cm-editor) { flex: 1; min-height: 0; }
  .msg { margin: 0; font-size: var(--font-size-2xs); color: var(--text-muted); }
  .msg.error { color: var(--error); }
  .msg code { font-family: var(--font-code); }
</style>
