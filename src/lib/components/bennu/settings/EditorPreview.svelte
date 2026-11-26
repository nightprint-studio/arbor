<script lang="ts">
  /**
   * A small editor that shows what Settings › Editor does: the code in colour, line numbers, the line
   * the caret is on, indentation guides, whitespace glyphs, the right margin, the caret itself, sticky
   * scroll and the overview strip. A fixed sample — the point is to see what a switch does to the
   * text, and the file you have open is the wrong place to look for that (it may have no tab, no
   * long line, no problem).
   */
  import type { CaretBlink, CaretStyle, CaretWidth } from '$lib/components/shared/ui/code-editor/caret';

  interface Props {
    fontSize: number;
    lineNumbers: boolean;
    problemMarkers: boolean;
    changeMarkers: boolean;
    currentLine: boolean;
    indentGuides: boolean;
    stickyScroll: boolean;
    overview: boolean;
    wordWrap: boolean;
    whitespace: boolean;
    rightMargin: number;
    tabSize: number;
    tabs: boolean;
    caretStyle: CaretStyle;
    caretWidth: CaretWidth;
    caretBlink: CaretBlink;
    caretColor: string;
  }
  let p: Props = $props();

  /** `[indent level, code]`. One long line, so wrapping and the margin have something to act on. */
  const SOURCE: [number, string][] = [
    [0, '@Service'],
    [0, 'public class OrderService {'],
    [1, 'private final OrderRepository repository;'],
    [0, ''],
    [1, '// TODO: cache the totals'],
    [1, 'public BigDecimal total(Long id) {'],
    [2, 'var order = repository.findById(id).orElseThrow();'],
    [2, 'int count = order.getLines().size();'],
    [2, 'return order.getLines().stream().map(Line::getAmount).reduce(BigDecimal.ZERO, BigDecimal::add).multiply(BigDecimal.valueOf(count));'],
    [1, '}'],
    [0, '}'],
  ];
  /** The line the caret is on (0-based), the line with a problem, the line changed since the commit. */
  const CARET_LINE = 7;
  const PROBLEM_LINE = 7;
  const CHANGED_LINE = 6;
  /** What sticky scroll pins: the enclosing signatures of the line the editor is scrolled to. */
  const STICKY = ['public class OrderService {', '    public BigDecimal total(Long id) {'];

  type Kind = 'k' | 't' | 'a' | 's' | 'n' | 'c' | '';
  const TOKEN =
    /(\/\/.*)|("(?:[^"\\]|\\.)*")|(@\w+)|\b(public|private|final|return|var|int|class|new|static)\b|\b([A-Z]\w*)\b|\b(\d+)\b/g;

  /** The code of one line as coloured pieces. */
  function pieces(code: string): { kind: Kind; text: string }[] {
    const out: { kind: Kind; text: string }[] = [];
    let at = 0;
    for (const m of code.matchAll(TOKEN)) {
      if (m.index > at) out.push({ kind: '', text: code.slice(at, m.index) });
      const kind: Kind = m[1] ? 'c' : m[2] ? 's' : m[3] ? 'a' : m[4] ? 'k' : m[5] ? 't' : 'n';
      out.push({ kind, text: m[0] });
      at = m.index + m[0].length;
    }
    if (at < code.length) out.push({ kind: '', text: code.slice(at) });
    return out;
  }

  const unit = $derived(Math.max(1, p.tabSize));
  const levels = (n: number) => Array.from({ length: n }, (_, i) => i);
  /** A space is a dot and a tab an arrow — the glyphs the real editor draws. */
  const dots = $derived('·'.repeat(unit));
  const caretPx = $derived(p.caretWidth === 'thick' ? 3 : p.caretWidth === 'normal' ? 2 : 1);
  const caretTone = $derived(
    p.caretColor === 'accent' ? 'var(--accent)' : p.caretColor.startsWith('#') ? p.caretColor : 'var(--text-primary)',
  );
</script>

<div class="ep" style:font-size="{p.fontSize}px" role="img" aria-label="Preview of the editor settings on a Java class">
  {#if p.stickyScroll}
    <div class="sticky" aria-hidden="true">
      {#each STICKY as line}<div class="row"><span class="code">{line}</span></div>{/each}
    </div>
  {/if}

  <div class="body">
    <div class="lines" class:wrap={p.wordWrap}>
      {#each SOURCE as [level, code], i}
        <div class="row" class:current={p.currentLine && i === CARET_LINE}>
          {#if p.lineNumbers || p.problemMarkers || p.changeMarkers}
            <div class="gutter" aria-hidden="true">
              {#if p.changeMarkers}<span class="bar" class:on={i === CHANGED_LINE}></span>{/if}
              {#if p.problemMarkers}<span class="dot" class:on={i === PROBLEM_LINE}></span>{/if}
              {#if p.lineNumbers}<span class="num">{i + 1}</span>{/if}
            </div>
          {/if}
          <div class="code">
            {#each levels(level) as n (n)}<span class="ind" class:guide={p.indentGuides} style:width="{unit}ch">{#if p.whitespace}{p.tabs ? '→' : dots}{/if}</span>{/each}{#each pieces(code) as piece}<span class={piece.kind}>{piece.text}</span>{/each}{#if i === CARET_LINE}<span
                class="caret {p.caretStyle} {p.caretBlink}"
                style:--caret-px="{caretPx}px"
                style:--caret-tone={caretTone}
              ></span>{/if}
          </div>
        </div>
      {/each}
      {#if p.rightMargin > 0}
        <span class="margin" style:left="calc({p.lineNumbers ? 3.2 : 0}em + 12px + {p.rightMargin}ch)" aria-hidden="true"></span>
      {/if}
    </div>
    {#if p.overview}
      <div class="overview" aria-hidden="true">
        <span style="top: 62%" class="mark err"></span>
        <span style="top: 34%" class="mark warn"></span>
      </div>
    {/if}
  </div>
</div>

<style>
  .ep {
    margin: 10px 14px 12px; background: var(--bg-base); border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md); overflow: hidden; user-select: none;
    font-family: var(--font-code); line-height: 1.55; color: var(--text-primary);
  }
  .sticky { border-bottom: 1px solid var(--border-subtle); background: var(--bg-elevated); padding: 2px 0; }
  .sticky .row { padding-left: 12px; white-space: pre; color: var(--text-secondary); }
  .body { position: relative; display: flex; }
  .lines { position: relative; flex: 1; min-width: 0; overflow-x: auto; padding: 6px 0; }
  .row { display: flex; align-items: baseline; min-height: 1.55em; }
  .row.current { background: color-mix(in srgb, var(--accent) 10%, transparent); }
  .gutter { display: flex; align-items: center; flex: none; padding: 0 8px 0 4px; gap: 2px; color: var(--text-muted); }
  .num { min-width: 2em; text-align: right; font-size: 0.9em; }
  .bar { width: 3px; align-self: stretch; border-radius: 1px; }
  .bar.on { background: var(--warning); }
  .dot { width: 8px; height: 8px; border-radius: 50%; }
  .dot.on { background: var(--danger); }
  .code { flex: 1; min-width: 0; white-space: pre; padding-right: 12px; }
  .row:not(:has(.gutter)) .code { padding-left: 12px; }
  .wrap .code { white-space: pre-wrap; overflow-wrap: anywhere; }
  .ind { display: inline-block; vertical-align: baseline; color: var(--text-muted); opacity: 0.55; overflow: hidden; white-space: pre; }
  .ind.guide { box-shadow: inset 1px 0 0 color-mix(in srgb, var(--text-muted) 40%, transparent); }
  .k { color: var(--syntax-keyword, #cc7832); }
  .t { color: var(--syntax-type, #4d78cc); }
  .a { color: var(--syntax-annotation, #bbb529); }
  .s { color: var(--syntax-string, #6a8759); }
  .n { color: var(--syntax-number, #6897bb); }
  .c { color: var(--text-muted); font-style: italic; }
  .margin { position: absolute; top: 0; bottom: 0; width: 0; border-left: 1px dashed color-mix(in srgb, var(--text-muted) 55%, transparent); pointer-events: none; }
  .overview { position: relative; width: 12px; flex: none; background: var(--bg-elevated); border-left: 1px solid var(--border-subtle); }
  .mark { position: absolute; left: 2px; right: 2px; height: 3px; border-radius: 1px; }
  .mark.err { background: var(--danger); }
  .mark.warn { background: var(--warning); }

  .caret { display: inline-block; vertical-align: text-bottom; background: var(--caret-tone); }
  .caret.line { width: var(--caret-px); height: 1.2em; }
  .caret.block { width: 1ch; height: 1.2em; opacity: 0.6; }
  .caret.underline { width: 1ch; height: var(--caret-px); }
  .caret.standard { animation: ep-blink 1.06s steps(1) infinite; }
  .caret.smooth { animation: ep-fade 1.06s ease-in-out infinite; }
  .caret.solid { animation: none; }
  @keyframes ep-blink { 50% { opacity: 0; } }
  @keyframes ep-fade { 50% { opacity: 0.1; } }
  @media (prefers-reduced-motion: reduce) { .caret { animation: none !important; } }
</style>
