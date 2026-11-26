//! Mapping and repository errors that stop Hibernate or Spring Data — at start-up, or the first time
//! the thing is used — and that nothing in the editor said a word about.
//!
//! The same discipline as the rest of the crate: **report only what is certain.** Each check names the
//! failure the provider gives, is silent when the model cannot see everything it would need (a
//! superclass that leaves the project, a target type nobody scanned), and lands on the thing to change.
//! Where the fix is mechanical, the problem carries it (see [`crate::mapping_fix`]) and Alt+Enter offers it.
//!
//! What is checked, and what each one costs when it is missed:
//!
//! - an `@Entity` with **no `@Id`** — `No identifier specified for entity`, at start-up;
//! - two entities with the **same name** — `DuplicateMappingException`, at start-up;
//! - an entity with **no no-argument constructor** — `No default constructor for entity`, the first
//!   time a row is loaded;
//! - a **`mappedBy` naming a field the other side does not have** — at start-up;
//! - a to-many relation on a field that is **not a collection**, and a to-one on one that is;
//! - **`@Temporal` on a `java.time` type** — `@Temporal should only be set on a java.util.Date or
//!   Calendar property`;
//! - **`@Convert` with a converter for another type** — a `ClassCastException` on the first row;
//! - **`@Column(scale = …)` on a `double` / `float`** — `scale has no meaning for SQL floating point
//!   types`, at start-up;
//! - two fields on **the same column**, neither read-only — `Repeated column in mapping for entity`;
//! - a repository whose **id type is not the entity's**;
//! - a **`Page` / `Slice` method with no `Pageable`**, and an **`update` / `delete` query with no
//!   `@Modifying`**.

use bennu_facts::prelude::AnnFacts;
use bennu_proto::prelude::Diagnostic;

use crate::derived::chain_is_complete;
use crate::index::{self, JavaUnit};
use crate::mapping_fix::{
    annotation_before, append_parameter, body_start, import_edit, indent_at, line_start, remove_annotation,
    second_type_argument, Edit, Finding, FixFor,
};
use crate::model::{simple_name, strip_generics, Entity, EntityField, JpaModel, Repository};
use crate::scan::scan_java;

/// Every mapping and repository error in `unit`, against what the project's model knows.
pub fn check(model: &JpaModel, unit: &JavaUnit) -> Vec<Diagnostic> {
    findings(model, unit).into_iter().map(|f| f.diagnostic).collect()
}

/// The fixes for the problems in `source`.
pub fn fixes(model: &JpaModel, path: &str, source: &str) -> Vec<FixFor> {
    let Some(facts) = scan_java(path, source) else { return Vec::new() };
    let unit = JavaUnit { facts, text: source.to_string() };
    findings(model, &unit)
        .into_iter()
        .flat_map(|f| {
            let (code, start, end) = (f.diagnostic.code.to_string(), f.diagnostic.start, f.diagnostic.end);
            f.fixes.into_iter().map(move |fix| FixFor { code: code.clone(), start, end, fix })
        })
        .collect()
}

fn findings(model: &JpaModel, unit: &JavaUnit) -> Vec<Finding> {
    let mut out = Vec::new();
    let entities = index::entities(std::slice::from_ref(unit));
    for e in &entities {
        if e.kind == "entity" {
            entity_level(model, unit, e, &mut out);
        }
        for f in e.fields.iter().filter(|f| !f.transient) {
            relation_level(model, unit, e, f, &mut out);
        }
        duplicate_columns(unit, e, &mut out);
    }
    for r in index::repositories(std::slice::from_ref(unit)) {
        repository_level(model, unit, &r, &mut out);
    }
    out
}

fn name_span(e: &Entity) -> (usize, usize) {
    (e.offset, e.offset + e.simple.len())
}

// ── The entity ──────────────────────────────────────────────────────────────────────────────

fn entity_level(model: &JpaModel, unit: &JavaUnit, e: &Entity, out: &mut Vec<Finding>) {
    let (start, end) = name_span(e);
    let facts = unit.facts.types.iter().find(|t| t.fqcn == e.fqcn);

    // A type that cannot be an entity at all.
    if let Some(t) = facts.filter(|t| matches!(t.kind, "record" | "enum" | "interface")) {
        out.push(Finding::new(
            start,
            end,
            "error",
            "jpa.entity-kind",
            format!("A {} cannot be an `@Entity` — Hibernate needs a class it can subclass and instantiate.", t.kind),
        ));
        return;
    }

    // No identifier anywhere in the hierarchy — and the hierarchy is all in sight.
    if chain_is_complete(model, e) && !model.fields_of(e).iter().any(|f| f.is_id && !f.transient) {
        out.push(Finding::new(
            start,
            end,
            "error",
            "jpa.no-id",
            format!(
                "`{}` has no `@Id` (nor `@EmbeddedId`) — Hibernate stops at start-up with \"No identifier specified for entity\".",
                e.simple
            ),
        ));
    }

    // Two entities answering to the same name: the JPQL name is the import, and it is taken.
    if let Some(other) = model.entities.iter().find(|o| o.kind == "entity" && o.fqcn != e.fqcn && o.entity_name == e.entity_name) {
        out.push(Finding::new(
            start,
            end,
            "error",
            "jpa.duplicate-entity-name",
            format!(
                "`{}` is also the name of {} — Hibernate refuses the duplicate (\"DuplicateMappingException\"). Give one of them `@Entity(name = \"…\")`.",
                e.entity_name, other.fqcn
            ),
        ));
    }

    // No constructor Hibernate can call.
    if let Some(t) = facts.filter(|t| t.kind == "class" && !t.is_abstract) {
        let ctors: Vec<_> = t.methods.iter().filter(|m| m.is_constructor).collect();
        let has = |name: &str| t.annotations.iter().any(|a| a.name == name);
        let no_args_written = ctors.iter().any(|c| c.params.is_empty());
        // Lombok writes a constructor with arguments when asked and none otherwise — and any written
        // constructor switches the implicit one off.
        let writes_args_only = has("AllArgsConstructor") || has("Builder") || has("Value");
        let missing = if ctors.is_empty() { writes_args_only } else { !no_args_written };
        if missing && !has("NoArgsConstructor") {
            let mut f = Finding::new(
                start,
                end,
                "error",
                "jpa.no-default-constructor",
                format!(
                    "`{}` has no no-argument constructor — Hibernate fails with \"No default constructor for entity\" the first time it loads one. \
                     Add `@NoArgsConstructor` (or a protected constructor with no parameters).",
                    e.simple
                ),
            );
            // By hand: right after the brace that opens the body.
            if let Some(body) = body_start(&unit.text, e.offset) {
                let indent = indent_at(&unit.text, e.offset);
                f = f.fix(
                    "Add a protected no-argument constructor",
                    vec![Edit::insert(body, format!("\n{indent}    protected {}() {{\n{indent}    }}\n", e.simple))],
                );
            }
            // With Lombok, when the file already uses it.
            if unit.facts.imports.iter().any(|i| i.starts_with("lombok.")) {
                let first = t.annotations.iter().map(|a| a.start).min().unwrap_or(e.offset);
                let at = line_start(&unit.text, first);
                let indent = indent_at(&unit.text, first);
                let mut edits = vec![Edit::insert(at, format!("{indent}@NoArgsConstructor\n"))];
                edits.extend(import_edit(unit, "lombok.NoArgsConstructor"));
                f = f.fix("Add @NoArgsConstructor", edits);
            }
            out.push(f);
        }
    }
}

// ── A relation ──────────────────────────────────────────────────────────────────────────────

const COLLECTIONS: &[&str] = &[
    "List", "Set", "Collection", "Map", "SortedSet", "SortedMap", "NavigableSet", "NavigableMap",
    "ArrayList", "HashSet", "LinkedHashSet", "TreeSet", "HashMap", "LinkedHashMap", "TreeMap",
];

fn is_collection(type_text: &str) -> bool {
    COLLECTIONS.contains(&simple_name(&strip_generics(type_text))) || type_text.trim().ends_with("[]")
}

/// The annotation called `name` on the field called `field`, as the scan saw it.
fn field_annotation<'u>(unit: &'u JavaUnit, owner: &Entity, field: &str, name: &str) -> Option<&'u AnnFacts> {
    let t = unit.facts.types.iter().find(|t| t.fqcn == owner.fqcn)?;
    t.fields.iter().find(|f| f.name == field)?.annotations.iter().find(|a| a.name == name)
}

fn relation_level(model: &JpaModel, unit: &JavaUnit, owner: &Entity, f: &EntityField, out: &mut Vec<Finding>) {
    convert_matches_the_field(model, unit, owner, f, out);
    if !f.relation.is_empty() {
        let to_many = matches!(f.relation.as_str(), "OneToMany" | "ManyToMany");
        let collection = is_collection(&f.type_text);
        // Only judged against a target the model has scanned: a type nobody has seen could be a
        // collection of its own making.
        let target_known = model.entity(&f.target).is_some();
        if to_many && !collection && target_known {
            out.push(Finding::new(
                f.offset,
                f.offset + f.name.len(),
                "error",
                "jpa.relation-type",
                format!(
                    "`@{}` needs a collection, and `{}` is a single {} — Hibernate rejects it (\"Collection ... is not a collection\"). Use `List<{}>` or `Set<{}>`, or `@ManyToOne` / `@OneToOne` for one.",
                    f.relation, f.name, f.type_text, f.type_text, f.type_text
                ),
            ));
        }
        if !to_many && collection {
            out.push(Finding::new(
                f.offset,
                f.offset + f.name.len(),
                "error",
                "jpa.relation-type",
                format!(
                    "`@{}` points at a single entity, and `{}` is a collection — use `@OneToMany` or `@ManyToMany`.",
                    f.relation, f.name
                ),
            ));
        }
        if !f.mapped_by.is_empty() {
            mapped_by(model, owner, f, out);
        }
    }

    scale_on_floating_point(unit, owner, f, out);

    // `@Temporal` is for `java.util.Date` and `Calendar`; the `java.time` types need nothing and refuse it.
    if f.annotations.iter().any(|a| a == "Temporal") {
        let base = simple_name(&strip_generics(&f.type_text)).to_string();
        const TIME: &[&str] =
            &["LocalDate", "LocalDateTime", "LocalTime", "Instant", "OffsetDateTime", "ZonedDateTime", "OffsetTime", "Duration"];
        if TIME.contains(&base.as_str()) {
            let mut finding = Finding::new(
                f.offset,
                f.offset + f.name.len(),
                "error",
                "jpa.temporal-on-java-time",
                format!(
                    "`@Temporal` is only for `java.util.Date` and `Calendar` — `{base}` is stored as it is, and Hibernate rejects the annotation. Remove it.",
                ),
            );
            if let Some(a) = field_annotation(unit, owner, &f.name, "Temporal") {
                finding = finding.fix("Remove @Temporal", vec![remove_annotation(&unit.text, a.start, a.end)]);
            }
            out.push(finding);
        }
    }
}

/// A `@Convert` whose converter the project's own sources do not declare — it lives in a library — and
/// the field it is put on. The model cannot judge it (it has no bytecode); the backend, which has the
/// classpath, reads the converter's `AttributeConverter<A, D>` and compares `A` with the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalConvert {
    pub field: String,
    pub field_type: String,
    /// The class as written in `converter = …`, without `.class` — simple or qualified.
    pub converter: String,
    /// The `@Convert(…)` annotation's span, where a finding lands.
    pub start: usize,
    pub end: usize,
}

/// Every `@Convert` of `unit` that names a converter absent from the model's own converters.
pub fn external_convert_uses(model: &JpaModel, unit: &JavaUnit) -> Vec<ExternalConvert> {
    let mut out = Vec::new();
    for owner in index::entities(std::slice::from_ref(unit)) {
        for f in owner.fields.iter().filter(|f| !f.transient) {
            let Some(a) = field_annotation(unit, &owner, &f.name, "Convert") else { continue };
            if a.args.iter().any(|(k, v)| k == "attributeName" || (k == "disableConversion" && v.trim() == "true")) {
                continue;
            }
            let Some(written) = crate::converter::converter_written(&a.args, &a.positional) else { continue };
            let simple = written.rsplit('.').next().unwrap_or(&written);
            // A converter the sources declare is judged by the model itself.
            if model.converters.iter().any(|c| c.simple == simple) {
                continue;
            }
            out.push(ExternalConvert {
                field: f.name.clone(),
                field_type: f.type_text.clone(),
                converter: written,
                start: a.start,
                end: a.end,
            });
        }
    }
    out
}

/// `@Convert(converter = X.class)` on a field whose type is not the one `X` converts: nothing fails at
/// compile time or at start-up — the converter's methods take `A` — and the first row read or written
/// throws a `ClassCastException` naming neither the field nor the converter.
fn convert_matches_the_field(model: &JpaModel, unit: &JavaUnit, owner: &Entity, f: &EntityField, out: &mut Vec<Finding>) {
    let Some(a) = field_annotation(unit, owner, &f.name, "Convert") else { return };
    // `attributeName` points inside an embedded value, and `disableConversion` turns the converter off.
    if a.args.iter().any(|(k, v)| k == "attributeName" || (k == "disableConversion" && v.trim() == "true")) {
        return;
    }
    let Some(name) = crate::converter::converter_named(&a.args, &a.positional) else { return };
    let mut found = model.converters.iter().filter(|c| c.simple == name);
    let (Some(conv), None) = (found.next(), found.next()) else { return };
    if crate::converter::attribute_mismatch(&f.type_text, &conv.attribute_type) {
        out.push(Finding::new(
            a.start,
            a.end,
            "error",
            crate::converter::MISMATCH_CODE,
            crate::converter::mismatch_message(&conv.simple, &conv.attribute_type, &f.name, &f.type_text),
        ));
    }
}

/// `@Column(scale = …)` on a `double` / `float`: a floating-point column has no fixed number of
/// decimals, and Hibernate refuses the mapping (`scale has no meaning for SQL floating point types`).
/// `scale` is for `BigDecimal`; `precision` alone is accepted, so only the scale is flagged.
fn scale_on_floating_point(unit: &JavaUnit, owner: &Entity, f: &EntityField, out: &mut Vec<Finding>) {
    let stripped = strip_generics(&f.type_text);
    let base = simple_name(&stripped);
    if !matches!(base, "double" | "float" | "Double" | "Float") {
        return;
    }
    let Some(a) = field_annotation(unit, owner, &f.name, "Column") else { return };
    // A scale of 0 is what an unwritten one means.
    let Some((_, value)) = a.args.iter().find(|(n, v)| n == "scale" && v.trim() != "0") else { return };
    let mut finding = Finding::new(
        a.start,
        a.end,
        "error",
        "jpa.scale-on-floating-point",
        format!(
            "`scale = {value}` on `{}`, a `{base}` — a floating-point column has no scale, and Hibernate fails with \"scale has no meaning for SQL floating point types\". \
             Remove `scale`, or make the field a `BigDecimal`.",
            f.name
        ),
    );
    if let Some(edit) = remove_argument(&unit.text, a.start, a.end, "scale") {
        finding = finding.fix("Remove scale", vec![edit]);
    }
    out.push(finding);
}

/// The edit that takes the argument `name = …` out of the annotation written at `start..end`,
/// with its separating comma; the whole `(…)` goes when it was the only one.
fn remove_argument(text: &str, start: usize, end: usize, name: &str) -> Option<Edit> {
    let written = &text[start..end];
    let open = written.find('(')?;
    let inner = &written[open + 1..written.len().checked_sub(1)?];
    // Split at top-level commas only: a value may hold a call or a string with commas.
    let (mut parts, mut depth, mut quoted, mut from) = (Vec::new(), 0i32, false, 0usize);
    for (i, c) in inner.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '{' if !quoted => depth += 1,
            ')' | '}' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                parts.push((from, i));
                from = i + 1;
            }
            _ => {}
        }
    }
    parts.push((from, inner.len()));
    let is_target = |&&(s, e): &&(usize, usize)| {
        inner[s..e].split('=').next().map(str::trim) == Some(name) && inner[s..e].contains('=')
    };
    let idx = parts.iter().position(|p| is_target(&p))?;
    if parts.len() == 1 {
        return Some(Edit::replace(start, end, written[..open].to_string()));
    }
    let base = start + open + 1;
    let (s, e) = parts[idx];
    // Not the last: take the argument and the comma after it. The last: the comma before it.
    let (from, to) = if idx + 1 < parts.len() { (s, e + 1) } else { (parts[idx - 1].1, e) };
    let mut to = to;
    // Eat the blank that followed the removed comma, so `a, scale = 2, b` leaves `a, b`.
    while idx + 1 < parts.len() && inner[to..].starts_with(' ') {
        to += 1;
    }
    let lead = inner[from..to].len() - inner[from..to].trim_start().len();
    let from = if idx + 1 < parts.len() { from + lead } else { from };
    Some(Edit::delete(base + from, base + to))
}

/// `mappedBy = "x"` has to name a field of the entity on the other end.
fn mapped_by(model: &JpaModel, owner: &Entity, f: &EntityField, out: &mut Vec<Finding>) {
    let Some(target) = model.entity(&f.target) else { return };
    // A target with an unseen superclass may well have the field up there.
    if !chain_is_complete(model, target) {
        return;
    }
    let fields = model.fields_of(target);
    let (at, end) = (f.mapped_by_at, f.mapped_by_at + f.mapped_by.len());
    let message = match fields.iter().find(|x| x.name == f.mapped_by && !x.transient) {
        None => format!(
            "`{}` has no field called `{}` — `mappedBy` must name the field of {} that owns this relation. Hibernate stops at start-up (\"mappedBy reference an unknown target entity property\").",
            target.simple, f.mapped_by, target.simple
        ),
        Some(x) if x.relation.is_empty() => format!(
            "`{}.{}` is not a relation, so it cannot be what `{}.{}` is mapped by.",
            target.simple, x.name, owner.simple, f.name
        ),
        Some(_) => return,
    };
    let mut finding = Finding::new(at, end, "error", "jpa.mapped-by-unknown", message);
    // The fields of the other side that point back here — the likely meaning.
    let back: Vec<&&EntityField> = fields
        .iter()
        .filter(|x| !x.transient && !x.relation.is_empty() && simple_name(&strip_generics(&x.target)) == owner.simple)
        .collect();
    for candidate in back.iter().take(3) {
        finding = finding.fix(format!("Use mappedBy = \"{}\"", candidate.name), vec![Edit::replace(at, end, candidate.name.clone())]);
    }
    out.push(finding);
}

/// Two fields on one column: Hibernate refuses the second (`Repeated column in mapping for entity`)
/// unless one of them cannot write it.
fn duplicate_columns(unit: &JavaUnit, e: &Entity, out: &mut Vec<Finding>) {
    let named = |f: &&EntityField| {
        !f.transient && !f.column_read_only && !f.embedded && (!f.column.is_empty() || !f.join_column.is_empty())
    };
    let column_of = |f: &EntityField| if f.column.is_empty() { f.join_column.to_ascii_lowercase() } else { f.column.to_ascii_lowercase() };
    let fields: Vec<&EntityField> = e.fields.iter().filter(named).collect();
    for (i, f) in fields.iter().enumerate() {
        if !fields[..i].iter().any(|g| column_of(g) == column_of(f)) {
            continue;
        }
        let mut finding = Finding::new(
            f.offset,
            f.offset + f.name.len(),
            "error",
            "jpa.repeated-column",
            format!(
                "`{}` maps column `{}`, which another field of {} already maps — Hibernate fails with \"Repeated column in mapping for entity\". \
                 Make one of them `insertable = false, updatable = false`.",
                f.name,
                column_of(f),
                e.simple
            ),
        );
        let ann = ["Column", "JoinColumn"].iter().find_map(|n| field_annotation(unit, e, &f.name, n));
        if let Some(a) = ann {
            let written = &unit.text[a.start..a.end];
            let edit = if written.ends_with(')') && written.contains('(') && !written[written.find('(').unwrap() + 1..written.len() - 1].trim().is_empty() {
                Edit::insert(a.end - 1, ", insertable = false, updatable = false")
            } else {
                Edit::replace(a.start, a.end, format!("@{}(insertable = false, updatable = false)", a.name))
            };
            finding = finding.fix(format!("Make `{}` read-only (insertable = false, updatable = false)", f.name), vec![edit]);
        }
        out.push(finding);
    }
}

// ── The repository ──────────────────────────────────────────────────────────────────────────

fn repository_level(model: &JpaModel, unit: &JavaUnit, r: &Repository, out: &mut Vec<Finding>) {
    // The id type has to be the entity's — `findById` fails on the conversion otherwise.
    if let Some(entity) = model.entity(&r.entity) {
        if let Some(id) = model.fields_of(entity).iter().find(|f| f.is_id && !f.embedded) {
            let (declared, actual) = (boxed(&r.id_type), boxed(&id.type_text));
            let known = |t: &str| {
                matches!(t, "Long" | "Integer" | "Short" | "Byte" | "String" | "UUID" | "BigDecimal" | "BigInteger" | "Character")
            };
            if !r.id_type.is_empty() && known(&declared) && known(&actual) && declared != actual && chain_is_complete(model, entity) {
                let mut finding = Finding::new(
                    r.offset,
                    r.offset + r.simple.len(),
                    "error",
                    "jpa.id-type-mismatch",
                    format!(
                        "`{}` declares the id as `{}`, but the id of {} (`{}`) is `{}` — `findById` and `deleteById` fail on the conversion.",
                        r.simple, r.id_type, entity.simple, id.name, id.type_text
                    ),
                );
                if let Some((s, e)) = second_type_argument(&unit.text, r.offset) {
                    finding = finding.fix(format!("Use `{actual}` as the id type"), vec![Edit::replace(s, e, actual.clone())]);
                }
                out.push(finding);
            }
        }
    }

    let facts = unit.facts.types.iter().find(|t| t.fqcn == r.fqcn);
    for m in &r.methods {
        let method_facts = facts.and_then(|t| t.methods.iter().find(|x| x.name == m.name && x.name_offset == m.offset));
        let annotation = |name: &str| method_facts.and_then(|x| x.annotations.iter().find(|a| a.name == name));
        let ret = simple_name(&strip_generics(&m.return_type)).to_string();
        let pageable = m.params.iter().any(|p| simple_name(&strip_generics(&p.type_text)) == "Pageable");
        if matches!(ret.as_str(), "Page" | "Slice") && !pageable {
            let mut finding = Finding::new(
                m.offset,
                m.offset + m.name.len(),
                "error",
                "jpa.page-without-pageable",
                format!(
                    "`{}` returns `{ret}` but takes no `Pageable` — Spring Data stops at start-up (\"Paging query needs to have a Pageable parameter\").",
                    m.name
                ),
            );
            if let Some(edit) = append_parameter(&unit.text, m.offset, m.name.len(), "Pageable pageable") {
                let mut edits = vec![edit];
                edits.extend(import_edit(unit, "org.springframework.data.domain.Pageable"));
                finding = finding.fix("Add a Pageable parameter", edits);
            }
            out.push(finding);
        }
        let Some(q) = &m.query else { continue };
        // `?3` in a method that takes two parameters: Spring Data checks the numbers at start-up. The
        // parameters it supplies itself (`Pageable`, `Sort`) are not numbered.
        let bound = m.params.iter().filter(|p| !matches!(simple_name(&strip_generics(&p.type_text)), "Pageable" | "Sort" | "Limit")).count();
        if let Some(over) = q.positional_params.iter().copied().filter(|n| *n as usize > bound).max() {
            let at = crate::hql::placeholders(&q.text).into_iter().find(|p| p.positional && p.name == over.to_string());
            let (start, end) = at.map_or((q.start, q.end), |p| (q.start + p.start, q.start + p.end));
            out.push(Finding::new(
                start,
                end,
                "error",
                "jpa.positional-out-of-range",
                format!(
                    "`?{over}` has no parameter to bind: `{}` takes {bound}. Spring Data stops at start-up (\"Using more parameters than declared\").",
                    m.name
                ),
            ));
        }
        let first = q.text.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        if matches!(first.as_str(), "update" | "delete" | "insert") && !m.modifying {
            let mut finding = Finding::new(
                m.offset,
                m.offset + m.name.len(),
                "error",
                "jpa.modifying-missing",
                format!(
                    "`{}` runs an `{first}` and has no `@Modifying` — Spring Data runs it as a select and it fails on the first call. Add `@Modifying`.",
                    m.name
                ),
            );
            if let Some(query) = annotation("Query") {
                let mut edits = vec![annotation_before(&unit.text, query.start, "@Modifying")];
                edits.extend(import_edit(unit, "org.springframework.data.jpa.repository.Modifying"));
                finding = finding.fix("Add @Modifying", edits);
            }
            out.push(finding);
        }
        if m.modifying && first == "select" {
            let mut finding = Finding::new(
                m.offset,
                m.offset + m.name.len(),
                "error",
                "jpa.modifying-on-select",
                format!("`{}` is `@Modifying` but its query is a select — it cannot be executed as an update.", m.name),
            );
            if let Some(a) = annotation("Modifying") {
                finding = finding.fix("Remove @Modifying", vec![remove_annotation(&unit.text, a.start, a.end)]);
            }
            out.push(finding);
        }
    }
}

/// `long` → `Long`: a repository's id type argument is always boxed.
fn boxed(type_text: &str) -> String {
    let t = simple_name(&strip_generics(type_text)).to_string();
    match t.as_str() {
        "long" => "Long",
        "int" => "Integer",
        "short" => "Short",
        "byte" => "Byte",
        "char" => "Character",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests;
