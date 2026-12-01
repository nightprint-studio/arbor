//! How many and in what order: comparisons (`con più di 5 parametri`, `più lunghi di 80 righe`, `bigger than 100 kb`), an
//! order (`i più lunghi`, `con più metodi`, `in ordine alfabetico`, `largest`), a cut (`i primi 10`, `last 5`), a grouping
//! (`per package`, `by folder`). Keys are folded: `più` is `piu`.

use super::Reader;
use crate::project_query::model::{Cmp, Entity, Filter, Limit, Measure, Order};
use crate::project_query::vocab::{self, Size, ENTITIES, GROUPS, MEASURES, ROLES, SIZES, SUPERLATIVES};

/// The ways a comparison is said, longest first where one starts another.
const COMPARATORS: &[(&[&str], Cmp)] = &[
    (&["non", "piu", "di"], Cmp::Le), (&["non", "meno", "di"], Cmp::Ge), (&["no", "more", "than"], Cmp::Le), (&["no", "less", "than"], Cmp::Ge),
    (&["no", "fewer", "than"], Cmp::Ge), (&["piu", "di"], Cmp::Gt), (&["meno", "di"], Cmp::Lt), (&["more", "than"], Cmp::Gt), (&["greater", "than"], Cmp::Gt),
    (&["less", "than"], Cmp::Lt), (&["fewer", "than"], Cmp::Lt), (&["at", "least"], Cmp::Ge), (&["at", "most"], Cmp::Le), (&["up", "to"], Cmp::Le),
    (&["al", "massimo"], Cmp::Le), (&["fino", "a"], Cmp::Le), (&["superiore", "a"], Cmp::Gt), (&["maggiore", "di"], Cmp::Gt), (&["inferiore", "a"], Cmp::Lt),
    (&["minore", "di"], Cmp::Lt), (&["sopra", "le"], Cmp::Gt), (&["sopra", "i"], Cmp::Gt), (&["sotto", "le"], Cmp::Lt), (&["sotto", "i"], Cmp::Lt),
    (&["oltre"], Cmp::Gt), (&["sopra"], Cmp::Gt), (&["over"], Cmp::Gt), (&["above"], Cmp::Gt), (&["superano"], Cmp::Gt), (&["supera"], Cmp::Gt),
    (&["exceeding"], Cmp::Gt), (&["exceed"], Cmp::Gt), (&["almeno"], Cmp::Ge), (&["minimo"], Cmp::Ge), (&["sotto"], Cmp::Lt), (&["under"], Cmp::Lt),
    (&["below"], Cmp::Lt), (&["massimo"], Cmp::Le), (&["esattamente"], Cmp::Eq), (&["exactly"], Cmp::Eq), (&["solo"], Cmp::Eq), (&["only"], Cmp::Eq),
];

/// What opens a comparison or an order on a measure: `con`, `che hanno`, `having`.
const LEADS: &[&[&str]] = &[&["che", "hanno"], &["che", "ha"], &["that", "have"], &["that", "has"], &["which", "have"], &["con"], &["with"], &["having"], &["aventi"], &["coi"], &["col"]];

/// English comparatives.
const COMPARATIVES: &[(&str, Size)] = &[
    ("longer", Size::Long), ("shorter", Size::Short), ("bigger", Size::Big), ("larger", Size::Big), ("greater", Size::Big), ("heavier", Size::Big),
    ("smaller", Size::Small), ("lighter", Size::Small),
];

const LESS: &[&str] = &["meno", "least", "fewest"];
const DESCENDING: &[&str] = &["decrescente", "decrescenti", "descending", "desc", "discendente", "inverso", "reverse", "reversed"];
const ASCENDING: &[&str] = &["crescente", "crescenti", "ascending", "asc", "ascendente"];

impl Reader {
    fn sequence(&self, i: usize, seq: &[&str]) -> bool {
        seq.iter().enumerate().all(|(k, w)| self.is(i + k, &[w]))
    }

    /// The comparator at `i`, and how many words it took.
    fn comparator(&self, i: usize) -> Option<(Cmp, usize)> {
        COMPARATORS.iter().find(|(seq, _)| self.sequence(i, seq)).map(|(seq, c)| (*c, seq.len()))
    }

    /// The lead of a measure (`con`, `che hanno`) at `i`: how many words.
    fn measure_lead(&self, i: usize) -> usize {
        LEADS.iter().find(|seq| self.sequence(i, seq)).map_or(0, |s| s.len())
    }

    /// The measure a size word speaks of, for what is asked about: `lunghi` is lines, `grandi` the size of a file and
    /// the lines of a class.
    pub(super) fn measure_of(&self, size: Size) -> Measure {
        match size {
            Size::Long | Size::Short => Measure::Lines,
            Size::Big | Size::Small if matches!(self.entity, Some(Entity::Files | Entity::Folders)) => Measure::Size,
            Size::Big | Size::Small => Measure::Lines,
            Size::Recent | Size::Old => Measure::Modified,
        }
    }

    /// A number and its measure at `k` (`5 parametri`, `100 kb`): the measure, the value in its unit, where it ends.
    /// `implied` is the measure a size word gave, when no unit follows.
    fn amount(&mut self, k: usize, implied: Option<Measure>) -> Option<(Measure, u64, usize)> {
        let (n, used) = self.number_at(k)?;
        let after = k + used;
        // the unit said wins over the one a size word implies (`file più grandi di 1000 righe`)
        if let Some((measure, factor)) = self.sense(after, MEASURES) {
            return Some((measure, n * factor, after + 1));
        }
        let measure = implied?;
        // a size said with no unit, of a file: kilobytes, the unit sizes are thought in
        let factor = if measure == Measure::Size { 1024 } else { 1 };
        Some((measure, n * factor, after))
    }

    /// `con più di 5 parametri`, `con almeno 3 metodi`, `con 2 parametri`, `più lunghi di 80 righe`, `longer than 50
    /// lines`, `bigger than 100 kb`, `lunghi più di 80 righe`, `tra 10 e 20 metodi`, `che superano le 500 righe`.
    pub(super) fn comparison(&mut self, i: usize) -> Option<usize> {
        let lead = self.measure_lead(i);
        let j = i + lead;
        // `tra 10 e 20 metodi`, `between 10 and 20 methods`
        if self.is(j, &["tra", "fra", "between"]) {
            let (lo, used) = self.number_at(j + 1)?;
            if self.is(j + 1 + used, &["e", "and", "a"]) {
                let (hi, used2) = self.number_at(j + 2 + used)?;
                let at = j + 2 + used + used2;
                let (measure, factor) = self.sense(at, MEASURES)?;
                self.push(Filter::Measure { measure, cmp: Cmp::Ge, n: lo * factor });
                self.push(Filter::Measure { measure, cmp: Cmp::Le, n: hi * factor });
                self.take(i, at + 1);
                return Some(at + 1);
            }
            return None;
        }
        // `più lunghi di 80 righe`, `meno grandi di`, `longer than 50 lines`
        let (size_at, more) = if self.is(j, &["piu"]) { (j + 1, true) } else if self.is(j, LESS) { (j + 1, false) } else { (j, true) };
        if let Some(size) = vocab::lookup(SIZES, self.key(size_at)).map(|(s, _)| s).filter(|_| self.free(size_at) && (size_at > j || lead == 0)) {
            if size_at > j && self.is(size_at + 1, &["di", "than"]) {
                let up = matches!(size, Size::Long | Size::Big) == more;
                let cmp = if up { Cmp::Gt } else { Cmp::Lt };
                let (measure, n, end) = self.amount(size_at + 2, Some(self.measure_of(size)))?;
                self.push(Filter::Measure { measure, cmp, n });
                self.take(i, end);
                return Some(end);
            }
            // `lunghi più di 80 righe`
            if size_at == j {
                if let Some((cmp, used)) = self.comparator(j + 1) {
                    let (measure, n, end) = self.amount(j + 1 + used, Some(self.measure_of(size)))?;
                    self.push(Filter::Measure { measure, cmp, n });
                    self.take(i, end);
                    return Some(end);
                }
            }
        }
        if let Some(size) = COMPARATIVES.iter().find(|(w, _)| self.is(j, &[w])).map(|(_, s)| *s) {
            if self.is(j + 1, &["than", "di"]) {
                let cmp = if matches!(size, Size::Long | Size::Big) { Cmp::Gt } else { Cmp::Lt };
                let (measure, n, end) = self.amount(j + 2, Some(self.measure_of(size)))?;
                self.push(Filter::Measure { measure, cmp, n });
                self.take(i, end);
                return Some(end);
            }
        }
        // `con più di 5 parametri`, `con almeno 3 metodi`
        if let Some((cmp, used)) = self.comparator(j) {
            let (measure, n, end) = self.amount(j + used, None)?;
            self.push(Filter::Measure { measure, cmp, n });
            self.take(i, end);
            return Some(end);
        }
        // `con 2 parametri`: after a lead only
        if lead > 0 {
            if let Some((measure, n, end)) = self.amount(j, None) {
                self.push(Filter::Measure { measure, cmp: Cmp::Eq, n });
                self.take(i, end);
                return Some(end);
            }
        }
        None
    }

    /// `ordinati per nome`, `in ordine alfabetico`, `i più lunghi`, `con più metodi`, `dal più grande`, `largest`, `più
    /// recenti`, and `decrescente` after one.
    pub(super) fn order(&mut self, i: usize) -> Option<usize> {
        const SORTED: &[&str] = &["ordinati", "ordinate", "ordinato", "ordinata", "ordina", "ordinali", "ordinale", "ordinandoli", "sorted", "ordered", "sort", "order"];
        // `decrescente` after an order said
        if self.order.is_some() && (self.is(i, DESCENDING) || self.is(i, ASCENDING)) {
            let descending = self.is(i, DESCENDING);
            if let Some(o) = self.order.as_mut() {
                o.descending = descending;
            }
            self.take(i, i + 1);
            return Some(i + 1);
        }
        // `in ordine alfabetico`, `alfabeticamente`, `alphabetically`
        if self.is(i, &["alfabeticamente", "alphabetically"]) {
            return Some(self.set_order(i, i + 1, None, false));
        }
        if self.sequence(i, &["in", "ordine", "alfabetico"]) || self.sequence(i, &["in", "alphabetical", "order"]) {
            return Some(self.set_order(i, i + 3, None, false));
        }
        // `ordinati per numero di metodi`, `sorted by size`, `ordinati per data di modifica decrescente`
        if self.is(i, SORTED) {
            let mut j = i + 1;
            while self.is(j, &["per", "by", "in", "base", "a", "secondo", "on", "the", "numero", "number", "di", "of", "il", "la"]) {
                j += 1;
            }
            let (measure, descending) = if self.is(j, &["nome", "name", "alfabetico", "alphabetical", "alfabetica"]) {
                (None, false)
            } else if self.is(j, &["dimensione", "dimensioni", "grandezza", "peso", "size"]) {
                (Some(if matches!(self.entity, Some(Entity::Files | Entity::Folders)) { Measure::Size } else { Measure::Lines }), true)
            } else if self.is(j, &["lunghezza", "length"]) {
                (Some(Measure::Lines), true)
            } else if self.is(j, &["data", "date", "modifica", "modified", "ultima"]) {
                while self.is(j + 1, &["di", "of", "modifica", "modified", "ultima", "last"]) {
                    j += 1;
                }
                (Some(Measure::Modified), true)
            } else if let Some((measure, _)) = self.sense(j, MEASURES) {
                (Some(measure), true)
            } else {
                return None;
            };
            let mut end = j + 1;
            let descending = if self.is(end, DESCENDING) {
                end += 1;
                true
            } else if self.is(end, ASCENDING) {
                end += 1;
                false
            } else {
                descending
            };
            return Some(self.set_order(i, end, measure, descending));
        }
        // `modificati di recente`, `recently modified`, `last modified`
        if self.sequence(i, &["modificati", "di", "recente"]) || self.sequence(i, &["modificate", "di", "recente"]) {
            return Some(self.set_order(i, i + 3, Some(Measure::Modified), true));
        }
        if self.sequence(i, &["recently", "modified"]) || self.sequence(i, &["last", "modified"]) || self.sequence(i, &["recentemente", "modificati"]) {
            return Some(self.set_order(i, i + 2, Some(Measure::Modified), true));
        }
        // `largest`, `the longest`
        let j = if self.is(i, &["the", "i", "le", "gli", "il", "la", "lo"]) { i + 1 } else { i };
        if let Some(size) = SUPERLATIVES.iter().find(|(w, _)| self.is(j, &[w])).map(|(_, s)| *s) {
            let m = self.measure_of(size);
            self.size_order = Some(size);
            return Some(self.set_order(i, j + 1, Some(m), matches!(size, Size::Long | Size::Big | Size::Recent)));
        }
        // `i più lunghi`, `dal più grande`, `le meno documentate`… (not `più lunghi di 80`: a comparison)
        let j = if self.is(i, &["dal", "dai", "dalla", "dalle", "dallo", "from", "the", "i", "le", "gli", "il", "la", "lo"]) { i + 1 } else { i };
        let more = self.is(j, &["piu", "most"]);
        let less = self.is(j, LESS);
        if more || less {
            if let Some((size, _)) = vocab::lookup(SIZES, self.key(j + 1)) {
                if self.is(j + 2, &["di", "than"]) && self.number_at(j + 3).is_some() {
                    return None;
                }
                let m = self.measure_of(size);
                let up = matches!(size, Size::Long | Size::Big | Size::Recent);
                self.size_order = Some(size);
                return Some(self.set_order(i, j + 2, Some(m), up == more));
            }
        }
        // `con più metodi`, `with the most fields`, `con meno righe`
        let lead = self.measure_lead(i);
        if lead > 0 {
            let mut k = i + lead;
            if self.is(k, &["the"]) {
                k += 1;
            }
            let more = self.is(k, &["piu", "most"]);
            let less = self.is(k, LESS);
            if (more || less) && self.number_at(k + 1).is_none() && !self.is(k + 1, &["di", "than"]) {
                if let Some((measure, _)) = self.sense(k + 1, MEASURES) {
                    return Some(self.set_order(i, k + 2, Some(measure), more));
                }
            }
        }
        None
    }

    fn set_order(&mut self, from: usize, to: usize, measure: Option<Measure>, descending: bool) -> usize {
        self.order = Some(Order { measure, descending });
        self.take(from, to);
        to
    }

    /// `i primi 10`, `top 5`, `gli ultimi 3`, `le 5 classi più lunghe`, `il primo`.
    pub(super) fn limit(&mut self, i: usize) -> Option<usize> {
        const FIRST: &[&str] = &["primi", "prime", "primo", "prima", "first", "top"];
        const LAST: &[&str] = &["ultimi", "ultime", "ultimo", "ultima", "last", "latest", "bottom"];
        let first = self.is(i, FIRST);
        let last = self.is(i, LAST);
        if first || last {
            if let Some((n, used)) = self.number_at(i + 1) {
                self.limit = Some(Limit { n: n.max(1) as u32, last });
                self.take(i, i + 1 + used);
                return Some(i + 1 + used);
            }
            // `il primo metodo`: one, when a noun follows
            if matches!(self.key(i), "primo" | "prima" | "ultimo" | "ultima" | "first" | "last") && self.next_is_noun(i + 1) {
                self.limit = Some(Limit { n: 1, last });
                self.take(i, i + 1);
                return Some(i + 1);
            }
            return None;
        }
        // `le 5 classi più lunghe`, `the 10 largest classes`: a number right before what is asked about
        if self.entity.is_none() && self.limit.is_none() {
            let (n, used) = self.number_at(i)?;
            let mut k = i + used;
            while self.is(k, &["piu", "most", "meno", "least"]) || SUPERLATIVES.iter().any(|(w, _)| self.is(k, &[w])) || vocab::lookup(SIZES, self.key(k)).is_some() && self.free(k) && self.is(k - 1, &["piu", "most", "meno", "least"]) {
                k += 1;
            }
            if self.next_is_noun(k) && n > 0 {
                self.limit = Some(Limit { n: n as u32, last: false });
                self.take(i, i + used);
                return Some(i + used);
            }
        }
        None
    }

    fn next_is_noun(&self, k: usize) -> bool {
        self.free(k) && (vocab::lookup(ENTITIES, self.key(k)).is_some() || vocab::lookup(ROLES, self.key(k)).is_some() || self.is(k, &["test", "tests"]))
    }

    /// `per package`, `raggruppati per cartella`, `by folder`, `per ogni modulo`, `in ogni package`, `for each kind`.
    pub(super) fn group(&mut self, i: usize) -> Option<usize> {
        const VERBS: &[&str] = &[
            "raggruppati", "raggruppate", "raggruppato", "raggruppata", "raggruppa", "raggruppali", "raggruppale", "suddivisi", "suddivise", "divisi",
            "divise", "grouped", "group", "split", "broken", "organized", "organizzati",
        ];
        let mut j = i;
        let verb = self.is(j, VERBS);
        if verb {
            j += 1;
            if self.is(j, &["down"]) {
                j += 1;
            }
        }
        let by = self.is(j, &["per", "by", "secondo"]) || (self.is(j, &["in", "for"]) && self.is(j + 1, &["ogni", "each", "ciascun", "ciascuna", "every"]));
        if !by {
            return None;
        }
        j += 1;
        while self.is(j, &["ogni", "ciascun", "ciascuna", "ciascuno", "each", "every", "singolo", "singola", "the", "il", "la"]) {
            j += 1;
        }
        let key = self.sense(j, GROUPS)?;
        self.group = Some(key);
        self.take(i, j + 1);
        Some(j + 1)
    }
}
