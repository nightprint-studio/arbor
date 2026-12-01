<script lang="ts">
  /**
   * Generate a Tauri command at the caret of a Rust file — the `#[tauri::command]` function, its
   * `generate_handler!` line, and a typed `invoke()` wrapper for the frontend (arguments in camelCase, the
   * way Tauri hands them over).
   */
  import { onMount } from 'svelte';
  import { Plug } from 'lucide-svelte';
  import FormField from '$lib/components/shared/ui/FormField.svelte';
  import FormSection from '$lib/components/shared/ui/FormSection.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { createGeneratorSession, type GeneratorHost } from '$lib/stores/bennu/generator-session.svelte';
  import GeneratorShell from './GeneratorShell.svelte';
  import FieldRows from './FieldRows.svelte';

  interface Param { name: string; ty: string }
  interface Options {
    name: string;
    params: Param[];
    returns: string;
    fallible: boolean;
    async_fn: boolean;
    state: string;
    app_handle: boolean;
    window: boolean;
    public: boolean;
  }

  let { host, onClose }: { host: GeneratorHost; onClose: () => void } = $props();

  const session = createGeneratorSession<Options>('tauri-command', host);
  onMount(() => void session.open());
  const o = $derived(session.options);
</script>

<GeneratorShell {session} icon={Plug} title="Tauri command" {onClose} height="620px">
  {#snippet form()}
    <FormSection label="Command" first>
      <FormField label="Name"><Input block size="sm" ariaLabel="Command name" bind:value={o.name} /></FormField>
      <FormField label="Returns"><Input block size="sm" placeholder="() for nothing" ariaLabel="Return type" bind:value={o.returns} /></FormField>
      <Toggle bind:checked={o.fallible} size="sm" label="Result<T, String>" />
      <Toggle bind:checked={o.async_fn} size="sm" label="async" />
      <Toggle bind:checked={o.public} size="sm" label="pub" />
    </FormSection>

    <FormSection label="Arguments">
      <FieldRows bind:items={o.params} addLabel="Argument" ariaLabel="Argument" />
    </FormSection>

    <FormSection label="Injected">
      <FormField label="Managed state" hint="Taken as tauri::State<'_, T>">
        <Input block size="sm" placeholder="AppState" ariaLabel="Managed state" bind:value={o.state} />
      </FormField>
      <Toggle bind:checked={o.app_handle} size="sm" label="AppHandle" />
      <Toggle bind:checked={o.window} size="sm" label="Window" />
    </FormSection>
  {/snippet}
</GeneratorShell>
