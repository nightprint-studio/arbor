// Builds the compact lexicons arbor-phrase embeds, from the published sources:
//
//   node convert.mjs it <morph-it_048.txt>   -> it.lex.gz
//   node convert.mjs en <agid infl.txt>      -> en.lex.gz
//
// Output (UTF-8, gzip): a `#arbor-lexicon <source>` line, then one line per lemma and part of speech:
// `lemma<TAB>TAG<TAB>form form …`. TAG is Morph-it!'s category head (`NOUN`, `VER`, …) or AGID's
// letter (`N`, `V`, `A`); `lexicon.rs` maps both. Forms are lowercase; the lemma is among them.
//
// See README.md for the sources, their licences and what is kept.

import { readFileSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const [lang, input] = process.argv.slice(2);
if (!['it', 'en'].includes(lang) || !input) {
  console.error('usage: node convert.mjs it|en <source file>');
  process.exit(2);
}

/** (lemma, tag) -> set of forms, in first-seen order. */
const groups = new Map();
/** Words only: an abbreviation (`co.`) or a symbol is no form of a word. */
const WORD = /^[\p{L}']+$/u;

function add(lemma, tag, form) {
  if (!WORD.test(form) || !WORD.test(lemma)) return;
  const key = `${lemma}\t${tag}`;
  let forms = groups.get(key);
  if (!forms) groups.set(key, (forms = new Set([lemma])));
  forms.add(form);
}

if (lang === 'it') {
  // Morph-it! 0.48 is ISO-8859-1: `form<TAB>lemma<TAB>FEATURES`.
  for (const line of readFileSync(input).toString('latin1').split(/\r?\n/)) {
    const [form, lemma, features] = line.split('\t');
    if (!form || !lemma || !features) continue;
    const tag = features.split(/[-:+]/)[0];
    // punctuation, symbols and sentence marks say nothing about a request; proper names (`NPR`) are
    // names, and would make `ordine` or `città` read as one
    if (['PON', 'SENT', 'SYM', 'SMI', 'NPR'].includes(tag)) continue;
    add(lemma.toLowerCase(), tag, form.toLowerCase());
  }
} else {
  // AGID: `word POS[?]: forms | forms …`, each form `word[~<!?][ level][ {explanation}]`.
  for (const line of readFileSync(input, 'utf8').split(/\r?\n/)) {
    const m = /^([A-Za-z']+) ([VNA])\??: (.*)$/.exec(line);
    if (!m) continue;
    const [, lemma, tag, rest] = m;
    // proper nouns are names, not words a request is built from
    if (lemma[0] !== lemma[0].toLowerCase()) continue;
    for (const entry of rest.split(/ \| |, /)) {
      const e = /^([A-Za-z']+)([~<!?]*)(?: (\d+(?:\.\d+)?))?(?: \{[^}]*\})?$/.exec(entry.trim());
      if (!e) continue;
      const [, form, marks, level] = e;
      // `~` slight chance, `!` likely another word's, `?` never seen; level 2 is archaic or doubtful
      if (/[~!?]/.test(marks) || (level && Number(level) >= 2)) continue;
      add(lemma.toLowerCase(), tag, form.toLowerCase());
    }
  }
}

const lines = [`#arbor-lexicon ${lang === 'it' ? 'Morph-it! 0.48' : 'AGID 2016.01.19'}`];
for (const [key, forms] of groups) lines.push(`${key}\t${[...forms].join(' ')}`);
const out = join(here, `${lang}.lex.gz`);
const gz = gzipSync(Buffer.from(lines.join('\n') + '\n', 'utf8'), { level: 9 });
writeFileSync(out, gz);
console.log(`${out}: ${groups.size} lemmas, ${gz.length} bytes`);
