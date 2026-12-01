//! A query command's words read left to right into what the method says: its verb, its conditions, its order, how many
//! rows, its paging. A word nothing reads stops the reading with what can be said instead.

use super::op::{Cond, Op};
use super::phrases::{ask_date, count_of, date_field, is_collection, is_date_type, recency_at, relation_at, time_at};
use crate::decl::{Class, Decls};
use crate::expr::constants_for;
use crate::outcome::{reason, Outcome, Reason, Silent};
use crate::words::{self, names, NEGATIONS, PAGED};

/// Words that say nothing of the method: the command's own, articles, `per`, `dove`.
const SKIP_WORDS: [&str; 18] = ["metodo", "method", "query", "jpql", "hql", "che", "con", "un", "una", "repository", "per", "by", "dove", "where", "quelli", "quelle", "il", "cui"];

/// What the words of a query command said.
pub(super) struct Said {
    pub(super) why: Vec<Reason>,
    pub(super) verb: &'static str,
    pub(super) top: Option<u32>,
    pub(super) distinct: bool,
    pub(super) paged: bool,
    pub(super) conds: Vec<Cond>,
    pub(super) order: Option<(String, bool)>,
    /// A value word that fits several fields: one alternative per field.
    pub(super) ambiguous: Option<(usize, Vec<(String, String)>)>,
    /// A `non` said and not yet applied to anything.
    pub(super) negate: bool,
}

/// The command's words on the entity's `fields`: what they said, or — `Err` — what stopped them.
pub(super) fn read_words(decls: &Decls, entity: &Class, fields: &[(String, String)], tokens: &[String]) -> Result<Said, Outcome> {
    let said = Said { why: Vec::new(), verb: "find", top: None, distinct: false, paged: false, conds: Vec::new(), order: None, ambiguous: None, negate: false };
    let mut r = Reader { decls, entity, fields, tokens, said, next_or: false, i: 0 };
    while r.i < tokens.len() {
        r.word()?;
    }
    Ok(r.said)
}

fn field_named<'a>(fields: &'a [(String, String)], w: &str) -> Option<&'a (String, String)> {
    fields
        .iter()
        .find(|(_, n)| names(w, n) || words::subwords(n).last().is_some_and(|last| names(w, last) && words::subwords(n).len() <= 2))
        // «data» → the field whose type is a date
        .or_else(|| fields.iter().find(|(t, _)| t != "String" && words::subwords(t).iter().any(|s| names(w, s))))
}

/// The reading, word after word.
struct Reader<'a> {
    decls: &'a Decls,
    entity: &'a Class,
    fields: &'a [(String, String)],
    tokens: &'a [String],
    said: Said,
    /// The next condition joins with `Or`.
    next_or: bool,
    /// The word being read.
    i: usize,
}

impl Reader<'_> {
    /// Reads the word at `i` and what goes with it, moving `i` past them.
    fn word(&mut self) -> Result<(), Outcome> {
        if self.relation_or_time()? || self.keyword()? || self.field() || self.value()? {
            return Ok(());
        }
        let (tokens, fields) = (self.tokens, self.fields);
        let w = tokens[self.i].as_str();
        // a boolean field by its adjective
        if let Some(f) = fields.iter().find(|(t, n)| (t == "boolean" || t == "Boolean") && names(w, n)) {
            self.said.conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op: if self.said.negate { Op::False } else { Op::True }, or: std::mem::take(&mut self.next_or) });
            self.said.negate = false;
            self.i += 1;
            return Ok(());
        }
        if w.parse::<u32>().is_ok() {
            self.i += 1;
            return Ok(());
        }
        Err(Outcome::Silent(Silent::with_chips(format!("non capito: «{w}»"), format!("Campi di {}:", self.entity.name), fields.iter().map(|f| f.1.clone()).collect(), w)))
    }

    /// A relation on a collection, a span of time (on the entity's date or on the date field named), how recent.
    fn relation_or_time(&mut self) -> Result<bool, Outcome> {
        let (tokens, fields, i) = (self.tokens, self.fields, self.i);
        let w = tokens[i].as_str();
        // `che hanno ordini`, `senza allegati`, `con più di 3 ordini`, `che hanno ordinato più di 5 volte`
        if let Some((f, op, used)) = relation_at(tokens, i, fields) {
            // a `non` said before it turns rows into none and none into rows
            let op = match (std::mem::take(&mut self.said.negate), op) {
                (true, Op::NotEmpty) => Op::Empty,
                (true, Op::Empty) => Op::NotEmpty,
                (_, op) => op,
            };
            self.said.why.push(reason(format!("«{}» diventa {} su {}", tokens[i..i + used].join(" "), op.keyword(), f.1), 0.85));
            self.said.conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op, or: std::mem::take(&mut self.next_or) });
            self.i += used;
            return Ok(true);
        }
        // `negli ultimi 30 giorni`, `del mese scorso`, `nel 2025`: the entity's date, after / before / between
        if let Some((op, used)) = time_at(tokens, i) {
            let Some(f) = date_field(fields) else { return Err(ask_date(fields)) };
            self.said.why.push(reason(format!("«{}» diventa {} su {} (i limiti sono parametri)", tokens[i..i + used].join(" "), op.keyword(), f.1), 0.9));
            self.said.conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op, or: std::mem::take(&mut self.next_or) });
            self.i += used;
            return Ok(true);
        }
        // `creati prima del 2024`: a word naming one of the date fields, then its span
        if let Some((op, used)) = time_at(tokens, i + 1) {
            let named = fields
                .iter()
                .filter(|(t, _)| is_date_type(t))
                // `creati` names `createdAt` by its word, `inviati` names `dataInvio` by its verb
                .find(|(_, n)| words::subwords(n).iter().any(|s| arbor_phrase::prelude::same_word(w, s) || arbor_phrase::prelude::names_by_verb(w, s)));
            if let Some(f) = named {
                self.said.conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op, or: std::mem::take(&mut self.next_or) });
                self.i += 1 + used;
                return Ok(true);
            }
        }
        // `dal più recente`, `più recenti`, `gli ultimi 20`: newest first, maybe only the first N
        if let Some((desc, used, n)) = recency_at(tokens, i) {
            let Some(f) = date_field(fields) else { return Err(ask_date(fields)) };
            self.said.order = Some((f.1.clone(), desc));
            if n.is_some() {
                self.said.top = n;
            }
            self.i += used;
            return Ok(true);
        }
        Ok(false)
    }

    /// A word that says how the method is written rather than a condition: its verb, a negation, a conjunction, paging,
    /// `distinti`, `primi N`, an order — or nothing at all (an article, the entity's own name).
    fn keyword(&mut self) -> Result<bool, Outcome> {
        let tokens = self.tokens;
        let w = tokens[self.i].as_str();
        if let Some(a) = words::verb(w) {
            self.said.verb = match a {
                crate::grammar::Action::Count => "count",
                crate::grammar::Action::Exists => "exists",
                crate::grammar::Action::Delete => "delete",
                _ => self.said.verb,
            };
            self.i += 1;
            return Ok(true);
        }
        if NEGATIONS.contains(&w) {
            self.said.negate = true;
            self.i += 1;
            return Ok(true);
        }
        // `attivi ma non archiviati`: one more condition, as with `e`
        if matches!(w, "ma" | "but" | "però" | "pero") {
            self.i += 1;
            return Ok(true);
        }
        if words::DISJUNCTIONS.contains(&w) {
            self.next_or = true;
            self.i += 1;
            return Ok(true);
        }
        if PAGED.contains(&w) {
            self.said.paged = true;
            self.i += 1;
            return Ok(true);
        }
        if matches!(w, "distinti" | "distinte" | "distinct" | "diversi") {
            self.said.distinct = true;
            self.i += 1;
            return Ok(true);
        }
        if matches!(w, "primi" | "prime" | "primo" | "prima" | "top" | "first") && tokens.get(self.i + 1).and_then(|n| count_of(n)).is_some() {
            self.said.top = tokens.get(self.i + 1).and_then(|n| count_of(n));
            self.i += 2;
            return Ok(true);
        }
        if matches!(w, "primo" | "first") {
            self.said.top = Some(1);
            self.i += 1;
            return Ok(true);
        }
        if matches!(w, "ordinati" | "ordinate" | "ordinato" | "ordinata" | "ordina" | "order" | "sorted" | "ordered") {
            self.ordered()?;
            return Ok(true);
        }
        if SKIP_WORDS.contains(&w) || words::is_filler(w) || words::subwords(&self.entity.name).iter().any(|s| names(w, s)) {
            self.i += 1;
            return Ok(true);
        }
        Ok(false)
    }

    /// `ordinati per data decrescente`: the field after «per»/«by»; «decrescente», «desc» after it.
    fn ordered(&mut self) -> Result<(), Outcome> {
        let (tokens, fields) = (self.tokens, self.fields);
        let mut j = self.i + 1;
        while j < tokens.len() && matches!(tokens[j].as_str(), "per" | "by" | "in" | "base" | "a") {
            j += 1;
        }
        let Some(f) = tokens.get(j).and_then(|t| field_named(fields, t)) else {
            return Err(Outcome::Silent(Silent::with_chips("ordinati per quale campo?", "Campi:", fields.iter().map(|f| f.1.clone()).collect(), "")));
        };
        let desc = tokens.get(j + 1).is_some_and(|d| matches!(d.as_str(), "decrescente" | "discendente" | "desc" | "descending" | "recenti" | "ultimi"));
        self.said.order = Some((f.1.clone(), desc));
        self.i = j + 1 + usize::from(desc);
        Ok(())
    }

    /// A field, maybe followed by an operator.
    fn field(&mut self) -> bool {
        let tokens = self.tokens;
        let i = self.i;
        let Some(f) = field_named(self.fields, tokens[i].as_str()) else { return false };
        // `creati negli ultimi 30 giorni`: the date field named, then its span
        if is_date_type(&f.0) {
            if let Some((op, used)) = time_at(tokens, i + 1) {
                self.said.conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op, or: std::mem::take(&mut self.next_or) });
                self.said.negate = false;
                self.i += 1 + used;
                return true;
            }
        }
        let negate = self.said.negate;
        let mut op = if negate { Op::Not } else { Op::Is };
        let mut j = i + 1;
        if let Some(o) = tokens.get(j).and_then(|t| Op::said(t)) {
            op = o;
            j += 1;
            // «maggiore di», «non nullo»
            while j < tokens.len() && matches!(tokens[j].as_str(), "di" | "than" | "a" | "con" | "with" | "da") {
                j += 1;
            }
        }
        if negate && op == Op::IsNull {
            op = Op::IsNotNull;
        }
        // a collection named with nothing after it: rows in it, or (negated) none
        if is_collection(&f.0) && matches!(op, Op::Is | Op::Not) {
            op = if op == Op::Not { Op::Empty } else { Op::NotEmpty };
        }
        if f.0 == "boolean" || f.0 == "Boolean" {
            op = if negate { Op::False } else { Op::True };
        }
        self.said.conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op, or: std::mem::take(&mut self.next_or) });
        self.said.negate = false;
        self.i = j;
        true
    }

    /// A value: the field is the one of its type.
    fn value(&mut self) -> Result<bool, Outcome> {
        let (tokens, fields, i) = (self.tokens, self.fields, self.i);
        let (len, hits) = constants_for(self.decls, tokens, i);
        if len == 0 {
            return Ok(false);
        }
        let negate = self.said.negate;
        let fits: Vec<(String, String)> = fields.iter().filter(|(t, _)| hits.iter().any(|(_, _, ty, _)| ty == t)).cloned().collect();
        match fits.as_slice() {
            [] => return Err(Outcome::Silent(Silent::plain(format!("«{}» non è un valore di nessun campo di {}", tokens[i..i + len].join(" "), self.entity.name)))),
            [one] => {
                self.said.why.push(reason(format!("«{}» diventa il parametro {} (una query derivata non tiene costanti)", tokens[i..i + len].join(" "), one.1), 0.95));
                self.said.conds.push(Cond { field: one.1.clone(), ty: one.0.clone(), op: if negate { Op::Not } else { Op::Is }, or: std::mem::take(&mut self.next_or) });
            }
            many => {
                self.said.ambiguous = Some((self.said.conds.len(), many.to_vec()));
                self.said.conds.push(Cond { field: many[0].1.clone(), ty: many[0].0.clone(), op: if negate { Op::Not } else { Op::Is }, or: std::mem::take(&mut self.next_or) });
            }
        }
        self.said.negate = false;
        self.i += len;
        Ok(true)
    }
}
