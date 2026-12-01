<script lang="ts">
  /**
   * PackageField — where a generated type goes, the one package field every Bennu dialog uses.
   *
   * A text field that completes the project's packages as you type (the preferred ones the dialog
   * passes first, with why), plus `…` — or Shift+Enter — for the whole tree in
   * {@link PackageChooserModal}, where a new package can be made too. A name that is not a package
   * is said under the field; one that does not exist yet is fine: its folder is created with the file.
   *
   * The packages are read from the project each time the field appears, so a folder made a minute
   * ago is offered.
   */
  import { onMount } from 'svelte';
  import { Ellipsis } from 'lucide-svelte';
  import SuggestInput, { type SuggestResult } from '$lib/components/shared/ui/SuggestInput.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { packagesStore } from '$lib/stores/bennu/packages.svelte';
  import PackageChooserModal from './PackageChooserModal.svelte';
  import { packageProblem, suggestPackages, type PreferredPackage } from './package-picker';

  let {
    value,
    onchange,
    sourceRoot,
    preferred = [],
    ariaLabel = 'Package',
    placeholder = 'com.example.model',
    autofocus = false,
  }: {
    value: string;
    onchange: (name: string) => void;
    /** Offer only the packages of this source root (the module the file goes in); every main root when omitted. */
    sourceRoot?: string;
    /** Offered first while nothing is typed, each with why. */
    preferred?: PreferredPackage[];
    ariaLabel?: string;
    placeholder?: string;
    /** Marked as the field the modal focuses on open. */
    autofocus?: boolean;
  } = $props();

  let choosing = $state(false);

  onMount(() => {
    const root = projectStore.project?.root;
    if (root) void packagesStore.refresh(root);
  });

  const entries = $derived(packagesStore.entries(sourceRoot));
  const problem = $derived(packageProblem(value));

  function suggest(text: string): SuggestResult | null {
    const items = suggestPackages(entries, text, preferred);
    return items.length ? { from: 0, to: text.length, items } : null;
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && e.shiftKey) {
      e.preventDefault();
      choosing = true;
    }
  }
</script>

<div class="pf">
  <div class="pf-input">
    <SuggestInput
      {value}
      {suggest}
      {placeholder}
      {ariaLabel}
      error={problem}
      {onkeydown}
      attrs={autofocus ? { 'data-modal-autofocus': '' } : undefined}
      oninput={onchange}
    />
  </div>
  <IconButton tooltip={{ content: 'Choose from the tree', shortcut: 'Shift+Enter' }} size={26} onclick={() => (choosing = true)}>
    <Ellipsis size={14} />
  </IconButton>
</div>

{#if choosing}
  <PackageChooserModal
    {entries}
    {value}
    onPick={(name) => { choosing = false; onchange(name); }}
    onCreate={(name) => packagesStore.addCreated(name, sourceRoot)}
    onClose={() => (choosing = false)}
  />
{/if}

<style>
  .pf { display: flex; align-items: flex-start; gap: 4px; min-width: 0; }
  .pf-input { flex: 1; min-width: 0; }
</style>
