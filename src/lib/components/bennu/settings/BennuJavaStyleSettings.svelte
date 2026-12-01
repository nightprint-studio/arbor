<script lang="ts">
  /**
   * Settings › Java › Code Style — how generated Java is written, by Generate and by every code
   * template, with a preview that reflects each choice.
   */
  import { Database, Wand2 } from 'lucide-svelte';
  import Button from '$lib/components/shared/ui/Button.svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import Select from '$lib/components/shared/ui/Select.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import SettingsSplit from '$lib/components/shared/ui/SettingsSplit.svelte';
  import { highlightCode } from '$lib/utils/highlight';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';

  /** Opens another settings page (the shell owns the navigation). */
  let { onGoTo }: { onGoTo?: (page: string) => void } = $props();

  const s = bennuSettingsStore;

  /** Whether the open project has Lombok — it changes the wording of one row, not whether it can
   *  be chosen: the setting is yours for every project, and each applies it only where Lombok is. */
  const hasLombok = $derived(projectStore.capabilities?.lombok ?? false);

  const indentUnit = $derived(s.indentStyle === 'tabs' ? '\t' : ' '.repeat(s.tabSize));

  /** A minimal class whose formatting reflects the cards above: final params, val / var locals,
   *  arrow switch, brace spacing, and the blank line between members. */
  const styleSnippet = $derived.by(() => {
    const i = indentUnit;
    const fin = s.finalParams ? 'final ' : '';
    // A local with an initializer — the only kind `val` and `var` can declare.
    const localDecl = s.useLombokVal ? 'val' : s.useLocalVar ? `${fin}var` : `${fin}Account`;
    // Spaces-in-braces only affects single-line bodies (the getter here).
    const openB = s.spaceInBraces ? '{ ' : '{';
    const closeB = s.spaceInBraces ? ' }' : '}';
    const gap = s.blankLineBetweenMembers ? '\n' : '';

    const getter = `${i}public String getName() ${openB}return this.name;${closeB}`;

    const copy = [
      `${i}public Account copy() {`,
      `${i}${i}${localDecl} copy = new Account();`,
      `${i}${i}copy.name = this.name;`,
      `${i}${i}return copy;`,
      `${i}}`,
    ].join('\n');

    const label = s.switchWithReturn
      ? [
          `${i}public String label(${fin}int code) {`,
          `${i}${i}return switch (code) {`,
          `${i}${i}${i}case 0 -> "off";`,
          `${i}${i}${i}default -> "on";`,
          `${i}${i}};`,
          `${i}}`,
        ].join('\n')
      : [
          `${i}public String label(${fin}int code) {`,
          `${i}${i}String result;`,
          `${i}${i}switch (code) {`,
          `${i}${i}${i}case 0: result = "off"; break;`,
          `${i}${i}${i}default: result = "on";`,
          `${i}${i}}`,
          `${i}${i}return result;`,
          `${i}}`,
        ].join('\n');

    return [
      'public class Account {',
      `${i}private String name;`,
      gap ? '' : null,
      getter,
      gap ? '' : null,
      copy,
      gap ? '' : null,
      label,
      '}',
    ].filter((l) => l !== null).join('\n');
  });
</script>

<div class="section-header">
  <h2>Code Style</h2>
  <p>How generated Java is written — by <strong>Generate</strong> and by every code template.</p>
</div>
<SettingsSplit>
<div class="card">
  <div class="card-section-title"><Wand2 size={12} /> Declarations</div>
  <FormRow label="Final generated params and locals" description="Declare the parameters and locals Bennu writes as final — Generate, templates, quick fixes, refactorings and generators.">
    <Toggle checked={s.finalParams} onchange={(v) => s.setFinalParams(v)} ariaLabel="Final generated params and locals" />
  </FormRow>
  <!-- Not disabled without Lombok: the setting is yours for every project, and each one applies it
       only where Lombok is — so the project open now decides the wording, not whether it can be
       chosen. -->
  <FormRow label="Use Lombok val for locals" description={hasLombok ? 'Declare generated locals with Lombok’s val, in projects that have Lombok.' : 'Declare generated locals with Lombok’s val, in projects that have Lombok — this one does not, so it keeps the type.'}>
    <Toggle checked={s.useLombokVal} onchange={(v) => s.setUseLombokVal(v)} ariaLabel="Use Lombok val for locals" />
  </FormRow>
  <FormRow label="Use var for locals" description="Declare generated locals with var in projects on Java 10 or later. Where Lombok’s val is chosen too and the project has Lombok, val wins.">
    <Toggle checked={s.useLocalVar} onchange={(v) => s.setUseLocalVar(v)} ariaLabel="Use var for locals" />
  </FormRow>
  <FormRow label="Switch with return" description="Write generated switches in the arrow style (case X ->) — templates and Replace if chain with switch — in projects on Java 14 or later.">
    <Toggle checked={s.switchWithReturn} onchange={(v) => s.setSwitchWithReturn(v)} ariaLabel="Switch with return" />
  </FormRow>
</div>
<div class="card">
  <div class="card-section-title"><Wand2 size={12} /> Spacing</div>
  <FormRow label="Spaces inside braces" description="Add a space just inside the braces on single-line generated bodies.">
    <Toggle checked={s.spaceInBraces} onchange={(v) => s.setSpaceInBraces(v)} ariaLabel="Spaces inside braces" />
  </FormRow>
  <FormRow label="Blank line between members" description="Separate each generated method with a blank line.">
    <Toggle checked={s.blankLineBetweenMembers} onchange={(v) => s.setBlankLineBetweenMembers(v)} ariaLabel="Blank line between members" />
  </FormRow>
</div>
<div class="card">
  <div class="card-section-title"><Database size={12} /> Entities</div>
  <FormRow label="Lombok accessors" description="@Getter / @Setter on a generated entity instead of written getters and setters.">
    <Toggle checked={s.entityLombok} onchange={(v) => s.setEntityLombok(v)} ariaLabel="Lombok accessors" />
  </FormRow>
  <FormRow label="Fluent accessors" description="name() and name(value) returning this, instead of getName() and setName(value).">
    <Toggle checked={s.entityFluent} onchange={(v) => s.setEntityFluent(v)} ariaLabel="Fluent accessors" />
  </FormRow>
  <FormRow label="Constructors" description="With one taking every column, the protected no-args constructor JPA needs is written too.">
    <Select value={s.entityConstructors} narrow ariaLabel="Constructors"
      options={[{ value: 'default', label: 'None (JPA default)' }, { value: 'all-args', label: 'All columns' }]}
      onchange={(v) => s.setEntityConstructors(v === 'all-args' ? 'all-args' : 'default')} />
  </FormRow>
  <FormRow label="Lombok builder" description={s.entityLombok ? '@Builder, with the constructors it needs.' : '@Builder, with the constructors it needs — only with Lombok accessors.'}>
    <Toggle checked={s.entityBuilder && s.entityLombok} disabled={!s.entityLombok} onchange={(v) => s.setEntityBuilder(v)} ariaLabel="Lombok builder" />
  </FormRow>
  <FormRow label="equals / hashCode" description="Over the id: equal only once persisted, hashed by class so a set survives the persist.">
    <Select value={s.entityEquals} narrow ariaLabel="equals and hashCode"
      options={[{ value: 'none', label: 'Not written' }, { value: 'id', label: 'By id' }]}
      onchange={(v) => s.setEntityEquals(v === 'id' ? 'id' : 'none')} />
  </FormRow>
</div>
<div class="card">
  <div class="card-section-title"><Wand2 size={12} /> Formatter</div>
  <p class="set-hint">
    What <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> does to a <code>.java</code> file — indentation, braces, wrapping,
    imports and more — has its own page, with a live preview. A language with a language server is formatted by it
    instead, reading the project's own <code>rustfmt.toml</code> or <code>.prettierrc</code>.
  </p>
  <div class="fmt-link">
    <Button variant="outline" size="sm" onclick={() => onGoTo?.('formatter')}>Open the Formatter settings…</Button>
  </div>
</div>
{#snippet preview()}
<div class="card">
  <div class="card-section-title"><Wand2 size={12} /> Preview</div>
  <pre class="set-snippet" aria-label="Java style preview"><code>{@html highlightCode(styleSnippet, 'java')}</code></pre>
</div>
{/snippet}
</SettingsSplit>
