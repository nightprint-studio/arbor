<script lang="ts">
  /** Settings › HTTP files — what a `.http` buffer shows: the request blocks, the URL colours, the resolved URL and the rows above a request. */
  import { Eye, Rows3 } from 'lucide-svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';

  const s = bennuSettingsStore;
  const h = $derived(s.http);
</script>

<div class="section-header">
  <h2>HTTP files</h2>
  <p>What a <code>.http</code> / <code>.rest</code> file shows around its requests. Running them, environments and the response panel are not affected.</p>
</div>

<div class="card">
  <div class="card-section-title"><Eye size={12} /> In the text</div>
  <FormRow label="Tint each request" description="A background and an edge in the colour of the verb, over the whole request.">
    <Toggle checked={h.tint} onchange={(v) => s.setHttp('tint', v)} ariaLabel="Tint each request" />
  </FormRow>
  <FormRow label="Colour the URL part by part" description="Host, path segments, query keys and values, and the {{variables}} wherever they are.">
    <Toggle checked={h.urlColors} onchange={(v) => s.setHttp('urlColors', v)} ariaLabel="Colour the URL part by part" />
  </FormRow>
  <FormRow label="Show the resolved URL" description="After the request line, the address it goes to once the variables the file defines are filled in.">
    <Toggle checked={h.resolvedUrl} onchange={(v) => s.setHttp('resolvedUrl', v)} ariaLabel="Show the resolved URL" />
  </FormRow>
</div>

<div class="card">
  <div class="card-section-title"><Rows3 size={12} /> Rows above a request</div>
  <FormRow label="Run" description="▶ Run, beside the ▶ in the gutter.">
    <Toggle checked={h.lensRun} onchange={(v) => s.setHttp('lensRun', v)} ariaLabel="Run row" />
  </FormRow>
  <FormRow label="Last answer" description="The status and time of the last run of the request.">
    <Toggle checked={h.lensAnswer} onchange={(v) => s.setHttp('lensAnswer', v)} ariaLabel="Last answer row" />
  </FormRow>
  <FormRow label="cURL" description="Copy the request as a curl command.">
    <Toggle checked={h.lensCurl} onchange={(v) => s.setHttp('lensCurl', v)} ariaLabel="cURL row" />
  </FormRow>
  <FormRow label="Spring handler" description="The controller method that answers the request, when the project has one that matches.">
    <Toggle checked={h.lensController} onchange={(v) => s.setHttp('lensController', v)} ariaLabel="Spring handler row" />
  </FormRow>
  <FormRow label="Usages" description="How many times a variable or a named request is used, over its definition.">
    <Toggle checked={h.lensUsages} onchange={(v) => s.setHttp('lensUsages', v)} ariaLabel="Usages row" />
  </FormRow>
</div>
