//! The generators — repositories, projections, and query methods.
//!
//! ## Two destinations, on purpose
//!
//! A repository is its own file. A **projection** is genuinely both: it can be a top-level
//! interface, or it can be nested inside the repository that returns it — and which one is right
//! is a house-style question, not a technical one. So every generator returns whichever of the
//! two it can honestly offer ([`Generated`]), and the choice stays with the person generating.
//!
//! ## The query builder is the point
//!
//! Writing `findByCustomerNameAndTotalGreaterThanOrderByCreatedAtDesc` by hand is how the typos
//! in [`crate::derived`] get written in the first place. Built from the entity's own fields, the
//! name cannot be wrong — every segment came from a property that exists, and the argument list
//! is derived from the keywords rather than counted by eye.
//!
//! Nothing here writes to disk. Generating produces **text**; the caller decides what to do with
//! it, which is also what makes all of it testable.

use crate::model::{capitalize, simple_name, Entity, JpaModel, Repository};

/// A file a generator would create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedFile {
    /// Suggested absolute path, forward-slashed. The caller may put it elsewhere.
    pub path: String,
    pub content: String,
}

/// Text to splice into a file that already exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insertion {
    pub file: String,
    /// Byte offset to insert at.
    pub offset: usize,
    pub text: String,
}

/// What a generator produced. At least one of the two is always present.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Generated {
    /// As a file of its own.
    pub file: Option<GeneratedFile>,
    /// Spliced into an existing file — nested in the repository, or added to its body.
    pub insertion: Option<Insertion>,
    /// What the caller shows in the preview pane. Always the fuller of the two.
    pub preview: String,
}

/// One condition of a query being built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    /// Property path on the entity, dotted (`customer.name`).
    pub path: String,
    /// A keyword from [`crate::derived`]'s table, or empty for plain equality.
    pub keyword: String,
    pub ignore_case: bool,
    /// Joined to the previous condition with `Or` rather than `And`.
    pub or: bool,
    /// A value fixed in the query itself instead of a parameter the caller passes (`status = 'ACTIVE'`).
    ///
    /// A derived name cannot carry a value, so a constant forces the `@Query` — see
    /// [`QuerySpec::name`]. Comma-separated for the keywords that bind several (`In`, `Between`).
    pub value: Option<String>,
}

impl Condition {
    /// Whether this condition binds a method parameter. A constant, and a keyword that takes no
    /// argument at all (`IsNull`), do not.
    fn binds_parameter(&self) -> bool {
        self.value.is_none() && args_for(&self.keyword) > 0
    }
}

/// What the query-method form collected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuerySpec {
    /// A name written by hand instead of the derived one.
    ///
    /// Empty is the normal case and the better one: a name built from properties that exist
    /// cannot be misspelled, which is the whole guarantee of the builder. But Spring Data
    /// accepts a `@Query`-annotated method under **any** name, and house conventions
    /// (`soggetti_aderenti`) are a real reason to override — so the field exists, and the
    /// generated name is what it defaults to rather than what it imposes.
    pub name: String,
    /// Write the `@Query` out even though the derived name would resolve on its own.
    ///
    /// Off by default and that is the right default — a derived name is checked against the
    /// entity every time the project is opened, whereas a hand-written query is a string nobody
    /// verifies until it runs. But it is a real choice: an explicit query is what you reach for
    /// when the generated JPQL is a *starting point* you mean to edit (a join, a fetch, a
    /// projection the name cannot express), and having to delete the method and write it by hand
    /// to get there is the annoying way to find that out.
    ///
    /// Forced on by [`Self::name`]: a renamed method is no longer derivable at all.
    pub with_query: bool,
    pub subject: String,
    pub distinct: bool,
    pub limit: Option<u32>,
    pub conditions: Vec<Condition>,
    /// `(path, descending)` pairs.
    pub order_by: Vec<(String, bool)>,
    /// What the method hands back. See [`ReturnShape`].
    pub returns: ReturnShape,
    /// Take a `Sort` parameter, so the caller decides the ordering.
    ///
    /// Mutually useful with [`Self::order_by`] rather than exclusive — a fixed `OrderBy` in the
    /// name and a `Sort` argument can coexist, and Spring Data applies the argument. Meaningless
    /// on a paged method, where the `Pageable` already carries the sort, and dropped there.
    pub sorted: bool,
    /// Return this projection interface instead of the entity.
    pub projection: String,
}

/// What a finder hands back.
///
/// A single field rather than the two booleans it replaces (`many` + `paged`), because the six
/// answers are one choice and encoding them as flags made three of them unreachable: `Slice` and
/// `Stream` had nowhere to live, and "a single result, but not wrapped in `Optional`" — which is
/// what half of a legacy codebase's finders look like — was not expressible at all.
///
/// Only the finders use it. `count` is a `long`, `exists` is a `boolean`, and `delete` is a `long`
/// or `void`; none of those has a shape to choose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReturnShape {
    /// `Optional<E>` — the honest single result, and the default for that reason.
    #[default]
    Optional,
    /// `E` — a single result that may be null. What most existing code does.
    Single,
    /// `List<E>`.
    List,
    /// `Page<E>` + a `Pageable` parameter: the rows **and** the total count.
    Page,
    /// `Slice<E>` + a `Pageable` parameter: the rows and whether more follow, with no `count(*)`.
    /// The right answer for infinite scrolling, and the one people reach for `Page` instead of.
    Slice,
    /// `Stream<E>` — for a result set too large to hold, closed by the caller.
    Stream,
}

impl ReturnShape {
    /// The wire spelling, which is also what the UI stores.
    pub fn as_str(self) -> &'static str {
        match self {
            ReturnShape::Optional => "optional",
            ReturnShape::Single => "single",
            ReturnShape::List => "list",
            ReturnShape::Page => "page",
            ReturnShape::Slice => "slice",
            ReturnShape::Stream => "stream",
        }
    }

    /// Read one back. Anything unrecognised is [`ReturnShape::Optional`] — a frontend one build
    /// ahead of the backend should generate something correct, not fail.
    pub fn parse(text: &str) -> Self {
        match text {
            "single" => ReturnShape::Single,
            "list" => ReturnShape::List,
            "page" => ReturnShape::Page,
            "slice" => ReturnShape::Slice,
            "stream" => ReturnShape::Stream,
            _ => ReturnShape::Optional,
        }
    }

    /// Whether the method takes a `Pageable`.
    pub fn paged(self) -> bool {
        matches!(self, ReturnShape::Page | ReturnShape::Slice)
    }

    /// Whether it returns more than one row — which is also what makes a `delete` return a count.
    pub fn many(self) -> bool {
        !matches!(self, ReturnShape::Optional | ReturnShape::Single)
    }

    /// The return type, given the row type.
    pub fn type_text(self, row: &str) -> String {
        match self {
            ReturnShape::Single => row.to_string(),
            ReturnShape::Optional => format!("Optional<{row}>"),
            ReturnShape::List => format!("List<{row}>"),
            ReturnShape::Page => format!("Page<{row}>"),
            ReturnShape::Slice => format!("Slice<{row}>"),
            ReturnShape::Stream => format!("Stream<{row}>"),
        }
    }
}

/// The name the method will actually carry: the override when one was written, else the
/// derived one.
///
/// An override is **not** a derived query any more — Spring Data resolves a method by its name
/// only when there is no `@Query` on it, so a renamed method needs one. [`query_method`] says so
/// in the generated code rather than letting it fail at startup.
pub fn effective_name(spec: &QuerySpec) -> String {
    if spec.name.trim().is_empty() {
        method_name(spec)
    } else {
        spec.name.trim().to_string()
    }
}

/// The generated method name for a spec. Cannot be misspelled: every segment came from a
/// property that exists.
pub fn method_name(spec: &QuerySpec) -> String {
    let subject = match spec.subject.as_str() {
        "count" => "count",
        "exists" => "exists",
        "delete" => "delete",
        _ => "find",
    };
    let mut name = String::from(subject);
    if spec.distinct {
        name.push_str("Distinct");
    }
    if let Some(n) = spec.limit {
        name.push_str(&format!("First{n}"));
    }
    name.push_str("By");
    for (i, c) in spec.conditions.iter().enumerate() {
        if i > 0 {
            name.push_str(if c.or { "Or" } else { "And" });
        }
        name.push_str(&path_segment(&c.path));
        name.push_str(&c.keyword);
        if let Some(value) = &c.value {
            name.push_str(&value_segment(value));
        }
        if c.ignore_case {
            name.push_str("IgnoreCase");
        }
    }
    if !spec.order_by.is_empty() {
        name.push_str("OrderBy");
        for (i, (path, desc)) in spec.order_by.iter().enumerate() {
            if i > 0 {
                name.push_str("And");
            }
            name.push_str(&path_segment(path));
            name.push_str(if *desc { "Desc" } else { "Asc" });
        }
    }
    name
}

/// A constant as the word a method name can carry: `'ACTIVE'` → `ACTIVE`, `18` → `18`,
/// `a, b` → `AB`. Cosmetic — the `@Query` is what runs — but it keeps two finders that differ
/// only by their constant from getting the same name.
fn value_segment(value: &str) -> String {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(capitalize)
        .collect()
}

/// `customer.name` → `CustomerName` — the camel-cased path a derived name spells it with.
fn path_segment(path: &str) -> String {
    path.split('.').map(capitalize).collect()
}

/// How many bound arguments a keyword consumes. Mirrors [`crate::derived`]'s table, which is
/// the authority; only the handful that differ from one are listed.
///
/// Public because a form needs it to say *what* a condition compares against — "not equal to"
/// with no parameter named is half a sentence.
pub fn keyword_args(keyword: &str) -> usize {
    match keyword {
        "Between" | "NotBetween" | "IsBetween" => 2,
        "IsNull" | "NotNull" | "IsNotNull" | "Null" | "True" | "False" | "IsTrue" | "IsFalse"
        | "IsEmpty" | "IsNotEmpty" | "Empty" | "NotEmpty" => 0,
        _ => 1,
    }
}

/// Whether the argument a keyword binds is a **collection** rather than a single value — the
/// other thing a form has to know to name the parameter the way the generator will.
pub fn keyword_binds_collection(keyword: &str) -> bool {
    matches!(keyword, "In" | "NotIn" | "IsNotIn" | "IsIn")
}

/// Internal shorthand, so the generator reads the same as it always did.
fn args_for(keyword: &str) -> usize {
    keyword_args(keyword)
}

/// Build the query method and place it inside `repo`'s body.
///
/// `source` is the repository file's live text — the closing brace of the interface is found in
/// it, which is where a new method goes.
pub fn query_method(
    model: &JpaModel,
    repo: &Repository,
    source: &str,
    spec: &QuerySpec,
) -> Generated {
    let entity = model.entity(&repo.entity);
    // `Object` when the entity cannot be named at all — a repository extending a generic base
    // (`extends BaseRepo<T>`) has a type variable there, not a type. It reads as "we could not
    // work this out", which is true; the alternative was `List<>`, which reads as broken.
    let entity_simple = entity
        .map(|e| e.simple.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| Some(repo.entity.clone()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "Object".to_string());
    let row = if spec.projection.is_empty() { entity_simple.clone() } else { spec.projection.clone() };
    let return_type = return_type_of(spec, &row);

    // Two reasons to write the query out. One is a choice (`with_query`); the other is not — a
    // renamed method is no longer derivable from its name, so without the annotation Spring Data
    // tries to parse `soggetti_aderenti` as a property path and the context fails to start.
    // …and one reason not to: with no entity name there is no `from` clause to write, and an
    // annotation holding invalid JPQL is worse than none — it fails at startup instead of at
    // compile time, which is the exact failure mode this whole crate exists to prevent.
    let has_constant = spec.conditions.iter().any(|c| c.value.is_some());
    let wants_query = !spec.name.trim().is_empty() || spec.with_query || has_constant;
    let writes_query = wants_query && entity.is_some();
    // A written query binds by NAME (`:codice`), and Spring Data matches a name to a parameter only through
    // `@Param` or the `-parameters` compiler flag — which a legacy build does not set, and whose absence
    // fails at the first call, not at start-up. So every parameter of a method that carries a query is
    // annotated; a method derived from its name binds by position and needs none.
    let params = parameters_of(model, entity, spec, writes_query);

    let annotation = if writes_query {
        format!("    @Query(\"{}\")\n", jpql_for(model, repo, spec))
    } else {
        String::new()
    };
    let text = format!(
        "\n{annotation}    {return_type} {}({});\n",
        effective_name(spec),
        params.join(", "),
    );
    Generated {
        insertion: Some(Insertion {
            file: repo.file.clone(),
            offset: body_end(source),
            text: text.clone(),
        }),
        file: None,
        preview: text.trim_start_matches('\n').trim_end().to_string(),
    }
}

/// What a query method returns, given the type of a row.
pub(crate) fn return_type_of(spec: &QuerySpec, row: &str) -> String {
    match spec.subject.as_str() {
        "count" => "long".to_string(),
        "exists" => "boolean".to_string(),
        "delete" if spec.returns.many() => "long".to_string(),
        "delete" => "void".to_string(),
        _ => spec.returns.type_text(row),
    }
}

/// A query method's parameters: one per bound argument, named after the property it compares, then
/// a finder's `Pageable` or `Sort`. `named` puts `@Param` on each — what a written query binds by.
pub(crate) fn parameters_of(model: &JpaModel, entity: Option<&Entity>, spec: &QuerySpec, named: bool) -> Vec<String> {
    let bound = |name: &str| if named { format!("@Param(\"{name}\") ") } else { String::new() };

    // A second argument for the same property (a `Between`) gets a suffix rather than a clash.
    let mut params: Vec<String> = Vec::new();
    for c in &spec.conditions {
        let base = c.path.rsplit('.').next().unwrap_or(&c.path).to_string();
        let ty = entity
            .and_then(|e| resolve_field_type(model, e, &c.path))
            .unwrap_or_else(|| "Object".to_string());
        if !c.binds_parameter() {
            continue;
        }
        match args_for(&c.keyword) {
            0 => {}
            2 => {
                params.push(format!("{}{ty} {base}From", bound(&format!("{base}From"))));
                params.push(format!("{}{ty} {base}To", bound(&format!("{base}To"))));
            }
            _ if c.keyword == "In" || c.keyword == "NotIn" || c.keyword == "IsNotIn" => {
                params.push(format!("{}Collection<{ty}> {base}s", bound(&format!("{base}s"))));
            }
            _ => params.push(format!("{}{ty} {base}", bound(&base))),
        }
    }
    // A finder's trailing arguments, and only a finder's: `count`, `exists` and `delete` return a
    // scalar, so neither paging nor sorting has anything to act on.
    let is_finder = !matches!(spec.subject.as_str(), "count" | "exists" | "delete");
    if is_finder && spec.returns.paged() {
        params.push("Pageable pageable".to_string());
    } else if is_finder && spec.sorted {
        // Only when there is no `Pageable`: that already carries a `Sort`, and a method taking
        // both is a compile error rather than a preference.
        params.push("Sort sort".to_string());
    }
    params
}

/// The types a generated repository method names that are known by where they live, whatever the
/// project: the JDK's and Spring Data's.
const KNOWN_TYPES: &[(&str, &str)] = &[
    ("Optional", "java.util.Optional"), ("List", "java.util.List"), ("Set", "java.util.Set"),
    ("Collection", "java.util.Collection"), ("UUID", "java.util.UUID"), ("Date", "java.util.Date"),
    ("Stream", "java.util.stream.Stream"),
    ("LocalDate", "java.time.LocalDate"), ("LocalDateTime", "java.time.LocalDateTime"), ("LocalTime", "java.time.LocalTime"),
    ("Instant", "java.time.Instant"), ("OffsetDateTime", "java.time.OffsetDateTime"), ("ZonedDateTime", "java.time.ZonedDateTime"),
    ("BigDecimal", "java.math.BigDecimal"), ("BigInteger", "java.math.BigInteger"),
    ("Page", "org.springframework.data.domain.Page"), ("Pageable", "org.springframework.data.domain.Pageable"),
    ("Slice", "org.springframework.data.domain.Slice"), ("Sort", "org.springframework.data.domain.Sort"),
    ("Query", "org.springframework.data.jpa.repository.Query"), ("Modifying", "org.springframework.data.jpa.repository.Modifying"),
    ("Param", "org.springframework.data.repository.query.Param"),
    ("Transactional", "org.springframework.transaction.annotation.Transactional"),
    // What a repository interface itself is written with.
    ("JpaRepository", "org.springframework.data.jpa.repository.JpaRepository"),
    ("JpaSpecificationExecutor", "org.springframework.data.jpa.repository.JpaSpecificationExecutor"),
    ("CrudRepository", "org.springframework.data.repository.CrudRepository"),
    ("ListCrudRepository", "org.springframework.data.repository.ListCrudRepository"),
    ("PagingAndSortingRepository", "org.springframework.data.repository.PagingAndSortingRepository"),
    ("Repository", "org.springframework.stereotype.Repository"),
];

/// `java.lang` and the primitives' boxes: never imported.
const IMPLICIT_TYPES: &[&str] = &[
    "String", "Object", "Long", "Integer", "Short", "Byte", "Double", "Float", "Boolean", "Character", "Number", "Void",
];

/// The capitalised names `text` writes as code — a string literal's content (a query's `from Order o`)
/// is not code and names nothing to import.
fn type_names_in(text: &str) -> Vec<String> {
    let mut code = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for c in text.chars() {
        match (in_string, c) {
            (true, '\\') if !escaped => { escaped = true; continue; }
            (true, '"') if !escaped => in_string = false,
            (false, '"') => in_string = true,
            (true, _) => {}
            (false, c) => code.push(c),
        }
        escaped = false;
        if in_string { code.push(' '); }
    }
    let mut out: Vec<String> = Vec::new();
    for word in code.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')) {
        if word.starts_with(|c: char| c.is_ascii_uppercase()) && !out.iter().any(|w| w == word) {
            out.push(word.to_string());
        }
    }
    out
}

/// The `import` lines generated code inserted into a file needs, as ONE insertion `(byte offset,
/// text)` in `source` — the file's text the insertion was computed against (a repository, or the
/// entity itself). Every type the code names is resolved: the JDK's and Spring Data's by their known
/// place, an entity of the model by its own name, and a type `entity`'s fields use (an enum, an
/// embeddable) through that entity's imports or its package — read with `entity_source`. A type the
/// file already reaches (imported, by wildcard, in its own package) adds nothing; one that cannot be
/// resolved is left alone rather than guessed. `None` when nothing is missing.
pub fn inserted_imports(
    model: &JpaModel,
    entity: Option<&Entity>,
    source: &str,
    inserted_text: &str,
    entity_source: &dyn Fn(&str) -> Option<String>,
) -> Option<(usize, String)> {
    let facts = crate::scan::scan_java("/inserted.java", source)?;
    let own_package = facts.package.clone();
    let unit = crate::index::JavaUnit { facts, text: source.to_string() };
    // The managing entity's imports, read once: they are where its fields' types come from.
    let mut missing: Vec<String> = imports_for(model, entity, &own_package, inserted_text, entity_source);
    missing.retain(|fqcn| crate::mapping_fix::import_edit(&unit, fqcn).is_some());
    let first = missing.first()?;
    let edit = crate::mapping_fix::import_edit(&unit, first)?;
    let block: String = missing.iter().map(|f| format!("import {f};\n")).collect();
    Some((edit.start, edit.text.replacen(&format!("import {first};\n"), &block, 1)))
}

/// The imports `code` needs in a file of `package`, sorted: every type it names resolved the way
/// [`inserted_imports`] does, minus those of the package itself and of `java.lang`.
pub fn imports_for(
    model: &JpaModel,
    entity: Option<&Entity>,
    package: &str,
    code: &str,
    entity_source: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    // The managing entity's imports, read once: they are where its fields' types come from.
    let entity_facts = entity.and_then(|e| crate::scan::scan_java(&e.file, &entity_source(&e.file)?));
    let mut out: Vec<String> = Vec::new();
    for name in type_names_in(code) {
        if IMPLICIT_TYPES.contains(&name.as_str()) {
            continue;
        }
        let fqcn = KNOWN_TYPES
            .iter()
            .find(|(simple, _)| *simple == name)
            .map(|(_, fqcn)| fqcn.to_string())
            .or_else(|| model.entities.iter().find(|e| e.simple == name).map(|e| e.fqcn.clone()))
            .or_else(|| {
                let facts = entity_facts.as_ref()?;
                facts.imports.iter().find(|i| i.rsplit('.').next() == Some(name.as_str())).cloned().or_else(|| {
                    // Not imported by the entity, yet one of its fields' types: it lives beside it.
                    let used = entity?.fields.iter().any(|f| simple_name(&f.type_text) == name || f.target == name);
                    (used && !facts.package.is_empty()).then(|| format!("{}.{name}", facts.package))
                })
            });
        let Some(fqcn) = fqcn else { continue };
        if package_of(&fqcn) != package && !out.contains(&fqcn) {
            out.push(fqcn);
        }
    }
    out.sort();
    out
}

/// The JPQL a renamed method needs, written from the same conditions the name was built from.
///
/// Deliberately plain — an alias, a `where` and `and`/`or`. The point is a query that is
/// *correct and readable*, not one that shows off: whatever this emits, the author is going to
/// edit it, and a dense one-liner is worse to start from than an obvious one.
fn jpql_for(model: &JpaModel, repo: &Repository, spec: &QuerySpec) -> String {
    let entity = model
        .entity(&repo.entity)
        .map(|e| e.entity_name.clone())
        .unwrap_or_else(|| repo.entity.clone());
    let alias = "e";
    let head = match spec.subject.as_str() {
        "count" => format!("select count({alias}) from {entity} {alias}"),
        "delete" => format!("delete from {entity} {alias}"),
        _ if spec.distinct => format!("select distinct {alias} from {entity} {alias}"),
        _ => format!("select {alias} from {entity} {alias}"),
    };
    let mut out = head;
    for (i, c) in spec.conditions.iter().enumerate() {
        out.push_str(if i == 0 {
            " where "
        } else if c.or {
            " or "
        } else {
            " and "
        });
        let ty = entity_type_of(model, repo, &c.path);
        out.push_str(&format!("{alias}.{} {}", c.path, comparison_of(&c.keyword, &rhs_of(c, &ty))));
    }
    for (i, (path, desc)) in spec.order_by.iter().enumerate() {
        out.push_str(if i == 0 { " order by " } else { ", " });
        out.push_str(&format!("{alias}.{path}"));
        if *desc {
            out.push_str(" desc");
        }
    }
    out
}

/// What a condition compares against: a parameter the caller binds, or a value written into the
/// query.
enum Rhs<'a> {
    Param(&'a str),
    Constant { ty: &'a str, value: &'a str },
}

impl Rhs<'_> {
    /// The operand for one slot of the keyword: the only one, a `Between`'s two ends, or a
    /// collection.
    fn operand(&self, slot: Slot) -> String {
        match self {
            Rhs::Param(p) => match slot {
                Slot::One => format!(":{p}"),
                Slot::From => format!(":{p}From"),
                Slot::To => format!(":{p}To"),
                Slot::Many => format!(":{p}s"),
            },
            Rhs::Constant { ty, value } => {
                let parts: Vec<String> = value.split(',').map(|v| literal(ty, v.trim())).collect();
                match slot {
                    Slot::One | Slot::From => parts[0].clone(),
                    Slot::To => parts.get(1).unwrap_or(&parts[0]).clone(),
                    Slot::Many => format!("({})", parts.join(", ")),
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Slot {
    One,
    From,
    To,
    Many,
}

/// A constant as JPQL text. Strings are quoted (and a quote inside doubled); numbers, booleans and
/// anything the user already quoted or qualified (`com.acme.Status.ACTIVE`, an enum constant) go
/// in as written, because guessing a type's literal syntax wrong is worse than leaving it alone.
fn literal(ty: &str, value: &str) -> String {
    let string_like = matches!(ty, "String" | "Character" | "char" | "CharSequence");
    if string_like && !value.starts_with('\'') {
        format!("'{}'", value.replace('\'', "''"))
    } else {
        value.to_string()
    }
}

fn rhs_of<'a>(c: &'a Condition, ty: &'a str) -> Rhs<'a> {
    match &c.value {
        Some(value) => Rhs::Constant { ty, value },
        None => Rhs::Param(leaf(&c.path)),
    }
}

/// The declared type of a condition's property, `Object` when it cannot be worked out.
fn entity_type_of(model: &JpaModel, repo: &Repository, path: &str) -> String {
    model
        .entity(&repo.entity)
        .and_then(|e| resolve_field_type(model, e, path))
        .unwrap_or_else(|| "Object".to_string())
}

/// A keyword rendered as JPQL against `rhs`.
fn comparison_of(keyword: &str, rhs: &Rhs) -> String {
    let one = || rhs.operand(Slot::One);
    match keyword {
        "" | "Is" | "Equals" => format!("= {}", one()),
        "Not" => format!("<> {}", one()),
        "GreaterThan" => format!("> {}", one()),
        "GreaterThanEqual" => format!(">= {}", one()),
        "LessThan" => format!("< {}", one()),
        "LessThanEqual" => format!("<= {}", one()),
        "After" => format!("> {}", one()),
        "Before" => format!("< {}", one()),
        "Between" => format!("between {} and {}", rhs.operand(Slot::From), rhs.operand(Slot::To)),
        "Like" => format!("like {}", one()),
        "NotLike" => format!("not like {}", one()),
        "StartingWith" => format!("like concat({}, '%')", one()),
        "EndingWith" => format!("like concat('%', {})", one()),
        "Containing" | "Contains" => format!("like concat('%', {}, '%')", one()),
        "In" => format!("in {}", rhs.operand(Slot::Many)),
        "NotIn" => format!("not in {}", rhs.operand(Slot::Many)),
        "IsNull" | "Null" => "is null".to_string(),
        "IsNotNull" | "NotNull" => "is not null".to_string(),
        "True" | "IsTrue" => "= true".to_string(),
        "False" | "IsFalse" => "= false".to_string(),
        "IsEmpty" | "Empty" => "is empty".to_string(),
        "IsNotEmpty" | "NotEmpty" => "is not empty".to_string(),
        _ => format!("= {}", one()),
    }
}

/// The declared type of a dotted property path, for naming the generated parameter.
fn resolve_field_type<'a>(model: &'a JpaModel, entity: &'a Entity, path: &str) -> Option<String> {
    let mut current = entity;
    let mut segments = path.split('.').peekable();
    while let Some(seg) = segments.next() {
        let field = model.fields_of(current).into_iter().find(|f| f.name == seg)?;
        if segments.peek().is_none() {
            return Some(simple_name(&field.type_text).to_string());
        }
        let target = if field.relation.is_empty() { &field.type_text } else { &field.target };
        current = model.entity(target)?;
    }
    None
}

/// Generate a projection interface over `fields` of `entity`.
///
/// Offered **both ways**, which is the whole reason this returns a `Generated` with two halves:
/// a top-level interface in its own file, or the same interface nested inside the repository
/// that will return it. Both are idiomatic; neither is more correct.
pub fn projection(
    model: &JpaModel,
    entity: &Entity,
    name: &str,
    fields: &[String],
    repo: Option<(&Repository, &str)>,
    source_root: &str,
) -> Generated {
    let accessors: Vec<String> = fields
        .iter()
        .filter_map(|path| {
            let ty = resolve_field_type(model, entity, path)?;
            let getter = path.split('.').map(|s| capitalize(s)).collect::<String>();
            Some(format!("    {ty} get{getter}();"))
        })
        .collect();
    let body = accessors.join("\n");

    let package = package_of(&entity.fqcn);
    let content =
        format!("package {package};\n\npublic interface {name} {{\n{body}\n}}\n");

    // Nested: same members, one indent deeper, spliced into the repository's body.
    let insertion = repo.map(|(r, source)| Insertion {
        file: r.file.clone(),
        offset: body_end(source),
        text: format!(
            "\n    interface {name} {{\n{}\n    }}\n",
            accessors.iter().map(|a| format!("    {a}")).collect::<Vec<_>>().join("\n"),
        ),
    });

    Generated {
        file: Some(GeneratedFile {
            path: format!(
                "{}/{}/{name}.java",
                source_root.trim_end_matches('/'),
                package.replace('.', "/"),
            ),
            content: content.clone(),
        }),
        insertion,
        preview: content,
    }
}

/// Generate a projection interface from a **query**: each column of its select list becomes a
/// property, named by its alias (or the last name of its path) and typed from the entity field it
/// reads. See [`crate::projection_query`] for what is read and what is refused.
///
/// The entity the query reads decides the package; `fallback` stands in when the query names none
/// the model knows (a table no entity maps). Offered both ways like [`projection`]: its own file,
/// with the imports its getters need, or nested in a repository, with those types written qualified.
pub fn projection_from_query(
    model: &JpaModel,
    fallback: &Entity,
    name: &str,
    query: &str,
    repo: Option<(&Repository, &str)>,
    source_root: &str,
) -> Result<Generated, String> {
    if name.trim().is_empty() {
        return Err("a projection needs a name".to_string());
    }
    let shape = crate::projection_query::shape(model, query)?;
    let entity = shape.entity.unwrap_or(fallback);
    let package = package_of(&entity.fqcn);

    let (iface, imports) = crate::projection_query::interface_text(model, &shape, name, &package, false);
    let import_block = if imports.is_empty() {
        String::new()
    } else {
        format!("{}\n\n", imports.iter().map(|i| format!("import {i};")).collect::<Vec<_>>().join("\n"))
    };
    let content = format!("package {package};\n\n{import_block}public {iface}\n");

    let insertion = repo.map(|(r, source)| {
        let (nested, _) = crate::projection_query::interface_text(model, &shape, name, &package, true);
        Insertion {
            file: r.file.clone(),
            offset: body_end(source),
            text: format!("\n{}\n", nested.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n")),
        }
    });

    Ok(Generated {
        file: Some(GeneratedFile {
            path: format!("{}/{}/{name}.java", source_root.trim_end_matches('/'), package.replace('.', "/")),
            content: content.clone(),
        }),
        insertion,
        preview: content,
    })
}

pub(crate) fn package_of(fqcn: &str) -> String {
    fqcn.rsplit_once('.').map(|(p, _)| p.to_string()).unwrap_or_default()
}

// ── Writing into an entity ───────────────────────────────────────────────────

/// What the "add attribute" form collected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttributeSpec {
    pub name: String,
    /// The field's type, or — for a relation — the entity on the other end.
    pub type_text: String,
    /// What kind of mapping this is: `""`/`base` a plain column, `enum` an `@Enumerated`,
    /// `embedded` an `@Embedded` value type, `lob` an `@Lob`.
    ///
    /// Separate from [`Self::relation`] because they are different axes: a relation is *to another
    /// entity*, these four are ways of mapping a value. Ignored when a relation is set.
    pub kind: String,
    /// `@Column(name = …)`. Empty leaves the provider's default naming in place.
    pub column: String,
    /// `nullable = false` when this is off.
    pub optional: bool,
    pub unique: bool,
    /// `length = …`, meaningful for a string column only.
    pub length: Option<u32>,
    /// A field initializer (`= 0`, `= new BigDecimal("0")`). Written as given; empty writes none.
    pub default_value: String,
    /// Bean Validation annotations to add, unqualified (`NotNull`, `Size`, `Email`).
    ///
    /// A list rather than three flags: which constraints exist is Jakarta's business, and the form
    /// offers the handful that apply to the chosen type. `Size` takes the column length when there
    /// is one, which is the pairing people forget and the reason it is offered next to it.
    pub validation: Vec<String>,
    /// `""` for a plain column, else `ManyToOne` / `OneToMany` / `ManyToMany` / `OneToOne`.
    pub relation: String,
    /// The collection a to-many relation is held in: `Set` (the default and the right one),
    /// `List`, or `Map`. Ignored for a to-one.
    ///
    /// `Set` by default because a `List` of children on a `@OneToMany` makes Hibernate delete and
    /// re-insert the whole collection on any change unless it is ordered — the classic "why are
    /// there 400 statements" bug.
    pub collection: String,
    /// The owning side's field name, for an inverse relation.
    pub mapped_by: String,
    pub lazy: bool,
    /// `cascade = {…}` members, unqualified (`PERSIST`, `MERGE`, `REMOVE`, `REFRESH`, `DETACH`),
    /// or the single entry `ALL`.
    pub cascade: Vec<String>,
    /// `orphanRemoval = true` — a child removed from the collection is deleted.
    pub orphan_removal: bool,
    /// Also write a getter and a setter.
    pub accessors: bool,
}

/// The cascade types a relation form offers, in the order they are worth reading.
pub const CASCADE_TYPES: &[&str] = &["ALL", "PERSIST", "MERGE", "REMOVE", "REFRESH", "DETACH"];

/// The Bean Validation constraints the attribute form offers.
pub const VALIDATIONS: &[&str] = &["NotNull", "NotBlank", "Size", "Email", "Positive", "PastOrPresent"];

/// A field (and optionally its accessors) added to an entity.
///
/// The relation half is where this earns its place: the difference between a `@ManyToOne` that
/// works and one that generates a second table is a `@JoinColumn` on the owning side and a
/// `mappedBy` on the other, and that is exactly the pair people get backwards by hand.
pub fn entity_attribute(entity: &Entity, source: &str, spec: &AttributeSpec) -> Generated {
    let to_many = matches!(spec.relation.as_str(), "OneToMany" | "ManyToMany");
    let field_type = if to_many {
        let holder = match spec.collection.as_str() {
            "List" => "List",
            "Map" => "Map",
            _ => "Set",
        };
        if holder == "Map" {
            // A `Map` needs a key type, and nothing here knows it. `String` is the placeholder
            // that compiles once you replace it, which beats a type variable that does not.
            format!("Map<String, {}>", spec.type_text)
        } else {
            format!("{holder}<{}>", spec.type_text)
        }
    } else {
        spec.type_text.clone()
    };

    let mut lines: Vec<String> = Vec::new();
    // Bean Validation goes above the mapping: it is about the value, and reading it first is how
    // the annotation stack stays legible.
    for constraint in &spec.validation {
        lines.push(match (constraint.as_str(), spec.length) {
            ("Size", Some(n)) => format!("    @Size(max = {n})"),
            _ => format!("    @{constraint}"),
        });
    }
    if spec.relation.is_empty() {
        // The mapping annotation that says how the value is stored. `@Column` still applies on top
        // of `@Enumerated` and `@Lob`, which is why this is not an either/or.
        match spec.kind.as_str() {
            // STRING, not the ORDINAL default: an ordinal column silently changes meaning the day
            // somebody inserts a constant in the middle of the enum, and that data loss is
            // unrecoverable.
            "enum" => lines.push("    @Enumerated(EnumType.STRING)".to_string()),
            "lob" => lines.push("    @Lob".to_string()),
            "embedded" => lines.push("    @Embedded".to_string()),
            _ => {}
        }
        let mut attrs: Vec<String> = Vec::new();
        if !spec.column.is_empty() {
            attrs.push(format!("name = \"{}\"", spec.column));
        }
        if !spec.optional {
            attrs.push("nullable = false".to_string());
        }
        if spec.unique {
            attrs.push("unique = true".to_string());
        }
        if let Some(n) = spec.length {
            attrs.push(format!("length = {n}"));
        }
        // An `@Embedded` maps several columns, so a `@Column` on it is meaningless — and one
        // naming a single column is actively wrong.
        if !attrs.is_empty() && spec.kind != "embedded" {
            lines.push(format!("    @Column({})", attrs.join(", ")));
        }
    } else {
        let mut attrs: Vec<String> = Vec::new();
        if !spec.mapped_by.is_empty() {
            attrs.push(format!("mappedBy = \"{}\"", spec.mapped_by));
        }
        if !spec.cascade.is_empty() {
            let members: Vec<String> =
                spec.cascade.iter().map(|c| format!("CascadeType.{c}")).collect();
            attrs.push(if members.len() == 1 {
                format!("cascade = {}", members[0])
            } else {
                format!("cascade = {{{}}}", members.join(", "))
            });
        }
        if spec.lazy {
            attrs.push("fetch = FetchType.LAZY".to_string());
        }
        // Only ever on the side that owns the children — `orphanRemoval` on a `@ManyToOne` means
        // "delete the parent when the child stops pointing at it", which is never what was meant.
        if spec.orphan_removal && matches!(spec.relation.as_str(), "OneToMany" | "OneToOne") {
            attrs.push("orphanRemoval = true".to_string());
        }
        // `optional` exists on the to-one annotations only; on a collection it means nothing.
        if !spec.optional && matches!(spec.relation.as_str(), "ManyToOne" | "OneToOne") {
            attrs.push("optional = false".to_string());
        }
        lines.push(if attrs.is_empty() {
            format!("    @{}", spec.relation)
        } else {
            format!("    @{}({})", spec.relation, attrs.join(", "))
        });
        // The owning side is the one with the foreign key, and only that side gets the column.
        if spec.mapped_by.is_empty() && matches!(spec.relation.as_str(), "ManyToOne" | "OneToOne") {
            let column = if spec.column.is_empty() {
                format!("{}_id", spec.name).to_uppercase()
            } else {
                spec.column.clone()
            };
            lines.push(format!("    @JoinColumn(name = \"{column}\")"));
        }
    }
    // A collection field is initialized at declaration, always. An uninitialized one is a
    // `NullPointerException` the first time anything adds to a freshly-`new`ed entity, and it is
    // the single most common omission when this is written by hand.
    let initializer = if to_many {
        match spec.collection.as_str() {
            "List" => " = new ArrayList<>()".to_string(),
            "Map" => " = new LinkedHashMap<>()".to_string(),
            _ => " = new LinkedHashSet<>()".to_string(),
        }
    } else if spec.default_value.trim().is_empty() {
        String::new()
    } else {
        format!(" = {}", spec.default_value.trim())
    };
    lines.push(format!("    private {field_type} {}{initializer};", spec.name));

    if spec.accessors {
        let suffix = capitalize(&spec.name);
        lines.push(String::new());
        lines.push(format!("    public {field_type} get{suffix}() {{"));
        lines.push(format!("        return {};", spec.name));
        lines.push("    }".to_string());
        lines.push(String::new());
        lines.push(format!("    public void set{suffix}({field_type} {}) {{", spec.name));
        lines.push(format!("        this.{0} = {0};", spec.name));
        lines.push("    }".to_string());
    }

    let text = format!("\n{}\n", lines.join("\n"));
    Generated {
        insertion: Some(Insertion {
            file: entity.file.clone(),
            offset: body_end(source),
            text: text.clone(),
        }),
        file: None,
        preview: text.trim_matches('\n').to_string(),
    }
}

/// The `ALTER TABLE` an attribute implies, or empty when it implies none.
///
/// ## Why an editor generates DDL at all
///
/// Because the field and the column are one decision made in two places, and the second place is
/// usually a migration file somebody writes later from memory. Showing the statement next to the
/// annotations is what makes `nullable = false` on a column that already has nulls a question you
/// ask *now* rather than at deploy time.
///
/// It is a **starting point, not a migration**: no dialect is chosen, no `DEFAULT` back-fill is
/// written for a `NOT NULL` added to a populated table, and nothing is transacted. Which is why it
/// is offered to read and copy rather than to run.
///
/// Empty for the two cases where there is nothing honest to say: an inverse relation (the column
/// lives on the other table) and an `@Embedded` (the columns are the embeddable's, and this does
/// not know them).
pub fn attribute_ddl(entity: &Entity, spec: &AttributeSpec) -> String {
    if spec.kind == "embedded" || !spec.mapped_by.is_empty() {
        return String::new();
    }
    // A to-many owns no column on this table: `@OneToMany` puts the key on the other side and
    // `@ManyToMany` needs a join table, which is a different statement entirely.
    if matches!(spec.relation.as_str(), "OneToMany" | "ManyToMany") {
        return String::new();
    }
    let table = if entity.table.is_empty() {
        to_snake_upper(&entity.simple)
    } else {
        entity.table.clone()
    };
    let column = if !spec.column.is_empty() {
        spec.column.clone()
    } else if spec.relation.is_empty() {
        to_snake_upper(&spec.name)
    } else {
        format!("{}_ID", to_snake_upper(&spec.name))
    };
    let sql_type = if spec.relation.is_empty() {
        sql_type_of(&spec.type_text, spec.kind.as_str(), spec.length)
    } else {
        // A foreign key's type is the target's id column, which this cannot see from here.
        "bigint".to_string()
    };

    let mut out = format!("alter table {table}\n    add column {column} {sql_type}");
    if !spec.optional {
        out.push_str(" not null");
    }
    out.push(';');
    if spec.unique {
        out.push_str(&format!(
            "\n\nalter table {table}\n    add constraint UK_{table}_{column} unique ({column});"
        ));
    }
    if !spec.relation.is_empty() {
        out.push_str(&format!(
            "\n\nalter table {table}\n    add constraint FK_{table}_{column}\n    foreign key ({column}) references {};",
            to_snake_upper(&spec.type_text),
        ));
    }
    out
}

/// The SQL type a Java type maps to, near enough to read. Deliberately dialect-free: `varchar`,
/// `numeric` and `timestamp` mean the same thing everywhere, and picking a dialect would make this
/// wrong on every database except one.
fn sql_type_of(java: &str, kind: &str, length: Option<u32>) -> String {
    if kind == "lob" {
        // A `@Lob` is a `clob`/`blob` by the Java type, and the distinction is the one that matters.
        return if java.contains("byte") { "blob".to_string() } else { "clob".to_string() };
    }
    // An enum stored as STRING is a string column, whatever the Java type is called.
    if kind == "enum" {
        return format!("varchar({})", length.unwrap_or(50));
    }
    match simple_name(java) {
        "String" | "Character" | "char" => format!("varchar({})", length.unwrap_or(255)),
        "boolean" | "Boolean" => "boolean".to_string(),
        "int" | "Integer" | "short" | "Short" => "integer".to_string(),
        "long" | "Long" => "bigint".to_string(),
        "double" | "Double" | "float" | "Float" => "double precision".to_string(),
        "BigDecimal" => "numeric(19, 2)".to_string(),
        "BigInteger" => "numeric(19, 0)".to_string(),
        "LocalDate" | "Date" => "date".to_string(),
        "LocalTime" => "time".to_string(),
        "LocalDateTime" | "Instant" | "Timestamp" | "OffsetDateTime" | "ZonedDateTime" => {
            "timestamp".to_string()
        }
        "UUID" => "uuid".to_string(),
        // Unknown is left as the Java name rather than guessed into `varchar`: a statement that
        // obviously needs a decision is better than one that silently makes the wrong one.
        other => other.to_string(),
    }
}

/// `createdAt` → `CREATED_AT`. The naming JPA's own implicit strategy uses, which is what makes
/// this the column you would get if you wrote no `@Column` at all.
fn to_snake_upper(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.char_indices() {
        if c.is_uppercase() && i > 0 && !out.ends_with('_') {
            out.push('_');
        }
        out.extend(c.to_uppercase());
    }
    out
}

/// What the "add named query" form collected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedQuerySpec {
    /// The unqualified half — `Order.` is prepended, which is the convention every JPA codebase
    /// follows and the one that makes `em.createNamedQuery` readable.
    pub name: String,
    pub query: String,
}

/// The conventional name of a named query on this entity.
pub fn named_query_name(entity: &Entity, spec: &NamedQuerySpec) -> String {
    let name = spec.name.trim();
    if name.contains('.') {
        name.to_string()
    } else {
        format!("{}.{}", entity.entity_name, name)
    }
}

/// A `@NamedQuery` added to the entity's own annotations.
///
/// Placed on the line the type is declared on, so it lands *under* `@Entity` and `@Table` rather
/// than above them — which is where a reader looks for it, and where a repeated `@NamedQuery`
/// stacks naturally without needing a `@NamedQueries` wrapper.
pub fn named_query(entity: &Entity, source: &str, spec: &NamedQuerySpec) -> Generated {
    let query = if spec.query.trim().is_empty() {
        format!("select e from {} e", entity.entity_name)
    } else {
        spec.query.trim().to_string()
    };
    let text = format!(
        "@NamedQuery(name = \"{}\", query = \"{}\")\n",
        named_query_name(entity, spec),
        query.replace('"', "\\\""),
    );
    Generated {
        insertion: Some(Insertion {
            file: entity.file.clone(),
            offset: declaration_line_start(source, &entity.simple),
            text: text.clone(),
        }),
        file: None,
        preview: text.trim_end().to_string(),
    }
}

/// The JPA lifecycle callbacks, with when each fires. The whole set — there are seven, they are
/// closed, and an editor that offered four of them would be a worse reference than the spec.
pub const LIFECYCLE_EVENTS: &[(&str, &str)] = &[
    ("PrePersist", "before the row is inserted"),
    ("PostPersist", "after the row is inserted"),
    ("PreUpdate", "before the row is updated"),
    ("PostUpdate", "after the row is updated"),
    ("PreRemove", "before the row is deleted"),
    ("PostRemove", "after the row is deleted"),
    ("PostLoad", "after the entity is loaded"),
];

/// A lifecycle callback method on the entity.
///
/// `name` is optional; the default (`onPrePersist`) says which event it serves, which matters
/// because the annotation is the only thing that wires it and a method called `touch()` gives a
/// reader nothing to go on.
pub fn lifecycle_callback(entity: &Entity, source: &str, event: &str, name: &str) -> Generated {
    let name = if name.trim().is_empty() {
        format!("on{event}")
    } else {
        name.trim().to_string()
    };
    let text = format!("\n    @{event}\n    void {name}() {{\n    }}\n");
    Generated {
        insertion: Some(Insertion {
            file: entity.file.clone(),
            offset: body_end(source),
            text: text.clone(),
        }),
        file: None,
        preview: text.trim_matches('\n').to_string(),
    }
}

// ── Writing into a repository ────────────────────────────────────────────────

/// What the "add modify method" form collected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModifySpec {
    /// A hand-written name instead of the derived one.
    pub name: String,
    /// `true` for a delete, `false` for an update.
    pub delete: bool,
    /// Property paths the update assigns, each bound to a parameter of the same leaf name.
    /// Ignored for a delete.
    pub assignments: Vec<String>,
    pub conditions: Vec<Condition>,
    /// Return the number of rows affected rather than `void`.
    pub returns_count: bool,
}

/// A bulk update or delete on the repository.
///
/// **Always a `@Query`, never a derived name** — and that is not a shortcut. Spring Data derives
/// `deleteBy…` from a name, but there is no naming scheme for an update anywhere in Spring Data:
/// a method called `updateStatusById` with no annotation is parsed as a *query* subject it does
/// not recognise and the context fails to start. Writing the JPQL is the only honest option for
/// half the cases, so both halves are written the same way rather than one silently behaving
/// differently from the other.
///
/// A derived `deleteBy…` also loads each row and deletes it one at a time (so `@PreRemove` fires);
/// the bulk form here does not. That is a real semantic difference, and it is the one the button
/// says it is doing.
pub fn modify_method(
    model: &JpaModel,
    repo: &Repository,
    source: &str,
    spec: &ModifySpec,
) -> Generated {
    let entity = model.entity(&repo.entity);
    let entity_name = entity
        .map(|e| e.entity_name.clone())
        .unwrap_or_else(|| simple_name(&repo.entity).to_string());
    let alias = "e";

    let mut jpql = if spec.delete {
        format!("delete from {entity_name} {alias}")
    } else {
        let sets: Vec<String> = spec
            .assignments
            .iter()
            .map(|path| format!("{alias}.{path} = :{}", leaf(path)))
            .collect();
        format!("update {entity_name} {alias} set {}", sets.join(", "))
    };
    for (i, c) in spec.conditions.iter().enumerate() {
        jpql.push_str(if i == 0 {
            " where "
        } else if c.or {
            " or "
        } else {
            " and "
        });
        let ty = entity_type_of(model, repo, &c.path);
        jpql.push_str(&format!("{alias}.{} {}", c.path, comparison_of(&c.keyword, &rhs_of(c, &ty))));
    }

    // Bound by name, so every parameter carries `@Param` — without it the binding depends on the
    // `-parameters` compiler flag being on, which on a legacy build it is not.
    let type_of = |path: &str| {
        entity
            .and_then(|e| resolve_field_type(model, e, path))
            .unwrap_or_else(|| "Object".to_string())
    };
    let mut params: Vec<String> = Vec::new();
    if !spec.delete {
        for path in &spec.assignments {
            let name = leaf(path);
            params.push(format!("@Param(\"{name}\") {} {name}", type_of(path)));
        }
    }
    for c in &spec.conditions {
        let name = leaf(&c.path);
        let ty = type_of(&c.path);
        if !c.binds_parameter() {
            continue;
        }
        match args_for(&c.keyword) {
            0 => {}
            2 => {
                params.push(format!("@Param(\"{name}From\") {ty} {name}From"));
                params.push(format!("@Param(\"{name}To\") {ty} {name}To"));
            }
            _ if c.keyword == "In" || c.keyword == "NotIn" || c.keyword == "IsNotIn" => {
                params.push(format!("@Param(\"{name}s\") Collection<{ty}> {name}s"));
            }
            _ => params.push(format!("@Param(\"{name}\") {ty} {name}")),
        }
    }

    let name = if spec.name.trim().is_empty() {
        modify_method_name(spec)
    } else {
        spec.name.trim().to_string()
    };
    let returns = if spec.returns_count { "int" } else { "void" };
    let text = format!(
        "\n    @Modifying\n    @Query(\"{jpql}\")\n    {returns} {name}({});\n",
        params.join(", "),
    );
    Generated {
        insertion: Some(Insertion {
            file: repo.file.clone(),
            offset: body_end(source),
            text: text.clone(),
        }),
        file: None,
        preview: text.trim_matches('\n').to_string(),
    }
}

/// The generated name of a modify method: `updateStatusById`, `deleteByCreatedAtBefore`.
pub fn modify_method_name(spec: &ModifySpec) -> String {
    let mut name = String::from(if spec.delete { "delete" } else { "update" });
    if !spec.delete {
        for path in &spec.assignments {
            name.push_str(&path_segment(path));
        }
    }
    name.push_str("By");
    for (i, c) in spec.conditions.iter().enumerate() {
        if i > 0 {
            name.push_str(if c.or { "Or" } else { "And" });
        }
        name.push_str(&path_segment(&c.path));
        name.push_str(&c.keyword);
        if let Some(value) = &c.value {
            name.push_str(&value_segment(value));
        }
    }
    name
}

/// The last segment of a dotted path — the parameter a condition or an assignment binds to.
fn leaf(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Where a member goes: just inside the type's closing brace.
///
/// Read off the **live buffer** rather than off an indexed offset, on purpose. The model may be
/// one keystroke stale, and an insertion placed from a stale offset lands in the middle of a
/// declaration — which is the one failure mode a generator must not have.
pub(crate) fn body_end(source: &str) -> usize {
    source.rfind('}').unwrap_or(source.len())
}

/// The start of the line the type is declared on, so an annotation inserted there lands under
/// the ones already written and above `public class …`.
///
/// Also read off the live buffer, and falling back to offset 0 rather than guessing: an
/// annotation at the top of the file is visibly wrong and fixable, whereas one spliced into the
/// middle of a method is not.
fn declaration_line_start(source: &str, simple: &str) -> usize {
    for keyword in ["class ", "record ", "interface ", "enum "] {
        let needle = format!("{keyword}{simple}");
        let mut from = 0usize;
        while let Some(i) = source[from..].find(&needle) {
            let at = from + i;
            let after = at + needle.len();
            let boundary = source[after..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '$');
            if boundary {
                return source[..at].rfind('\n').map(|n| n + 1).unwrap_or(0);
            }
            from = at + needle.len();
        }
    }
    0
}

/// The subject verbs the form offers, with the return shape each implies.
pub const SUBJECTS: &[(&str, &str)] = &[
    ("find", "the matching rows"),
    ("count", "how many match"),
    ("exists", "whether any match"),
    ("delete", "remove the matching rows"),
];

/// The comparison keywords the form offers, grouped by what they apply to. `""` is plain
/// equality — the default, and the one nobody should have to pick.
pub const KEYWORDS: &[(&str, &str)] = &[
    ("", "equals"),
    ("Not", "not equal to"),
    ("GreaterThan", "greater than"),
    ("GreaterThanEqual", "at least"),
    ("LessThan", "less than"),
    ("LessThanEqual", "at most"),
    ("Between", "between two values"),
    ("Like", "matches a pattern"),
    ("NotLike", "does not match a pattern"),
    ("StartingWith", "starts with"),
    ("EndingWith", "ends with"),
    ("Containing", "contains"),
    ("In", "in a collection"),
    ("NotIn", "not in a collection"),
    ("IsNull", "is null"),
    ("IsNotNull", "is not null"),
    ("True", "is true"),
    ("False", "is false"),
    ("Before", "before"),
    ("After", "after"),
    ("IsEmpty", "is an empty collection"),
    ("IsNotEmpty", "is a non-empty collection"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Entity, EntityField};

    fn field(name: &str, ty: &str, relation: &str, target: &str) -> EntityField {
        EntityField {
            name: name.into(),
            type_text: ty.into(),
            relation: relation.into(),
            target: target.into(),
            is_id: name == "id",
            ..EntityField::default()
        }
    }

    fn model() -> JpaModel {
        JpaModel {
            entities: vec![
                Entity {
                    fqcn: "com.acme.domain.Order".into(),
                    simple: "Order".into(),
                    entity_name: "Order".into(),
                    fields: vec![
                        field("id", "Long", "", ""),
                        field("total", "java.math.BigDecimal", "", ""),
                        field("customer", "Customer", "ManyToOne", "Customer"),
                    ],
                    ..Entity::default()
                },
                Entity {
                    fqcn: "com.acme.domain.Customer".into(),
                    simple: "Customer".into(),
                    entity_name: "Customer".into(),
                    fields: vec![field("name", "String", "", "")],
                    ..Entity::default()
                },
            ],
            repositories: vec![Repository {
                fqcn: "com.acme.repo.CustomerRepository".into(),
                simple: "CustomerRepository".into(),
                entity: "Customer".into(),
                file: "/p/CustomerRepository.java".into(),
                ..Repository::default()
            }],
            ..JpaModel::default()
        }
    }

    fn cond(path: &str, keyword: &str) -> Condition {
        Condition { path: path.into(), keyword: keyword.into(), ignore_case: false, or: false, value: None }
    }

    #[test]
    fn a_constant_is_written_into_the_query_and_binds_no_parameter() {
        let m = model();
        let repo = m.repositories[0].clone();
        let spec = QuerySpec {
            subject: "find".into(),
            conditions: vec![
                cond("name", ""),
                Condition { value: Some("VIP".into()), ..cond("name", "Not") },
            ],
            ..QuerySpec::default()
        };
        let out = query_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(out.preview.contains("@Query"), "a constant cannot live in a derived name");
        assert!(out.preview.contains("<> 'VIP'"), "{}", out.preview);
        assert!(out.preview.contains("(@Param(\"name\") String name);"), "only the other condition is a parameter, and a written query binds it by name: {}", out.preview);
    }

    fn imports_for(source: &str, inserted: &str) -> Option<(usize, String)> {
        let m = model();
        let entity_files = |file: &str| -> Option<String> {
            (file == "/p/Order.java").then(|| "package com.acme.domain;\nimport com.acme.types.Status;\nclass Order {}\n".to_string())
        };
        let mut order = m.entity("Order").unwrap().clone();
        order.file = "/p/Order.java".into();
        order.fields.push(field("status", "Status", "", ""));
        order.fields.push(field("kind", "OrderKind", "", ""));
        inserted_imports(&m, Some(&order), source, inserted, &entity_files)
    }

    #[test]
    fn the_param_import_is_added_once_and_only_when_it_is_needed() {
        let bare = "package p;\n\nimport java.util.List;\n\npublic interface R {\n}\n";
        let (at, text) = imports_for(bare, "@Query(\"select a from A a\") List<String> f(@Param(\"a\") int a);").expect("an import");
        assert_eq!(text, "import org.springframework.data.jpa.repository.Query;\nimport org.springframework.data.repository.query.Param;\n");
        assert_eq!(&bare[..at], "package p;\n\nimport java.util.List;\n", "after the last import");
        // Nothing to import for a method naming only what the file reaches, or by wildcard.
        assert!(imports_for(bare, "List<String> f(int a);").is_none());
        let wild = "package p;\nimport org.springframework.data.repository.query.*;\nimport org.springframework.data.jpa.repository.*;\ninterface R {\n}\n";
        assert!(imports_for(wild, "@Query(\"x\") void f(@Param(\"a\") int a);").is_none());
    }

    /// Every type the method writes: the JDK's, Spring Data's, the entity, and the types of its
    /// fields — through the entity's own imports, or beside it in its package.
    #[test]
    fn a_generated_query_method_brings_every_import_it_needs() {
        let repo = "package com.acme.repo;\n\npublic interface OrderRepository {\n}\n";
        let method = "Optional<Order> findByStatusAndKind(Status status, OrderKind kind);\n\nPage<Order> findAllByTotal(BigDecimal total, Pageable pageable);";
        let (_, text) = imports_for(repo, method).expect("imports");
        for fqcn in [
            "com.acme.domain.Order", "com.acme.domain.OrderKind", "com.acme.types.Status", "java.math.BigDecimal",
            "java.util.Optional", "org.springframework.data.domain.Page", "org.springframework.data.domain.Pageable",
        ] {
            assert!(text.contains(&format!("import {fqcn};\n")), "{fqcn} missing from:\n{text}");
        }
        // A query's string names its entity in JPQL: that is not code, and imports nothing twice.
        assert_eq!(text.matches("com.acme.domain.Order;").count(), 1);
        // String, Long: java.lang.
        assert!(!text.contains("java.lang"), "{text}");
    }

    #[test]
    fn a_method_with_a_written_query_binds_every_parameter_by_name_and_a_derived_one_by_position() {
        let m = model();
        let repo = m.repositories[0].clone();
        let derived = QuerySpec {
            subject: "find".into(),
            conditions: vec![cond("name", ""), cond("total", "Between")],
            ..QuerySpec::default()
        };
        // Derived from its name: Spring Data binds by position, and `@Param` would only be noise.
        let plain = query_method(&m, &repo, "interface R {\n}\n", &derived);
        assert!(!plain.preview.contains("@Param") && !plain.preview.contains("@Query"), "{}", plain.preview);
        // The same method with its query written out: every parameter is named, `Between`'s two ends too.
        let written = query_method(&m, &repo, "interface R {\n}\n", &QuerySpec { with_query: true, ..derived });
        assert!(written.preview.contains("@Query"), "{}", written.preview);
        assert!(
            written.preview.contains("@Param(\"name\") String name")
                && written.preview.contains("@Param(\"totalFrom\")")
                && written.preview.contains("@Param(\"totalTo\")"),
            "{}",
            written.preview
        );
    }

    /// The point of building the name rather than typing it: it round-trips through the parser
    /// that validates it, which is the strongest guarantee this module can offer.
    #[test]
    fn a_generated_name_parses_back_to_the_spec_that_made_it() {
        let spec = QuerySpec {
            subject: "find".into(),
            conditions: vec![cond("customer.name", ""), Condition { or: true, ..cond("total", "GreaterThan") }],
            order_by: vec![("total".into(), true)],
            ..QuerySpec::default()
        };
        let name = method_name(&spec);
        assert_eq!(name, "findByCustomerNameOrTotalGreaterThanOrderByTotalDesc");

        let m = model();
        let parsed = crate::derived::parse(&name).expect("the generator's own output");
        let (resolved, issues) =
            crate::derived::resolve(&m, m.entity("Order").unwrap(), &parsed);
        assert!(issues.is_empty(), "a generated name cannot be wrong");
        assert_eq!(resolved.predicates[0].path, ["customer", "name"]);
        assert!(resolved.order_by[0].descending);
    }

    #[test]
    fn keyword_arity_drives_the_parameter_list() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = QuerySpec {
            subject: "find".into(),
            conditions: vec![cond("total", "Between"), cond("customer.name", "IsNull")],
            returns: ReturnShape::List,
            ..QuerySpec::default()
        };
        let g = query_method(&m, &repo, "interface R {\n}\n", &spec);
        // Two parameters for the Between, none for the IsNull.
        assert!(g.preview.contains("(BigDecimal totalFrom, BigDecimal totalTo)"), "{}", g.preview);
        // `trim_start`: a preview shows the text as it will be INSERTED, indent and all (see the
        // `assert_eq!`s over `entity_attribute`). What is asserted here is what comes first on the
        // line, not that the line begins at column zero.
        assert!(g
            .preview
            .trim_start()
            .starts_with("List<Order> findByTotalBetweenAndCustomerNameIsNull"));
    }

    /// A renamed method stops being derivable, so it must arrive with its query written out —
    /// otherwise Spring Data tries to parse the new name as a property path and the context
    /// fails to start. This is the whole reason the override is not just a string swap.
    #[test]
    fn an_overridden_name_brings_its_query_with_it() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = QuerySpec {
            name: "soggetti_aderenti".into(),
            subject: "find".into(),
            conditions: vec![cond("customer.name", "Containing"), cond("total", "GreaterThan")],
            returns: ReturnShape::List,
            ..QuerySpec::default()
        };
        let g = query_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(g.preview.contains("List<Order> soggetti_aderenti("), "{}", g.preview);
        assert!(
            g.preview.contains(
                "@Query(\"select e from Order e where e.customer.name like concat('%', :name, '%') \
                 and e.total > :total\")"
            ),
            "{}",
            g.preview,
        );
    }

    /// The default is unchanged: no override, no annotation, and the name stays derived.
    #[test]
    fn without_an_override_nothing_changes() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = QuerySpec {
            subject: "find".into(),
            conditions: vec![cond("total", "GreaterThan")],
            returns: ReturnShape::List,
            ..QuerySpec::default()
        };
        let g = query_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(!g.preview.contains("@Query"), "a derived name needs none");
        assert_eq!(effective_name(&spec), "findByTotalGreaterThan");
    }

    /// The query can be written out on a derived name too — a starting point to edit, for the
    /// joins and fetches a name cannot express.
    #[test]
    fn the_query_can_be_asked_for_without_renaming_anything() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = QuerySpec {
            with_query: true,
            subject: "find".into(),
            conditions: vec![cond("total", "GreaterThan")],
            returns: ReturnShape::List,
            ..QuerySpec::default()
        };
        let g = query_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(g.preview.contains("@Query(\"select e from Order e where e.total > :total\")"), "{}", g.preview);
        assert!(g.preview.contains("List<Order> findByTotalGreaterThan("), "the name stays derived");
    }

    /// The failure that made this worth a test: one base with two type arguments used to be read
    /// as two bases, so the entity came back empty and the method generated as `List<>`.
    #[test]
    fn a_repository_whose_entity_did_not_resolve_is_not_generated_into_nonsense() {
        let m = model();
        let repo = Repository { entity: String::new(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = QuerySpec { subject: "find".into(), returns: ReturnShape::List, ..QuerySpec::default() };
        let g = query_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(!g.preview.contains("List<>"), "an empty row type is never emitted: {}", g.preview);
    }

    #[test]
    fn a_paged_query_takes_a_pageable_and_returns_a_page() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = QuerySpec {
            subject: "find".into(),
            conditions: vec![cond("total", "GreaterThan")],
            returns: ReturnShape::Page,
            ..QuerySpec::default()
        };
        let g = query_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(g.preview.trim_start().starts_with("Page<Order> "));
        assert!(g.preview.contains("Pageable pageable"));
    }

    /// The three shapes the old two booleans could not express, plus the `Sort` parameter.
    #[test]
    fn every_return_shape_is_reachable_and_sort_never_collides_with_a_pageable() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let build = |returns: ReturnShape, sorted: bool| {
            let spec = QuerySpec {
                subject: "find".into(),
                conditions: vec![cond("total", "GreaterThan")],
                returns,
                sorted,
                ..QuerySpec::default()
            };
            // Trimmed: what each shape RETURNS is the question here, and the preview carries the
            // insertion's indent (see `entity_attribute`'s exact-match tests).
            query_method(&m, &repo, "interface R {\n}\n", &spec).preview.trim_start().to_string()
        };
        assert!(build(ReturnShape::Slice, false).starts_with("Slice<Order> "));
        assert!(build(ReturnShape::Stream, false).starts_with("Stream<Order> "));
        assert!(build(ReturnShape::Single, false).starts_with("Order "), "a bare single result");
        assert!(build(ReturnShape::Optional, false).starts_with("Optional<Order> "));

        // A `Sort` argument where the caller decides the ordering…
        assert!(build(ReturnShape::List, true).contains("Sort sort"));
        // …but never next to a `Pageable`, which already carries one: taking both does not compile.
        let paged = build(ReturnShape::Page, true);
        assert!(paged.contains("Pageable pageable"));
        assert!(!paged.contains("Sort sort"), "{paged}");
        // And never on a scalar — there is nothing to sort.
        let spec = QuerySpec {
            subject: "count".into(),
            conditions: vec![cond("total", "GreaterThan")],
            sorted: true,
            ..QuerySpec::default()
        };
        assert!(!query_method(&m, &repo, "interface R {\n}\n", &spec).preview.contains("Sort"));
    }

    #[test]
    fn a_count_returns_a_long_and_binds_no_row_type() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = QuerySpec {
            subject: "count".into(),
            conditions: vec![cond("total", "GreaterThan")],
            ..QuerySpec::default()
        };
        assert!(query_method(&m, &repo, "interface R {\n}\n", &spec)
            .preview
            .trim_start()
            .starts_with("long countByTotalGreaterThan("));
    }

    #[test]
    fn the_method_lands_inside_the_interface_body() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let source = "package p;\ninterface R extends JpaRepository<Order, Long> {\n}\n";
        let spec = QuerySpec { subject: "find".into(), conditions: vec![cond("total", "")], ..QuerySpec::default() };
        let ins = query_method(&m, &repo, source, &spec).insertion.unwrap();
        let mut applied = source.to_string();
        applied.insert_str(ins.offset, &ins.text);
        assert!(applied.contains("    Optional<Order> findByTotal(BigDecimal total);\n}"), "{applied}");
    }

    /// The "both ways" the form offers, in one call.
    #[test]
    fn a_projection_comes_back_as_a_file_and_as_a_nested_interface() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let source = "package p;\ninterface R {\n}\n";
        let g = projection(
            &m,
            m.entity("Order").unwrap(),
            "OrderSummary",
            &["total".to_string(), "customer.name".to_string()],
            Some((&repo, source)),
            "/p/src/main/java",
        );
        let file = g.file.unwrap();
        assert!(file.content.contains("BigDecimal getTotal();"));
        assert!(file.content.contains("String getCustomerName();"), "a path becomes one getter");

        let nested = g.insertion.unwrap();
        assert!(nested.text.contains("    interface OrderSummary {"));
        assert!(nested.text.contains("        String getCustomerName();"), "one indent deeper");
    }

    /// A projection from a query: the file carries the imports its getters need, the nested one is
    /// qualified instead, and a query that cannot be named is an error rather than a guess.
    #[test]
    fn a_projection_from_a_query_is_a_file_a_nested_interface_or_a_refusal() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let query = "select o.id as codice, o.total from Order o";
        let g = projection_from_query(&m, m.entity("Order").unwrap(), "OrderRow", query, Some((&repo, "package p;\ninterface R {\n}\n")), "/p/src/main/java")
            .unwrap();
        let file = g.file.unwrap();
        assert!(file.content.contains("import java.math.BigDecimal;"), "{}", file.content);
        assert!(file.content.contains("public interface OrderRow {") && file.content.contains("BigDecimal getTotal();"));
        assert!(file.content.contains("Long getCodice();"), "{}", file.content);
        let nested = g.insertion.unwrap();
        assert!(nested.text.contains("        java.math.BigDecimal getTotal();"), "{}", nested.text);

        let refused = projection_from_query(&m, m.entity("Order").unwrap(), "X", "select count(*) from Order o", None, "/p");
        assert!(refused.unwrap_err().contains("alias"));
        assert!(projection_from_query(&m, m.entity("Order").unwrap(), " ", query, None, "/p").is_err());
    }

    // ── Writing into an entity ───────────────────────────────────────────────

    fn order_source() -> &'static str {
        "package com.acme.domain;\n\n@Entity\n@Table(name = \"ORDINI\")\npublic class Order {\n    @Id\n    private Long id;\n}\n"
    }

    #[test]
    fn a_plain_attribute_carries_only_the_constraints_that_were_asked_for() {
        let m = model();
        let spec = AttributeSpec {
            name: "status".into(),
            type_text: "String".into(),
            column: "STATO".into(),
            length: Some(32),
            ..AttributeSpec::default()
        };
        let g = entity_attribute(m.entity("Order").unwrap(), order_source(), &spec);
        assert_eq!(
            g.preview,
            "    @Column(name = \"STATO\", nullable = false, length = 32)\n    private String status;",
        );

        // Nothing asked for, nothing written — an entity full of empty `@Column()` is noise.
        let bare = AttributeSpec {
            name: "note".into(),
            type_text: "String".into(),
            optional: true,
            ..AttributeSpec::default()
        };
        assert_eq!(
            entity_attribute(m.entity("Order").unwrap(), order_source(), &bare).preview,
            "    private String note;",
        );
    }

    /// The pair people get backwards by hand: the owning side has the join column, the inverse
    /// side has `mappedBy` and no column at all.
    #[test]
    fn only_the_owning_side_of_a_relation_gets_a_join_column() {
        let m = model();
        let e = m.entity("Order").unwrap();
        let owning = AttributeSpec {
            name: "customer".into(),
            type_text: "Customer".into(),
            relation: "ManyToOne".into(),
            lazy: true,
            ..AttributeSpec::default()
        };
        let g = entity_attribute(e, order_source(), &owning);
        assert!(g.preview.contains("@ManyToOne(fetch = FetchType.LAZY, optional = false)"), "{}", g.preview);
        assert!(g.preview.contains("@JoinColumn(name = \"CUSTOMER_ID\")"));

        let inverse = AttributeSpec {
            name: "lines".into(),
            type_text: "OrderLine".into(),
            relation: "OneToMany".into(),
            mapped_by: "order".into(),
            optional: true,
            ..AttributeSpec::default()
        };
        let g = entity_attribute(e, order_source(), &inverse);
        assert!(g.preview.contains("@OneToMany(mappedBy = \"order\")"), "{}", g.preview);
        assert!(!g.preview.contains("@JoinColumn"), "the inverse side owns no column");
        assert!(
            g.preview.contains("private Set<OrderLine> lines = new LinkedHashSet<>();"),
            "a collection defaults to Set and is initialized: {}",
            g.preview,
        );
    }

    /// A collection field that is never initialized is an NPE the first time anything adds to a
    /// freshly-`new`ed entity, and it is the most common omission when this is written by hand.
    #[test]
    fn a_collection_is_held_in_what_was_chosen_and_always_initialized() {
        let m = model();
        let e = m.entity("Order").unwrap();
        let listed = AttributeSpec {
            name: "lines".into(),
            type_text: "OrderLine".into(),
            relation: "OneToMany".into(),
            collection: "List".into(),
            mapped_by: "order".into(),
            optional: true,
            cascade: vec!["PERSIST".into(), "MERGE".into()],
            orphan_removal: true,
            ..AttributeSpec::default()
        };
        let g = entity_attribute(e, order_source(), &listed);
        assert!(g.preview.contains("private List<OrderLine> lines = new ArrayList<>();"), "{}", g.preview);
        assert!(
            g.preview.contains("cascade = {CascadeType.PERSIST, CascadeType.MERGE}"),
            "{}",
            g.preview,
        );
        assert!(g.preview.contains("orphanRemoval = true"));

        // `orphanRemoval` on the many side means "delete the parent", which is never what was
        // meant — so it is dropped rather than written.
        let owning = AttributeSpec {
            name: "customer".into(),
            type_text: "Customer".into(),
            relation: "ManyToOne".into(),
            orphan_removal: true,
            optional: true,
            ..AttributeSpec::default()
        };
        assert!(!entity_attribute(e, order_source(), &owning).preview.contains("orphanRemoval"));
    }

    #[test]
    fn a_value_mapping_writes_the_annotation_that_says_how_it_is_stored() {
        let m = model();
        let e = m.entity("Order").unwrap();
        let enumerated = AttributeSpec {
            name: "status".into(),
            type_text: "OrderStatus".into(),
            kind: "enum".into(),
            optional: true,
            ..AttributeSpec::default()
        };
        // STRING and not the ORDINAL default: an ordinal column changes meaning the day a constant
        // is inserted in the middle of the enum, and that data loss is unrecoverable.
        assert!(entity_attribute(e, order_source(), &enumerated)
            .preview
            .contains("@Enumerated(EnumType.STRING)"));

        // An `@Embedded` maps several columns, so a `@Column` naming one is actively wrong.
        let embedded = AttributeSpec {
            name: "address".into(),
            type_text: "Address".into(),
            kind: "embedded".into(),
            column: "NOPE".into(),
            optional: true,
            ..AttributeSpec::default()
        };
        let g = entity_attribute(e, order_source(), &embedded);
        assert!(g.preview.contains("@Embedded"));
        assert!(!g.preview.contains("@Column"), "{}", g.preview);
    }

    #[test]
    fn bean_validation_sits_above_the_mapping_and_borrows_the_column_length() {
        let m = model();
        let spec = AttributeSpec {
            name: "email".into(),
            type_text: "String".into(),
            length: Some(120),
            validation: vec!["NotNull".into(), "Size".into(), "Email".into()],
            default_value: "\"\"".into(),
            ..AttributeSpec::default()
        };
        let g = entity_attribute(m.entity("Order").unwrap(), order_source(), &spec);
        let lines: Vec<&str> = g.preview.lines().map(str::trim).collect();
        assert_eq!(lines[0], "@NotNull");
        assert_eq!(lines[1], "@Size(max = 120)", "the constraint takes the column's own length");
        assert_eq!(lines[2], "@Email");
        assert!(lines[3].starts_with("@Column("), "the mapping comes after the constraints");
        assert_eq!(lines[4], "private String email = \"\";");
    }

    #[test]
    fn accessors_are_written_only_when_asked_for() {
        let m = model();
        let spec = AttributeSpec {
            name: "total".into(),
            type_text: "BigDecimal".into(),
            optional: true,
            accessors: true,
            ..AttributeSpec::default()
        };
        let g = entity_attribute(m.entity("Order").unwrap(), order_source(), &spec);
        assert!(g.preview.contains("public BigDecimal getTotal() {"));
        assert!(g.preview.contains("this.total = total;"));
    }

    #[test]
    fn an_attribute_lands_inside_the_class_body() {
        let m = model();
        let spec = AttributeSpec { name: "x".into(), type_text: "String".into(), optional: true, ..AttributeSpec::default() };
        let ins = entity_attribute(m.entity("Order").unwrap(), order_source(), &spec).insertion.unwrap();
        let mut applied = order_source().to_string();
        applied.insert_str(ins.offset, &ins.text);
        assert!(applied.contains("    private String x;\n}"), "{applied}");
    }

    /// Under `@Entity` and `@Table`, above `public class` — where a reader looks for it.
    #[test]
    fn a_named_query_lands_on_the_declaration_line_not_at_the_top_of_the_file() {
        let m = model();
        let spec = NamedQuerySpec {
            name: "findOpen".into(),
            query: "select o from Order o where o.status = :status".into(),
        };
        let g = named_query(m.entity("Order").unwrap(), order_source(), &spec);
        assert_eq!(
            g.preview,
            "@NamedQuery(name = \"Order.findOpen\", query = \"select o from Order o where o.status = :status\")",
        );
        let ins = g.insertion.unwrap();
        let mut applied = order_source().to_string();
        applied.insert_str(ins.offset, &ins.text);
        assert!(applied.contains("@Table(name = \"ORDINI\")\n@NamedQuery("), "{applied}");
        assert!(applied.contains(")\npublic class Order {"), "{applied}");
    }

    #[test]
    fn a_named_query_is_qualified_by_its_entity_unless_it_already_is() {
        let m = model();
        let e = m.entity("Order").unwrap();
        assert_eq!(named_query_name(e, &NamedQuerySpec { name: "byId".into(), ..NamedQuerySpec::default() }), "Order.byId");
        assert_eq!(
            named_query_name(e, &NamedQuerySpec { name: "Legacy.byId".into(), ..NamedQuerySpec::default() }),
            "Legacy.byId",
            "a name that already qualifies itself is left alone",
        );
        // An empty query is still a legal starting point rather than a broken annotation.
        assert!(named_query(e, order_source(), &NamedQuerySpec { name: "x".into(), query: String::new() })
            .preview
            .contains("select e from Order e"));
    }

    #[test]
    fn a_lifecycle_callback_says_which_event_it_serves() {
        let m = model();
        let e = m.entity("Order").unwrap();
        assert_eq!(
            lifecycle_callback(e, order_source(), "PrePersist", "").preview,
            "    @PrePersist\n    void onPrePersist() {\n    }",
        );
        assert!(lifecycle_callback(e, order_source(), "PreUpdate", "touch")
            .preview
            .contains("void touch()"));
    }

    // ── Writing into a repository ────────────────────────────────────────────

    /// There is no derived form of an update anywhere in Spring Data, so the annotation is not a
    /// preference — a bare `updateStatusById` fails at application start.
    #[test]
    fn an_update_is_written_as_modifying_jpql_with_bound_parameters() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = ModifySpec {
            assignments: vec!["total".into()],
            conditions: vec![cond("id", "")],
            returns_count: true,
            ..ModifySpec::default()
        };
        let g = modify_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(
            g.preview.contains("@Query(\"update Order e set e.total = :total where e.id = :id\")"),
            "{}",
            g.preview,
        );
        assert!(g.preview.contains("@Modifying"));
        assert!(
            g.preview.contains("int updateTotalById(@Param(\"total\") BigDecimal total, @Param(\"id\") Long id);"),
            "{}",
            g.preview,
        );
    }

    #[test]
    fn a_delete_assigns_nothing_and_may_return_nothing() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = ModifySpec {
            delete: true,
            assignments: vec!["total".into()],
            conditions: vec![cond("total", "LessThan")],
            ..ModifySpec::default()
        };
        let g = modify_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(g.preview.contains("@Query(\"delete from Order e where e.total < :total\")"), "{}", g.preview);
        assert!(g.preview.contains("void deleteByTotalLessThan("), "{}", g.preview);
        assert!(!g.preview.contains("set "), "an assignment on a delete is ignored, not emitted");
    }

    #[test]
    fn a_between_condition_binds_both_ends_on_a_modify_method_too() {
        let m = model();
        let repo = Repository { entity: "Order".into(), file: "/p/R.java".into(), ..Repository::default() };
        let spec = ModifySpec {
            delete: true,
            conditions: vec![cond("total", "Between")],
            ..ModifySpec::default()
        };
        let g = modify_method(&m, &repo, "interface R {\n}\n", &spec);
        assert!(g.preview.contains("between :totalFrom and :totalTo"), "{}", g.preview);
        assert!(g.preview.contains("@Param(\"totalFrom\") BigDecimal totalFrom"), "{}", g.preview);
    }

    /// A stale model offset would splice a member into the middle of a declaration; the live
    /// buffer cannot.
    #[test]
    fn every_insertion_point_is_read_off_the_buffer_not_off_the_index() {
        assert_eq!(body_end("interface R {\n}\n"), 14);
        assert_eq!(body_end("no braces here"), 14, "a file mid-edit still gets a valid offset");
        let src = "package p;\n\n@Entity\npublic class Order {\n}\n";
        assert_eq!(&src[declaration_line_start(src, "Order")..][..6], "public");
        assert_eq!(declaration_line_start(src, "Nope"), 0, "a name that is not there falls back visibly");
        // `Orders` must not satisfy a search for `Order`.
        let src = "class Orders {\n}\nclass Order {\n}\n";
        assert_eq!(&src[declaration_line_start(src, "Order")..][..11], "class Order");
    }

    #[test]
    fn a_projection_field_that_resolves_to_nothing_is_dropped_rather_than_guessed() {
        let m = model();
        let g = projection(
            &m,
            m.entity("Order").unwrap(),
            "Bad",
            &["total".to_string(), "nope".to_string()],
            None,
            "/p/src",
        );
        let content = g.file.unwrap().content;
        assert!(content.contains("getTotal"));
        assert!(!content.contains("getNope"));
    }
}
