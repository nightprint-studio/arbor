<script lang="ts">
  /**
   * The package a generated type (a projection, an extracted interface) is written into: the ones the project suggests, and a folder picker for
   * any other — an existing package or a new folder, which becomes the package it names.
   *
   * The picker starts at the project's source root, and a pick outside it is refused: a package is a
   * path under a source root, and a folder elsewhere has no package to name.
   */
  import { FolderOpen } from 'lucide-svelte';
  import Select from '$lib/components/shared/ui/Select.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import FileExplorerModal from '$lib/components/sitta/FileExplorerModal.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { packageOfFolder } from './projection-model';

  let { pkg, packages: known, sourceRoot, onchange }: {
    /** The package now chosen. */
    pkg: string;
    /** The packages to suggest — the project's own. */
    packages: string[];
    /** The folder a package is relative to; empty when unknown, and then no folder can be picked. */
    sourceRoot: string;
    onchange: (pkg: string) => void;
  } = $props();

  let picking = $state(false);

  const packages = $derived.by(() => {
    const all = known;
    return (pkg && !all.includes(pkg) ? [pkg, ...all] : all).map((p) => ({ value: p, label: p }));
  });

  function picked(folder: string) {
    picking = false;
    const chosen = packageOfFolder(sourceRoot, folder);
    if (chosen === null) {
      toastStore.show(`Pick a folder inside ${sourceRoot || 'the source root'} — a package is a path under it`, 'warning');
      return;
    }
    if (!chosen) {
      toastStore.show('That is the source root itself — pick a folder inside it', 'warning');
      return;
    }
    onchange(chosen);
  }
</script>

<div class="pk">
  <div class="pk-select"><Select value={pkg} options={packages} searchable onchange={onchange} /></div>
  <IconButton tooltip="Pick a folder — an existing package or a new one" size={26} onclick={() => (picking = true)}>
    <FolderOpen size={14} />
  </IconButton>
</div>

{#if picking}
  <FileExplorerModal
    mode="folder"
    title="Package folder"
    initialPath={sourceRoot || undefined}
    onConfirm={picked}
    onCancel={() => (picking = false)}
  />
{/if}

<style>
  .pk { display: flex; align-items: center; gap: 4px; min-width: 0; }
  .pk-select { flex: 1; min-width: 0; }
</style>
