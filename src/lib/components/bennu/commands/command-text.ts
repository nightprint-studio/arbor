/**
 * The short command's text work, kept apart from the editor so it can be tested: a template filled with the answers,
 * a chip put back into the command, and the edits that write accepted code where it goes (the caret, a new member, a
 * field to inject, the imports) — all in the editor's UTF-16 coordinates.
 */

// the module itself, not the package index: the index brings the Svelte editor with it, which a unit test does not need
import { makeByteToU16 } from '$lib/components/shared/ui/code-editor/highlight';
import type { CommandAsk, CommandCode, CommandReason } from '$lib/ipc/bennu/commands';

/** `template` with each question's `⟦n⟧` replaced by the option chosen (`choices[n]`, else the preselected one). */
export function fillTemplate(template: string, asks: CommandAsk[], choices: number[]): string {
  let out = template;
  // highest index first, so `⟦1⟧` is never read inside `⟦10⟧`
  for (let n = asks.length - 1; n >= 0; n--) {
    const a = asks[n];
    const pick = Math.min(choices[n] ?? a.preselect, a.options.length - 1);
    const opt = a.options[pick];
    if (opt) out = out.split(`⟦${n}⟧`).join(opt.fragment);
  }
  return out;
}

/** The colour a confidence is shown in. */
export function level(confidence: number): 'ok' | 'mid' | 'low' {
  return confidence >= 0.8 ? 'ok' : confidence >= 0.6 ? 'mid' : 'low';
}

export function percent(confidence: number): string {
  return `${Math.round(confidence * 100)}%`;
}

/** A reason's cost as the panel shows it: `−10%`. */
export function cost(r: CommandReason): string {
  const p = Math.round((1 - r.factor) * 100);
  return p === 0 ? '·' : `−${p}%`;
}

/** The command with a chip picked: the words that stopped it replaced, or the chip appended when nothing is named. */
export function applyChip(prompt: string, replace: string, into: string, chip: string): string {
  const said = into.split('{chip}').join(chip);
  const norm = prompt.trim().replace(/\s+/g, ' ');
  if (replace && norm.toLowerCase().includes(replace.toLowerCase())) {
    const i = norm.toLowerCase().indexOf(replace.toLowerCase());
    return norm.slice(0, i) + said + norm.slice(i + replace.length);
  }
  return `${norm} ${said}`.trim();
}

/** The indentation of the line holding `pos`. */
export function lineIndent(src: string, pos: number): string {
  const start = src.lastIndexOf('\n', pos - 1) + 1;
  return /^[ \t]*/.exec(src.slice(start))?.[0] ?? '';
}

export interface PlannedEdit {
  from: number;
  to: number;
  insert: string;
}

export interface Planned {
  changes: PlannedEdit[];
  /** Where the code written at the caret starts and how long it is (to put the caret after it); `null` for a member. */
  here: { at: number; length: number } | null;
}

function indented(lines: string[], indent: string): string {
  return lines.map((l) => (l ? indent + l : '')).join('\n');
}

/**
 * The edits that write `code` (its template filled with `choices`) into `src`, with the command typed at `anchor`.
 * `unit` is one level of indentation in this editor.
 */
export function planInsert(code: CommandCode, choices: number[], src: string, anchor: number, unit: string): Planned {
  const b2u = makeByteToU16(src);
  const text = fillTemplate(code.template, code.asks, choices);
  const lines = text.split('\n');
  const changes: PlannedEdit[] = [];
  let here: Planned['here'] = null;
  let memberIndent = '';
  // what goes where a new member goes: the method asked for and/or the helper it calls, a blank line between
  const members: string[][] = [];
  if (code.placement === 'here') {
    const indent = lineIndent(src, anchor);
    const written = lines.map((l, i) => (i === 0 ? l : l ? indent + l : '')).join('\n');
    changes.push({ from: anchor, to: anchor, insert: written });
    here = { at: anchor, length: written.length };
  } else {
    members.push(lines);
  }
  if (code.extra_member) members.push(code.extra_member.split('\n'));
  if (members.length > 0) {
    const memberLines = members.flatMap((m, i) => (i === 0 ? m : ['', ...m]));
    const at = b2u(code.member_at);
    if (src[at] === '}') {
      // before the class's closing brace: a line of its own, one level in from the brace
      const lineStart = src.lastIndexOf('\n', at - 1) + 1;
      memberIndent = lineIndent(src, at) + unit;
      const before = src.slice(0, lineStart).replace(/[ \t]*\n$/, '');
      const blankBefore = /\n[ \t]*$/.test(before) || before.endsWith('{');
      changes.push({ from: lineStart, to: lineStart, insert: `${blankBefore ? '' : '\n'}${indented(memberLines, memberIndent)}\n` });
    } else {
      // right after the method the caret is in, a blank line between
      memberIndent = lineIndent(src, at);
      changes.push({ from: at, to: at, insert: `\n\n${indented(memberLines, memberIndent)}` });
    }
  }
  if (code.inject) {
    const at = b2u(code.inject_at);
    const indent = src[at - 1] === '{' ? lineIndent(src, at - 1) + unit : lineIndent(src, at);
    // `@Autowired` and the field are two lines: each one indented like the fields
    const fieldIndent = indent || memberIndent || unit;
    changes.push({ from: at, to: at, insert: code.inject.split('\n').map((l) => `\n${fieldIndent}${l}`).join('') });
  }
  for (const e of code.extra_edits ?? []) {
    const at = b2u(e.at);
    changes.push({ from: at, to: at, insert: e.text });
  }
  if (code.imports.length > 0) {
    const at = b2u(code.import_at);
    const lead = /^\s*import\s/m.test(src) ? '' : '\n';
    const insert = at === 0 ? code.imports.map((i) => `import ${i};\n`).join('') : lead + code.imports.map((i) => `\nimport ${i};`).join('');
    changes.push({ from: at, to: at, insert });
  }
  return { changes, here };
}

/**
 * The key a correction is remembered under — `action:` the row picked for these words, `rephrase:` what they were said
 * again as — the words compared as the reader compares them (`bennu-commands`' `corrections::normalize`).
 */
export function correctionKey(kind: 'action' | 'rephrase', text: string): string {
  const said = text.split(/\s+/).filter(Boolean).join(' ').replace(/[?!.]+$/, '').trim().toLowerCase();
  return `${kind}:${said}`;
}
