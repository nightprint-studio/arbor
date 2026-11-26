<script lang="ts">
  /**
   * Which declaration a page variable means, on this page — the picker for a name the page declares more
   * than once as different classes.
   *
   * A legacy page defines its helper inside the `<s:if>` / `<s:else>` that wants it, one declaration
   * each, and `helper.campo` after them means whichever branch the request took. Where the page's
   * action settles it (a branch whose test is a property the action does not have is never taken) the
   * editor already knows; this is for the rest. Shown only while there is something to choose, and a
   * declaration the action does not reach is listed last and marked.
   */
  import { ChevronDown, GitBranch } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import Dropdown from '$lib/components/shared/ui/Dropdown.svelte';
  import type { DropdownItem } from '$lib/components/shared/ui/Dropdown.svelte';
  import { jspVarDecls, setJspVarDecl, type VarChoice } from '$lib/ipc/bennu/nav';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuIndexStore } from '$lib/stores/bennu/index.svelte';
  import { setFocusedTimeout, clearFocusedTimeout } from '$lib/utils/focused-timeout';

  let { path }: { path: string } = $props();

  let choices = $state<VarChoice[]>([]);
  // Bumped after a pick so the list (and the checks that read it) are fetched again.
  let rev = $state(0);

  $effect(() => {
    const file = path;
    const source = projectStore.sourceOf(file);
    void bennuIndexStore.buildRevision;
    void rev;
    // A name declared twice needs two `var=` attributes: no round trip for a page without them.
    if ((source.match(/\bvar\s*=/g)?.length ?? 0) < 2) {
      choices = [];
      return;
    }
    let cancelled = false;
    const t = setFocusedTimeout(() => {
      void jspVarDecls(file, source)
        .then((c) => { if (!cancelled) choices = c; })
        .catch(() => { if (!cancelled) choices = []; });
    }, 500);
    return () => { cancelled = true; clearFocusedTimeout(t); };
  });

  async function pick(name: string, expr: string | null) {
    await setJspVarDecl(path, name, expr).catch(() => {});
    rev += 1;
  }

  const pending = $derived(choices.filter((c) => !c.chosen).length);

  const items: DropdownItem[] = $derived.by(() => {
    const out: DropdownItem[] = [];
    for (const c of choices) {
      out.push({ kind: 'separator', label: c.name });
      // The ones the action takes first; a skipped one is still pickable — the user may know better.
      for (const d of [...c.declarations].sort((a, b) => Number(a.skipped) - Number(b.skipped))) {
        out.push({
          kind: 'item',
          id: `${c.name}.${d.line}`,
          label: d.class ?? '(type not inferred)',
          subtitle: `${d.source_expr} · line ${d.line}${d.skipped ? ' · not taken by this action' : ''}`,
          active: c.chosen === d.source_expr,
          onclick: () => void pick(c.name, d.source_expr),
        });
      }
      out.push({
        kind: 'item',
        id: `${c.name}.__auto`,
        label: 'Automatic (nearest above the use)',
        active: !c.chosen,
        onclick: () => void pick(c.name, null),
      });
    }
    return out;
  });
</script>

{#if choices.length}
  <Dropdown {items} position="fixed" direction="down" width="300px">
    {#snippet trigger({ open, toggle })}
      <Button
        variant="outline"
        size="xs"
        onclick={toggle}
        ariaHaspopup="menu"
        ariaExpanded={open}
        tooltip="This page declares the same variable as different classes in different branches — pick which one a reference means (for hover, go-to and the unknown-property check)"
      >
        {#snippet iconStart()}<GitBranch size={12} />{/snippet}
        {pending ? `Page variables · ${pending} declared twice` : 'Page variables'}
        {#snippet iconEnd()}<ChevronDown size={11} />{/snippet}
      </Button>
    {/snippet}
  </Dropdown>
{/if}
