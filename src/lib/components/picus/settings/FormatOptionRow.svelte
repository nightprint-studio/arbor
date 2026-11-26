<script lang="ts">
  /**
   * One formatter option as a settings row — the control follows the option's kind, so the page
   * renders the whole catalogue without a hand-written row.
   *
   * Beside the control: a badge when the project's own override decides the value, and a reset
   * button when the scope being edited has a value of its own to undo.
   */
  import { RotateCcw } from 'lucide-svelte';
  import Badge from '$lib/components/shared/ui/Badge.svelte';
  import FormRow from '$lib/components/shared/ui/FormRow.svelte';
  import IconButton from '$lib/components/shared/ui/IconButton.svelte';
  import NumberStepper from '$lib/components/shared/ui/NumberStepper.svelte';
  import RadioGroup from '$lib/components/shared/ui/RadioGroup.svelte';
  import Select from '$lib/components/shared/ui/Select.svelte';
  import Toggle from '$lib/components/shared/ui/Toggle.svelte';
  import { describeValue, type FormatOption } from '../format-options';
  import type { FormatScope } from '$lib/stores/picus/format-style.svelte';
  import type { FormatLayer } from '$lib/types/picus-format';

  interface Props {
    option: FormatOption;
    value: unknown;
    /** Which layer decides the effective value. */
    layer: FormatLayer;
    /** What the effective value is — the badge's tooltip names it when it is not the one shown. */
    effectiveValue: unknown;
    scope: FormatScope;
    /** The scope being edited has a value of its own here. */
    modified: boolean;
    onchange: (value: unknown) => void;
    onreset: () => void;
  }

  let { option, value, layer, effectiveValue, scope, modified, onchange, onreset }: Props = $props();

  /** Segments read better than a dropdown while there are only a few, short choices. */
  const SEGMENT_MAX = 3;

  const showBadge = $derived(layer === 'project');
  const badgeTip = $derived(
    scope === 'project'
      ? 'Value comes from this project’s style'
      : `In the open project, its own style sets this to ${describeValue(option.key, effectiveValue)}`,
  );

  const segmented = $derived(option.kind === 'enum' && option.choices.length <= SEGMENT_MAX);
</script>

<FormRow label={option.label} description={option.description}>
  <div class="fo-ctl">
    {#if showBadge}
      <Badge variant="tone" tone="accent" size="sm" label="project" tooltip={badgeTip} />
    {/if}
    {#if modified}
      <IconButton tooltip={scope === 'project' ? 'Use the global style' : 'Back to the default'} size={22} onclick={onreset}>
        <RotateCcw size={12} />
      </IconButton>
    {/if}

    {#if option.kind === 'bool'}
      <Toggle checked={value as boolean} onchange={(v) => onchange(v)} ariaLabel={option.label} />
    {:else if option.kind === 'int'}
      <NumberStepper value={value as number} min={option.min} max={option.max} step={option.step ?? 1}
                     suffix={option.suffix} narrow onchange={(v) => onchange(v)} ariaLabel={option.label} />
    {:else if option.kind === 'enum' && segmented}
      <RadioGroup value={value as string} options={option.choices} size="sm" nowrap
                  onchange={(v) => onchange(v)} />
    {:else if option.kind === 'enum'}
      <Select value={value as string} options={option.choices} size="sm" narrow
              onchange={(v) => onchange(v)} ariaLabel={option.label} />
    {/if}
  </div>
</FormRow>

<style>
  .fo-ctl { display: flex; align-items: center; gap: 6px; }
</style>
