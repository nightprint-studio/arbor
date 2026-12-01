<script lang="ts">
  /**
   * The first pane of the SOAP generator: where the service is described, and which operation to call.
   *
   * Three ways in — the address of the running service, a pasted WSDL, a pasted envelope — and one
   * result: a WSDL that was read lists its operations, and picking one writes the request for it, so the
   * rest of the dialog never asks the same question twice. The envelope is the way in for a service that
   * has no WSDL to give, or a request captured from a tool.
   */
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import FormField from '$lib/components/shared/ui/FormField.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import PropertyList, { type PropertyRow } from '$lib/components/shared/ui/PropertyList.svelte';
  import Tabs, { type TabItem } from '$lib/components/shared/ui/Tabs.svelte';
  import Textarea from '$lib/components/shared/ui/Textarea.svelte';
  import FormSection from '$lib/components/shared/ui/FormSection.svelte';
  import type { SoapSource } from './soap-source.svelte';
  import SoapOperationList from './SoapOperationList.svelte';
  import type { SourceTab } from './operations';

  let {
    source,
    wsdl = $bindable(''),
    envelope = $bindable(''),
    operation = $bindable(''),
    tab,
    onTab,
    onPick,
  }: {
    source: SoapSource;
    wsdl?: string;
    envelope?: string;
    operation?: string;
    tab: SourceTab;
    onTab: (tab: SourceTab) => void;
    /** The reader picked an operation: the request is now written from the WSDL. */
    onPick: (name: string) => void;
  } = $props();

  const TABS: TabItem[] = [
    { id: 'url', label: 'From a URL' },
    { id: 'wsdl', label: 'Paste WSDL' },
    { id: 'envelope', label: 'Paste envelope' },
  ];

  const info = $derived(source.info);

  const rows = $derived.by((): PropertyRow[] => {
    if (!info) return [];
    return [
      { label: 'Service', value: info.service ?? '', hidden: !info.service },
      { label: 'Port', value: info.port ?? '', hidden: !info.port },
      { label: 'Address', value: info.address ?? '', hidden: !info.address, wrap: true },
      { label: 'Namespace', value: info.target_namespace, hidden: !info.target_namespace, wrap: true },
      { label: 'Operations', value: String(info.operations.length) },
    ];
  });

  function onUrlKey(e: KeyboardEvent) {
    // A bare Enter fetches; Ctrl/Cmd+Enter is the dialog's Generate and must reach it.
    if (e.key !== 'Enter' || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    e.stopPropagation();
    void source.fetchFromUrl();
  }
</script>

<Tabs items={TABS} value={tab} variant="segmented" size="sm" fill onSelect={(id) => onTab(id as SourceTab)} ariaLabel="Where the service is described" />

{#if tab === 'url'}
  <FormField label="Service address" hint="The running service — usually the address followed by ?wsdl">
    <div class="ss-url">
      <Input
        block
        size="sm"
        placeholder="http://host:8080/ws/service?wsdl"
        ariaLabel="WSDL address"
        bind:value={source.url}
        onkeydown={onUrlKey}
      />
      <Button variant="secondary" size="sm" loading={source.fetching} disabled={!source.url.trim()} onclick={() => void source.fetchFromUrl()}>
        Fetch
      </Button>
    </div>
  </FormField>
  {#if source.fetchError}<Alert variant="error" compact text={source.fetchError} />{/if}
{:else if tab === 'wsdl'}
  <FormField label="WSDL" hint="Gives the address, the SOAPAction, the service and port names — and the types, for the model classes">
    <Textarea framed minRows={6} maxRows={12} ariaLabel="WSDL" placeholder="<wsdl:definitions …>" bind:value={wsdl} />
  </FormField>
{:else}
  <FormField label="SOAP envelope" hint="Every value inside the operation becomes an argument. A WSDL pasted in its tab still gives the address and SOAPAction">
    <Textarea framed minRows={10} maxRows={18} ariaLabel="SOAP envelope" placeholder="<soapenv:Envelope …>" bind:value={envelope} />
  </FormField>
{/if}

{#if tab !== 'envelope'}
  {#if source.infoError}
    <Alert variant="warning" compact title="The WSDL could not be read" text={source.infoError} />
  {:else if info}
    <FormSection label="The service">
      <PropertyList {rows} />
    </FormSection>
    <FormSection label="Operation" hint="Picking one writes the request for it">
      <SoapOperationList operations={info.operations} bind:selected={operation} onpick={onPick} />
    </FormSection>
  {/if}
{/if}

<style>
  .ss-url { display: flex; gap: 6px; align-items: center; }
  .ss-url :global(:first-child) { flex: 1; min-width: 0; }
</style>
