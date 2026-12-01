//! `? clienti di Milano con più di 5 ordini` — a request in Italian or English, written as SQL
//! against the connection's schema.
//!
//! `arbor-phrase` reads the request into a frame (what to find, filtered how, grouped, ordered,
//! cut); this module **binds** it: a phrase becomes a table or a column by its name, through
//! inflection, the two languages and small typos, and a table the request reaches through another
//! is joined on the foreign key between them — the same keys the abbreviation language reads, and
//! never a guessed condition.
//!
//! Anything that does not bind to exactly one thing is refused with the candidates, and so are
//! words the reader could not place: a query that runs and means something else is the expensive
//! kind of wrong, and a refusal in a preview costs a second.

use arbor_phrase::prelude::{
    is_project_name, names_identifier, read, same_word, Action, Cond, Group, Op, OrderBy, Phrase, Query, TimeSpan, TimeUnit,
    Val, PLACE_FIELDS,
};
use arbor_sql_abbrev::prelude::{keys_between, ColumnMeta, SchemaView, TableMeta, Value, ValueKind};
use picus_ast::prelude::EngineKind;

/// The prefix that makes a line a request rather than SQL.
pub(crate) const PREFIX: char = '?';

/// Whether `line` is a request: `? …`, after any indentation.
pub(crate) fn is_request(line: &str) -> bool {
    line.trim_start().starts_with(PREFIX)
}

/// The SQL for the request on `line`, or why there is none.
pub(crate) fn natural_sql(line: &str, view: &SchemaView, dialect: EngineKind) -> Result<String, String> {
    let text = line.trim_start().trim_start_matches(PREFIX).trim();
    if text.is_empty() {
        return Err("write what you want after the `?` — e.g. `? clienti di Milano con più di 5 ordini`".to_string());
    }
    let q = read(text);
    if !q.unread.is_empty() {
        return Err(format!(
            "I could not place {} in this request — rephrase it, or put a value in quotes",
            q.unread.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", ")
        ));
    }
    let corrected = q.corrected.clone();
    let q = reread_entities(q, view);
    let sql = Binder::new(view, dialect, &q)?.sql(&q)?;
    // a word read as another is said, where the SQL is read: a comment the statement carries harmlessly
    Ok(if corrected.is_empty() {
        sql
    } else {
        format!("{sql} /* read as: {} */", corrected.iter().map(|c| format!("{} → {}", c.from, c.to)).collect::<Vec<_>>().join(", "))
    })
}

/// `ordini dei clienti` reads like `nome dei clienti` — a field of the clients — and only the schema
/// can tell them apart: when the "field" is no column of the subject but is a table, it is the
/// subject, reached through the other.
fn reread_entities(mut q: Query, view: &SchemaView) -> Query {
    let (Some(subject), [field]) = (q.subject.clone(), q.fields.as_slice()) else { return q };
    let Ok(subject_table) = table_for(view, &subject) else { return q };
    let is_column = !best_columns(subject_table, field, &|_| true).is_empty();
    if !is_column && table_for(view, field).is_ok() {
        q.related.insert(0, subject);
        q.subject = Some(field.clone());
        q.fields.clear();
    }
    q
}

// ── binding ──────────────────────────────────────────────────────────────────────────────────────

pub(crate) struct Scoped<'v> {
    pub(crate) meta: &'v TableMeta,
    pub(crate) alias: String,
    /// `JOIN … ON …`, empty for the subject.
    join: String,
}

pub(crate) struct Binder<'v> {
    pub(crate) view: &'v SchemaView,
    dialect: EngineKind,
    /// The subject first, then every table joined in.
    tables: Vec<Scoped<'v>>,
}

impl<'v> Binder<'v> {
    fn new(view: &'v SchemaView, dialect: EngineKind, q: &Query) -> Result<Self, String> {
        let subject = q.subject.as_ref().ok_or("I could not tell which rows the request is about — name them: `? ordini …`")?;
        let meta = table_for(view, subject)?;
        let mut b = Binder { view, dialect, tables: vec![Scoped { meta, alias: alias_of(&meta.name, &[]), join: String::new() }] };
        for related in &q.related {
            let table = table_for(view, related)?;
            b.join(table)?;
        }
        Ok(b)
    }

    pub(crate) fn subject(&self) -> &Scoped<'v> {
        &self.tables[0]
    }

    /// Join `table` to whichever table already in scope has exactly one foreign key to it.
    fn join(&mut self, table: &'v TableMeta) -> Result<usize, String> {
        if let Some(i) = self.tables.iter().position(|t| t.meta.name == table.name) {
            return Ok(i);
        }
        for i in 0..self.tables.len() {
            let keys = keys_between(self.tables[i].meta, table);
            match keys.len() {
                0 => continue,
                1 => {
                    let taken: Vec<String> = self.tables.iter().map(|t| t.alias.clone()).collect();
                    let alias = alias_of(&table.name, &taken);
                    let near = &self.tables[i];
                    let on = keys[0]
                        .oriented(&near.meta.name)
                        .into_iter()
                        .map(|(l, r)| format!("{}.{} = {alias}.{r}", near.alias, l))
                        .collect::<Vec<_>>()
                        .join(" AND ");
                    self.tables.push(Scoped { meta: table, alias: alias.clone(), join: format!("JOIN {} {alias} ON {on}", table.name) });
                    return Ok(self.tables.len() - 1);
                }
                _ => {
                    return Err(format!(
                        "{} and {} are linked by more than one foreign key — write this one as an abbreviation with `>{}:column`",
                        self.tables[i].meta.name,
                        table.name,
                        table.name.to_lowercase()
                    ))
                }
            }
        }
        Err(format!("{} is not linked to {} by a foreign key, so there is nothing to join them on", table.name, self.subject().meta.name))
    }

    /// The tables a column may be looked for in: the ones in scope, then their direct neighbours.
    fn neighbours(&self) -> Vec<&'v TableMeta> {
        let in_scope: Vec<&str> = self.tables.iter().map(|t| t.meta.name.as_str()).collect();
        let mut out: Vec<&'v TableMeta> = Vec::new();
        for t in &self.tables {
            for other in &self.view.tables {
                if !in_scope.contains(&other.name.as_str())
                    && !out.iter().any(|o| o.name == other.name)
                    && keys_between(t.meta, other).len() == 1
                {
                    out.push(other);
                }
            }
        }
        out
    }

    /// The one column `phrase` names: in the subject, then in joined tables, then in a neighbour
    /// (which is then joined). `kind` narrows it when the request implies one (a date, a number).
    pub(crate) fn column(&mut self, phrase: &Phrase, kind: Option<ValueKind>) -> Result<String, String> {
        let fits = |c: &ColumnMeta| kind.map_or(true, |k| c.kind == k || c.kind == ValueKind::Other);
        for scope in 0..self.tables.len() {
            let found = best_columns(self.tables[scope].meta, phrase, &fits);
            match found.as_slice() {
                [] => continue,
                [one] => return Ok(format!("{}.{}", self.tables[scope].alias, one.name)),
                many => return Err(ambiguous(&phrase.text, &self.tables[scope].meta.name, many)),
            }
        }
        let mut hits: Vec<(&'v TableMeta, &'v ColumnMeta)> = Vec::new();
        for n in self.neighbours() {
            for c in best_columns(n, phrase, &fits) {
                hits.push((n, c));
            }
        }
        match hits.as_slice() {
            [(table, column)] => {
                let (table, column) = (*table, *column);
                let i = self.join(table)?;
                Ok(format!("{}.{}", self.tables[i].alias, column.name))
            }
            [] => Err(format!(
                "no column of {} (or of the tables linked to it) is called like `{}`",
                self.subject().meta.name,
                phrase.text
            )),
            many => Err(format!(
                "`{}` could be {} — say which",
                phrase.text,
                many.iter().map(|(t, c)| format!("{}.{}", t.name, c.name)).collect::<Vec<_>>().join(", ")
            )),
        }
    }

    pub(crate) fn kind_of(&self, qualified: &str) -> ValueKind {
        let (alias, name) = qualified.split_once('.').unwrap_or(("", qualified));
        self.tables
            .iter()
            .find(|t| t.alias == alias)
            .and_then(|t| t.meta.columns.iter().find(|c| c.name == name))
            .map_or(ValueKind::Other, |c| c.kind)
    }

    /// The subject's date column: the one named, else the only one, else the one called like a
    /// date or a creation.
    fn date_column(&mut self, field: Option<&Phrase>) -> Result<String, String> {
        if let Some(field) = field {
            return self.column(field, Some(ValueKind::Date));
        }
        let subject = self.subject().meta;
        let dates: Vec<&ColumnMeta> = subject.columns.iter().filter(|c| c.kind == ValueKind::Date).collect();
        let pick = match dates.as_slice() {
            [] => return Err(format!("{} has no date column to apply a time span to", subject.name)),
            [one] => *one,
            many => {
                let preferred: Vec<&&ColumnMeta> = many
                    .iter()
                    .filter(|c| words_of(&c.name).iter().any(|w| ["data", "date", "creazione", "created", "inserimento"].iter().any(|p| same_word(w, p))))
                    .collect();
                match preferred.as_slice() {
                    [one] => **one,
                    _ => {
                        return Err(format!(
                            "{} has several date columns ({}) — say which: `create negli ultimi 30 giorni`, `by due date`",
                            subject.name,
                            many.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
                        ))
                    }
                }
            }
        };
        Ok(format!("{}.{}", self.subject().alias, pick.name))
    }

    // ── conditions ───────────────────────────────────────────────────────────────────────────────

    fn cond(&mut self, cond: &Cond) -> Result<String, String> {
        Ok(match cond {
            Cond::All { of } => of.iter().map(|c| self.cond(c)).collect::<Result<Vec<_>, _>>()?.join(" AND "),
            Cond::Any { of } => format!("({})", of.iter().map(|c| self.cond(c)).collect::<Result<Vec<_>, _>>()?.join(" OR ")),
            Cond::Not { cond } => format!("NOT ({})", self.cond(cond)?),
            Cond::Compare { field: Some(field), op, value } => {
                let kind = match value {
                    Val::Number { .. } | Val::Range { .. } => None,
                    _ => None,
                };
                let column = self.column(field, kind)?;
                self.compare(&column, *op, value)
            }
            Cond::Compare { field: None, op, value } => {
                let column = self.place_column(value)?;
                self.compare(&column, *op, value)
            }
            Cond::Flag { word } => self.flag(word)?,
            Cond::Time { field, span } => {
                let column = self.date_column(field.as_ref())?;
                self.time(&column, span)
            }
            Cond::CountOf { what, op, value } => {
                let (table, on) = self.related(what)?;
                format!("(SELECT COUNT(*) FROM {table} z WHERE {on}) {} {}", op_sql(*op), number(*value))
            }
            Cond::Has { what } => match self.column(what, None) {
                Ok(column) => format!("{column} IS NOT NULL"),
                Err(_) => {
                    let (table, on) = self.related(what)?;
                    format!("EXISTS (SELECT 1 FROM {table} z WHERE {on})")
                }
            },
            Cond::Did { verb, times, amount, span } => crate::nl_did::did(self, verb, *times, *amount, span.as_ref())?,
        })
    }

    fn compare(&self, column: &str, op: Op, value: &Val) -> String {
        let kind = self.kind_of(column);
        match (op, value) {
            (Op::IsNull, _) => format!("{column} IS NULL"),
            (Op::IsNotNull, _) => format!("{column} IS NOT NULL"),
            (Op::Between, Val::Range { from, to }) => format!("{column} BETWEEN {} AND {}", number(*from), number(*to)),
            (Op::Contains | Op::StartsWith | Op::EndsWith, value) => {
                let text = val_text(value);
                let pattern = match op {
                    Op::Contains => format!("%{text}%"),
                    Op::StartsWith => format!("{text}%"),
                    _ => format!("%{text}"),
                };
                format!("UPPER({column}) LIKE UPPER({})", quote(&pattern))
            }
            (op, Val::Text { text }) if kind == ValueKind::Text || kind == ValueKind::Other => {
                // A value written in a sentence is compared regardless of case: `milano` finds `MILANO`.
                format!("UPPER({column}) {} UPPER({})", op_sql(op), quote(text))
            }
            (op, value) => {
                let literal = match value {
                    Val::Number { value } => number(*value),
                    other => {
                        let text = val_text(other);
                        if Value::Bare(text.clone()).needs_quotes(kind) { quote(&text) } else { text }
                    }
                };
                format!("{column} {} {literal}", op_sql(op))
            }
        }
    }

    /// Where a bare value like `Milano` lives: a place column of a table in scope or linked to it.
    fn place_column(&mut self, value: &Val) -> Result<String, String> {
        let shown = val_text(value);
        let places: Vec<Phrase> = PLACE_FIELDS.iter().map(|p| Phrase { text: p.to_string(), words: vec![p.to_string()] }).collect();
        let mut found: Vec<String> = Vec::new();
        for p in &places {
            if let Ok(c) = self.column_quiet(p) {
                if !found.contains(&c) {
                    found.push(c);
                }
            }
        }
        match found.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(format!("I do not know which column to look for `{shown}` in — write it as `con <colonna> {shown}`")),
            many => Err(format!("`{shown}` could be in {} — write which: `con città {shown}`", many.join(" or "))),
        }
    }

    /// [`Self::column`] restricted to the tables already in scope, without joining anything.
    fn column_quiet(&self, phrase: &Phrase) -> Result<String, ()> {
        for t in &self.tables {
            if let [one] = best_columns(t.meta, phrase, &|c: &ColumnMeta| c.kind == ValueKind::Text || c.kind == ValueKind::Other).as_slice() {
                return Ok(format!("{}.{}", t.alias, one.name));
            }
        }
        Err(())
    }

    /// `evasi`, `attivi`: a boolean (or 0/1) column of that name.
    pub(crate) fn flag(&mut self, word: &Phrase) -> Result<String, String> {
        let column = self.column(word, None).map_err(|_| {
            format!("`{}` is not a column here — if it is a state, write it as `con stato '{}'`", word.text, word.text.to_uppercase())
        })?;
        Ok(match self.kind_of(&column) {
            ValueKind::Boolean => format!("{column} = TRUE"),
            ValueKind::Number => format!("{column} = 1"),
            _ => {
                return Err(format!(
                    "`{}` is a column that is not a yes/no — write the value: `con {} 'valore'`",
                    column, word.text
                ))
            }
        })
    }

    /// A table related to the subject, as `(FROM part, correlation)` for a sub-query.
    fn related(&self, what: &Phrase) -> Result<(String, String), String> {
        self.correlate(table_for(self.view, what)?)
    }

    /// `table` as `(FROM part, correlation)` for a sub-query on the subject's rows, aliased `z`.
    pub(crate) fn correlate(&self, table: &TableMeta) -> Result<(String, String), String> {
        let subject = self.subject();
        let keys = keys_between(subject.meta, table);
        let key = match keys.as_slice() {
            [one] => one,
            [] => return Err(format!("{} is not linked to {} by a foreign key", table.name, subject.meta.name)),
            _ => return Err(format!("{} and {} are linked by more than one foreign key", table.name, subject.meta.name)),
        };
        let on = key
            .oriented(&subject.meta.name)
            .into_iter()
            .map(|(near, far)| format!("z.{far} = {}.{near}", subject.alias))
            .collect::<Vec<_>>()
            .join(" AND ");
        Ok((table.name.clone(), on))
    }

    pub(crate) fn time(&self, column: &str, span: &TimeSpan) -> String {
        let d = Dates(self.dialect);
        match span {
            TimeSpan::Last { n, unit } => format!("{column} >= {}", d.ago(*n, *unit)),
            TimeSpan::Current { unit } => format!("{column} >= {} AND {column} < {}", d.start(*unit), d.plus(&d.start(*unit), 1, *unit)),
            TimeSpan::Previous { unit } => {
                format!("{column} >= {} AND {column} < {}", d.plus(&d.start(*unit), -1, *unit), d.start(*unit))
            }
            TimeSpan::Within { date } => format!("{column} >= {} AND {column} < {}", lit(date.iso_start()), lit(date.iso_after())),
            TimeSpan::MonthOfThisYear { month } => {
                let start = d.month_of_this_year(*month);
                format!("{column} >= {start} AND {column} < {}", d.plus(&start, 1, TimeUnit::Month))
            }
            TimeSpan::Since { date, inclusive: true } => format!("{column} >= {}", lit(date.iso_start())),
            TimeSpan::Since { date, inclusive: false } => format!("{column} >= {}", lit(date.iso_after())),
            TimeSpan::Until { date, inclusive: true } => format!("{column} < {}", lit(date.iso_after())),
            TimeSpan::Until { date, inclusive: false } => format!("{column} < {}", lit(date.iso_start())),
            TimeSpan::Between { from, to } => format!("{column} >= {} AND {column} < {}", lit(from.iso_start()), lit(to.iso_after())),
        }
    }

    // ── the statement ────────────────────────────────────────────────────────────────────────────

    fn sql(mut self, q: &Query) -> Result<String, String> {
        // Conditions first: they may join tables the select list then reads.
        let filter = match &q.filter {
            Some(c) => Some(self.cond(c)?),
            None => None,
        };
        let mut groups: Vec<String> = Vec::new();
        for g in &q.group_by {
            groups.push(match g {
                Group::Field { field } => self.column(field, None)?,
                Group::Time { unit } => {
                    let date = self.date_column(None)?;
                    Dates(self.dialect).truncate(&date, *unit)
                }
            });
        }
        let measure = match q.action {
            Action::Sum | Action::Avg | Action::Min | Action::Max => {
                let m = q.measure.as_ref().ok_or("a total, an average, a maximum… of what? `? somma dell'importo degli ordini`")?;
                let column = self.column(m, Some(ValueKind::Number)).or_else(|_| self.column(m, None))?;
                let f = match q.action {
                    Action::Sum => "SUM",
                    Action::Avg => "AVG",
                    Action::Min => "MIN",
                    _ => "MAX",
                };
                Some(format!("{f}({column})"))
            }
            Action::Count | Action::Exists => Some("COUNT(*)".to_string()),
            Action::Find => None,
        };
        let mut select: Vec<String> = groups.clone();
        if let Some(m) = &measure {
            select.push(if groups.is_empty() { m.clone() } else { format!("{m} AS {}", if q.action == Action::Count { "N" } else { "TOTALE" }) });
        } else {
            for f in &q.fields {
                let c = self.column(f, None)?;
                select.push(c);
            }
            if select.is_empty() {
                let s = &self.subject().alias;
                select.push(if self.tables.len() > 1 { format!("{s}.*") } else { "*".to_string() });
            }
        }
        let mut order: Vec<String> = Vec::new();
        for o in &q.order {
            let key = match &o.by {
                OrderBy::Field { field } => self.column(field, None)?,
                OrderBy::Measure => measure.clone().ok_or("order by what? the request computes nothing to order by")?,
                OrderBy::Time => self.date_column(None)?,
                OrderBy::Name => self.name_column()?,
            };
            order.push(if o.descending { format!("{key} DESC") } else { key });
        }

        let s = self.subject();
        let mut sql = format!("SELECT {} FROM {} {}", select.join(", "), s.meta.name, s.alias);
        for t in &self.tables[1..] {
            sql.push(' ');
            sql.push_str(&t.join);
        }
        if let Some(f) = filter {
            sql.push_str(&format!(" WHERE {f}"));
        }
        if !groups.is_empty() {
            sql.push_str(&format!(" GROUP BY {}", groups.join(", ")));
        }
        if !order.is_empty() {
            sql.push_str(&format!(" ORDER BY {}", order.join(", ")));
        }
        if let Some(n) = q.limit {
            sql.push_str(&format!(" FETCH FIRST {n} ROWS ONLY"));
        }
        Ok(sql)
    }

    fn name_column(&mut self) -> Result<String, String> {
        for candidate in ["nome", "name", "ragione_sociale", "descrizione", "description", "cognome"] {
            let p = Phrase { text: candidate.to_string(), words: vec![candidate.to_string()] };
            if let Ok(c) = self.column_quiet(&p) {
                return Ok(c);
            }
        }
        Err(format!("{} has no name column to sort alphabetically by — say which column", self.subject().meta.name))
    }
}

// ── matching names ───────────────────────────────────────────────────────────────────────────────

/// A name's words: `ID_CLIENTE_FATT` → `id`, `cliente`, `fatt`; `createdAt` → `created`, `at`.
pub(crate) fn words_of(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in name.split(['_', ' ', '-']).filter(|p| !p.is_empty()) {
        for t in arbor_phrase::prelude::tokenize(part, true) {
            out.push(t.norm);
        }
    }
    out
}

/// How well `phrase` names `name`: how many of its words a word of the name matches, and whether
/// the name has nothing else in it.
fn score(name: &str, phrase: &Phrase) -> (usize, bool) {
    // a word of the project's own (`codfisc`), no language's, names an identifier whole: `COD_FISCALE`
    if let [w] = phrase.words.as_slice() {
        if is_project_name(w) && names_identifier(w, name) {
            return (1, true);
        }
    }
    let parts = words_of(name);
    let matched = phrase.words.iter().filter(|w| parts.iter().any(|p| same_word(w, p))).count();
    (matched, matched == phrase.words.len() && parts.len() == phrase.words.len())
}

/// The table `phrase` names, or a refusal that lists what it could have been.
fn table_for<'v>(view: &'v SchemaView, phrase: &Phrase) -> Result<&'v TableMeta, String> {
    let mut best: Vec<(&TableMeta, (usize, bool))> = view
        .tables
        .iter()
        .map(|t| (t, score(&t.name, phrase)))
        .filter(|(_, (n, _))| *n > 0)
        .collect();
    best.sort_by(|a, b| b.1.cmp(&a.1));
    match best.as_slice() {
        [] => Err(format!("the schema has no table for `{}`", phrase.text)),
        [(t, _)] => Ok(t),
        [(t, s), (_, s2), ..] if s > s2 => Ok(t),
        tied => Err(format!(
            "`{}` could be {} — name the table",
            phrase.text,
            tied.iter().take(4).map(|(t, _)| t.name.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The columns of `table` that `phrase` names best (a tie keeps them all, for the refusal).
fn best_columns<'v>(table: &'v TableMeta, phrase: &Phrase, fits: &dyn Fn(&ColumnMeta) -> bool) -> Vec<&'v ColumnMeta> {
    let scored: Vec<(&ColumnMeta, (usize, bool))> = table
        .columns
        .iter()
        .filter(|c| fits(c))
        .map(|c| (c, score(&c.name, phrase)))
        .filter(|(_, (n, _))| *n > 0)
        .collect();
    let Some(top) = scored.iter().map(|(_, s)| *s).max() else { return Vec::new() };
    // A column called exactly like the phrase beats one that merely contains it: `citta` over `id_citta`.
    scored.into_iter().filter(|(_, s)| *s == top).map(|(c, _)| c).collect()
}

fn ambiguous(phrase: &str, table: &str, columns: &[&ColumnMeta]) -> String {
    format!(
        "`{phrase}` could be any of {} in {table} — say which",
        columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
    )
}

/// First letters of a name's words, made unique: `ORDINI_RIGHE` → `OR`, then `OR2`.
fn alias_of(name: &str, taken: &[String]) -> String {
    let base: String = name
        .split('_')
        .filter_map(|p| p.chars().next())
        .collect::<String>()
        .to_uppercase();
    let base = if base.is_empty() { "T".to_string() } else { base };
    if !taken.contains(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}{n}")).find(|a| !taken.contains(a)).expect("some number is free")
}

// ── literals ─────────────────────────────────────────────────────────────────────────────────────

pub(crate) fn op_sql(op: Op) -> &'static str {
    match op {
        Op::Eq => "=",
        Op::Ne => "<>",
        Op::Gt => ">",
        Op::Ge => ">=",
        Op::Lt => "<",
        Op::Le => "<=",
        _ => "=",
    }
}

pub(crate) fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { n.to_string() }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn val_text(v: &Val) -> String {
    match v {
        Val::Text { text } => text.clone(),
        Val::Number { value } => number(*value),
        Val::Range { from, to } => format!("{}..{}", number(*from), number(*to)),
        Val::Nothing => String::new(),
    }
}

/// `DATE '2025-01-01'` — the standard literal, which both engines read.
fn lit(iso: String) -> String {
    format!("DATE '{iso}'")
}

/// Date arithmetic, which is where the two engines disagree.
#[derive(Clone, Copy)]
struct Dates(EngineKind);

impl Dates {
    fn oracle(self) -> bool {
        self.0 == EngineKind::Oracle
    }

    /// `n` units before now.
    fn ago(self, n: u32, unit: TimeUnit) -> String {
        let n = i64::from(n);
        if self.oracle() {
            match unit {
                TimeUnit::Minute => format!("SYSDATE - {n}/1440"),
                TimeUnit::Hour => format!("SYSDATE - {n}/24"),
                TimeUnit::Day => format!("TRUNC(SYSDATE) - {n}"),
                TimeUnit::Week => format!("TRUNC(SYSDATE) - {}", n * 7),
                TimeUnit::Month => format!("ADD_MONTHS(TRUNC(SYSDATE), -{n})"),
                TimeUnit::Year => format!("ADD_MONTHS(TRUNC(SYSDATE), -{})", n * 12),
            }
        } else {
            let (base, word) = match unit {
                TimeUnit::Minute => ("CURRENT_TIMESTAMP", "minutes"),
                TimeUnit::Hour => ("CURRENT_TIMESTAMP", "hours"),
                TimeUnit::Day => ("CURRENT_DATE", "days"),
                TimeUnit::Week => ("CURRENT_DATE", "weeks"),
                TimeUnit::Month => ("CURRENT_DATE", "months"),
                TimeUnit::Year => ("CURRENT_DATE", "years"),
            };
            format!("{base} - INTERVAL '{n} {word}'")
        }
    }

    /// The start of the current `unit`.
    fn start(self, unit: TimeUnit) -> String {
        if self.oracle() {
            match unit {
                TimeUnit::Minute => "TRUNC(SYSDATE, 'MI')".into(),
                TimeUnit::Hour => "TRUNC(SYSDATE, 'HH')".into(),
                TimeUnit::Day => "TRUNC(SYSDATE)".into(),
                TimeUnit::Week => "TRUNC(SYSDATE, 'IW')".into(),
                TimeUnit::Month => "TRUNC(SYSDATE, 'MM')".into(),
                TimeUnit::Year => "TRUNC(SYSDATE, 'YYYY')".into(),
            }
        } else {
            format!("date_trunc('{}', CURRENT_TIMESTAMP)", pg_unit(unit))
        }
    }

    /// `base` plus `n` units (`n` may be negative).
    fn plus(self, base: &str, n: i64, unit: TimeUnit) -> String {
        if self.oracle() {
            match unit {
                TimeUnit::Month => format!("ADD_MONTHS({base}, {n})"),
                TimeUnit::Year => format!("ADD_MONTHS({base}, {})", n * 12),
                TimeUnit::Week => format!("({base} + {})", n * 7),
                TimeUnit::Day => format!("({base} + {n})"),
                TimeUnit::Hour => format!("({base} + {n}/24)"),
                TimeUnit::Minute => format!("({base} + {n}/1440)"),
            }
        } else {
            let sign = if n < 0 { "-" } else { "+" };
            format!("({base} {sign} INTERVAL '{} {}s')", n.abs(), pg_unit(unit))
        }
    }

    /// The first day of `month` of this year.
    fn month_of_this_year(self, month: u32) -> String {
        if self.oracle() {
            format!("ADD_MONTHS(TRUNC(SYSDATE, 'YYYY'), {})", month - 1)
        } else {
            format!("make_date(EXTRACT(YEAR FROM CURRENT_DATE)::int, {month}, 1)")
        }
    }

    /// `column` truncated to `unit`, for grouping.
    fn truncate(self, column: &str, unit: TimeUnit) -> String {
        if self.oracle() {
            let f = match unit {
                TimeUnit::Minute => "MI",
                TimeUnit::Hour => "HH",
                TimeUnit::Day => "DD",
                TimeUnit::Week => "IW",
                TimeUnit::Month => "MM",
                TimeUnit::Year => "YYYY",
            };
            format!("TRUNC({column}, '{f}')")
        } else {
            format!("date_trunc('{}', {column})", pg_unit(unit))
        }
    }
}

fn pg_unit(unit: TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Minute => "minute",
        TimeUnit::Hour => "hour",
        TimeUnit::Day => "day",
        TimeUnit::Week => "week",
        TimeUnit::Month => "month",
        TimeUnit::Year => "year",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arbor_sql_abbrev::prelude::ForeignKeyMeta;

    fn schema() -> SchemaView {
        SchemaView::new(vec![
            TableMeta::new(
                "CLIENTI",
                vec![
                    ColumnMeta::new("ID", ValueKind::Number),
                    ColumnMeta::new("NOME", ValueKind::Text),
                    ColumnMeta::new("CITTA", ValueKind::Text),
                    ColumnMeta::new("EMAIL", ValueKind::Text),
                    ColumnMeta::new("ATTIVO", ValueKind::Boolean),
                    ColumnMeta::new("DATA_CREAZIONE", ValueKind::Date),
                    ColumnMeta::new("DATA_REGISTRAZIONE", ValueKind::Date),
                    ColumnMeta::new("COD_FISCALE", ValueKind::Text),
                ],
            ),
            TableMeta::new(
                "ORDINI",
                vec![
                    ColumnMeta::new("ID", ValueKind::Number),
                    ColumnMeta::new("ID_CLIENTE", ValueKind::Number),
                    ColumnMeta::new("IMPORTO", ValueKind::Number),
                    ColumnMeta::new("STATO", ValueKind::Text),
                    ColumnMeta::new("EVASO", ValueKind::Boolean),
                    ColumnMeta::new("DATA_ORDINE", ValueKind::Date),
                ],
            )
            .with_foreign_keys(vec![ForeignKeyMeta::new("ID_CLIENTE", "CLIENTI", "ID")]),
        ])
    }

    fn pg(line: &str) -> String {
        natural_sql(line, &schema(), EngineKind::Postgres).unwrap_or_else(|e| panic!("{line}: {e}"))
    }

    #[test]
    fn a_place_and_a_count_of_related_rows() {
        assert_eq!(
            pg("? clienti di Milano con più di 5 ordini"),
            "SELECT * FROM CLIENTI C WHERE UPPER(C.CITTA) = UPPER('Milano') AND \
             (SELECT COUNT(*) FROM ORDINI z WHERE z.ID_CLIENTE = C.ID) > 5"
        );
    }

    #[test]
    fn a_column_of_a_linked_table_joins_it_on_the_foreign_key() {
        assert_eq!(
            pg("? ordini dei clienti di Torino con importo maggiore di 100"),
            "SELECT O.* FROM ORDINI O JOIN CLIENTI C ON O.ID_CLIENTE = C.ID WHERE UPPER(C.CITTA) = UPPER('Torino') AND O.IMPORTO > 100"
        );
    }

    #[test]
    fn an_aggregate_groups_and_orders() {
        assert_eq!(
            pg("? somma dell'importo degli ordini per cliente"),
            "SELECT O.ID_CLIENTE, SUM(O.IMPORTO) AS TOTALE FROM ORDINI O GROUP BY O.ID_CLIENTE"
        );
        assert_eq!(
            pg("? quanti ordini per mese"),
            "SELECT date_trunc('month', O.DATA_ORDINE), COUNT(*) AS N FROM ORDINI O GROUP BY date_trunc('month', O.DATA_ORDINE)"
        );
    }

    #[test]
    fn time_spans_follow_the_engine() {
        assert_eq!(pg("? ordini degli ultimi 30 giorni"), "SELECT * FROM ORDINI O WHERE O.DATA_ORDINE >= CURRENT_DATE - INTERVAL '30 days'");
        let oracle = natural_sql("? ordini degli ultimi 30 giorni", &schema(), EngineKind::Oracle).expect("oracle");
        assert_eq!(oracle, "SELECT * FROM ORDINI O WHERE O.DATA_ORDINE >= TRUNC(SYSDATE) - 30");
        assert_eq!(
            pg("? ordini nel 2025"),
            "SELECT * FROM ORDINI O WHERE O.DATA_ORDINE >= DATE '2025-01-01' AND O.DATA_ORDINE < DATE '2026-01-01'"
        );
    }

    #[test]
    fn flags_negations_order_and_limit() {
        assert_eq!(pg("? ordini non evasi"), "SELECT * FROM ORDINI O WHERE NOT (O.EVASO = TRUE)");
        assert_eq!(pg("? clienti senza email"), "SELECT * FROM CLIENTI C WHERE NOT (C.EMAIL IS NOT NULL)");
        assert_eq!(
            pg("? i 10 ordini più recenti"),
            "SELECT * FROM ORDINI O ORDER BY O.DATA_ORDINE DESC FETCH FIRST 10 ROWS ONLY"
        );
        assert_eq!(pg("? clienti in ordine alfabetico"), "SELECT * FROM CLIENTI C ORDER BY C.NOME");
    }

    #[test]
    fn english_requests_bind_to_italian_names() {
        assert_eq!(
            pg("? customers from Milan with more than 2 orders"),
            "SELECT * FROM CLIENTI C WHERE UPPER(C.CITTA) = UPPER('Milan') AND \
             (SELECT COUNT(*) FROM ORDINI z WHERE z.ID_CLIENTE = C.ID) > 2"
        );
    }

    #[test]
    fn what_the_rows_did_goes_through_the_table_the_verb_names() {
        let count = "(SELECT COUNT(*) FROM ORDINI z WHERE z.ID_CLIENTE = C.ID)";
        assert_eq!(pg("? clienti che hanno ordinato più di 5 volte"), format!("SELECT * FROM CLIENTI C WHERE {count} > 5"));
        assert_eq!(pg("? customers who ordered more than 5 times"), format!("SELECT * FROM CLIENTI C WHERE {count} > 5"));
        assert_eq!(
            pg("? clienti che non hanno mai ordinato"),
            "SELECT * FROM CLIENTI C WHERE NOT (EXISTS (SELECT 1 FROM ORDINI z WHERE z.ID_CLIENTE = C.ID))"
        );
        let last_month = pg("? clienti che hanno ordinato nell'ultimo mese");
        assert!(last_month.starts_with("SELECT * FROM CLIENTI C WHERE EXISTS (SELECT 1 FROM ORDINI z WHERE z.ID_CLIENTE = C.ID AND z.DATA_ORDINE >= "), "{last_month}");
    }

    #[test]
    fn money_spent_is_added_up_where_an_amount_is_kept() {
        assert_eq!(
            pg("? clienti che hanno speso più di 1000 euro"),
            "SELECT * FROM CLIENTI C WHERE (SELECT COALESCE(SUM(z.IMPORTO), 0) FROM ORDINI z WHERE z.ID_CLIENTE = C.ID) > 1000"
        );
    }

    #[test]
    fn a_verb_with_no_table_names_a_column_of_the_subject() {
        assert_eq!(
            pg("? clienti che si sono registrati nel 2025"),
            "SELECT * FROM CLIENTI C WHERE C.DATA_REGISTRAZIONE >= DATE '2025-01-01' AND C.DATA_REGISTRAZIONE < DATE '2026-01-01'"
        );
        let err = natural_sql("? clienti che hanno nuotato", &schema(), EngineKind::Postgres).expect_err("nothing named so");
        assert!(err.contains("nuotato"), "{err}");
    }

    #[test]
    fn a_project_name_names_its_column_and_a_typo_its_word() {
        assert_eq!(pg("? clienti con codfisc 'RSSMRA'"), "SELECT * FROM CLIENTI C WHERE UPPER(C.COD_FISCALE) = UPPER('RSSMRA')");
        // the typo is read as the word, and the SQL says so
        assert_eq!(pg("? clineti di Milano"), "SELECT * FROM CLIENTI C WHERE UPPER(C.CITTA) = UPPER('Milano') /* read as: clineti → clienti */");
    }

    #[test]
    fn what_does_not_bind_is_refused_with_a_reason() {
        let err = natural_sql("? fornitori di Roma", &schema(), EngineKind::Postgres).expect_err("no such table");
        assert!(err.contains("no table"), "{err}");
        let err = natural_sql("? clienti con colore rosso", &schema(), EngineKind::Postgres).expect_err("no column");
        assert!(err.contains("no column"), "{err}");
    }

    #[test]
    fn only_a_question_mark_makes_a_line_a_request() {
        assert!(is_request("  ? clienti"));
        assert!(!is_request("SELECT 1"));
    }
}
