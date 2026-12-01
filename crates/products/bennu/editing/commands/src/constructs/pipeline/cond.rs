//! A condition of the request, as Java on the element's getters: `importo maggiore di 100` → `o.getImporto().compareTo(new
//! BigDecimal("100")) > 0`, `evasi` → `o.getStato() == StatoOrdine.EVASO`, `con più di 3 righe` → `o.getRighe().size() > 3`,
//! `che hanno ordinato nell'ultimo mese` → `c.getOrdini().stream().anyMatch(o -> …)`. What does not bind is refused with the
//! reason, never guessed.

use arbor_phrase::prelude::{names_by_verb, Bound, Cond, Op, Phrase, TimeSpan, Val, AMOUNT_FIELDS, DATE_FIELDS};

use super::dates;
use crate::catalog::render;
use crate::constructs::{element_of, entity, read_on};
use crate::decl::{simple_type, Class, Decls};
use crate::sort::accessor;
use crate::words::{names, subwords};


/// What binds the conditions of one list's elements.
pub(crate) struct Conditions<'a> {
    pub decls: &'a Decls,
    pub entity: &'a Class,
    /// The lambda's variable: `o` in `o -> o.isAttivo()`.
    pub item: String,
}

impl Conditions<'_> {
    pub fn cond(&self, c: &Cond) -> Result<String, String> {
        match c {
            Cond::All { of } => Ok(self.joined(of, "cond.and")?),
            Cond::Any { of } => Ok(render("cond.group", &[("cond", &self.joined(of, "cond.or")?)])),
            Cond::Not { cond } => Ok(render("cond.not", &[("cond", &render("cond.group", &[("cond", &self.cond(cond)?)]))])),
            Cond::Compare { field: Some(field), op, value } => self.compare(field, *op, value),
            Cond::Compare { field: None, op, value } => {
                let place = self.place_field().ok_or_else(|| format!("in quale campo di {} cercare «{}»?", self.entity.name, text_of(value)))?;
                self.compare_on(place, *op, value)
            }
            Cond::Flag { word } => self.flag(word),
            Cond::Time { field, span } => {
                let f = match field {
                    Some(p) => self.date_named(p).ok_or_else(|| format!("«{}» non è una data di {}", p.text, self.entity.name))?,
                    None => self.date_field().ok_or_else(|| format!("{} non ha una data a cui applicare il periodo, o ne ha più d'una: nominala", self.entity.name))?,
                };
                self.on_date(f, span)
            }
            Cond::CountOf { what, op, value } => {
                let f = self.collection_named(what).ok_or_else(|| format!("«{}» non è una collezione di {}", what.text, self.entity.name))?;
                Ok(render("cond.size", &[("get", &self.get(f)?), ("op", op_java(*op)), ("n", &number(*value))]))
            }
            Cond::Has { what } => match self.collection_named(what) {
                Some(f) => Ok(render("cond.not", &[("cond", &render("cond.empty", &[("get", &self.get(f)?)]))])),
                None => {
                    let f = self.field_for(what).ok_or_else(|| format!("{} non ha un campo «{}»", self.entity.name, what.text))?;
                    Ok(render("cond.notnull", &[("get", &self.get(f)?)]))
                }
            },
            Cond::Did { verb, times, amount, span } => self.did(verb, *times, *amount, span.as_ref()),
        }
    }

    fn joined(&self, of: &[Cond], joiner: &str) -> Result<String, String> {
        Ok(of.iter().map(|c| self.cond(c)).collect::<Result<Vec<_>, _>>()?.join(&render(joiner, &[])))
    }

    /// `o.getImporto()` for a field.
    pub fn get(&self, f: &(String, String)) -> Result<String, String> {
        let (reference, _) = accessor(self.entity, &f.1, &f.0).ok_or_else(|| format!("{} non ha un getter per «{}»", self.entity.name, f.1))?;
        Ok(read_on(&self.item, &reference))
    }

    // ── fields ───────────────────────────────────────────────────────────────────────────────────

    /// The field a phrase names: all its words (`data creazione` → `dataCreazione`), else its head or first word.
    pub fn field_for(&self, phrase: &Phrase) -> Option<&(String, String)> {
        let all = self.entity.fields.iter().find(|(_, n)| {
            let parts = subwords(n);
            parts.len() == phrase.words.len() && parts.iter().all(|p| phrase.words.iter().any(|w| names(w, p)))
        });
        all.or_else(|| [phrase.head(), phrase.words.first().map(String::as_str).unwrap_or("")].into_iter().find_map(|w| crate::constructs::field_named(self.entity, w)))
    }

    fn collection_named(&self, phrase: &Phrase) -> Option<&(String, String)> {
        self.entity.fields.iter().filter(|(t, _)| element_of(t).is_some()).find(|(_, n)| phrase.words.iter().any(|w| names(w, n)))
    }

    /// The entity's date: the only one, or the one named like a date or a creation.
    pub fn date_field(&self) -> Option<&(String, String)> {
        let dates: Vec<&(String, String)> = self.entity.fields.iter().filter(|(t, _)| dates::is_date(t)).collect();
        match dates.as_slice() {
            [one] => Some(one),
            many => {
                let named: Vec<&&(String, String)> = many.iter().filter(|(_, n)| subwords(n).iter().any(|p| DATE_FIELDS.iter().any(|d| names(p, d)))).collect();
                match named.as_slice() {
                    [one] => Some(**one),
                    _ => None,
                }
            }
        }
    }

    /// A date named by a phrase: by its words, or by a verb (`spedite` → `dataSpedizione`).
    fn date_named(&self, phrase: &Phrase) -> Option<&(String, String)> {
        self.field_for(phrase).filter(|(t, _)| dates::is_date(t)).or_else(|| {
            self.entity.fields.iter().filter(|(t, _)| dates::is_date(t)).find(|(_, n)| subwords(n).iter().any(|p| names_by_verb(phrase.head(), p)))
        })
    }

    /// Where a bare place (`di Milano`) lives: the one text field named like a place.
    fn place_field(&self) -> Option<&(String, String)> {
        let places: Vec<&(String, String)> = self
            .entity
            .fields
            .iter()
            .filter(|(t, n)| t == "String" && subwords(n).iter().any(|p| arbor_phrase::prelude::PLACE_FIELDS.iter().any(|f| names(p, f))))
            .collect();
        match places.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    // ── comparisons ──────────────────────────────────────────────────────────────────────────────

    fn compare(&self, field: &Phrase, op: Op, value: &Val) -> Result<String, String> {
        let f = self.field_for(field).ok_or_else(|| format!("{} non ha un campo «{}»", self.entity.name, field.text))?;
        self.compare_on(f, op, value)
    }

    fn compare_on(&self, f: &(String, String), op: Op, value: &Val) -> Result<String, String> {
        let get = self.get(f)?;
        let ty = simple_type(&f.0);
        match (op, value) {
            (Op::IsNull, _) => return Ok(render("cond.null", &[("get", &get)])),
            (Op::IsNotNull, _) => return Ok(render("cond.notnull", &[("get", &get)])),
            (Op::Between, Val::Range { from, to }) => {
                let lo = self.number_compare(&get, &ty, Op::Ge, *from);
                let hi = self.number_compare(&get, &ty, Op::Le, *to);
                return Ok(format!("{lo}{}{hi}", render("cond.and", &[])));
            }
            _ => {}
        }
        match value {
            Val::Number { value } => Ok(self.number_compare(&get, &ty, op, *value)),
            Val::Text { text } => {
                if let Some((enum_ty, constant)) = self.constant_of(&ty, text) {
                    let id = if op == Op::Ne { "cond.not.equals" } else { "cond.equals" };
                    return Ok(render(id, &[("get", &get), ("value", &format!("{enum_ty}.{constant}"))]));
                }
                if ty != "String" {
                    return Err(format!("«{text}» per {} ({ty}): scrivilo come valore del suo tipo", f.1));
                }
                let lower = text.to_lowercase();
                let id = match op {
                    Op::Contains => "cond.text.contains",
                    Op::StartsWith => "cond.text.starts",
                    Op::EndsWith => "cond.text.ends",
                    _ => "cond.text.equals",
                };
                let cond = render(id, &[("get", &get), ("value", if id == "cond.text.equals" { text } else { &lower })]);
                Ok(if op == Op::Ne { render("cond.not", &[("cond", &render("cond.group", &[("cond", &cond)]))]) } else { cond })
            }
            _ => Err(format!("un confronto su {} che non so scrivere", f.1)),
        }
    }

    fn number_compare(&self, get: &str, ty: &str, op: Op, value: f64) -> String {
        if ty == "BigDecimal" {
            render("cond.compare.decimal", &[("get", get), ("op", op_java(op)), ("value", &number(value))])
        } else {
            render("cond.compare", &[("get", get), ("op", op_java(op)), ("value", &number(value))])
        }
    }

    /// The enum constant a word names, when `ty` is an enum: `evasi` → `EVASO`, `bozza` → `BOZZA`.
    fn constant_of(&self, ty: &str, word: &str) -> Option<(String, String)> {
        let class = self.decls.class(ty).filter(|c| c.is_enum())?;
        let w = word.to_lowercase();
        class.constants.iter().find(|k| names(&w, &k.to_lowercase()) || subwords(k).iter().any(|p| names(&w, p))).map(|k| (class.name.clone(), k.clone()))
    }

    // ── states ───────────────────────────────────────────────────────────────────────────────────

    /// How the code names the state a word says: the yes/no field (`Active` for `active`), or the enum constant camel-cased
    /// (`Failed` for `FAILED`).
    pub fn named_state(&self, w: &str) -> Option<String> {
        if let Some((_, n)) = self.entity.fields.iter().find(|(t, n)| (t == "boolean" || t == "Boolean") && names(w, n)) {
            return Some(crate::words::capital(n));
        }
        self.entity.fields.iter().find_map(|f| self.constant_of(&simple_type(&f.0), w)).map(|(_, k)| crate::words::capital(&k.to_lowercase().replace('_', "")))
    }

    /// `attivi` → `o.isAttivo()`; `evasi` → `o.getStato() == StatoOrdine.EVASO`.
    fn flag(&self, word: &Phrase) -> Result<String, String> {
        let w = word.head();
        if let Some(f) = self.entity.fields.iter().find(|(t, n)| (t == "boolean" || t == "Boolean") && names(w, n)) {
            return Ok(render("cond.flag", &[("get", &self.get(f)?)]));
        }
        for f in &self.entity.fields {
            if let Some((enum_ty, constant)) = self.constant_of(&simple_type(&f.0), w) {
                return Ok(render("cond.equals", &[("get", &self.get(f)?), ("value", &format!("{enum_ty}.{constant}"))]));
            }
        }
        Err(format!("«{}»: {} non ha un campo sì/no né uno stato che si chiami così", word.text, self.entity.name))
    }

    fn on_date(&self, f: &(String, String), span: &TimeSpan) -> Result<String, String> {
        let d = dates::as_date(&self.get(f)?, &f.0).ok_or_else(|| format!("{} è di tipo {}: scrivi il periodo a mano", f.1, f.0))?;
        dates::within(&d, span)
    }

    // ── what the rows did ────────────────────────────────────────────────────────────────────────

    /// `che hanno ordinato più di 5 volte`: through the collection the verb names, else a field of the element's own.
    fn did(&self, verb: &Phrase, times: Option<Bound>, amount: Option<Bound>, span: Option<&TimeSpan>) -> Result<String, String> {
        let word = verb.head();
        let collection = self.entity.fields.iter().filter(|(t, _)| element_of(t).is_some()).find(|(_, n)| subwords(n).iter().any(|p| names_by_verb(word, p) || names(word, p)));
        // `che hanno speso più di 1000 euro`: no collection is called like `spendere`, but money is spent where an amount is kept —
        // when one collection's elements keep one
        let collection = collection.or_else(|| amount.and_then(|_| self.the_collection_with_an_amount()));
        let Some(f) = collection else { return self.did_on_own_field(verb, times, amount, span) };
        let get = self.get(f)?;
        let elem_name = element_of(&f.0).unwrap_or_default().to_string();
        let elem = entity(self.decls, &elem_name);
        let inner_item = inner_variable(&elem_name, &self.item);
        let inner = elem.map(|e| Conditions { decls: self.decls, entity: e, item: inner_item.clone() });
        // the rows of the collection in the period: a condition on each of them
        let in_span = match (span, &inner) {
            (Some(s), Some(c)) => {
                let date = c.date_named(verb).or_else(|| c.date_field()).ok_or_else(|| format!("{elem_name} non ha una data a cui applicare il periodo"))?;
                Some(c.on_date(date, s)?)
            }
            (Some(_), None) => return Err(format!("non conosco i campi di {elem_name}: il periodo non si può applicare")),
            (None, _) => None,
        };
        if let Some(bound) = amount {
            let c = inner.as_ref().ok_or_else(|| format!("non conosco i campi di {elem_name}"))?;
            let money = c.amount_field().ok_or_else(|| format!("{elem_name} non ha un campo importo da sommare"))?;
            let (reference, kind) = accessor(c.entity, &money.1, &money.0).ok_or_else(|| format!("{elem_name} non ha un getter per «{}»", money.1))?;
            let mut rows = render("pipeline.stream", &[("list", &get)]);
            if let Some(cond) = &in_span {
                rows.push_str(&render("pipeline.filter", &[("item", &inner_item), ("cond", cond)]));
            }
            return Ok(if simple_type(&money.0) == "BigDecimal" {
                let sum = format!("{rows}{}", render("pipeline.sum.decimal", &[("ref", &reference)]));
                render("cond.compare.decimal", &[("get", &sum), ("op", op_java(bound.op)), ("value", &number(bound.value))])
            } else {
                let sum = format!("{rows}{}", render("pipeline.sum", &[("kind", if kind.is_empty() { "Double" } else { kind }), ("ref", &reference)]));
                render("cond.compare", &[("get", &sum), ("op", op_java(bound.op)), ("value", &number(bound.value))])
            });
        }
        Ok(match (times, in_span) {
            (Some(bound), None) => render("cond.size", &[("get", &get), ("op", op_java(bound.op)), ("n", &number(bound.value))]),
            (Some(bound), Some(cond)) => {
                let count = format!("{}{}{}", render("pipeline.stream", &[("list", &get)]), render("pipeline.filter", &[("item", &inner_item), ("cond", &cond)]), render("pipeline.count", &[]));
                render("cond.compare", &[("get", &count), ("op", op_java(bound.op)), ("value", &number(bound.value))])
            }
            (None, Some(cond)) => render("cond.any", &[("get", &get), ("inner", &inner_item), ("cond", &cond)]),
            (None, None) => render("cond.not", &[("cond", &render("cond.empty", &[("get", &get)]))]),
        })
    }

    /// No collection: a field of the element the verb names — a date for a period (`registrati nel 2024` →
    /// `dataRegistrazione`), a number for a bound, a yes/no for nothing more.
    fn did_on_own_field(&self, verb: &Phrase, times: Option<Bound>, amount: Option<Bound>, span: Option<&TimeSpan>) -> Result<String, String> {
        let word = verb.head();
        let named = |fits: &dyn Fn(&str) -> bool| self.entity.fields.iter().filter(|(t, _)| fits(t)).find(|(_, n)| names(word, n) || subwords(n).iter().any(|p| names_by_verb(word, p)));
        if let Some(span) = span {
            let f = named(&dates::is_date).ok_or_else(|| nowhere(&self.entity.name, &verb.text))?;
            return self.on_date(f, span);
        }
        if let Some(bound) = amount.or(times) {
            let f = named(&|t| numeric(t)).ok_or_else(|| nowhere(&self.entity.name, &verb.text))?;
            return Ok(self.number_compare(&self.get(f)?, &simple_type(&f.0), bound.op, bound.value));
        }
        let f = named(&|t| t == "boolean" || t == "Boolean").ok_or_else(|| nowhere(&self.entity.name, &verb.text))?;
        Ok(render("cond.flag", &[("get", &self.get(f)?)]))
    }

    fn the_collection_with_an_amount(&self) -> Option<&(String, String)> {
        let with: Vec<&(String, String)> = self
            .entity
            .fields
            .iter()
            .filter(|(t, _)| element_of(t).and_then(|e| entity(self.decls, e)).is_some_and(|e| Conditions { decls: self.decls, entity: e, item: String::new() }.amount_field().is_some()))
            .collect();
        match with.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    fn amount_field(&self) -> Option<&(String, String)> {
        let money: Vec<&(String, String)> =
            self.entity.fields.iter().filter(|(t, n)| numeric(t) && subwords(n).iter().any(|p| AMOUNT_FIELDS.iter().any(|a| names(p, a)))).collect();
        match money.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }
}

fn nowhere(entity: &str, verb: &str) -> String {
    format!("«{verb}»: {entity} non ha una collezione né un campo che il verbo nomini")
}

pub(super) fn numeric(ty: &str) -> bool {
    matches!(simple_type(ty).as_str(), "long" | "int" | "double" | "float" | "short" | "Long" | "Integer" | "Double" | "Float" | "Short" | "BigDecimal")
}

/// The variable of a lambda inside another: the element's initial, unless the outer one already has it.
fn inner_variable(element: &str, outer: &str) -> String {
    let initial = element.chars().next().map(|c| c.to_lowercase().to_string()).unwrap_or_else(|| "x".into());
    if initial == outer { format!("{initial}2") } else { initial }
}

pub(super) fn op_java(op: Op) -> &'static str {
    match op {
        Op::Eq => "==",
        Op::Ne => "!=",
        Op::Gt => ">",
        Op::Ge => ">=",
        Op::Lt => "<",
        Op::Le => "<=",
        _ => "==",
    }
}

/// `5` for 5.0, `2.5` for 2.5.
pub(super) fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

fn text_of(v: &Val) -> String {
    match v {
        Val::Text { text } => text.clone(),
        Val::Number { value } => number(*value),
        Val::Range { from, to } => format!("{}–{}", number(*from), number(*to)),
        Val::Nothing => String::new(),
    }
}
