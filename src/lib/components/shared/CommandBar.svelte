<script lang="ts">
  /**
   * CommandBar — the short command outside an editor, in every window (Ctrl+Shift+8): `avvisami quando finisce la
   * pipeline di main`, `fetch e poi pull`, `commit di Mario su OrderService la settimana scorsa`, `endpoint senza
   * @PreAuthorize`, `come faccio il rebase?`, and the window's own actions by name.
   *
   * Built on the command palette's shell: what the command reads as becomes rows — the thing to start (a watch, a
   * sequence, a search of the project), the actions it names, what a question found, the manual's sections — and ↵
   * runs the row picked. Code is never written here: there is no caret, and the answer says so.
   */
  import { Play, Clock, Search, BookOpen, FileText, Info, Zap, Repeat } from 'lucide-svelte';
  import CommandPaletteShell, { type PaletteSection, type PaletteItem } from '$lib/components/shared/ui/CommandPaletteShell.svelte';
  import { commandAnywhere, commandLookup, type CommandOutcome, type CommandReply } from '$lib/ipc/bennu/commands';
  import { doWatchAction } from '$lib/ipc/watches';
  import { runSequence } from '$lib/utils/command-sequence';
  import { commandBarStore as bar } from '$lib/stores/command-bar.svelte';
  import { watchesStore } from '$lib/stores/watches.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import type { IconComponent } from '$lib/types/icon';

  let { onClose }: { onClose: () => void } = $props();

  let query = $state('');
  let reply = $state.raw<CommandReply | null>(null);
  let loading = $state(false);
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const ICONS: Record<string, IconComponent> = { play: Play, clock: Clock, search: Search, book: BookOpen, file: FileText, info: Info, zap: Zap, repeat: Repeat };
  const icon = (name: string) => ICONS[name] ?? Info;

  const host = $derived(bar.host);
  const root = () => host?.root() ?? '';

  // read a moment after the typing stops; a newer read supersedes an older one
  $effect(() => {
    const text = query;
    clearTimeout(timer);
    if (!text.trim()) {
      reply = null;
      return;
    }
    timer = setTimeout(() => void read(text), 220);
  });

  async function read(text: string) {
    const mine = ++seq;
    loading = true;
    try {
      const got = await commandAnywhere(root(), text, host?.actions() ?? []);
      if (mine === seq) reply = got;
    } catch (e) {
      if (mine === seq) reply = { words: [], outcome: { kind: 'silent', why: String(e), chips: [], replace: '', into: '{chip}' } };
    } finally {
      if (mine === seq) loading = false;
    }
  }

  function done(text = query) {
    bar.remember(text);
    onClose();
  }

  function startWatch(o: Extract<CommandOutcome, { kind: 'watch' }>) {
    done();
    watchesStore
      .add(o.plan, host?.product ?? 'arbor', root())
      .then(() => toastStore.show(`In attesa: ${o.plan.summary}`, 'success'))
      .catch((e) => toastStore.show(`Osservazione non avviata: ${e}`, 'error'));
  }

  function runSteps(o: Extract<CommandOutcome, { kind: 'steps' }>) {
    done();
    // outside Bennu nothing tells when a step's process ends: the steps go one after the other
    void runSequence(o.steps, {
      runWindowAction: (id, arg) => host?.run(id, arg) ?? false,
      doAction: (action) => doWatchAction(action, host?.product ?? 'arbor', root()),
      snapshot: () => null,
      settle: async () => null,
    }).then((r) => {
      if (r.missing.length > 0) toastStore.show(`Non disponibili qui ora: ${r.missing.join(', ')}`, 'error');
    });
  }

  async function lookUp(o: Extract<CommandOutcome, { kind: 'lookup' }>) {
    loading = true;
    const mine = ++seq;
    const found = await commandLookup(root(), '', o.lookup).catch((e): CommandOutcome => ({ kind: 'silent', why: String(e), chips: [], replace: '', into: '{chip}' }));
    if (mine !== seq) return;
    loading = false;
    if (found.kind === 'actions' && found.hits.length === 1) {
      runHit(found.hits[0].id, found.hits[0].arg);
      return;
    }
    reply = { words: [], outcome: found };
  }

  function runHit(id: string, arg?: string) {
    if (id === 'prefill-command' && arg) {
      query = arg;
      return;
    }
    done();
    if (!host?.run(id, arg)) toastStore.show('Questa azione non c’è in questa finestra', 'info');
  }

  const row = (id: string, title: string, iconName: string, action: () => void, subtitle?: string): PaletteItem => ({ id, title, subtitle, icon: iconName, action });

  function rowsOf(o: CommandOutcome): PaletteSection[] {
    switch (o.kind) {
      case 'watch':
        return [{ id: 'do', label: 'Osservazione', items: [row('watch', o.plan.summary, 'clock', () => startWatch(o), '↵ la avvia')] }];
      case 'steps':
        return [{ id: 'do', label: 'Sequenza', items: [row('steps', o.steps.map((s) => s.title).join('  →  '), 'play', () => runSteps(o), '↵ le esegue in fila')] }];
      case 'lookup':
        return [{ id: 'do', label: 'Domanda sul progetto', items: [row('lookup', o.why[0]?.text ?? 'Cerca nel progetto', 'search', () => void lookUp(o), '↵ cerca')] }];
      case 'repeat': {
        const last = bar.history[0];
        return last ? [{ id: 'do', label: 'Di nuovo', items: [row('repeat', last, 'repeat', () => { query = last; })] }] : [];
      }
      case 'actions':
        return [{ id: 'actions', label: 'Azioni', items: o.hits.map((h, i) => row(`a${i}`, h.title, h.id === 'prefill-command' ? 'zap' : 'play', () => runHit(h.id, h.arg))) }];
      case 'found':
        return [{ id: 'found', label: o.title, items: o.items.map((f, i) => row(`f${i}`, f.label, 'file', () => { done(); host?.openFile?.(f.file, f.line ?? null); }, f.detail)) }];
      case 'docs':
        return [{ id: 'docs', label: 'Documentazione', items: o.hits.map((h, i) => row(`d${i}`, `${h.program} · ${h.page} › ${h.title}`, 'book', () => done(), h.snippet)) }];
      case 'answer':
        return [{ id: 'answer', label: o.title, items: o.lines.map((l, i) => row(`l${i}`, l, 'info', () => done())) }];
      case 'silent':
        return [{ id: 'silent', label: 'Non capito', items: [row('why', o.why, 'info', () => {})] }];
      default:
        return [{ id: 'code', label: 'Codice', items: [row('code', 'Il codice si scrive nell’editor di Bennu (Alt+Shift+K al cursore)', 'info', () => {})] }];
    }
  }

  const sections = $derived(reply ? rowsOf(reply.outcome) : []);

  // ↑ in the empty field: the last command again
  function keydown(e: KeyboardEvent): boolean {
    if (e.key === 'ArrowUp' && !query && bar.history[0]) {
      query = bar.history[0];
      return true;
    }
    return false;
  }
</script>

<CommandPaletteShell
  {onClose}
  iconResolver={icon}
  {sections}
  bind:query
  placeholder="avvisami quando… · fetch e poi pull · commit di… · endpoint senza… · cosa puoi fare?"
  {loading}
  loadingLabel="Leggo…"
  onKeydownCapture={keydown}
>
  {#snippet emptyMessage()}
    <span>Scrivi cosa fare: un’osservazione, più azioni in fila, una domanda sul progetto o su git, o un’azione di questa finestra.</span>
  {/snippet}
</CommandPaletteShell>
