//! Emmet for queries in Java: `s#Ordine>cliente[stato](numero)^-data` typed where a query goes.
//!
//! The abbreviation language is `arbor-sql-abbrev`'s, unchanged — what this module supplies is the
//! **schema**, read from the project's entities instead of a database, in the two shapes a Java
//! project writes queries in:
//!
//! * **JPQL** (`@Query`, `createQuery`): entities and their fields, joined along the relation
//!   fields — `JOIN o.cliente c`, the path, never a guessed condition;
//! * **native SQL** (`nativeQuery = true`, `createNativeQuery`, a string marked as SQL): the tables
//!   and columns the mapping says (`@Table`, `@Column`, `@JoinColumn`, or the names a provider
//!   derives), joined on the foreign key a to-one relation owns.
//!
//! In a repository, on a line of its own, an abbreviation becomes a whole method: the `@Query`,
//! the name Spring Data would give it, and its `@Param`s. A condition written without a value
//! (`[stato]`, `[totale>]`) is a parameter named after its field.

use arbor_sql_abbrev::prelude::{
    context_at, expand, parse, render, Aggregate, CursorContext, ColumnMeta, ColumnRef, ForeignKeyMeta, JoinKind, Operator, OrderTarget, RenderStyle,
    SchemaView, SelectExpr, SelectItem, Statement, TableMeta, Value, ValueKind,
};

use crate::model::{Entity, EntityField, JpaModel, Repository};
use crate::sql_complete::{column_of, snake_upper};

/// Which language the query is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Jpql,
    Native,
}

/// Whether `text` is an abbreviation at all: a verb, then `#`.
pub fn looks_like(text: &str) -> bool {
    let p = parse(text.trim());
    p.hash.is_some() && !p.verb.text.trim().is_empty() && p.verb.text.chars().all(|c| c.is_ascii_alphabetic())
}

// ── the schema, from the entities ────────────────────────────────────────────────────────────────

fn kind_of(type_text: &str) -> ValueKind {
    let t = type_text.rsplit('.').next().unwrap_or(type_text);
    match t {
        "int" | "Integer" | "long" | "Long" | "short" | "Short" | "byte" | "Byte" | "double" | "Double" | "float" | "Float"
        | "BigDecimal" | "BigInteger" => ValueKind::Number,
        "boolean" | "Boolean" => ValueKind::Boolean,
        "String" | "char" | "Character" => ValueKind::Text,
        "LocalDate" | "LocalDateTime" | "LocalTime" | "Date" | "Instant" | "ZonedDateTime" | "OffsetDateTime" | "Timestamp" | "Calendar" => {
            ValueKind::Date
        }
        _ => ValueKind::Other,
    }
}

fn entities(model: &JpaModel) -> impl Iterator<Item = &Entity> {
    model.entities.iter().filter(|e| e.kind == "entity")
}

fn queryable(f: &EntityField) -> bool {
    !f.transient && !f.embedded
}

/// Entities as tables, fields as columns, to-one relations as foreign keys — the names JPQL uses.
pub fn jpql_schema(model: &JpaModel) -> SchemaView {
    let id_of = |name: &str| model.entity(name).and_then(Entity::id_field).map_or_else(|| "id".to_string(), |f| f.name.clone());
    SchemaView::new(
        entities(model)
            .map(|e| {
                let fields = model.fields_of(e);
                let columns = fields
                    .iter()
                    .filter(|f| queryable(f))
                    .map(|f| ColumnMeta::new(&f.name, if f.relation.is_empty() { kind_of(&f.type_text) } else { ValueKind::Other }))
                    .collect();
                let keys = fields
                    .iter()
                    .filter(|f| f.owns_column && !f.target.is_empty())
                    .filter_map(|f| {
                        let target = model.entity(&f.target)?;
                        Some(ForeignKeyMeta::new(&f.name, &target.entity_name, &id_of(&target.simple)))
                    })
                    .collect();
                TableMeta::new(&e.entity_name, columns).with_foreign_keys(keys)
            })
            .collect(),
    )
}

/// The table an entity is stored in: `@Table`'s name, else the one a provider derives.
fn table_name(e: &Entity) -> String {
    if e.table.is_empty() { snake_upper(&e.simple) } else { e.table.clone() }
}

/// The tables and columns the mapping says, for native SQL.
pub fn native_schema(model: &JpaModel) -> SchemaView {
    let id_column = |name: &str| {
        model
            .entity(name)
            .and_then(Entity::id_field)
            .and_then(column_of)
            .map_or_else(|| "ID".to_string(), |(c, _, _)| c)
    };
    SchemaView::new(
        entities(model)
            .filter(|e| model.table_owner(e).0.fqcn == e.fqcn)
            .map(|e| {
                let fields = model.fields_of(e);
                let columns = fields
                    .iter()
                    .filter_map(|f| {
                        let (name, _, _) = column_of(f)?;
                        let kind = if f.relation.is_empty() { kind_of(&f.type_text) } else { ValueKind::Number };
                        Some(ColumnMeta::new(&name, kind))
                    })
                    .collect();
                let keys = fields
                    .iter()
                    .filter(|f| f.owns_column && !f.target.is_empty())
                    .filter_map(|f| {
                        let target = model.entity(&f.target)?;
                        let (column, _, _) = column_of(f)?;
                        Some(ForeignKeyMeta::new(&column, &table_name(target), &id_column(&target.simple)))
                    })
                    .collect();
                TableMeta::new(&table_name(e), columns).with_foreign_keys(keys)
            })
            .collect(),
    )
}

// ── conditions without a value are parameters ────────────────────────────────────────────────────

/// `[stato]` → `[stato=:stato]`, `[totale>]` → `[totale>:totale]`, and `s#[…]` → `s#<default>[…]` — what a
/// query in code means by a condition with no value: a parameter.
pub fn with_parameters(input: &str, default_table: Option<&str>) -> String {
    let parsed = parse(input);
    let mut inserts: Vec<(usize, String)> = Vec::new();
    if parsed.hash.is_some() && parsed.table.is_blank() {
        if let Some(t) = default_table {
            inserts.push((parsed.table.span.start, t.to_string()));
        }
    }
    let blocks = parsed.preds.iter().chain(parsed.chain.iter().filter_map(|l| l.on.as_ref()));
    for block in blocks {
        for item in &block.items {
            if item.name.is_blank() || !item.value.is_blank() {
                continue;
            }
            let param = param_name(&item.name.text);
            if item.op.is_blank() {
                inserts.push((item.name.span.end, format!("=:{param}")));
            } else {
                inserts.push((item.op.span.end, format!(":{param}")));
            }
        }
    }
    let mut out = input.to_string();
    inserts.sort_by(|a, b| b.0.cmp(&a.0));
    for (at, text) in inserts {
        out.insert_str(at, &text);
    }
    out
}

/// `cliente.stato` → `stato`; `data_ordine` → `dataOrdine`.
fn param_name(field: &str) -> String {
    let last = field.rsplit('.').next().unwrap_or(field).trim();
    let mut out = String::new();
    let mut upper = false;
    for c in last.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

// ── expanding ────────────────────────────────────────────────────────────────────────────────────

/// The query an abbreviation stands for, in `target`'s language.
pub fn expand_query(model: &JpaModel, input: &str, target: Target, default_entity: Option<&str>) -> Result<String, String> {
    let default = default_entity.and_then(|e| model.entity(e)).map(|e| match target {
        Target::Jpql => e.entity_name.clone(),
        Target::Native => table_name(e),
    });
    let input = with_parameters(input.trim(), default.as_deref());
    match target {
        Target::Native => {
            let statement = expand(&input, &native_schema(model)).map_err(|e| e.to_string())?;
            Ok(render(&statement, &RenderStyle::default()))
        }
        Target::Jpql => {
            let statement = expand(&input, &jpql_schema(model)).map_err(|e| e.to_string())?;
            Jpql { model, statement: &statement }.render(false).map(|(q, _)| q)
        }
    }
}

/// A whole repository method for an abbreviation written on a line of `repo`: `@Query`, the name
/// Spring Data would give it, and its parameters. `indent` is put before each line after the first.
pub fn expand_method(model: &JpaModel, repo: &Repository, input: &str, indent: &str) -> Result<String, String> {
    let entity = model.entity(&repo.entity).ok_or_else(|| format!("the entity `{}` of this repository is not among the sources", repo.entity))?;
    let input = with_parameters(input.trim(), Some(&entity.entity_name));
    let statement = expand(&input, &jpql_schema(model)).map_err(|e| e.to_string())?;
    let jpql = Jpql { model, statement: &statement };
    let (query, paged) = jpql.render(true)?;
    let signature = jpql.signature(paged)?;
    let escaped = query.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("@Query(\"{escaped}\")\n{indent}{signature};"))
}

/// A resolved statement, written as JPQL.
struct Jpql<'m, 's> {
    model: &'m JpaModel,
    statement: &'s Statement,
}

impl Jpql<'_, '_> {
    fn parts(&self) -> Result<SelectParts<'_>, String> {
        match self.statement {
            Statement::Select { tables, joins, columns, predicates, group_by, having, order_by, limit } => {
                Ok(SelectParts { tables, joins, columns, predicates, group_by, having, order_by, limit: *limit })
            }
            other => Err(format!("{} abbreviations are queries in JPQL — write `s#…` here", other.verb().describe())),
        }
    }

    /// The alias of each table of the statement, lower case: `o`, `c`.
    fn aliases(&self) -> Result<Vec<(String, String)>, String> {
        let p = self.parts()?;
        Ok(p.tables
            .iter()
            .map(|t| {
                let alias = t.alias.clone().unwrap_or_else(|| t.name.chars().next().map(String::from).unwrap_or_else(|| "e".into()));
                (t.name.clone(), alias.to_lowercase())
            })
            .collect())
    }

    fn alias_of(&self, table: &str) -> String {
        self.aliases()
            .ok()
            .and_then(|a| a.into_iter().find(|(t, _)| t == table).map(|(_, a)| a))
            .unwrap_or_else(|| "e".into())
    }

    fn column(&self, c: &ColumnRef) -> String {
        format!("{}.{}", self.alias_of(&c.table), c.name)
    }

    fn value(&self, v: &Value, kind: ValueKind) -> String {
        let text = v.text();
        if !v.needs_quotes(kind) {
            return text.to_string();
        }
        format!("'{}'", text.replace('\'', "''"))
    }

    fn expr(&self, e: &SelectExpr) -> String {
        match e {
            SelectExpr::Column { column } => self.column(column),
            SelectExpr::Aggregate { func, column, distinct } => {
                // JPQL counts entities, not rows: `COUNT(o)`.
                let arg = column.as_ref().map_or_else(|| self.root_alias(), |c| self.column(c));
                format!("{}({}{arg})", func.keyword(), if *distinct { "DISTINCT " } else { "" })
            }
        }
    }

    fn root_alias(&self) -> String {
        self.aliases().ok().and_then(|a| a.first().map(|(_, a)| a.clone())).unwrap_or_else(|| "e".into())
    }

    fn entity_named(&self, name: &str) -> Option<&Entity> {
        self.model.entities.iter().find(|e| e.entity_name == name)
    }

    /// `JOIN o.cliente c` when one side holds the relation field; `JOIN Cliente c ON …` otherwise.
    fn join(&self, j: &arbor_sql_abbrev::prelude::Join, tables: &[arbor_sql_abbrev::prelude::TableRef]) -> String {
        let near = &tables[j.to];
        let far = &tables[j.table];
        let (na, fa) = (self.alias_of(&near.name), self.alias_of(&far.name));
        let keyword = match j.kind {
            JoinKind::Inner => "JOIN",
            JoinKind::Left => "LEFT JOIN",
        };
        let filters: Vec<String> =
            j.filters.iter().map(|p| format!("{} {} {}", self.column(&p.column), p.op.sql(), self.value(&p.value, p.column.kind))).collect();
        let with = |base: String| if filters.is_empty() { base } else { format!("{base} ON {}", filters.join(" AND ")) };
        // a foreign key's join: one equality whose near or far side is a relation field
        if let [cond] = j.on.as_slice() {
            if cond.op == Operator::Eq {
                let near_entity = self.entity_named(&near.name);
                // near holds the relation: `o.cliente`
                if near_entity.and_then(|e| e.field(&cond.left.name)).is_some_and(|f| !f.relation.is_empty()) {
                    return with(format!("{keyword} {na}.{} {fa}", cond.left.name));
                }
                // far holds it: a collection on near mapped by it, else an entity join
                let far_entity = self.entity_named(&far.name);
                if far_entity.and_then(|e| e.field(&cond.right.name)).is_some_and(|f| !f.relation.is_empty()) {
                    if let Some(collection) = near_entity.and_then(|e| {
                        e.fields.iter().find(|f| f.mapped_by == cond.right.name && far_entity.is_some_and(|fe| fe.simple == f.target || fe.entity_name == f.target))
                    }) {
                        return with(format!("{keyword} {na}.{} {fa}", collection.name));
                    }
                    let base = format!("{keyword} {} {fa} ON {fa}.{} = {na}", far.name, cond.right.name);
                    return if filters.is_empty() { base } else { format!("{base} AND {}", filters.join(" AND ")) };
                }
            }
        }
        let mut on: Vec<String> = j.on.iter().map(|c| format!("{} {} {}", self.column(&c.left), c.op.sql(), self.column(&c.right))).collect();
        on.extend(filters);
        format!("{keyword} {} {fa} ON {}", far.name, on.join(" AND "))
    }

    /// The query, and whether it asked for a row limit (which JPQL cannot write: a repository takes
    /// a `Pageable` for it).
    fn render(&self, in_repository: bool) -> Result<(String, bool), String> {
        let p = self.parts()?;
        let root = &p.tables[0];
        let ra = self.alias_of(&root.name);
        let select = if p.columns.is_empty() {
            ra.clone()
        } else {
            p.columns
                .iter()
                .map(|i| match &i.alias {
                    Some(a) => format!("{} AS {a}", self.expr(&i.expr)),
                    None => self.expr(&i.expr),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut q = format!("SELECT {select} FROM {} {ra}", root.name);
        for j in p.joins {
            q.push(' ');
            q.push_str(&self.join(j, p.tables));
        }
        if !p.predicates.is_empty() {
            let w: Vec<String> = p
                .predicates
                .iter()
                .map(|c| format!("{} {} {}", self.column(&c.column), c.op.sql(), self.value(&c.value, c.column.kind)))
                .collect();
            q.push_str(&format!(" WHERE {}", w.join(" AND ")));
        }
        if !p.group_by.is_empty() {
            q.push_str(&format!(" GROUP BY {}", p.group_by.iter().map(|c| self.column(c)).collect::<Vec<_>>().join(", ")));
        }
        if !p.having.is_empty() {
            let h: Vec<String> = p
                .having
                .iter()
                .map(|h| format!("{} {} {}", self.expr(&h.item.expr), h.op.sql(), self.value(&h.value, h.item.kind())))
                .collect();
            q.push_str(&format!(" HAVING {}", h.join(" AND ")));
        }
        if !p.order_by.is_empty() {
            let o: Vec<String> = p
                .order_by
                .iter()
                .map(|k| {
                    let t = match &k.target {
                        OrderTarget::Column { column } => self.column(column),
                        OrderTarget::Alias { alias } => alias.clone(),
                    };
                    if k.descending { format!("{t} DESC") } else { t }
                })
                .collect();
            q.push_str(&format!(" ORDER BY {}", o.join(", ")));
        }
        if p.limit.is_some() && !in_repository {
            return Err("JPQL has no row limit — use `setMaxResults` on the query, or a `Pageable` in a repository".into());
        }
        Ok((q, p.limit.is_some()))
    }

    /// `List<Ordine> findByClienteStatoAndTotaleGreaterThanOrderByDataDesc(@Param("stato") String stato, …)`.
    fn signature(&self, paged: bool) -> Result<String, String> {
        let p = self.parts()?;
        let root = self.entity_named(&p.tables[0].name).ok_or("the root entity is not among the sources")?;
        let path = |c: &ColumnRef| -> String {
            let field = capital(&c.name);
            if c.table == p.tables[0].name {
                return field;
            }
            // through the relation field of the root that reaches that table
            let via = self
                .entity_named(&c.table)
                .and_then(|t| root.fields.iter().find(|f| f.target == t.simple || f.target == t.entity_name))
                .map(|f| capital(&f.name))
                .unwrap_or_else(|| capital(&c.table));
            format!("{via}{field}")
        };
        let count_only = p.columns.len() == 1
            && matches!(&p.columns[0].expr, SelectExpr::Aggregate { func: Aggregate::Count, .. })
            && p.group_by.is_empty();
        let mut name = String::from(if count_only { "count" } else { "find" });
        let distinct = p.columns.iter().any(|i| matches!(i.expr, SelectExpr::Aggregate { distinct: true, .. }));
        if distinct && !count_only {
            name.push_str("Distinct");
        }
        let conditions: Vec<String> = p
            .predicates
            .iter()
            .map(|c| {
                let op = match c.op {
                    Operator::Eq => "",
                    Operator::NotEq => "Not",
                    Operator::Lt => "LessThan",
                    Operator::LtEq => "LessThanEqual",
                    Operator::Gt => "GreaterThan",
                    Operator::GtEq => "GreaterThanEqual",
                    Operator::Like => "Like",
                };
                format!("{}{op}", path(&c.column))
            })
            .collect();
        if conditions.is_empty() && p.order_by.is_empty() {
            name.push_str("All");
        } else {
            name.push_str("By");
            name.push_str(&conditions.join("And"));
        }
        if !p.order_by.is_empty() {
            name.push_str("OrderBy");
            for k in p.order_by {
                match &k.target {
                    OrderTarget::Column { column } => name.push_str(&path(column)),
                    OrderTarget::Alias { alias } => name.push_str(&capital(alias)),
                }
                name.push_str(if k.descending { "Desc" } else { "Asc" });
            }
        }
        // parameters: every `:name` in a condition, once, typed by its field
        let mut params: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let conditions_with_values = p.predicates.iter().map(|c| (&c.column, &c.value)).chain(p.joins.iter().flat_map(|j| j.filters.iter().map(|f| (&f.column, &f.value))));
        for (column, value) in conditions_with_values {
            let Some(param) = value.text().strip_prefix(':') else { continue };
            if seen.iter().any(|s| s == param) {
                continue;
            }
            seen.push(param.to_string());
            let ty = self.field_type(column).unwrap_or_else(|| "Object".into());
            params.push(format!("@Param(\"{param}\") {ty} {param}"));
        }
        if paged {
            params.push("Pageable pageable".into());
        }
        let returns = if count_only {
            "long".to_string()
        } else if p.columns.is_empty() {
            format!("List<{}>", root.simple)
        } else if let [SelectItem { expr: SelectExpr::Column { column }, .. }] = p.columns {
            format!("List<{}>", boxed(&self.field_type(column).unwrap_or_else(|| "Object".into())))
        } else {
            "List<Object[]>".to_string()
        };
        Ok(format!("{returns} {name}({})", params.join(", ")))
    }

    fn field_type(&self, c: &ColumnRef) -> Option<String> {
        let e = self.entity_named(&c.table)?;
        self.model.fields_of(e).into_iter().find(|f| f.name == c.name).map(|f| f.type_text.clone())
    }
}

struct SelectParts<'s> {
    tables: &'s [arbor_sql_abbrev::prelude::TableRef],
    joins: &'s [arbor_sql_abbrev::prelude::Join],
    columns: &'s [SelectItem],
    predicates: &'s [arbor_sql_abbrev::prelude::Predicate],
    group_by: &'s [ColumnRef],
    having: &'s [arbor_sql_abbrev::prelude::HavingCondition],
    order_by: &'s [arbor_sql_abbrev::prelude::OrderKey],
    limit: Option<u64>,
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn boxed(t: &str) -> String {
    match t {
        "int" => "Integer".into(),
        "long" => "Long".into(),
        "double" => "Double".into(),
        "float" => "Float".into(),
        "boolean" => "Boolean".into(),
        "short" => "Short".into(),
        "byte" => "Byte".into(),
        "char" => "Character".into(),
        other => other.to_string(),
    }
}

// ── where the caret is ───────────────────────────────────────────────────────────────────────────

/// What an abbreviation at the caret expands into, and the byte range it replaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// The abbreviation under `offset` in a Java `source`, expanded: inside a query string (JPQL or
/// native), or on a line of its own in a repository. `Ok(None)` when there is no abbreviation
/// there; `Err` when there is one that does not expand, with the reason.
pub fn at_caret(model: &JpaModel, file: &str, source: &str, offset: usize) -> Result<Option<Replacement>, String> {
    let Some(site) = site_at(model, file, source, offset) else { return Ok(None) };
    let text = &source[site.start..site.end];
    let expanded = match &site.place {
        Place::Query { target, entity } => {
            let query = expand_query(model, text, *target, entity.as_deref())?;
            query.replace('\\', "\\\\").replace('"', "\\\"")
        }
        Place::Method { indent } => {
            let repo = model.repository_in(file).ok_or("not a repository")?;
            expand_method(model, repo, text, indent)?
        }
        Place::SqlLine => expand_query(model, text, Target::Native, None)?,
    };
    Ok(Some(Replacement { start: site.start, end: site.end, text: expanded }))
}

/// Where an abbreviation sits in a Java source: its byte range, and what it becomes there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub start: usize,
    pub end: usize,
    pub place: Place,
}

/// What an abbreviation becomes where it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The contents of a query string, in its language. `entity` is the repository's, for `s#[…]`.
    Query { target: Target, entity: Option<String> },
    /// A line of its own in a repository: a whole method.
    Method { indent: String },
    /// A line of a `.sql` file: native SQL, written as it is (no string to escape for).
    SqlLine,
}

impl Site {
    /// The language the abbreviation's names are in.
    pub fn target(&self) -> Target {
        match &self.place {
            Place::Query { target, .. } => *target,
            Place::Method { .. } => Target::Jpql,
            Place::SqlLine => Target::Native,
        }
    }
}

/// The abbreviation under `offset` in a Java `source`, if there is one: inside a query string, or on
/// a line of its own in a repository. Nowhere else — a line in an ordinary class is Java.
pub fn site_at(model: &JpaModel, file: &str, source: &str, offset: usize) -> Option<Site> {
    let offset = offset.min(source.len());
    if file.to_ascii_lowercase().ends_with(".sql") {
        let (start, end) = line_at(source, offset);
        let line = &source[start..end];
        let lead = line.len() - line.trim_start().len();
        let text = line.trim();
        return looks_like(text).then(|| Site { start: start + lead, end: start + lead + text.len(), place: Place::SqlLine });
    }
    let repo = model.repository_in(file);
    if let Some((start, end, native)) = query_string_at(source, offset) {
        if !looks_like(&source[start..end]) {
            return None;
        }
        let target = if native { Target::Native } else { Target::Jpql };
        return Some(Site { start, end, place: Place::Query { target, entity: repo.map(|r| r.entity.clone()) } });
    }
    let (line_start, line_end) = line_at(source, offset);
    let line = &source[line_start..line_end];
    let trimmed = line.trim();
    if repo.is_none() || !looks_like(trimmed) || trimmed.contains('"') {
        return None;
    }
    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    let start = line_start + indent.len();
    Some(Site { start, end: start + trimmed.len(), place: Place::Method { indent } })
}

/// The byte range of the line around `offset`, without its line break (`\r` included).
fn line_at(source: &str, offset: usize) -> (usize, usize) {
    let start = source[..offset].rfind('\n').map_or(0, |i| i + 1);
    let end = source[offset..].find('\n').map_or(source.len(), |i| offset + i);
    (start, start + source[start..end].trim_end_matches('\r').len())
}

// ── completion inside an abbreviation ────────────────────────────────────────────────────────────

/// One name worth offering at the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub label: String,
    /// The type of a field, the table of an entity, the target of a relation.
    pub detail: String,
    pub kind: CandidateKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateKind {
    Verb,
    Entity,
    Field,
    Relation,
    Operator,
}

/// What to offer at the caret inside an abbreviation, and the part of the word under it a pick
/// replaces. `None` outside one, and on a value: what to compare a field to is the user's data.
pub fn candidates_at(model: &JpaModel, file: &str, source: &str, offset: usize) -> Option<(String, Vec<Candidate>)> {
    let site = site_at(model, file, source, offset)?;
    let text = &source[site.start..site.end];
    let target = site.target();
    let default = match &site.place {
        Place::Query { entity, .. } => entity.clone(),
        Place::Method { .. } => model.repository_in(file).map(|r| r.entity.clone()),
        Place::SqlLine => None,
    };
    // a blank root (`s#[…]`, `s#>cliente(…)`) is the repository's entity — the parser leaves it out
    let blank_root = parse(text).table.is_blank();
    let named_or_default = |tables: Vec<String>| -> Vec<String> {
        let mut out: Vec<String> = if blank_root { default.iter().cloned().collect() } else { Vec::new() };
        out.extend(tables.into_iter().filter(|t| !t.trim().is_empty()));
        out
    };
    let (prefix, options) = match context_at(text, offset.saturating_sub(site.start)) {
        CursorContext::Verb { prefix } => (prefix, vec![Candidate { label: "s".into(), detail: "SELECT".into(), kind: CandidateKind::Verb }]),
        CursorContext::Table { prefix } => (prefix, entity_candidates(model, target)),
        CursorContext::JoinTable { from, prefix } => {
            let from = if from.trim().is_empty() { default.clone().unwrap_or_default() } else { from };
            let mut out = if target == Target::Jpql { relation_candidates(model, &from) } else { Vec::new() };
            out.extend(entity_candidates(model, target));
            (prefix, out)
        }
        CursorContext::Column { tables, prefix } | CursorContext::PredicateColumn { tables, prefix } => {
            (prefix, field_candidates(model, target, &named_or_default(tables)))
        }
        CursorContext::PredicateOperator { prefix, .. } => (
            prefix,
            CursorContext::operator_symbols()
                .into_iter()
                .map(|s| Candidate { label: s.into(), detail: String::new(), kind: CandidateKind::Operator })
                .collect(),
        ),
        _ => return None,
    };
    (!options.is_empty()).then_some((prefix, options))
}

/// The entity a name in an abbreviation stands for: an entity's name, or — in native SQL — its table.
fn entity_named<'a>(model: &'a JpaModel, name: &str, target: Target) -> Option<&'a Entity> {
    match target {
        Target::Jpql => model.entity(name),
        Target::Native => entities(model).find(|e| table_name(e).eq_ignore_ascii_case(name)).or_else(|| model.entity(name)),
    }
}

fn entity_candidates(model: &JpaModel, target: Target) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = entities(model)
        .map(|e| match target {
            Target::Jpql => Candidate { label: e.entity_name.clone(), detail: table_name(e), kind: CandidateKind::Entity },
            Target::Native => Candidate { label: table_name(e), detail: e.simple.clone(), kind: CandidateKind::Entity },
        })
        .collect();
    out.sort_by(|a, b| a.label.cmp(&b.label));
    out.dedup_by(|a, b| a.label == b.label);
    out
}

fn short(type_name: &str) -> &str {
    type_name.rsplit('.').next().unwrap_or(type_name)
}

/// The relation fields of `from`, which a JPQL join follows as a path.
fn relation_candidates(model: &JpaModel, from: &str) -> Vec<Candidate> {
    let Some(entity) = model.entity(from) else { return Vec::new() };
    model
        .fields_of(entity)
        .into_iter()
        .filter(|f| queryable(f) && !f.target.is_empty())
        .map(|f| Candidate { label: f.name.clone(), detail: format!("→ {}", short(&f.target)), kind: CandidateKind::Relation })
        .collect()
}

/// The fields (JPQL) or columns (native) of every entity named, deduplicated by name. A name that
/// is a relation path (`>cliente`) stands for the relation's target.
fn field_candidates(model: &JpaModel, target: Target, tables: &[String]) -> Vec<Candidate> {
    let via_path = |name: &str| {
        tables
            .iter()
            .filter_map(|t| model.entity(t))
            .flat_map(|e| model.fields_of(e))
            .find(|f| f.name == name && !f.target.is_empty())
            .and_then(|f| model.entity(&f.target))
    };
    let mut out: Vec<Candidate> = Vec::new();
    for name in tables {
        let Some(entity) = entity_named(model, name, target).or_else(|| via_path(name)) else { continue };
        for f in model.fields_of(entity).into_iter().filter(|f| queryable(f)) {
            let candidate = match target {
                Target::Jpql => Candidate {
                    label: f.name.clone(),
                    detail: short(&f.type_text).to_string(),
                    kind: if f.target.is_empty() { CandidateKind::Field } else { CandidateKind::Relation },
                },
                Target::Native => {
                    let Some((column, _, _)) = column_of(f) else { continue };
                    Candidate { label: column, detail: short(&f.type_text).to_string(), kind: CandidateKind::Field }
                }
            };
            if !out.iter().any(|c| c.label.eq_ignore_ascii_case(&candidate.label)) {
                out.push(candidate);
            }
        }
    }
    out
}

/// The string literal around `offset` when it is a query: the byte range of its contents, and
/// whether it is native SQL. A query is the argument of `@Query`, `createQuery` /
/// `createNativeQuery` and the like, or a string `crate::hql_sites` recognises.
pub fn query_string_at(source: &str, offset: usize) -> Option<(usize, usize, bool)> {
    if let Some(q) = crate::hql_sites::query_at(source, offset) {
        if q.start <= offset && offset <= q.end {
            return Some((q.start, q.end, q.native));
        }
    }
    let (start, end) = string_at(source, offset)?;
    // the code before the literal: `@Query(` or `@Query(value =`
    let before = &source[source[..start].rfind([';', '}', '{']).map_or(0, |i| i + 1)..start - 1];
    let at = before.rfind("@Query")?;
    if before[at..].contains(')') {
        return None;
    }
    // `nativeQuery = true` after it, before the annotation closes
    let rest = &source[end..];
    let close = rest.find(')').unwrap_or(rest.len());
    let native = rest[..close].replace(' ', "").contains("nativeQuery=true") || before[at..].replace(' ', "").contains("nativeQuery=true");
    Some((start, end, native))
}

/// The contents of the one-line string literal around `offset`.
fn string_at(source: &str, offset: usize) -> Option<(usize, usize)> {
    let line_start = source[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[offset..].find('\n').map_or(source.len(), |i| offset + i);
    let bytes = source.as_bytes();
    let mut open: Option<usize> = None;
    let mut i = line_start;
    while i < line_end {
        match bytes[i] {
            b'\\' if open.is_some() => i += 1,
            b'"' => match open {
                None => open = Some(i + 1),
                Some(s) => {
                    if s <= offset && offset <= i {
                        return Some((s, i));
                    }
                    open = None;
                }
            },
            _ => {}
        }
        i += 1;
    }
    // an unclosed literal being typed: up to the end of the line
    open.filter(|s| *s <= offset).map(|s| (s, line_end.max(offset)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Entity, EntityField, Repository};

    fn field(name: &str, ty: &str) -> EntityField {
        EntityField { name: name.into(), type_text: ty.into(), ..Default::default() }
    }

    fn relation(name: &str, target: &str) -> EntityField {
        EntityField { name: name.into(), type_text: target.into(), relation: "ManyToOne".into(), target: target.into(), owns_column: true, ..Default::default() }
    }

    fn entity(simple: &str, table: &str, fields: Vec<EntityField>) -> Entity {
        Entity { fqcn: format!("shop.{simple}"), simple: simple.into(), entity_name: simple.into(), table: table.into(), kind: "entity".into(), fields, ..Default::default() }
    }

    pub(crate) fn model() -> JpaModel {
        let mut id = field("id", "Long");
        id.is_id = true;
        let mut cid = field("id", "Long");
        cid.is_id = true;
        let mut ordini = EntityField { name: "ordini".into(), type_text: "List<Ordine>".into(), relation: "OneToMany".into(), target: "Ordine".into(), mapped_by: "cliente".into(), ..Default::default() };
        ordini.owns_column = false;
        let mut data = field("dataOrdine", "LocalDate");
        data.column = "DT_ORDINE".into();
        JpaModel {
            entities: vec![
                entity("Ordine", "ORDINI", vec![id, field("numero", "String"), field("stato", "String"), field("totale", "BigDecimal"), data, relation("cliente", "Cliente")]),
                entity("Cliente", "", vec![cid, field("nome", "String"), field("citta", "String"), field("attivo", "boolean"), ordini]),
            ],
            repositories: vec![Repository { simple: "OrdineRepository".into(), entity: "Ordine".into(), file: "/p/OrdineRepository.java".into(), ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn a_jpql_query_joins_along_the_relation_field() {
        let q = expand_query(&model(), "s#Ordine>Cliente[nome='Rossi']", Target::Jpql, None).expect("expands");
        assert_eq!(q, "SELECT o FROM Ordine o JOIN o.cliente c WHERE c.nome = 'Rossi'");
    }

    #[test]
    fn from_the_other_side_the_collection_is_the_path() {
        let q = expand_query(&model(), "s#Cliente>Ordine(nome,count(*):n)^-n", Target::Jpql, None).expect("expands");
        assert_eq!(q, "SELECT c.nome, COUNT(c) AS n FROM Cliente c JOIN c.ordini o GROUP BY c.nome ORDER BY n DESC");
    }

    #[test]
    fn a_condition_without_a_value_is_a_parameter() {
        assert_eq!(with_parameters("s#Ordine[stato,totale>]", None), "s#Ordine[stato=:stato,totale>:totale]");
        assert_eq!(with_parameters("s#[stato]", Some("Ordine")), "s#Ordine[stato=:stato]");
        assert_eq!(with_parameters("s#Ordine[data_ordine>=]", None), "s#Ordine[data_ordine>=:dataOrdine]");
        let q = expand_query(&model(), "s#Ordine(numero)[stato]", Target::Jpql, None).expect("expands");
        assert_eq!(q, "SELECT o.numero FROM Ordine o WHERE o.stato = :stato");
    }

    #[test]
    fn native_sql_uses_the_mapped_tables_and_columns() {
        let q = expand_query(&model(), "s#ORDINI>CLIENTE(numero,dt_ordine)[stato]^-dt_ordine!10", Target::Native, None).expect("expands");
        assert_eq!(
            q,
            "SELECT O.NUMERO, O.DT_ORDINE FROM ORDINI O JOIN CLIENTE C ON O.CLIENTE_ID = C.ID WHERE O.STATO = :stato ORDER BY O.DT_ORDINE DESC FETCH FIRST 10 ROWS ONLY"
        );
    }

    #[test]
    fn jpql_refuses_a_row_limit_outside_a_repository() {
        let err = expand_query(&model(), "s#Ordine!10", Target::Jpql, None).expect_err("no limit in JPQL");
        assert!(err.contains("Pageable"), "{err}");
    }

    #[test]
    fn a_repository_line_becomes_a_spring_data_method() {
        let m = model();
        let repo = &m.repositories[0];
        assert_eq!(
            expand_method(&m, repo, "s#>Cliente(numero)[stato,cliente.citta]^-dataOrdine", "    ").expect("expands"),
            "@Query(\"SELECT o.numero FROM Ordine o JOIN o.cliente c WHERE o.stato = :stato AND c.citta = :citta ORDER BY o.dataOrdine DESC\")\n    \
             List<String> findByStatoAndClienteCittaOrderByDataOrdineDesc(@Param(\"stato\") String stato, @Param(\"citta\") String citta);"
        );
        assert_eq!(
            expand_method(&m, repo, "s#(count(*))[totale>]", "").expect("expands"),
            "@Query(\"SELECT COUNT(o) FROM Ordine o WHERE o.totale > :totale\")\nlong countByTotaleGreaterThan(@Param(\"totale\") BigDecimal totale);"
        );
        assert_eq!(
            expand_method(&m, repo, "s#^-dataOrdine!20", "").expect("expands"),
            "@Query(\"SELECT o FROM Ordine o ORDER BY o.dataOrdine DESC\")\nList<Ordine> findByOrderByDataOrdineDesc(Pageable pageable);"
        );
    }

    #[test]
    fn the_caret_decides_where_and_what() {
        let m = model();
        let src = "interface OrdineRepository extends JpaRepository<Ordine, Long> {\n    @Query(\"s#[stato]\")\n    List<Ordine> x();\n    s#[stato]\n}";
        // inside the @Query string: the string's contents are replaced
        let in_string = src.find("s#[stato]\")").unwrap() + 4;
        let r = at_caret(&m, "/p/OrdineRepository.java", src, in_string).expect("ok").expect("an abbreviation");
        assert_eq!(&src[r.start..r.end], "s#[stato]");
        assert_eq!(r.text, "SELECT o FROM Ordine o WHERE o.stato = :stato");
        // on a line of its own: a method
        let on_line = src.rfind("s#[stato]").unwrap() + 9;
        let r = at_caret(&m, "/p/OrdineRepository.java", src, on_line).expect("ok").expect("a method");
        assert!(r.text.starts_with("@Query(\"SELECT o FROM Ordine o WHERE o.stato = :stato\")\n    List<Ordine> findByStato("), "{}", r.text);
        // anywhere else in a file that is not a repository: nothing
        assert_eq!(at_caret(&m, "/p/Other.java", "class X {\n  s#Ordine\n}", 14).expect("ok"), None);
        // a native @Query
        let native = "interface R {\n  @Query(value = \"s#ORDINI[stato]\", nativeQuery = true)\n  List<Object[]> y();\n}";
        let at = native.find("s#ORDINI").unwrap() + 3;
        let r = at_caret(&m, "/p/R.java", native, at).expect("ok").expect("native");
        assert_eq!(r.text, "SELECT * FROM ORDINI WHERE STATO = :stato");
    }

    fn labels(found: Option<(String, Vec<Candidate>)>) -> (String, Vec<String>) {
        let (prefix, options) = found.expect("candidates");
        (prefix, options.into_iter().map(|c| c.label).collect())
    }

    const REPO: &str = "/p/OrdineRepository.java";

    #[test]
    fn entities_are_offered_after_the_hash() {
        let src = "@Query(\"s#Or\")";
        let (prefix, names) = labels(candidates_at(&model(), "/p/X.java", src, src.find("Or\"").unwrap() + 2));
        assert_eq!(prefix, "Or");
        assert_eq!(names, ["Cliente", "Ordine"]);
    }

    #[test]
    fn native_sql_offers_tables_and_columns() {
        let src = "@Query(value = \"s#ORDINI(\", nativeQuery = true)";
        let (_, names) = labels(candidates_at(&model(), "/p/X.java", src, src.find("ORDINI(").unwrap() + 7));
        assert!(names.contains(&"DT_ORDINE".to_string()), "{names:?}");
        assert!(names.contains(&"CLIENTE_ID".to_string()) || names.iter().any(|n| n.starts_with("CLIENTE")), "{names:?}");
        let src = "@Query(value = \"s#CL\", nativeQuery = true)";
        let (_, names) = labels(candidates_at(&model(), "/p/X.java", src, src.find("CL\"").unwrap() + 2));
        assert!(names.contains(&"CLIENTE".to_string()) && names.contains(&"ORDINI".to_string()), "{names:?}");
    }

    #[test]
    fn a_join_offers_the_relation_paths_first() {
        let src = "@Query(\"s#Ordine>\")";
        let (_, names) = labels(candidates_at(&model(), "/p/X.java", src, src.find(">\"").unwrap() + 1));
        assert_eq!(names.first().map(String::as_str), Some("cliente"), "{names:?}");
        assert!(names.contains(&"Cliente".to_string()));
    }

    #[test]
    fn a_blank_root_in_a_repository_is_its_entity() {
        let src = "interface OrdineRepository {\n    s#[st\n}";
        let at = src.find("st\n").unwrap() + 2;
        let (prefix, names) = labels(candidates_at(&model(), REPO, src, at));
        assert_eq!(prefix, "st");
        assert!(names.contains(&"stato".to_string()) && names.contains(&"dataOrdine".to_string()), "{names:?}");
        // the columns after a join: both sides, the path standing for its target
        let src = "interface OrdineRepository {\n    s#>cliente(\n}";
        let at = src.find("(\n").unwrap() + 1;
        let (_, names) = labels(candidates_at(&model(), REPO, src, at));
        assert!(names.contains(&"numero".to_string()) && names.contains(&"citta".to_string()), "{names:?}");
    }

    #[test]
    fn operators_after_a_condition_field_and_nothing_on_a_value() {
        let src = "@Query(\"s#Ordine[stato\")";
        let at = src.find("stato").unwrap() + 5;
        // right after the name the field is still being typed; past it, the operators
        let (_, names) = labels(candidates_at(&model(), "/p/X.java", src, at));
        assert!(names.contains(&"stato".to_string()), "{names:?}");
        let src = "@Query(\"s#Ordine[stato='x\")";
        assert_eq!(candidates_at(&model(), "/p/X.java", src, src.find("x\"").unwrap() + 1), None);
    }

    #[test]
    fn nothing_is_offered_outside_a_query() {
        let src = "class X {\n    s#Or\n    String q = \"s#Or\";\n}";
        assert_eq!(candidates_at(&model(), "/p/X.java", src, src.find("Or\n").unwrap() + 2), None);
        assert_eq!(candidates_at(&model(), "/p/X.java", src, src.find("Or\"").unwrap() + 2), None);
    }

    #[test]
    fn crlf_lines_expand_without_the_carriage_return() {
        let m = model();
        let src = "interface OrdineRepository {\r\n    s#[stato]\r\n}";
        let at = src.find("]\r").unwrap() + 1;
        let r = at_caret(&m, REPO, src, at).expect("ok").expect("a method");
        assert_eq!(&src[r.start..r.end], "s#[stato]");
    }

    #[test]
    fn a_line_of_a_sql_file_is_native_sql_from_the_mapping() {
        let m = model();
        let src = "-- report\r\n  s#ORDINI(numero)[stato='EV']\r\nselect 1;";
        let at = src.find("]\r").unwrap() + 1;
        let r = at_caret(&m, "/p/db/report.SQL", src, at).expect("ok").expect("a line");
        assert_eq!(&src[r.start..r.end], "s#ORDINI(numero)[stato='EV']");
        // written as it is: no string around it to escape for
        assert_eq!(r.text, "SELECT NUMERO FROM ORDINI WHERE STATO = 'EV'");
        // every table: narrowing by the prefix is the editor's
        let (prefix, names) = labels(candidates_at(&m, "/p/db/report.sql", "s#OR", 4));
        assert_eq!((prefix.as_str(), names), ("OR", vec!["CLIENTE".to_string(), "ORDINI".to_string()]));
        assert_eq!(at_caret(&m, "/p/db/report.sql", src, 3).expect("ok"), None, "a comment line");
    }

    #[test]
    fn a_string_declared_as_sql_is_a_native_query() {
        let m = model();
        let src = "class Dao {\n  void f() {\n    // language=SQL\n    String q = \"s#ORDINI(numero)[stato]\";\n  }\n}";
        let at = src.find("]\"").unwrap() + 1;
        let r = at_caret(&m, "/p/Dao.java", src, at).expect("ok").expect("a declared SQL string");
        assert_eq!(r.text, "SELECT NUMERO FROM ORDINI WHERE STATO = :stato");
    }

    #[test]
    fn parameter_names_are_camel_case_and_lose_the_path() {
        assert_eq!(param_name("data_ordine"), "dataOrdine");
        assert_eq!(param_name("cliente.citta"), "citta");
        assert_eq!(param_name("stato"), "stato");
        assert_eq!(with_parameters("s#Ordine[stato='A',totale>]", None), "s#Ordine[stato='A',totale>:totale]");
    }

    #[test]
    fn what_looks_like_an_abbreviation() {
        assert!(looks_like("s#Ordine"));
        assert!(looks_like("  s#[stato] "));
        assert!(!looks_like("SELECT o FROM Ordine o"));
        assert!(!looks_like("a.b#c"));
        assert!(!looks_like("#Ordine"));
    }

    #[test]
    fn a_refusal_names_what_is_wrong() {
        let err = expand_query(&model(), "s#Ordine[colore='blu']", Target::Jpql, None).expect_err("no such field");
        assert!(err.contains("colore"), "{err}");
        let err = expand_query(&model(), "d#Ordine[id=1]", Target::Jpql, None).expect_err("not a query");
        assert!(err.contains("DELETE"), "{err}");
    }
}
