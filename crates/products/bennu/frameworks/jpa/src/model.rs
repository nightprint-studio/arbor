//! What this crate knows about a project's persistence layer.
//!
//! Facts with spans, and nothing that needs a database connection: everything here is read out
//! of Java source. Whether the column actually exists in the schema is Picus's question, not
//! this crate's — and pretending otherwise is how a tool starts lying about a legacy database
//! nobody has migrated.

/// A `@Entity` (or `@Embeddable` / `@MappedSuperclass`) class.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entity {
    pub fqcn: String,
    /// Simple name — how a repository's type argument and a JPQL `FROM` clause name it.
    pub simple: String,
    /// The name JPQL addresses it by: `@Entity(name = …)` when given, else the simple name.
    pub entity_name: String,
    /// `@Table(name = …)`, empty when defaulted.
    pub table: String,
    /// `entity` | `embeddable` | `mapped-superclass`.
    pub kind: String,
    /// The superclass as written, for folding a `@MappedSuperclass`'s fields in.
    pub extends: String,
    /// `@Inheritance(strategy = …)` as the constant's name (`SINGLE_TABLE`, `JOINED`,
    /// `TABLE_PER_CLASS`); empty when the type carries no `@Inheritance` — which on the root of a
    /// hierarchy means `SINGLE_TABLE`, the default.
    pub inheritance: String,
    pub fields: Vec<EntityField>,
    /// Absolute path, forward-slashed.
    pub file: String,
    /// Byte offset of the type name.
    pub offset: usize,
    pub line: u32,
}

impl Entity {
    /// The persistent field called `name`, if any.
    pub fn field(&self, name: &str) -> Option<&EntityField> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// The id field, when the entity declares one.
    pub fn id_field(&self) -> Option<&EntityField> {
        self.fields.iter().find(|f| f.is_id)
    }
}

/// One persistent field of an entity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityField {
    pub name: String,
    pub type_text: String,
    /// `@Column(name = …)` when given, else empty (the provider defaults it).
    pub column: String,
    pub is_id: bool,
    /// The relation annotation, when this field is one (`OneToMany`, …). Empty otherwise.
    pub relation: String,
    /// For a relation, the entity on the other end as written — the element type for a
    /// collection, the field type otherwise.
    pub target: String,
    /// `@Transient` — mapped by nothing, and therefore not addressable in a query.
    pub transient: bool,
    /// `@JoinColumn(name = …)` on a relation, empty when defaulted or absent.
    pub join_column: String,
    /// A to-one relation that holds the foreign key itself: a `@ManyToOne`, or a `@OneToOne` that is
    /// not `mappedBy` the other side. Such a field owns a column the field name does not spell.
    pub owns_column: bool,
    /// `@Convert` — an `AttributeConverter` stores it, so its Java type says nothing about the
    /// column's.
    pub converted: bool,
    /// `@Embedded` / `@EmbeddedId`: the columns are the embeddable's, not one named after the field.
    pub embedded: bool,
    /// `mappedBy = "…"` on a relation: the field of the other entity that owns it. Empty otherwise.
    pub mapped_by: String,
    /// Byte offset of the `mappedBy` literal's contents, for a diagnostic that lands on it.
    pub mapped_by_at: usize,
    /// The simple names of the annotations written on the field, for the checks that ask whether one
    /// is there (`Temporal`, `Enumerated`) without each needing a field of its own.
    pub annotations: Vec<String>,
    /// `@Column` / `@JoinColumn` with `insertable = false` or `updatable = false`: a second field may
    /// legitimately read the same column.
    pub column_read_only: bool,
    pub offset: usize,
    pub line: u32,
}

impl EntityField {
    /// Whether the path may continue below this field — a relation or an embedded object.
    pub fn is_navigable(&self) -> bool {
        !self.relation.is_empty()
    }
}

/// A Spring Data repository interface.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repository {
    pub fqcn: String,
    pub simple: String,
    /// The managed entity, as written in the `extends JpaRepository<Order, Long>` argument.
    pub entity: String,
    /// The id type, second type argument. Empty when it could not be read.
    pub id_type: String,
    /// The base interface it extends (`JpaRepository`, `CrudRepository`, `PagingAndSorting…`).
    pub base: String,
    pub methods: Vec<RepoMethod>,
    pub file: String,
    pub offset: usize,
    pub line: u32,
}

/// One method declared on a repository — the interesting half of the crate.
///
/// A repository method is a query written in one of two languages, and which one it is decides
/// what can be checked about it:
///
/// - **declared** (`@Query`) — the text is JPQL or SQL, and what can be verified is its
///   parameters against the method's;
/// - **derived** — the *name* is the query (`findByCustomerNameAndTotalGreaterThan`), and every
///   segment of it must be a real property path on the entity. This is the one that catches
///   bugs, because a typo in a derived name fails at **application start**, not at compile time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoMethod {
    pub name: String,
    pub return_type: String,
    /// Parameters as declared, with their `@Param("…")` name when they carry one.
    pub params: Vec<MethodParam>,
    /// The `@Query` on it, when written.
    pub query: Option<QueryDef>,
    /// Whether it carries `@Modifying` — a write, which JPA requires for anything but a select.
    pub modifying: bool,
    pub offset: usize,
    pub line: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MethodParam {
    pub name: String,
    pub type_text: String,
    /// The name `@Param("…")` binds it to, empty when it carries none.
    pub bound_name: String,
    pub offset: usize,
}

impl MethodParam {
    /// The name a `:placeholder` in a query must use to reach this parameter.
    pub fn effective_name(&self) -> &str {
        if self.bound_name.is_empty() {
            &self.name
        } else {
            &self.bound_name
        }
    }
}

/// A `@Query` — its text, where it is, and what it asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryDef {
    /// The query text with escapes as written.
    pub text: String,
    /// Byte span of the string literal's CONTENTS in the file (quotes excluded), so a
    /// highlight lands on the query and not on the Java syntax around it.
    pub start: usize,
    pub end: usize,
    /// `nativeQuery = true` — the text is SQL for the database, not JPQL for the provider.
    pub native: bool,
    /// The `:named` placeholders it uses, in order of first appearance.
    pub named_params: Vec<String>,
    /// The `?1` positional placeholders it uses, deduplicated and sorted.
    pub positional_params: Vec<u32>,
    /// `countQuery = "…"` — the query Spring Data runs for the total of a page. Same language as
    /// the query it belongs to (it is native exactly when that one is), so it is coloured and
    /// checked the same way.
    pub count: Option<Box<QueryDef>>,
}

/// A named query — what `@Query(name = "…")` and `createNamedQuery("…")` point at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedQuery {
    pub name: String,
    /// `@NamedNativeQuery` / `<named-native-query>`: SQL, not JPQL.
    pub native: bool,
    /// Absolute path, forward-slashed.
    pub file: String,
    /// Byte offset of the name's first character.
    pub offset: usize,
    pub line: u32,
    /// Where it is written, as a reader would say it: `@NamedQuery`, `named-query in orm.xml`, …
    pub origin: String,
    /// The query text when it could be read as one literal; empty otherwise.
    pub query: String,
}

/// One place a named query is used — the other end of [`NamedQuery`] for going back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedUse {
    pub name: String,
    pub file: String,
    pub offset: usize,
    /// `@Query(name)` or `createNamedQuery`.
    pub via: String,
}

/// A type a repository method hands back that is **not an entity** — a projection interface, or a
/// DTO class / record. Only the types some repository method returns are recorded: every other
/// interface in a project is none of this tool's business.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Projection {
    pub fqcn: String,
    pub simple: String,
    /// `interface` | `class` | `record`.
    pub kind: String,
    /// The getters an interface declares (own, not inherited). Empty for a class or a record.
    pub getters: Vec<ProjectionGetter>,
    /// The interfaces it extends, simple names.
    pub extends: Vec<String>,
    pub file: String,
    /// Byte offset of the type's name.
    pub offset: usize,
}

/// One abstract getter of a projection interface.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionGetter {
    /// The method as written (`getCreatedAt`).
    pub method: String,
    /// The property it reads: `createdAt`. What the query's column has to be called.
    pub property: String,
    pub type_text: String,
    /// `@Value("#{…}")` — computed from the row, so not a column and never checked against one.
    pub open: bool,
    pub offset: usize,
}

/// Everything the extension knows about a project's persistence layer.
#[derive(Debug, Default, Clone)]
pub struct JpaModel {
    pub entities: Vec<Entity>,
    pub repositories: Vec<Repository>,
    pub named_queries: Vec<NamedQuery>,
    pub named_uses: Vec<NamedUse>,
    pub projections: Vec<Projection>,
    /// Classes a query builds with `select new …`, with the constructors they offer.
    pub dtos: Vec<DtoClass>,
    /// The project's `AttributeConverter`s, for checking a `@Convert` against the field it is put on.
    pub converters: Vec<Converter>,
}

/// An `AttributeConverter<A, D>` of the project: `A` is the attribute's Java type, `D` the column's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Converter {
    pub fqcn: String,
    pub simple: String,
    /// `A`, as written.
    pub attribute_type: String,
    /// `D`, as written.
    pub column_type: String,
    /// `@Converter(autoApply = true)` — applied to every attribute of type `A` with no `@Convert`.
    pub auto_apply: bool,
    pub file: String,
    pub offset: usize,
}

impl JpaModel {
    /// The projection (or DTO) written as `name`, matched on the simple name.
    pub fn projection(&self, name: &str) -> Option<&Projection> {
        let stripped = strip_generics(name);
        let bare = simple_name(&stripped);
        self.projections.iter().find(|p| p.simple == bare)
    }

    /// Where the named query `name` is defined. Several is possible — the same name in an `orm.xml`
    /// and an annotation — and the caller asks which rather than picking one.
    pub fn named_query(&self, name: &str) -> Vec<&NamedQuery> {
        self.named_queries.iter().filter(|q| q.name == name).collect()
    }

    /// Where the named query `name` is used.
    pub fn uses_of_named_query(&self, name: &str) -> Vec<&NamedUse> {
        self.named_uses.iter().filter(|u| u.name == name).collect()
    }

    /// The entity written as `name` — matched on the simple name, then on the JPQL entity name,
    /// then on the fully-qualified one.
    pub fn entity(&self, name: &str) -> Option<&Entity> {
        let stripped = strip_generics(name);
        let bare = simple_name(&stripped);
        self.entities
            .iter()
            .find(|e| e.fqcn == name)
            .or_else(|| self.entities.iter().find(|e| e.simple == bare))
            .or_else(|| self.entities.iter().find(|e| e.entity_name == bare))
    }

    /// The entity whose table `entity` is stored in, and whether that table is shared.
    ///
    /// A subclass of an `@Entity` is not stored under its own name by default: with the default
    /// `SINGLE_TABLE` strategy the whole hierarchy lives in the root's table (told apart by the
    /// discriminator), and only `JOINED` and `TABLE_PER_CLASS` give a subclass a table of its own.
    /// A `@MappedSuperclass` between two entities does not count as a step: it has no table.
    ///
    /// Returns `(owner, shared)`: `owner` is `entity` itself unless it sits under the root of a
    /// single-table hierarchy; `shared` is true for that subclass and for such a root with subclasses,
    /// because a table several classes write to holds columns none of them alone can account for.
    pub fn table_owner<'a>(&'a self, entity: &'a Entity) -> (&'a Entity, bool) {
        let mut root = entity;
        let mut has_parent = false;
        // Bounded like `fields_of`: a hierarchy deeper than this is not a real design.
        let mut current = entity;
        for _ in 0..8 {
            if current.extends.is_empty() {
                break;
            }
            let Some(parent) = self.entity(&current.extends) else { break };
            if parent.fqcn == current.fqcn {
                break;
            }
            if parent.kind == "entity" {
                root = parent;
                has_parent = true;
            }
            current = parent;
        }
        let single = |e: &Entity| e.inheritance.is_empty() || e.inheritance == "SINGLE_TABLE";
        if has_parent && single(root) {
            return (root, true);
        }
        let root_with_children = !has_parent
            && single(entity)
            && self.entities.iter().any(|o| o.kind == "entity" && o.fqcn != entity.fqcn && self.parent_entity(o).is_some_and(|p| p.fqcn == entity.fqcn));
        (entity, root_with_children)
    }

    /// The nearest `@Entity` above `entity`, skipping a `@MappedSuperclass`.
    fn parent_entity<'a>(&'a self, entity: &'a Entity) -> Option<&'a Entity> {
        let mut current = entity;
        for _ in 0..8 {
            let parent = self.entity(&current.extends).filter(|p| p.fqcn != current.fqcn)?;
            if parent.kind == "entity" {
                return Some(parent);
            }
            current = parent;
        }
        None
    }

    /// The repositories that manage `entity` (by simple name). Several is normal and correct —
    /// a read-only projection repository beside the main one.
    pub fn repositories_of(&self, entity: &str) -> Vec<&Repository> {
        let stripped = strip_generics(entity);
        let bare = simple_name(&stripped);
        self.repositories
            .iter()
            .filter(|r| simple_name(&strip_generics(&r.entity)) == bare)
            .collect()
    }

    /// The repository declared at `file`, if the file declares one.
    pub fn repository_in(&self, file: &str) -> Option<&Repository> {
        self.repositories.iter().find(|r| r.file == file)
    }

    /// The entity, with the fields of its `@MappedSuperclass` chain folded in.
    ///
    /// Not a convenience: an `id` declared on `AbstractAuditable` and inherited by forty
    /// entities is the single most common thing a derived query addresses, and a check that
    /// cannot see it would report every one of them as unknown.
    ///
    /// The one lifetime is load-bearing rather than decoration: the result mixes the entity's own
    /// fields with its ancestors', which come from `self` — so the two borrows have to be the same
    /// one, and every caller that walks a chain of entities needs to say so too.
    pub fn fields_of<'a>(&'a self, entity: &'a Entity) -> Vec<&'a EntityField> {
        let mut out: Vec<&EntityField> = entity.fields.iter().collect();
        let mut current = entity;
        // Bounded: a mapped-superclass chain deeper than this is not a real design.
        for _ in 0..8 {
            if current.extends.is_empty() {
                break;
            }
            let Some(parent) = self.entity(&current.extends) else { break };
            if parent.fqcn == current.fqcn {
                break;
            }
            for f in &parent.fields {
                if !out.iter().any(|x| x.name == f.name) {
                    out.push(f);
                }
            }
            current = parent;
        }
        out
    }
}

/// `com.acme.Order` → `Order`; also the last segment of a nested name.
pub fn simple_name(fqcn: &str) -> &str {
    fqcn.rsplit(['.', '$']).next().unwrap_or(fqcn)
}

/// `List<Order>` → `List`.
pub fn strip_generics(type_text: &str) -> String {
    match type_text.find('<') {
        Some(i) => type_text[..i].trim().to_string(),
        None => type_text.trim().to_string(),
    }
}

/// The `n`th type argument of `Foo<A, B>`, respecting nesting. `None` when absent.
pub fn type_argument(type_text: &str, n: usize) -> Option<String> {
    let open = type_text.find('<')?;
    let close = type_text.rfind('>')?;
    if close <= open {
        return None;
    }
    let inner = &type_text[open + 1..close];
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut found = 0usize;
    for (i, c) in inner.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                if found == n {
                    return Some(inner[start..i].trim().to_string());
                }
                found += 1;
                start = i + 1;
            }
            _ => {}
        }
    }
    (found == n).then(|| inner[start..].trim().to_string())
}

/// The 1-based line of `offset` in `source`.
///
/// Re-exported rather than reimplemented: counting newlines is exactly the kind of three-line
/// function that ends up written four times with one of them off by one.
pub use bennu_complete::prelude::line_number as line_at;

/// A field name as a query would spell it in camelCase — the inverse of the segment splitting
/// in [`crate::derived`]. `"CustomerName"` → `"customerName"`.
pub fn decapitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A field name as a query method spells it — `"customerName"` → `"CustomerName"`.
pub fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str) -> EntityField {
        EntityField { name: name.to_string(), ..EntityField::default() }
    }

    fn entity(simple: &str, extends: &str, fields: &[&str]) -> Entity {
        Entity {
            fqcn: format!("com.acme.{simple}"),
            simple: simple.to_string(),
            entity_name: simple.to_string(),
            extends: extends.to_string(),
            fields: fields.iter().map(|f| field(f)).collect(),
            ..Entity::default()
        }
    }

    fn kinded(kind: &str, inheritance: &str, mut e: Entity) -> Entity {
        e.kind = kind.to_string();
        e.inheritance = inheritance.to_string();
        e
    }

    /// The subclass `VWsCataloghiEntity extends VWsElenchiEntityBase` with a bare `@Inheritance`: it has
    /// no table of its own, so asking the database for `vws_cataloghi_entity` reports a table that
    /// was never supposed to exist.
    #[test]
    fn a_subclass_in_a_single_table_hierarchy_is_stored_in_its_roots_table() {
        let m = JpaModel {
            entities: vec![
                kinded("entity", "SINGLE_TABLE", entity("Base", "", &["id"])),
                kinded("entity", "", entity("Child", "Base", &["extra"])),
                kinded("entity", "", entity("Grandchild", "Child", &["more"])),
            ],
            ..JpaModel::default()
        };
        let (owner, shared) = m.table_owner(m.entity("Child").unwrap());
        assert_eq!((owner.simple.as_str(), shared), ("Base", true));
        assert_eq!(m.table_owner(m.entity("Grandchild").unwrap()).0.simple, "Base");
        let (root, root_shared) = m.table_owner(m.entity("Base").unwrap());
        assert_eq!((root.simple.as_str(), root_shared), ("Base", true), "the root shares its table with its children");
    }

    #[test]
    fn the_default_strategy_is_single_table_and_joined_gives_a_subclass_its_own() {
        let m = JpaModel {
            entities: vec![
                kinded("entity", "", entity("Base", "", &[])),
                kinded("entity", "", entity("Child", "Base", &[])),
                kinded("entity", "JOINED", entity("JBase", "", &[])),
                kinded("entity", "", entity("JChild", "JBase", &[])),
                kinded("entity", "", entity("Alone", "", &[])),
                kinded("mapped-superclass", "", entity("Audit", "", &[])),
                kinded("entity", "", entity("Audited", "Audit", &[])),
            ],
            ..JpaModel::default()
        };
        assert_eq!(m.table_owner(m.entity("Child").unwrap()).0.simple, "Base", "no @Inheritance means SINGLE_TABLE");
        let (owner, shared) = m.table_owner(m.entity("JChild").unwrap());
        assert_eq!((owner.simple.as_str(), shared), ("JChild", false), "JOINED: its own table");
        assert_eq!(m.table_owner(m.entity("JBase").unwrap()), (m.entity("JBase").unwrap(), false));
        assert_eq!(m.table_owner(m.entity("Alone").unwrap()).1, false);
        // A @MappedSuperclass is not a table, so it is not a hierarchy to share one.
        assert_eq!(m.table_owner(m.entity("Audited").unwrap()).0.simple, "Audited");
    }

    #[test]
    fn an_entity_resolves_by_simple_qualified_or_jpql_name() {
        let m = JpaModel {
            entities: vec![Entity {
                entity_name: "OrderLine".to_string(),
                ..entity("Order", "", &["id"])
            }],
            ..JpaModel::default()
        };
        assert!(m.entity("Order").is_some());
        assert!(m.entity("com.acme.Order").is_some());
        assert!(m.entity("OrderLine").is_some(), "the name JPQL uses");
        // Stripped means the type's OWN arguments go — `Base<T>` names `Base`. It does not mean a
        // container is unwrapped: `List<Order>` names `List`, and asking this for the row type of
        // a collection is the caller's job (`type_argument`), not a silent unwrap here.
        assert!(m.entity("Order<T>").is_some(), "a type's own arguments are stripped");
        assert!(m.entity("List<Order>").is_none(), "a container is not the entity it holds");
        assert!(m.entity("Nope").is_none());
    }

    /// The inheritance case is not a nicety: an `id` on a shared `@MappedSuperclass` is what
    /// most derived queries address, and missing it would flag every one of them.
    #[test]
    fn a_mapped_superclasss_fields_are_folded_into_its_children() {
        let m = JpaModel {
            entities: vec![
                entity("Order", "Auditable", &["total"]),
                entity("Auditable", "", &["id", "createdAt"]),
            ],
            ..JpaModel::default()
        };
        let names: Vec<&str> =
            m.fields_of(m.entity("Order").unwrap()).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["total", "id", "createdAt"]);
    }

    #[test]
    fn a_cycle_in_the_superclass_chain_terminates() {
        let m = JpaModel {
            entities: vec![entity("A", "B", &["a"]), entity("B", "A", &["b"])],
            ..JpaModel::default()
        };
        assert_eq!(m.fields_of(m.entity("A").unwrap()).len(), 2);
    }

    #[test]
    fn repositories_are_found_by_the_entity_they_manage() {
        let m = JpaModel {
            repositories: vec![
                Repository { entity: "Order".into(), simple: "OrderRepo".into(), ..Repository::default() },
                Repository { entity: "com.acme.Order".into(), simple: "ReadOnly".into(), ..Repository::default() },
                Repository { entity: "Customer".into(), ..Repository::default() },
            ],
            ..JpaModel::default()
        };
        assert_eq!(m.repositories_of("Order").len(), 2, "qualified and simple both count");
    }

    #[test]
    fn type_arguments_respect_nesting() {
        assert_eq!(type_argument("JpaRepository<Order, Long>", 0).as_deref(), Some("Order"));
        assert_eq!(type_argument("JpaRepository<Order, Long>", 1).as_deref(), Some("Long"));
        assert_eq!(type_argument("Map<String, List<Order>>", 1).as_deref(), Some("List<Order>"));
        assert_eq!(type_argument("JpaRepository<Order, Long>", 2), None);
        assert_eq!(type_argument("Order", 0), None);
    }

    #[test]
    fn a_param_prefers_its_bound_name() {
        let bare = MethodParam { name: "id".into(), ..MethodParam::default() };
        assert_eq!(bare.effective_name(), "id");
        let bound = MethodParam { name: "id".into(), bound_name: "orderId".into(), ..MethodParam::default() };
        assert_eq!(bound.effective_name(), "orderId");
    }

    #[test]
    fn case_helpers_round_trip() {
        assert_eq!(capitalize("customerName"), "CustomerName");
        assert_eq!(decapitalize("CustomerName"), "customerName");
        assert_eq!(capitalize(""), "");
        assert_eq!(decapitalize("URL"), "uRL", "only the first character — Java's own rule");
    }
}

/// A constructor of a class a query instantiates with `select new …`: the types it takes, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ctor {
    pub params: Vec<String>,
}

/// A class named in a `select new …`: what the query's arguments are matched against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DtoClass {
    pub fqcn: String,
    pub simple: String,
    pub ctors: Vec<Ctor>,
    /// Whether `ctors` is every constructor the class has. Lombok writes some of them out of sight, and
    /// where it is not certain which, the list is a part and nothing is said about what is missing.
    pub complete: bool,
    pub file: String,
}
