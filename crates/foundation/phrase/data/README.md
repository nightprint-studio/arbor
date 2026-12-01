# Lexicons

The inflected forms `arbor-phrase` embeds, so `rinominando`, `ordinerei`, `children` or `ran` read as
their lemma without a rule having to guess.

| File | Source | Licence |
|---|---|---|
| `it.lex.gz` | [Morph-it!](https://docs.sslmit.unibo.it/doku.php?id=resources:morph-it) 0.48, Marco Baroni and Eros Zanchetta | CC BY-SA 2.0 or LGPL — `LICENSE-morph-it.txt`, `LICENSE-morph-it-lgpl.txt` |
| `en.lex.gz` | [AGID](http://wordlist.aspell.net/) 2016.01.19, Kevin Atkinson | permissive — `LICENSE-agid.txt` |

## What is kept

- **Morph-it!**: every form, without punctuation, symbols and proper names (`NPR`); converted from
  ISO-8859-1.
- **AGID**: the forms of lowercase words, plain or marked `<`; dropped are `~` (slight chance), `!`
  (likely another word's), `?` (never seen) and variant level 2 (archaic or doubtful).

## Format

UTF-8, gzip. A `#arbor-lexicon <source>` line, then one line per lemma and part of speech:
`lemma<TAB>TAG<TAB>form form …`, the lemma among its forms. `TAG` is Morph-it!'s category head
(`NOUN`, `VER`, `ADJ`, …) or AGID's letter (`N`, `V`, `A`); `src/dictionary.rs` maps both.

## Regenerating

```
node convert.mjs it <morph-it_048.txt>
node convert.mjs en <agid-2016.01.19/infl.txt>
```
