<script lang="ts">
  /**
   * SuggestInput — a text field that offers completions while you type, built from `Input` and
   * `SuggestionList`. The owner decides *what* to offer (`suggest`, a pure function of the text and the
   * caret); this draws the list under the field, keeps the focus in the field, and does the replacing.
   *
   * Keys: ↓ ↑ move, Enter or Tab pick, Esc closes the list (and only the list). The list is `position: fixed`,
   * so a field inside a scrolling table is not clipped by it.
   */
  import Input from './Input.svelte';
  import SuggestionList, { type Suggestion } from './SuggestionList.svelte';

  /** What to offer: the range of the text the pick replaces, and the rows (`id` is the text inserted). */
  export interface SuggestResult {
    from: number;
    to: number;
    items: Suggestion[];
  }

  interface Props {
    value: string;
    suggest: (text: string, caret: number) => SuggestResult | null;
    oninput: (value: string) => void;
    placeholder?: string;
    size?: 'sm' | 'md';
    quiet?: boolean;
    ariaLabel?: string;
    /** Shown under the field, which turns red. */
    error?: string | null;
    /** Keys the list does not take — all of them while it is closed, since it only takes the arrows,
     *  Enter, Tab and Esc while it is open. */
    onkeydown?: (e: KeyboardEvent) => void;
    /** Passed to the input — `data-modal-autofocus`, say. */
    attrs?: Record<string, unknown>;
  }

  let { value, suggest, oninput, placeholder, size = 'sm', quiet = false, ariaLabel, error, onkeydown: onkey, attrs }: Props = $props();

  const uid = `sg-${Math.random().toString(36).slice(2, 8)}`;
  let host = $state<HTMLElement | undefined>(undefined);
  let element = $state<HTMLInputElement | undefined>(undefined);
  let result = $state<SuggestResult | null>(null);
  let active = $state(0);
  let dismissed = $state(false);
  /** The user typed, or moved through the list, since the field took the focus. */
  let engaged = false;
  let box = $state({ left: 0, top: 0, width: 240 });

  function refresh() {
    const el = element;
    if (!el || document.activeElement !== el) { result = null; return; }
    const r = suggest(el.value, el.selectionStart ?? el.value.length);
    result = r && r.items.length ? r : null;
    active = 0;
    if (result && host) {
      const rect = host.getBoundingClientRect();
      box = { left: rect.left, top: rect.bottom + 2, width: Math.max(rect.width, 260) };
    }
  }

  function pick(item: Suggestion) {
    if (!result) return;
    const next = value.slice(0, result.from) + item.id + value.slice(result.to);
    const caret = result.from + item.id.length;
    result = null;
    oninput(next);
    queueMicrotask(() => element?.setSelectionRange(caret, caret));
  }

  function onkeydown(e: KeyboardEvent) {
    // A chord is never the list's: Ctrl+Enter submits the form, Shift+Enter is the owner's own.
    const chord = (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) && e.key !== 'Tab';
    if (!result || dismissed || chord) { onkey?.(e); return; }
    const n = result.items.length;
    if (e.key === 'ArrowDown') { active = (active + 1) % n; engaged = true; e.preventDefault(); }
    else if (e.key === 'ArrowUp') { active = (active - 1 + n) % n; engaged = true; e.preventDefault(); }
    // Tab completes only what the user is working on — something typed or an item reached with the
    // arrows. Tabbing THROUGH a filled field must move on and leave its value alone, not swap it for the
    // first suggestion the focus happened to open.
    else if (e.key === 'Enter' || (e.key === 'Tab' && engaged)) { pick(result.items[active]); e.preventDefault(); }
    else if (e.key === 'Escape') { result = null; dismissed = true; e.preventDefault(); e.stopPropagation(); }
  }
</script>

<div class="si" bind:this={host}>
  <Input
    {value}
    bind:element
    {placeholder}
    {size}
    {quiet}
    {ariaLabel}
    {error}
    {attrs}
    oninput={(v) => { dismissed = false; engaged = true; oninput(v); queueMicrotask(refresh); }}
    onkeydown={onkeydown}
    onfocus={() => { dismissed = false; engaged = false; refresh(); }}
    onblur={() => { result = null; }}
  />
  {#if result && !dismissed}
    <div class="si-pop" style:left="{box.left}px" style:top="{box.top}px" style:width="{box.width}px">
      <SuggestionList items={result.items} {active} id={uid} ariaLabel="Suggestions" onpick={pick} />
    </div>
  {/if}
</div>

<style>
  .si { min-width: 0; }
  .si-pop { position: fixed; z-index: var(--z-menu, 1000); }
</style>
