import { describe, expect, it } from 'vitest';
import type { CommandCandidate, CommandTuningView } from '$lib/ipc/bennu/commands';
import {
  appendRule, contextLabel, contributionBars, featureInfo, measureRows, presetOf, presetTuning, sameTuning, short, tidy, tuningOrigin, weightStep,
} from './reasoning-model';

const BENNU = [100, 30, 6, 4, 2.5, 1.5, 1, -1, 1, 0.3, 0.2, -0.05];
const view = (over: Partial<CommandTuningView>): CommandTuningView => ({
  project: null, profile: null, effective: { weights: null, tie_margin: 0, min_confidence: 0 }, features: [],
  bennu_weights: BENNU, learned_enabled: false, learned_examples: 0, learned_weights: [], learned_agreement: 0, ...over,
});

describe('tuning', () => {
  it('builds the three profiles the backend defines', () => {
    expect(presetTuning('cautious', BENNU)).toEqual({ weights: BENNU, tie_margin: 1, min_confidence: 0.6 });
    expect(presetTuning('balanced', BENNU)).toEqual({ weights: null, tie_margin: 0, min_confidence: 0 });
    expect(presetTuning('bold', BENNU)).toEqual({ weights: BENNU, tie_margin: 0, min_confidence: 0 });
  });

  it('recognises a profile and compares tunings', () => {
    expect(presetOf(presetTuning('bold', BENNU), BENNU)).toBe('bold');
    expect(presetOf({ weights: null, tie_margin: 0.5, min_confidence: 0 }, BENNU)).toBeNull();
    expect(presetOf(null, BENNU)).toBeNull();
    expect(sameTuning(null, null)).toBe(true);
    expect(sameTuning(presetTuning('bold', BENNU), { weights: [...BENNU.slice(0, 11), 0], tie_margin: 0, min_confidence: 0 })).toBe(false);
  });

  it('says where the tuning in use comes from', () => {
    const t = { weights: null, tie_margin: 0, min_confidence: 0 };
    expect(tuningOrigin(view({ project: t, profile: t }))).toBe('project');
    expect(tuningOrigin(view({ profile: t }))).toBe('profile');
    expect(tuningOrigin(view({ effective: { ...t, weights: BENNU }, learned_enabled: true, learned_examples: 4 }))).toBe('learned');
    expect(tuningOrigin(view({}))).toBe('bennu');
  });

  it('steps a weight by its size and names features', () => {
    expect([weightStep(100), weightStep(1.5), weightStep(-0.05)]).toEqual([1, 0.5, 0.05]);
    expect(featureInfo('at_hand').label).toBe('Service at hand');
    expect(featureInfo('mystery')).toEqual({ label: 'mystery', about: '' });
  });
});

describe('measuring', () => {
  it('turns counts into shares', () => {
    const rows = measureRows({ n: 4, right: 2, asked: 1, silent: 1, wrong: 0, misses: [] });
    expect(rows.map((r) => r.share)).toEqual([0.5, 0.25, 0.25, 0]);
    expect(measureRows({ n: 0, right: 0, asked: 0, silent: 0, wrong: 0, misses: [] })[0].share).toBe(0);
  });
});

describe('why', () => {
  it('takes a score apart, largest first, zero parts left out', () => {
    const c: CommandCandidate = {
      label: 'S.m', code: '', score: 0, confidence: 0.5, written: true,
      features: [
        { name: 'calls', value: 2, contribution: 0.6 },
        { name: 'declared', value: 1, contribution: -1 },
        { name: 'arity', value: 0, contribution: 0 },
      ],
    };
    const bars = contributionBars(c);
    expect(bars.map((b) => b.name)).toEqual(['declared', 'calls']);
    expect(bars[0]).toMatchObject({ width: 1, weight: -1 });
    expect(bars[1].width).toBeCloseTo(0.6);
    expect(bars[1].weight).toBeCloseTo(0.3);
  });

  it('adds a rule once', () => {
    expect(appendRule('a è B', 'per x usa Y')).toBe('a è B\nper x usa Y\n');
    expect(appendRule('per x usa Y\n', ' per x usa Y ')).toBe('per x usa Y\n');
    expect(appendRule('', 'r')).toBe('r\n');
  });

  it('shortens numbers', () => {
    expect([short(100), short(0.333333), short(-1.5)]).toEqual(['100', '0.33', '-1.5']);
    expect(tidy(0.1 + 0.2)).toBe(0.3);
    expect(tidy(NaN)).toBe(0);
  });
});

describe('context', () => {
  it('names the file and the line of a byte offset', () => {
    const source = 'class À {\n  void m() {\n    x\n  }\n}';
    const offset = new TextEncoder().encode('class À {\n  void m() {\n    ').length;
    expect(contextLabel('/p/src/Foo.java', source, offset)).toEqual({ name: 'Foo.java', line: 3 });
    expect(contextLabel('C:\\p\\Bar.java', source, 0)).toEqual({ name: 'Bar.java', line: 1 });
    expect(contextLabel('Baz.java', source, 10_000).line).toBe(5);
  });
});
