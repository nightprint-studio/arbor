/**
 * The short command's mark: a text cursor (you write) with a spark (it becomes code) and the lines it writes. Drawn like a
 * lucide icon — 24×24, `currentColor` strokes — so it sits beside them in the palette and takes the accent in the field.
 * One set of paths, used by the field (DOM) and by `ShortCommandIcon.svelte` (palette, docs).
 */

export const COMMAND_ICON_PATHS: readonly { d: string; fill?: boolean; spark?: boolean }[] = [
  // the text cursor
  { d: 'M5 4h5M7.5 4v16M5 20h5' },
  // the spark: in the field it turns slowly and bobs (see the field's theme)
  { d: 'M17.5 1l1.7 3.8 3.8 1.7-3.8 1.7L17.5 12l-1.7-3.8-3.8-1.7 3.8-1.7z', fill: true, spark: true },
  // what it writes
  { d: 'M12.5 14h8M12.5 18.5h5' },
];

const SVG = 'http://www.w3.org/2000/svg';

/** The mark as an SVG element, `size` pixels square. */
export function commandIconElement(size = 14): SVGSVGElement {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '2');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  for (const p of COMMAND_ICON_PATHS) {
    const path = document.createElementNS(SVG, 'path');
    path.setAttribute('d', p.d);
    if (p.fill) path.setAttribute('fill', 'currentColor');
    if (p.spark) {
      // two elements, two motions: the group bobs, the path turns — one transform each, so they do not fight
      const bob = document.createElementNS(SVG, 'g');
      bob.setAttribute('class', 'cm-sc-spark-bob');
      path.setAttribute('class', 'cm-sc-spark-spin');
      bob.append(path);
      svg.append(bob);
    } else {
      svg.append(path);
    }
  }
  return svg;
}
