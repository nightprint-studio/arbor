# arbor-phrase

Deterministic reading of Italian and English requests — no language model, no network.

- **Words**: tokens with their lemmas and parts of speech (`lexicon`), from built-in function words,
  the embedded Morph-it! (Italian) and AGID (English) dictionaries, and rules for what they lack.
- **Numbers and time** in words: `dieci`, `twenty-one`, `negli ultimi 30 giorni`, `last month`.
- **Times to come** (`when`): `tra mezz'ora`, `domani alle 9:30`, `ogni lunedì alle 9`, `every day at 6pm`
  → a `When` with no clock read, whose JSON is the friendly `when` `arbor-scheduler` turns into instants.
- **A query frame** (`query`): what to find, filtered how (and / or / not, comparisons, periods,
  counts of related rows, what the rows did — `che hanno ordinato più di 5 volte` — and chained
  states — `spediti ma non pagati`), grouped, ordered, cut. A host binds it to its own model — a
  schema (Picus), a repository (Corvus), an entity (Bennu) — and refuses what it cannot place.
- **Typing errors** are read as the real word of the request's language one edit away
  (`clineti` → `clienti`), and listed in `Query::corrected`.
- **The project's own names** (`identifier`): a word of no language (`codfisc`) is a name, and
  `names_identifier` matches it to a whole identifier (`COD_FISCALE`, `codiceFiscale`).

## Dictionaries

`data/it.lex.gz` and `data/en.lex.gz` are embedded (about 1.9 MB) and built on first use, a few
hundred milliseconds: a backend calls `prelude::warm_up()` at start so no request waits for them.
They **confirm** the rules rather than replace them — of `ordini`'s readings only `ordine` is kept,
the verb `ordinare` in its second person being no way a request is written — and decide alone only
on forms the rules cannot reach (`fu` → `essere`, `ran` → `run`). Sources, licences and how to
regenerate: `data/README.md`.

## Public API

Everything through `arbor_phrase::prelude`.
