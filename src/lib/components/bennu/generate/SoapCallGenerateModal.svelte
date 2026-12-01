<script lang="ts">
  /**
   * Generate a SOAP call — from the running service, a WSDL, or a pasted envelope.
   *
   * Three panes, left to right in the order the questions come: where the service is described and which
   * operation to call (`soap/SoapSource`); what the call is written with and how the answer is read; and
   * the Java that results, a tab per file. The operation gives the namespace, the SOAPAction and the arguments
   * (every value in the request becomes one); the WSDL gives the address, the service and port names, and
   * the types for the model classes, which are written the way the project writes its own.
   *
   * Variants: the JDK HttpClient with the envelope in a text block, Spring-WS, WebClient, CXF Dispatch or a
   * generated CXF port, Apache HttpClient; optionally a WS-Security UsernameToken, and the response read by
   * XPath, unmarshalled with JAXB, or returned as XML.
   */
  import { onMount } from 'svelte';
  import { FileCode2 } from 'lucide-svelte';
  import Alert from '$lib/components/shared/ui/Alert.svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import FormField from '$lib/components/shared/ui/FormField.svelte';
  import FormSection from '$lib/components/shared/ui/FormSection.svelte';
  import Input from '$lib/components/shared/ui/Input.svelte';
  import NumberStepper from '$lib/components/shared/ui/NumberStepper.svelte';
  import PropertyList, { type PropertyRow } from '$lib/components/shared/ui/PropertyList.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { createGeneratorSession, type GeneratorHost } from '$lib/stores/bennu/generator-session.svelte';
  import FieldRows from './FieldRows.svelte';
  import GeneratorShell from './GeneratorShell.svelte';
  import PackageField from '../packages/PackageField.svelte';
  import SoapSource from './soap/SoapSource.svelte';
  import type { SourceTab } from './soap/operations';
  import { createSoapSource } from './soap/soap-source.svelte';

  interface Options {
    envelope: string;
    wsdl: string;
    variant: string;
    class_name: string;
    package: string;
    endpoint: string;
    soap_action: string;
    ws_security: boolean;
    response: string;
    response_fields: { name: string; ty: string }[];
    response_type: string;
    timeout_seconds: number;
    from_wsdl: boolean;
    operation: string;
    soap12: boolean;
    models: boolean;
    model_package: string;
  }

  let { host, onClose }: { host: GeneratorHost; onClose: () => void } = $props();

  const session = createGeneratorSession<Options>('soap-call', host);
  onMount(() => void session.open());
  const o = $derived(session.options);

  // ── The source: the first pane ──────────────────────────────────────────────
  const source = createSoapSource(() => session.options);
  const info = $derived(source.info);
  const hasOperations = $derived((info?.operations.length ?? 0) > 0);

  let tab = $state<SourceTab>('url');

  /** A WSDL's operations write the request, an envelope is the request: the tab decides which. */
  function onTab(next: SourceTab) {
    tab = next;
    o.from_wsdl = next !== 'envelope' && hasOperations;
  }
  function onPick(name: string) {
    o.operation = name;
    o.from_wsdl = true;
  }
  // A WSDL that has just been read is used for the request, unless the envelope is what is being typed.
  $effect(() => {
    if (tab !== 'envelope' && hasOperations && session.opened && !o.from_wsdl) o.from_wsdl = true;
  });

  // ── What the call is written with ───────────────────────────────────────────
  const VARIANTS = [
    { value: 'jdk', label: 'JDK HttpClient', description: 'java.net.http, the envelope in a text block — no dependency' },
    { value: 'webservicetemplate', label: 'Spring-WS WebServiceTemplate', description: 'Sends the payload, reads the response source' },
    { value: 'webclient', label: 'Spring WebClient', description: 'Reactive, over Spring WebFlux' },
    { value: 'cxf-dispatch', label: 'CXF / JAX-WS Dispatch', description: 'A Dispatch on the service and port, no generated classes' },
    { value: 'cxf-port', label: 'CXF generated port', description: 'The typed port wsimport or cxf-codegen writes' },
    { value: 'apache', label: 'Apache HttpClient 5', description: 'Classic HttpClient, the envelope as the entity' },
  ];
  const RESPONSES = [
    { value: 'xpath', label: 'XPath' },
    { value: 'jaxb', label: 'JAXB' },
    { value: 'raw', label: 'Raw XML' },
  ];
  const VERSIONS = [
    { value: '1.1', label: 'SOAP 1.1' },
    { value: '1.2', label: 'SOAP 1.2' },
  ];

  /** The values of the request, as the arguments of the call they become. */
  const valueRows = $derived.by((): PropertyRow[] =>
    (source.request?.values ?? []).map((v) => ({
      label: v.name,
      value: v.sample ? `<${v.element}> ${v.sample}` : `<${v.element}>`,
      wrap: true,
    })),
  );
  const requestHint = $derived(
    source.request
      ? `${source.request.operation} · SOAP ${source.request.version} — each value becomes an argument`
      : 'Each value in the request becomes an argument',
  );

  /** The classes the WSDL's types became: every file of the preview but the client itself. */
  const modelFiles = $derived((session.preview?.files ?? []).slice(1).map((f) => f.name));
</script>

<GeneratorShell
  {session}
  icon={FileCode2}
  title="SOAP call"
  {onClose}
  width="min(1560px, 97vw)"
  height="min(780px, 92vh)"
>
  {#snippet lead()}
    <SoapSource
      {source}
      bind:wsdl={o.wsdl}
      bind:envelope={o.envelope}
      bind:operation={o.operation}
      {tab}
      {onTab}
      {onPick}
    />
  {/snippet}

  {#snippet form()}
    <FormSection label="Call" first>
      <RadioGroup bind:value={o.variant} options={VARIANTS} appearance="card" direction="vertical" size="sm" block />
      <FormField label="Endpoint"><Input block size="sm" placeholder="from the WSDL" ariaLabel="Endpoint" bind:value={o.endpoint} /></FormField>
      <FormField label="SOAPAction"><Input block size="sm" placeholder="from the WSDL" ariaLabel="SOAPAction" bind:value={o.soap_action} /></FormField>
      {#if o.from_wsdl}
        <RadioGroup
          value={o.soap12 ? '1.2' : '1.1'}
          options={VERSIONS}
          appearance="segment"
          size="sm"
          block
          onchange={(v) => (o.soap12 = v === '1.2')}
        />
      {/if}
      <Toggle bind:checked={o.ws_security} size="sm" label="WS-Security UsernameToken" description="Plain-text password, username and password as arguments of the constructor" />
      <FormField label="Timeout (seconds)">
        <NumberStepper value={o.timeout_seconds} min={1} max={3600} size="sm" onchange={(v) => (o.timeout_seconds = v)} ariaLabel="Timeout" />
      </FormField>
    </FormSection>

    {#if valueRows.length > 0}
      <FormSection label="Arguments" hint={requestHint}>
        <PropertyList rows={valueRows} />
      </FormSection>
    {:else if source.requestError}
      <FormSection label="Arguments">
        <Alert variant="warning" compact text={source.requestError} />
      </FormSection>
    {/if}

    {#if o.variant !== 'cxf-port'}
      <FormSection label="Response">
        <RadioGroup bind:value={o.response} options={RESPONSES} appearance="segment" size="sm" block />
        {#if o.response === 'xpath'}
          <FieldRows bind:items={o.response_fields} ariaLabel="Value" addLabel="Value" namePlaceholder="name" typePlaceholder="XPath, e.g. //*[local-name()='Temp']" />
        {:else if o.response === 'jaxb'}
          <FormField label="Unmarshal the first element of the Body to" hint="Left empty, it is the class the WSDL names for the response, or <Operation>Response">
            <Input block size="sm" placeholder="from the WSDL" ariaLabel="Response type" bind:value={o.response_type} />
          </FormField>
        {/if}
      </FormSection>
    {/if}

    <FormSection label="Classes">
      <FormField label="Name"><Input block size="sm" placeholder="derived from the operation" ariaLabel="Class name" bind:value={o.class_name} /></FormField>
      <FormField label="Package"><PackageField value={o.package} onchange={(p) => (o.package = p)} /></FormField>
      {#if o.response === 'jaxb' && o.variant !== 'cxf-port' && info}
        <Toggle bind:checked={o.models} size="sm" label="Write the model classes" description="The WSDL's types as JAXB classes and enums, written the way this project writes them (Lombok if it has it)" />
        {#if o.models}
          <FormField label="Model package"><Input block size="sm" placeholder="<package>.model" ariaLabel="Model package" bind:value={o.model_package} /></FormField>
          {#if modelFiles.length > 0}
            <div class="sc-classes" aria-label="Model classes written">
              {#each modelFiles as name (name)}
                <Badge variant="tone" tone="neutral" size="sm" label={name.replace(/\.java$/, '')} />
              {/each}
            </div>
          {/if}
          {#if info.unresolved.length}
            <Alert variant="warning" compact>{info.unresolved.join(', ')} come from a schema the WSDL imports and does not contain: typed Object.</Alert>
          {/if}
        {/if}
      {/if}
    </FormSection>
  {/snippet}
</GeneratorShell>

<style>
  .sc-classes { display: flex; flex-wrap: wrap; gap: 5px; }
</style>
