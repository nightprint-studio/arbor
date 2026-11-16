<script lang="ts">
  /**
   * Settings — what the field opened with `Alt+Shift+K` does on its own. The values live in the Bennu config file
   * through the settings store, like every other setting; this tab only shows them where the commands are tuned.
   * Tab walks the switches in order, Space flips one.
   */
  import FormSection from '$lib/components/shared/ui/FormSection.svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import NumberStepper from '$lib/components/shared/ui/NumberStepper.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
  import type { CommandsSettings } from '$lib/stores/bennu/commands-settings';

  const s = bennuSettingsStore;

  type Switch = Exclude<keyof CommandsSettings, 'debounceMs'>;
  const SWITCHES: readonly { key: Switch; label: string; description: string }[] = [
    { key: 'enabled', label: 'Short commands', description: 'Alt+Shift+K opens the field in a Java editor.' },
    { key: 'hints', label: 'Word hints', description: 'While a word is typed, the words that finish it show under the field.' },
    { key: 'suggest', label: 'Suggest commands', description: 'With nothing typed yet, commands that fit where the caret is.' },
    { key: 'comment', label: 'Commands in comments', description: 'A // comment under the caret is the command, and the code takes its place.' },
    { key: 'format', label: 'Format the code written', description: 'The code a command writes is laid out by the formatter, in the project’s style.' },
  ];
</script>

<div class="settings">
  <FormSection label="The field" boxed first>
    {#each SWITCHES as sw (sw.key)}
      <FormRow label={sw.label} description={sw.description}>
        <Toggle
          checked={s.commands[sw.key]}
          disabled={sw.key !== 'enabled' && !s.commands.enabled}
          onchange={(v) => s.setCommands(sw.key, v)}
          ariaLabel={sw.label}
        />
      </FormRow>
    {/each}
    <FormRow label="Pause before reading" description="How long after the last key the command is read. Shorter answers sooner; longer reads fewer half-typed words.">
      <NumberStepper
        value={s.commands.debounceMs}
        min={80}
        max={1000}
        step={20}
        suffix="ms"
        disabled={!s.commands.enabled}
        ariaLabel="Pause before reading, in milliseconds"
        onchange={(v) => s.setCommands('debounceMs', v)}
      />
    </FormRow>
  </FormSection>

  <FormSection label="Learning" boxed>
    <FormRow label="Learn from corrections" description="What you do with an answer counts: the kinds you keep come first next time, and a value you swap for another teaches the word its meaning. The same switch as ghost text’s, in Settings › Completion › Learning — turning it off here turns it off there too.">
      <Toggle checked={s.flc.learn} onchange={(v) => s.setFlc('learn', v)} ariaLabel="Learn from corrections" />
    </FormRow>
  </FormSection>
</div>

<style>
  .settings { height: 100%; min-height: 0; overflow-y: auto; padding: 0 2px 8px; }
</style>
