import { describe, expect, it } from 'vitest';
import { FORMAT_GROUPS, FORMAT_OPTIONS, optionFor, optionsOf } from './format-options';
import {
  DEFAULT_FORMAT_STYLE, effectiveStyle, mergeLayers, originOf, styleBelowProject, type StyleLayers,
} from './format-layers';

const KNOWN_ENUM_VALUES = new Set([
  'upper', 'lower', 'preserve',                    // WordCase
  'trailing', 'leading',                           // CommaPosition
  'same_line', 'next_line',                        // ClauseBody
  'one_per_line', 'fill', 'single_line',           // ListLayout
  'line_start', 'line_end', 'inline',              // LogicalOperator (+ inline of the layouts below)
  'expanded', 'compact',                           // BlockLayout (+ inline)
]);

describe('the option catalogue', () => {
  it('has unique keys', () => {
    const keys = FORMAT_OPTIONS.map((o) => o.key);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it('covers exactly the keys of the style, no more and no fewer', () => {
    const catalogued = FORMAT_OPTIONS.map((o) => o.key).sort();
    expect(catalogued).toEqual(Object.keys(DEFAULT_FORMAT_STYLE).sort());
  });

  it('only uses declared groups, and every group has options', () => {
    const groups = new Set(FORMAT_GROUPS.map((g) => g.id));
    expect(groups.size).toBe(FORMAT_GROUPS.length);
    for (const o of FORMAT_OPTIONS) expect(groups.has(o.group)).toBe(true);
    for (const g of FORMAT_GROUPS) expect(optionsOf(g.id).length).toBeGreaterThan(0);
  });

  it('offers only known enum strings, and always the default one', () => {
    for (const o of FORMAT_OPTIONS) {
      if (o.kind !== 'enum') continue;
      const values = o.choices.map((c) => c.value);
      expect(new Set(values).size).toBe(values.length);
      for (const v of values) expect(KNOWN_ENUM_VALUES.has(v)).toBe(true);
      expect(values).toContain(DEFAULT_FORMAT_STYLE[o.key]);
    }
  });

  it('has defaults of the right kind and inside the declared range', () => {
    for (const o of FORMAT_OPTIONS) {
      const v = DEFAULT_FORMAT_STYLE[o.key];
      if (o.kind === 'bool') expect(typeof v).toBe('boolean');
      if (o.kind === 'int') {
        expect(typeof v).toBe('number');
        expect(v as number).toBeGreaterThanOrEqual(o.min);
        expect(v as number).toBeLessThanOrEqual(o.max);
      }
    }
  });

  it('finds an option by key', () => {
    expect(optionFor('keyword_case')?.label).toBe('Keywords');
    expect(optionFor('nope')).toBeUndefined();
  });
});

describe('the layers', () => {
  const layers = (over: Partial<StyleLayers> = {}): StyleLayers => ({
    defaults: DEFAULT_FORMAT_STYLE,
    global: DEFAULT_FORMAT_STYLE,
    project: null,
    ...over,
  });

  it('lays a layer over the one below, naming only its own keys', () => {
    const merged = mergeLayers(DEFAULT_FORMAT_STYLE, { indent_width: 2 }, { use_tabs: true });
    expect(merged.indent_width).toBe(2);
    expect(merged.use_tabs).toBe(true);
    expect(merged.keyword_case).toBe('upper');
  });

  it('lets the project override the global style', () => {
    const global = { ...DEFAULT_FORMAT_STYLE, indent_width: 8 };
    const l = layers({ global, project: { indent_width: 2 } });
    expect(effectiveStyle(l).indent_width).toBe(2);
    expect(styleBelowProject(l).indent_width).toBe(8);
  });

  it('says which layer a value comes from', () => {
    const global = { ...DEFAULT_FORMAT_STYLE, keyword_case: 'lower' as const };
    const l = layers({ global, project: { indent_width: 2 } });
    expect(originOf('indent_width', l)).toBe('project');
    expect(originOf('keyword_case', l)).toBe('global');
    expect(originOf('use_tabs', l)).toBe('default');
  });
});
