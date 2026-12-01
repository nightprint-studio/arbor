<script lang="ts">
  /** The confirmation of a git operation said in the short command — nothing changes until it is confirmed. */
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import { bennuGitWordsStore as git } from '$lib/stores/bennu/git-words.svelte';
  import { describe } from './git-words';

  const said = $derived(git.pending ? describe(git.pending) : null);
</script>

{#if git.pending && said}
  <ConfirmModal
    title={said.title}
    message={said.message}
    variant="warning"
    confirmLabel={said.confirm}
    busy={git.busy}
    onConfirm={() => git.confirm()}
    onCancel={() => git.cancel()}
  />
{/if}
