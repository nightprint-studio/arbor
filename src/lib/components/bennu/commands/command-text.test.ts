import { describe, expect, it } from 'vitest';
import { applyChip, correctionKey, cost, fillTemplate, level, lineIndent, planInsert } from './command-text';
import type { CommandAsk, CommandCode } from '$lib/ipc/bennu/commands';

const ask = (labels: string[], preselect = 0): CommandAsk => ({
  key: 'k',
  question: 'q',
  options: labels.map((l) => ({ label: l, detail: '', fragment: l })),
  preselect,
  remember: '',
});

const code = (over: Partial<CommandCode>): CommandCode => ({
  kind: 'code',
  template: '',
  learn_key: '',
  asks: [],
  placement: 'here',
  member_at: 0,
  inject_at: 0,
  imports: [],
  import_at: 0,
  danger: false,
  understood: '',
  why: [],
  confidence: 1,
  ...over,
});

/** Applies planned edits to `src` (they refer to the original text). */
function apply(src: string, changes: { from: number; to: number; insert: string }[]): string {
  return [...changes].sort((a, b) => b.from - a.from).reduce((s, c) => s.slice(0, c.from) + c.insert + s.slice(c.to), src);
}

describe('fillTemplate', () => {
  it('fills each slot with the chosen option', () => {
    expect(fillTemplate('f(⟦0⟧, ⟦1⟧)', [ask(['a', 'b']), ask(['min', 'max'])], [1, 0])).toBe('f(b, min)');
  });
  it('uses the preselected option when nothing was chosen', () => {
    expect(fillTemplate('x(⟦0⟧)', [ask(['a', 'b'], 1)], [])).toBe('x(b)');
  });
  it('does not read slot 1 inside slot 10', () => {
    const asks = Array.from({ length: 11 }, (_, i) => ask([`v${i}`]));
    expect(fillTemplate('⟦1⟧ ⟦10⟧', asks, [])).toBe('v1 v10');
  });
});

describe('level and cost', () => {
  it('colours by confidence', () => {
    expect(level(0.9)).toBe('ok');
    expect(level(0.7)).toBe('mid');
    expect(level(0.4)).toBe('low');
  });
  it('says what a reason costs', () => {
    expect(cost({ text: '', factor: 0.9 })).toBe('−10%');
    expect(cost({ text: '', factor: 1 })).toBe('·');
  });
});

describe('applyChip', () => {
  it('replaces the words that stopped the command', () => {
    expect(applyChip('lista messaggi non priorità alta', 'non priorità alta', 'priorità {chip}', 'normale')).toBe('lista messaggi priorità normale');
  });
  it('replaces a single unknown word', () => {
    expect(applyChip('lista messaggi a12', 'a12', '{chip}', 'a11')).toBe('lista messaggi a11');
  });
  it('appends when nothing is named', () => {
    expect(applyChip('lista messaggi', '', '{chip}', 'bozza')).toBe('lista messaggi bozza');
  });
});

describe('lineIndent', () => {
  it('reads the indentation of the line', () => {
    expect(lineIndent('a\n    b\n', 7)).toBe('    ');
  });
});

describe('planInsert', () => {
  const SRC = 'package demo;\n\nimport java.util.List;\n\npublic class X {\n    private final A a;\n\n    void show() {\n        \n    }\n}\n';
  const caret = SRC.indexOf('        \n') + 8;

  it('writes statements at the caret, the next lines indented like it', () => {
    const p = planInsert(code({ template: 'int a = 1;\nint b = 2;' }), [], SRC, caret, '    ');
    expect(apply(SRC, p.changes)).toContain('        int a = 1;\n        int b = 2;\n');
    expect(p.here).toEqual({ at: caret, length: 'int a = 1;\n        int b = 2;'.length });
  });

  it('puts a member after the method the caret is in', () => {
    const at = new TextEncoder().encode(SRC.slice(0, SRC.lastIndexOf('    }') + 5)).length;
    const p = planInsert(code({ template: 'void m() {\n    run();\n}', placement: 'member', member_at: at }), [], SRC, caret, '    ');
    expect(apply(SRC, p.changes)).toContain('    }\n\n    void m() {\n        run();\n    }\n}');
    expect(p.here).toBeNull();
  });

  it('puts a member before the closing brace when there is no method', () => {
    const src = 'public interface R {\n}\n';
    const p = planInsert(code({ template: 'List<M> findAll();', placement: 'member', member_at: src.indexOf('}') }), [], src, 20, '    ');
    expect(apply(src, p.changes)).toBe('public interface R {\n    List<M> findAll();\n}\n');
  });

  it('adds the field to inject and the imports', () => {
    const fieldEnd = new TextEncoder().encode(SRC.slice(0, SRC.indexOf('A a;') + 4)).length;
    const importEnd = new TextEncoder().encode(SRC.slice(0, SRC.indexOf('List;') + 5)).length;
    const p = planInsert(code({ template: 'b.go()', inject: 'private final B b;', inject_at: fieldEnd, imports: ['demo.other.B'], import_at: importEnd }), [], SRC, caret, '    ');
    const out = apply(SRC, p.changes);
    expect(out).toContain('    private final A a;\n    private final B b;\n');
    expect(out).toContain('import java.util.List;\nimport demo.other.B;\n');
  });

  it('indents every line of an injected field', () => {
    const fieldEnd = new TextEncoder().encode(SRC.slice(0, SRC.indexOf('A a;') + 4)).length;
    const p = planInsert(code({ template: 'b.go()', inject: '@Autowired\nprivate B b;', inject_at: fieldEnd }), [], SRC, caret, '    ');
    expect(apply(SRC, p.changes)).toContain('    private final A a;\n    @Autowired\n    private B b;\n');
  });

  it('writes the helper beside a method, and beside code at the caret', () => {
    const at = new TextEncoder().encode(SRC.slice(0, SRC.lastIndexOf('    }') + 5)).length;
    const m = planInsert(code({ template: 'void m() {\n    h();\n}', placement: 'member', member_at: at, extra_member: 'void h() {\n}' }), [], SRC, caret, '    ');
    expect(apply(SRC, m.changes)).toContain('    }\n\n    void m() {\n        h();\n    }\n\n    void h() {\n    }\n}');
    const h = planInsert(code({ template: 'h();', member_at: at, extra_member: 'void h() {\n}' }), [], SRC, caret, '    ');
    const out = apply(SRC, h.changes);
    expect(out).toContain('        h();\n');
    expect(out).toContain('    }\n\n    void h() {\n    }\n}');
  });

  it('applies the constructor insertions', () => {
    const src = 'class X {\n    X(A a) {\n        this.a = a;\n    }\n}\n';
    const close = src.indexOf(')');
    const end = src.indexOf('a;') + 2;
    const p = planInsert(code({ template: 'b.go()', extra_edits: [{ at: close, text: ', B b' }, { at: end, text: '\n        this.b = b;' }] }), [], src, 0, '    ');
    expect(apply(src, p.changes)).toBe('b.go()class X {\n    X(A a, B b) {\n        this.a = a;\n        this.b = b;\n    }\n}\n');
  });

  it('maps UTF-8 offsets past accented text', () => {
    const src = '// città\npublic interface R {\n}\n';
    const at = new TextEncoder().encode(src.slice(0, src.indexOf('}'))).length;
    const p = planInsert(code({ template: 'void x();', placement: 'member', member_at: at }), [], src, 0, '    ');
    expect(apply(src, p.changes)).toBe('// città\npublic interface R {\n    void x();\n}\n');
  });
});

describe('the key a correction is remembered under', () => {
  it('compares the words as the reader does', () => {
    expect(correctionKey('action', '  Apri   problemi? ')).toBe('action:apri problemi');
    expect(correctionKey('rephrase', 'Mostrami i rotti!!')).toBe('rephrase:mostrami i rotti');
  });
});
