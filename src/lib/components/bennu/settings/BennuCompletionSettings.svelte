<script lang="ts">
  /** Settings › Editor › Completion — when the popup appears and how it matches what you type, for every language.
   *  The Java half (imports, ranking, ghost text, learning) is under Java › Completion. */
  import { ListTree } from 'lucide-svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import NumberStepper from '$lib/components/shared/ui/NumberStepper.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';

  const s = bennuSettingsStore;
</script>

<div class="section-header">
  <h2>Completion</h2>
  <p>When the completion popup appears and how it matches what you type, in every language. What completion does with Java — imports, smart suggestions, ghost text, learning — is under <strong>Java › Completion</strong>.</p>
</div>
<div class="card">
  <div class="card-section-title"><ListTree size={12} /> Popup</div>
  <FormRow label="Auto-popup on typing" description="Show suggestions automatically as you type an identifier.">
    <Toggle checked={s.autoPopup} onchange={(v) => s.setAutoPopup(v)} ariaLabel="Auto-popup on typing" />
  </FormRow>
  <FormRow label="Popup delay" description="How long to wait before the auto-popup opens.">
    <NumberStepper value={s.popupDelayMs} min={0} max={2000} step={50} narrow suffix="ms"
                   disabled={!s.autoPopup}
                   onchange={(v) => s.setPopupDelayMs(v)} ariaLabel="Popup delay in milliseconds" />
  </FormRow>
  <FormRow label="Case-sensitive matching" description="Require the prefix's case to match the candidate. Abbreviations are matched whatever case you type them in either way — the word is the template's name, not a symbol in your code.">
    <Toggle checked={s.caseSensitive} onchange={(v) => s.setCaseSensitive(v)} ariaLabel="Case-sensitive matching" />
  </FormRow>
</div>
