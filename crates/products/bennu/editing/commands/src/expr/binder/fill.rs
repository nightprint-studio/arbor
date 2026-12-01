//! The values the words leave open: a field named without one takes what is at hand (or becomes a parameter), an answer
//! remembered is applied without asking, and a negated value is written with what the filter offers to exclude it.

use super::{Binder, Bound, SlotDef, NOT, WRAPPED};
use crate::catalog::render;
use crate::expr::values::{collection_of, negating};
use crate::expr::{silent, Mode, Part};
use crate::outcome::{reason, slot, Ask, Opt, Reason, Silent};
use crate::words::same;

impl Binder<'_> {
    /// A field the command names without a value: a parameter in a method; in an expression the variable of its type — the
    /// one named like the field, else the only one, else a question.
    pub(super) fn fill_missing(&self, s: &SlotDef, b: &mut Bound) -> Result<String, Part> {
        if self.mode == Mode::Method {
            b.params.push((s.ty.clone(), s.name.clone()));
            b.told.push(format!("{} = parametro", s.name));
            return Ok(s.name.clone());
        }
        let vars: Vec<&(String, String)> = self.ctx.vars.iter().chain(&self.ctx.fields).filter(|(t, _)| *t == s.ty).collect();
        if let Some(v) = vars.iter().find(|v| same(&v.1, &s.name)) {
            b.why.push(reason(format!("{} preso dalla variabile «{}», che ha il suo nome", s.name, v.1), 0.95));
            b.told.push(format!("{} = {}", s.name, v.1));
            return Ok(v.1.clone());
        }
        match vars.as_slice() {
            [one] => {
                b.why.push(reason(format!("{} preso dalla variabile «{}»", s.name, one.1), 0.9));
                b.told.push(format!("{} = {}", s.name, one.1));
                Ok(one.1.clone())
            }
            [] => Err(silent(format!("«{}» non ha un valore, e qui non c’è nessun {}", s.name, s.ty))),
            many => {
                let key = format!("var:{}:{}@{}", s.name, s.ty, self.ctx.class);
                let names: Vec<&str> = many.iter().map(|v| v.1.as_str()).collect();
                if let Some(arg) = self.remembered(&key, &names, b, &format!("{} preso dalla variabile", s.name)) {
                    return Ok(arg);
                }
                let preselect = self.habits.choice(&key).and_then(|(l, _)| names.iter().position(|n| *n == l)).unwrap_or(0);
                b.asks.push(Ask {
                    key,
                    question: format!("«{}»: quale {}?", s.name, s.ty),
                    options: many.iter().map(|v| Opt { label: v.1.clone(), detail: if self.ctx.fields.contains(v) { "campo".into() } else { "variabile".into() }, fragment: v.1.clone() }).collect(),
                    preselect,
                    remember: format!("Ricorda: qui «{}» è «{}»", s.name, names[preselect]),
                });
                b.why.push(reason(format!("{} presa dalla variabile scelta", s.name), 0.9));
                b.told.push(format!("{} = ?", s.name));
                Ok(slot(b.asks.len() - 1))
            }
        }
    }

    /// An answer remembered with «Ricorda»: applied without asking.
    pub(in crate::expr) fn remembered(&self, key: &str, labels: &[&str], b: &mut Bound, said: &str) -> Option<String> {
        let (label, sticky) = self.habits.choice(key)?;
        if !sticky || !labels.contains(&label.as_str()) {
            return None;
        }
        b.why.push(reason(format!("{said} «{label}», come hai chiesto di ricordare"), 0.95));
        Some(label)
    }

    /// `field ≠ value`, written with what the filter offers. A setter that excludes (`statusNot(DRAFT)`, or one taking several:
    /// `statusNotIn(List.of(DRAFT))`); else one that selects several of the enum (`statusIn`), given every other value. Neither:
    /// silent, with the values to name instead — loading everything to filter it in memory is left to the user.
    pub(in crate::expr) fn exclusion(&self, slots: &[SlotDef], k: usize, value: &str) -> Result<(usize, String, Option<Reason>), Part> {
        if self.negatable {
            return Ok((k, format!("{NOT}{value}"), None));
        }
        let (field, ty) = (&slots[k].name, &slots[k].ty);
        let f = field.to_lowercase();
        let parent = slots[k].parent;
        let owns = |s: &str| s.to_lowercase().contains(&f);
        let slots: Vec<&SlotDef> = slots.iter().collect();
        let same = |s: &&SlotDef| s.parent == parent;
        if let Some(n) = slots.iter().position(|s| same(s) && negating(&s.name) && owns(&s.name) && s.ty == *ty) {
            return Ok((n, value.to_string(), None));
        }
        if let Some((n, c)) = slots.iter().enumerate().find_map(|(n, s)| collection_of(&s.ty, ty).filter(|_| same(s) && negating(&s.name) && owns(&s.name)).map(|c| (n, c))) {
            return Ok((n, render("value.collection", &[("collection", c), ("values", value)]), None));
        }
        let constant = value.rsplit('.').next().unwrap_or(value);
        let others: Vec<&String> = self.decls.class(ty).map(|c| c.constants.iter().filter(|x| *x != constant).collect()).unwrap_or_default();
        if let Some((n, c)) = slots.iter().enumerate().find_map(|(n, s)| collection_of(&s.ty, ty).filter(|_| same(s) && !negating(&s.name) && owns(&s.name)).map(|c| (n, c))) {
            let list = others.iter().map(|o| format!("{ty}.{o}")).collect::<Vec<_>>().join(", ");
            let all = render("value.collection", &[("collection", c), ("values", &list)]);
            let why = reason(format!("«non {}» scritto come tutti gli altri {ty}: un valore aggiunto dopo a {ty} resta fuori", constant.to_lowercase()), 0.85);
            return Ok((n, all, Some(why)));
        }
        // a wrapper that has a factory for «not» (`not_value(OrderState.BOZZA)`): that, already wrapped
        if let Some(f) = &slots[k].wrap_not {
            let why = reason(format!("«non {}» scritto con {f}", constant.to_lowercase()), 0.9);
            return Ok((k, format!("{WRAPPED}{f}({value})"), Some(why)));
        }
        let names = others.iter().map(|o| o.to_lowercase()).collect::<Vec<_>>();
        let filter = if self.owner.is_empty() { "il metodo".to_string() } else { self.owner.to_string() };
        Err(Part::Silent(
            Silent::with_chips(format!("{filter} non sa escludere un {ty}: nessun setter che escluda, nessuno che ne accetti più d’uno"), "Nomina i valori che vuoi:", names, ""),
            None,
        ))
    }
}
