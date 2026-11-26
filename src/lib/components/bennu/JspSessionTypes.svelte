<script lang="ts">
  /**
   * Which class a session / request key is, on this page — the picker for the keys Java types
   * more than once.
   *
   * `#session.selected.name` names an object some action wrote with `session.put("selected", …)`.
   * When every write agrees the class is known and nothing is asked; when two flows put different
   * objects under one key, the page cannot say which it reads and neither can the editor, so the
   * choice is the user's, stored per page. Shown only while there is something to choose, and the
   * candidates written by the page's own action come first.
   */
  import { ChevronDown, Database } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Dropdown from '$lib/components/shared/ui/Dropdown.svelte';
  import type { DropdownItem } from '$lib/components/shared/ui/Dropdown.svelte';
  import { jspSessionKeys, setJspSessionType, type SessionKeyChoice } from '$lib/ipc/bennu/nav';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuIndexStore } from '$lib/stores/bennu/index.svelte';
  import { setFocusedTimeout, clearFocusedTimeout } from '$lib/utils/focused-timeout';

  let { path }: { path: string } = $props();

  let keys = $state<SessionKeyChoice[]>([]);
  // Bumped after a pick so the list (and the checks that read it) are fetched again.
  let rev = $state(0);

  $effect(() => {
    const file = path;
    const source = projectStore.sourceOf(file);
    void bennuIndexStore.buildRevision;
    void rev;
    // Most pages read nothing off a session or a request — no round trip for those.
    if (!source.includes('ession') && !source.includes('equest')) {
      keys = [];
      return;
    }
    let cancelled = false;
    // Debounced like the other page-level fetches: it re-runs on every keystroke and on each
    // index-progress tick, and the answer only changes when a key is added or a write moves.
    const t = setFocusedTimeout(() => {
      void jspSessionKeys(file, source)
        .then((k) => { if (!cancelled) keys = k; })
        .catch(() => { if (!cancelled) keys = []; });
    }, 400);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  async function pick(k: SessionKeyChoice, fqcn: string | null) {
    await setJspSessionType(path, k.scope, k.key, fqcn).catch(() => {});
    rev += 1;
  }

  const base = (file: string) => file.split(/[\\/]/).pop() ?? file;

  const pending = $derived(keys.filter((k) => !k.chosen).length);

  const items: DropdownItem[] = $derived.by(() => {
    const out: DropdownItem[] = [];
    for (const k of keys) {
      out.push({ kind: 'separator', label: `${k.scope === 'session' ? '#session' : '#request'}.${k.key}` });
      for (const c of k.candidates) {
        out.push({
          kind: 'item',
          id: `${k.scope}.${k.key}.${c.fqcn}`,
          label: c.simple,
          // Where it is written: the line a reader would open to see for themselves.
          subtitle: `${base(c.file)}:${c.line}`,
          meta: c.writes > 1 ? `×${c.writes}` : undefined,
          active: k.chosen === c.fqcn,
          onclick: () => void pick(k, c.fqcn),
        });
      }
      out.push({
        kind: 'item',
        id: `${k.scope}.${k.key}.__auto`,
        label: 'Undecided (clear)',
        active: !k.chosen,
        onclick: () => void pick(k, null),
      });
    }
    return out;
  });
</script>

{#if keys.length}
  <Dropdown {items} position="fixed" direction="down" width="260px">
    {#snippet trigger({ open, toggle })}
      <Button
        variant="outline"
        size="xs"
        onclick={toggle}
        ariaHaspopup="menu"
        ariaExpanded={open}
        tooltip="Several flows put different objects under the same session key — pick which one this page reads (for property go-to and hover)"
      >
        {#snippet iconStart()}<Database size={12} />{/snippet}
        {pending ? `Session types · ${pending} to pick` : 'Session types'}
        {#snippet iconEnd()}<ChevronDown size={11} />{/snippet}
      </Button>
    {/snippet}
  </Dropdown>
{/if}
