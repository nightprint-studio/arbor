<script module lang="ts">
  export interface FieldSpec {
    key: string;
    label: string;
    value: string;
    /** A text area (grows to a few lines) instead of a single-line input. */
    multiline?: boolean;
    hint?: string;
  }
</script>

<script lang="ts">
  /**
   * A small form over a few named text fields — what an inline edit in a preview needs: one cell of
   * a table, or the headword / pronunciation / forms / definition of a dictionary entry.
   *
   * Generic on purpose (the caller names the fields and gets the values back by key), so both
   * previews share one modal instead of each growing its own. `Ctrl/Cmd+Enter` saves from any field,
   * `Esc` cancels, and the first field takes focus — the keyboard path is "open, type, Ctrl+Enter".
   */
  import { onMount, tick } from 'svelte';
  import Modal from '$lib/components/shared/Modal.svelte';
  import ModalHeader from '$lib/components/shared/ModalHeader.svelte';
  import ModalFooter from '$lib/components/shared/ModalFooter.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import FormField from '$lib/components/shared/ui/FormField.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Textarea from '$lib/components/shared/ui/Textarea.svelte';

  let {
    title,
    fields,
    confirmLabel = 'Save',
    width = '560px',
    onSave,
    onClose,
  }: {
    title: string;
    fields: FieldSpec[];
    confirmLabel?: string;
    width?: string;
    /** Receives every field's text by key. Resolve to close; throw to stay open. */
    onSave: (values: Record<string, string>) => void | Promise<void>;
    onClose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const values = $state<Record<string, string>>(Object.fromEntries(fields.map((f) => [f.key, f.value])));
  let saving = $state(false);
  let firstInput = $state<HTMLInputElement | undefined>();
  let firstArea = $state<HTMLTextAreaElement | undefined>();

  async function submit() {
    if (saving) return;
    saving = true;
    try {
      await onSave({ ...values });
      onClose();
    } catch {
      // The caller has told the user why; the modal stays so nothing typed is lost.
    } finally {
      saving = false;
    }
  }

  onMount(async () => {
    await tick();
    const el = firstInput ?? firstArea;
    el?.focus();
    el?.select();
  });
</script>

<Modal {onClose} {width} ariaLabel={title} onSubmit={() => void submit()}>
  {#snippet header()}
    <ModalHeader {title} {onClose} />
  {/snippet}

  <div class="fm">
    {#each fields as field, i (field.key)}
      <FormField label={field.label} hint={field.hint}>
        {#if field.multiline}
          {#if i === 0}
            <Textarea framed minRows={3} maxRows={10} ariaLabel={field.label} bind:value={values[field.key]}
              bind:element={firstArea} />
          {:else}
            <Textarea framed minRows={2} maxRows={10} ariaLabel={field.label} bind:value={values[field.key]} />
          {/if}
        {:else if i === 0}
          <Input bind:value={values[field.key]} bind:element={firstInput} ariaLabel={field.label} />
        {:else}
          <Input bind:value={values[field.key]} ariaLabel={field.label} />
        {/if}
      </FormField>
    {/each}
  </div>

  {#snippet footer()}
    <ModalFooter hint="to save">
      <Button variant="secondary" onclick={onClose} type="button">Cancel</Button>
      <Button variant="primary" onclick={() => void submit()} disabled={saving} type="button">{confirmLabel}</Button>
    </ModalFooter>
  {/snippet}
</Modal>

<style>
  .fm { display: flex; flex-direction: column; gap: 12px; }
</style>
