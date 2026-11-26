<script lang="ts">
  /**
   * What the Java editor draws on top of the code, with each switch of Settings › Java › Editor aids:
   * parameter and type hints, the usage count above a member, the profiler's number after a measured
   * line, and the import block folded to one row. A fixed sample — the point is to see what a switch
   * adds to the text, not to render the user's file.
   */
  interface Props {
    inlayHints: boolean;
    usageCounts: boolean;
    profilerHints: boolean;
    foldImports: boolean;
  }
  let { inlayHints, usageCounts, profilerHints, foldImports }: Props = $props();
</script>

<div class="aids" role="img" aria-label="Preview of the editor aids on a Java class">
  {#if foldImports}
    <div class="ln"><span class="k">import</span> java.util.List;<span class="fold">… +2 imports</span></div>
  {:else}
    <div class="ln"><span class="k">import</span> java.util.List;</div>
    <div class="ln"><span class="k">import</span> java.util.Optional;</div>
    <div class="ln"><span class="k">import</span> org.springframework.stereotype.Service;</div>
  {/if}
  <div class="ln"></div>
  <div class="ln"><span class="a">@Service</span></div>
  <div class="ln"><span class="k">public class</span> <span class="t">PraticaService</span> {'{'}</div>
  <div class="ln" style="--i:1"><span class="k">private final</span> <span class="t">PraticaRepository</span> repository;</div>
  <div class="ln"></div>
  {#if usageCounts}<div class="ln lens" style="--i:1">4 usages</div>{/if}
  <div class="ln row" style="--i:1">
    <span class="grow"><span class="k">public</span> <span class="t">List</span>&lt;<span class="t">Pratica</span>&gt; aperte(<span class="t">String</span> stato, <span class="k">int</span> pagina) {'{'}</span>
    {#if profilerHints}<span class="prof hot">● 38 ms</span>{/if}
  </div>
  <div class="ln" style="--i:2"><span class="k">var</span> chiave{#if inlayHints}<span class="hint">: String</span>{/if} = stato.trim();</div>
  <div class="ln" style="--i:2"><span class="k">int</span> limite = pagina * <span class="n">20</span>;</div>
  <div class="ln row" style="--i:2">
    <span class="grow"><span class="k">return</span> repository.findByStato({#if inlayHints}<span class="hint">stato:</span>{/if}chiave, {#if inlayHints}<span class="hint">limite:</span>{/if}limite);</span>
    {#if profilerHints}<span class="prof">● 12 ms</span>{/if}
  </div>
  <div class="ln" style="--i:1">{'}'}</div>
  <div class="ln">{'}'}</div>
</div>

<style>
  .aids {
    margin: 10px 14px 12px; padding: 10px 0;
    background: var(--bg-base); border: 1px solid var(--border-subtle); border-radius: var(--radius-md);
    font-family: var(--font-code); font-size: var(--font-size-sm); line-height: 1.6;
    color: var(--text-primary); overflow-x: auto; user-select: none;
  }
  /* Indented by a variable, not by leading spaces: the template compiler collapses whitespace at the start
     of an element's text, so spaces typed into the markup never reach the screen. */
  .ln { white-space: pre; padding: 0 12px 0 calc(12px + var(--i, 0) * 4ch); min-height: 1.6em; }
  /* A line with a number after it: the number follows the code, as in the editor. The code never
     shrinks (it is `pre`, so a shrunk box would let it spill over the number); a narrow pane scrolls. */
  .ln.row { display: flex; align-items: baseline; }
  .grow { flex: 0 0 auto; }
  .k { color: var(--syntax-keyword, #cc7832); }
  .t { color: var(--syntax-type, #4d78cc); }
  .a { color: var(--syntax-annotation, #bbb529); }
  .n { color: var(--syntax-number, #6897bb); }
  .hint {
    color: var(--text-secondary); font-style: italic; font-size: var(--font-size-xs);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    border-radius: var(--radius-sm); padding: 0 4px; margin: 0 3px 0 1px;
  }
  .lens { color: var(--text-muted); font-size: var(--font-size-xs); }
  .fold {
    color: var(--text-muted); background: var(--bg-hover); border-radius: var(--radius-sm);
    padding: 0 6px; margin-left: 8px; font-size: var(--font-size-xs);
  }
  .prof { color: var(--success); font-size: var(--font-size-xs); margin-left: 16px; }
  .prof.hot { color: var(--warning); }
</style>
