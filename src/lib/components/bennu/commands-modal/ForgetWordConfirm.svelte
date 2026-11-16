<script lang="ts">
  /** The confirmation before a word is forgotten — the same in the Words tab and the Learned tab. */
  import ConfirmModal from '$lib/components/shared/ConfirmModal.svelte';
  import { toastStore } from '$lib/feedback/stores/toasts.svelte';
  import { commandWordForget, type CommandWordRow } from '$lib/ipc/bennu/commands';

  let { root, row, onDone }: { root: string; row: CommandWordRow; /** `true` when it was forgotten. */ onDone: (forgotten: boolean) => void } = $props();

  async function forget() {
    const source = row.source;
    if (source !== 'project' && source !== 'profile' && source !== 'learned') return onDone(false);
    try {
      await commandWordForget(root, source, row.word);
      onDone(true);
    } catch (e) {
      toastStore.show(`Could not forget the word: ${e}`, 'error');
      onDone(false);
    }
  }
</script>

<ConfirmModal
  title="Forget this word?"
  message={`«${row.word}» will no longer mean «${row.meaning}» in commands.`}
  detail={row.source === 'learned' ? 'A later correction can teach it again.' : `It is removed from the ${row.source}'s glossary.`}
  variant="danger"
  confirmLabel="Forget"
  onConfirm={forget}
  onCancel={() => onDone(false)}
/>
