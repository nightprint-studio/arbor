<script lang="ts">
  /**
   * LiquidGlass — a surface that refracts what is behind it, like a lens of liquid glass rather than
   * frosted glass: the background bends at the edges and splits slightly into its colours, the rim
   * catches the light, and a sheen sweeps across when `sweep` changes.
   *
   * ⚠️ EXCEPTION ON TRIAL to the "no `backdrop-filter`" rule (CLAUDE.md, hard rule 6). Refraction
   * needs the pixels behind the element, and only `backdrop-filter` has them. It is allowed here for
   * one short-lived overlay at a time (Bennu's Ctrl+Tab switcher) while its cost on WebView2 is
   * measured — keep it on overlays that are open for seconds, never on chrome that is always on
   * screen. The filter itself is static: nothing behind or inside the glass animates the backdrop,
   * so it is computed when the overlay opens, not on every frame.
   *
   * Without `backdrop-filter` support the surface falls back to a plain translucent panel.
   */
  import type { Snippet } from 'svelte';

  interface Props {
    /** Corner radius, px. Default 28. */
    radius?: number;
    /** How strongly the background bends, 0..2. Default 1. */
    depth?: number;
    /** Change it to sweep a highlight across the glass (the selection index, say). */
    sweep?: unknown;
    /** Extra class on the root. */
    class?: string;
    children: Snippet;
  }

  let { radius = 28, depth = 1, sweep, class: cls = '', children }: Props = $props();

  // One filter per instance: an SVG filter is looked up by id across the whole document.
  const id = `liquid-glass-${Math.random().toString(36).slice(2, 10)}`;
  const scale = $derived(Math.max(0, Math.min(2, depth)) * 34);
</script>

<div class="lg {cls}" style:--lg-radius="{radius}px" style:--lg-filter="url(#{id})">
  <svg class="lg-defs" aria-hidden="true" focusable="false" width="0" height="0">
    <filter id={id} x="-5%" y="-5%" width="110%" height="110%" color-interpolation-filters="sRGB">
      <!-- A slow, smooth noise field: the "liquid" the background is seen through. -->
      <feTurbulence type="fractalNoise" baseFrequency="0.006 0.009" numOctaves="2" seed="11" result="noise" />
      <feGaussianBlur in="noise" stdDeviation="3" result="field" />
      <!-- Each colour bent by a slightly different amount: the faint rainbow fringe of real glass. -->
      <feDisplacementMap in="SourceGraphic" in2="field" scale={scale} xChannelSelector="R" yChannelSelector="G" result="bentR" />
      <feDisplacementMap in="SourceGraphic" in2="field" scale={scale * 0.93} xChannelSelector="R" yChannelSelector="G" result="bentG" />
      <feDisplacementMap in="SourceGraphic" in2="field" scale={scale * 0.86} xChannelSelector="R" yChannelSelector="G" result="bentB" />
      <feColorMatrix in="bentR" type="matrix" values="1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0" result="r" />
      <feColorMatrix in="bentG" type="matrix" values="0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0" result="g" />
      <feColorMatrix in="bentB" type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0" result="b" />
      <feBlend in="r" in2="g" mode="screen" result="rg" />
      <feBlend in="rg" in2="b" mode="screen" />
    </filter>
  </svg>
  <span class="lg-tint" aria-hidden="true"></span>
  {#key sweep}<span class="lg-sheen" aria-hidden="true"></span>{/key}
  <span class="lg-rim" aria-hidden="true"></span>
  <div class="lg-content">{@render children()}</div>
</div>

<style>
  .lg {
    position: relative;
    isolation: isolate;
    border-radius: var(--lg-radius);
    overflow: hidden;
    /* The exception — see the component doc. Bend, then soften a little, then lift the colours so the
       glass reads as clear rather than grey. */
    backdrop-filter: var(--lg-filter) blur(2px) saturate(170%) brightness(1.08);
    box-shadow:
      0 24px 60px rgba(0, 0, 0, 0.45),
      0 2px 8px rgba(0, 0, 0, 0.25);
  }
  @supports not (backdrop-filter: blur(1px)) {
    .lg { background: color-mix(in srgb, var(--bg-elevated) 88%, transparent); }
  }
  .lg-defs { position: absolute; width: 0; height: 0; overflow: hidden; }

  /* A whisper of tint, lighter at the top where the light comes from. */
  .lg-tint {
    position: absolute; inset: 0; z-index: 0; pointer-events: none;
    background: linear-gradient(170deg, rgba(255, 255, 255, 0.14), rgba(255, 255, 255, 0.04) 45%, rgba(0, 0, 0, 0.12));
  }

  /* The rim: a bright edge top-left, a darker one bottom-right, and an inner glow — the thickness of
     the glass. */
  .lg-rim {
    position: absolute; inset: 0; z-index: 2; pointer-events: none; border-radius: inherit;
    box-shadow:
      inset 1px 1px 0 rgba(255, 255, 255, 0.45),
      inset -1px -1px 0 rgba(255, 255, 255, 0.12),
      inset 0 0 22px rgba(255, 255, 255, 0.10),
      inset 0 -14px 28px rgba(0, 0, 0, 0.16);
  }

  /* One pass of light across the glass, each time `sweep` changes. Transform and opacity only. */
  .lg-sheen {
    position: absolute; top: -20%; bottom: -20%; left: 0; width: 38%; z-index: 1; pointer-events: none;
    background: linear-gradient(100deg, transparent, rgba(255, 255, 255, 0.16) 45%, rgba(255, 255, 255, 0.05) 60%, transparent);
    transform: translateX(-120%) skewX(-12deg);
    animation: lg-sweep 700ms cubic-bezier(0.25, 0.8, 0.3, 1) both;
  }

  .lg-content { position: relative; z-index: 3; }

  @keyframes lg-sweep {
    from { transform: translateX(-120%) skewX(-12deg); opacity: 1; }
    to   { transform: translateX(330%) skewX(-12deg); opacity: 0; }
  }
  @media (prefers-reduced-motion: reduce) {
    .lg-sheen { animation: none; opacity: 0; }
  }
</style>
