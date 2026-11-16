/**
 * The colours of Patina, from Patina.
 *
 * A `.ptn` is coloured by Patina's own rule (`patina_syntax::highlight`), which the Patina package exports and `bennu-be`
 * turns into semantic tokens of class `ptn-<kind>` (`cm-tok-ptn-<kind>` on the page). The palette comes from the same
 * package (`highlight-palette`): fulcrum's studio reads the very same table, so a mod script has the same colours in both
 * editors. Nothing here names a colour.
 *
 * The palette has a column for a dark and one for a light background; the column follows the theme's `--bg-base`, so a
 * custom theme gets the column that suits its background. The stylesheet is injected once, the first time an editor with
 * Patina in it is created, and rewritten when the theme changes.
 */

import { patinaHighlightPalette, type PatinaHighlightStyle } from '$lib/ipc/bennu/lsp';

/** The class prefix of a Patina kind on the page. */
export const PTN_CLASS_PREFIX = 'cm-tok-ptn-';

const STYLE_ID = 'arbor-patina-palette';

/**
 * The stylesheet for a palette on a dark or a light background. A kind drawn with the editor's ink gets no rule.
 *
 * The last rule settles the layering: the instant stream mode paints its own `cm-tok-ptn-*` spans, and where the semantic
 * answer nests one of them inside a span of another kind (`type` inside `type_decl`) the inner weight and slant must not win —
 * the shared `.cm-sem span { color: inherit }` already does the same for the colour.
 */
export function paletteCss(palette: readonly PatinaHighlightStyle[], dark: boolean): string {
  const rules: string[] = [];
  for (const p of palette) {
    const color = dark ? p.dark : p.light;
    const decls: string[] = [];
    if (color) decls.push(`color: ${color}`);
    if (p.bold) decls.push('font-weight: 600');
    if (p.italic) decls.push('font-style: italic');
    if (!decls.length) continue;
    // A kind is snake_case by contract; anything else would be a broken package, and must not break the stylesheet.
    if (!/^[a-z0-9_]+$/.test(p.kind)) continue;
    rules.push(`.cm-editor .${PTN_CLASS_PREFIX}${p.kind} { ${decls.join('; ')}; }`);
  }
  rules.push(`.cm-editor .cm-sem [class*="${PTN_CLASS_PREFIX}"] { font-weight: inherit; font-style: inherit; }`);
  return rules.join('\n');
}

/** Whether a CSS colour (`#rgb`, `#rrggbb`, `rgb(…)`) is dark: perceived luminance under one half. Unreadable is dark, Arbor's default. */
export function isDarkColor(css: string): boolean {
  const c = css.trim();
  let rgb: number[] | null = null;
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(c);
  if (hex) {
    const h = hex[1].length === 3 ? [...hex[1]].map((x) => x + x).join('') : hex[1];
    rgb = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
  } else {
    const m = /^rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)/i.exec(c);
    if (m) rgb = [m[1], m[2], m[3]].map(Number);
  }
  if (!rgb) return true;
  const [r, g, b] = rgb;
  return (0.299 * r + 0.587 * g + 0.114 * b) / 255 < 0.5;
}

let palette: PatinaHighlightStyle[] | null = null;
let requested = false;
let observer: MutationObserver | null = null;

function apply() {
  if (!palette || typeof document === 'undefined') return;
  const bg = getComputedStyle(document.documentElement).getPropertyValue('--bg-base');
  const css = paletteCss(palette, isDarkColor(bg));
  let el = document.getElementById(STYLE_ID) as HTMLStyleElement | null;
  if (!el) {
    el = document.createElement('style');
    el.id = STYLE_ID;
    document.head.appendChild(el);
  }
  if (el.textContent !== css) el.textContent = css;
}

/**
 * Load the palette once and keep the stylesheet in step with the theme. Safe to call from every editor: only the first call
 * asks the backend. A failed or empty answer (no package, or one that predates the palette) leaves `.ptn` uncoloured and is
 * asked again by the next editor.
 */
export function ensurePatinaPalette(): void {
  if (requested || typeof document === 'undefined') return;
  requested = true;
  patinaHighlightPalette()
    .then((p) => {
      if (!p.length) {
        requested = false;
        return;
      }
      palette = p;
      apply();
      // The theme store writes its variables on `<html style>`: a theme switch is a mutation of that attribute.
      observer ??= new MutationObserver(apply);
      observer.observe(document.documentElement, { attributes: true, attributeFilter: ['style', 'class', 'data-theme'] });
    })
    .catch((e) => {
      requested = false;
      console.warn('[patina] the highlight palette could not be read', e);
    });
}
