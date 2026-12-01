//! What the `repository` and `entity` kinds are rendered with — every decision already taken.
//!
//! Both kinds write code that has to work: a repository whose id type is wrong, an entity with no
//! constructor JPA can call, fail at start-up rather than at compile time. So the deciding is done in
//! code (the repository by `bennu-jpa`, the entity from a table by the Picus generator) and a template
//! only lays out what it is given — which is everything a person would want to restyle and nothing
//! they could get wrong by restyling it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::dates::today;

/// What a repository template is rendered with.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryContext {
    /// The interface — `OrderRepository`.
    pub name: String,
    /// Its package; empty for the default package.
    pub package: String,
    /// Every type it names, fully qualified and sorted — none of its own package or `java.lang`.
    pub imports: Vec<String>,
    /// The entity it manages.
    pub entity: RepositoryEntity,
    /// The interface it extends — `JpaRepository`, `CrudRepository`…
    pub base: String,
    /// Extends `JpaSpecificationExecutor<Entity>` too.
    pub specification: bool,
    /// Annotated `@Repository`.
    pub annotate: bool,
    /// Its derived query methods, each with the signature its name implies.
    pub methods: Vec<RepositoryMethodContext>,
    /// Today, `YYYY-MM-DD`.
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub year: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryEntity {
    /// `Order`.
    pub name: String,
    /// `com.acme.domain.Order`.
    pub fqcn: String,
    /// The id's type as written in the repository — `Long`, `WConfig.Key`.
    pub id_type: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryMethodContext {
    /// `findByCode`.
    pub name: String,
    /// The whole declaration, without indent — `Optional<Order> findByCode(String code);`.
    pub declaration: String,
}

impl RepositoryContext {
    /// With today's date filled in.
    pub fn dated(mut self) -> Self {
        let (date, year) = today();
        self.date = date;
        self.year = year;
        self
    }
}

/// What an entity template is rendered with: a class for a database table.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntityContext {
    /// The class — `OrderItem`.
    pub name: String,
    /// Its package; empty for the default package.
    pub package: String,
    /// The table it maps.
    pub table: String,
    /// Every type it names, fully qualified and sorted.
    pub imports: Vec<String>,
    /// The class's annotations, in order: `@Entity`, `@Table(…)`, Lombok's — each written whole.
    pub annotations: Vec<String>,
    /// A line to warn with above the class (a table with no primary key); empty when there is none.
    pub note: String,
    /// The fields, plain columns first, then the associations.
    pub fields: Vec<EntityFieldContext>,
    /// Accessors come from Lombok: none are written.
    pub lombok: bool,
    /// `name()` / `name(value)` returning `this`, instead of `getName()` / `setName(value)`.
    pub fluent: bool,
    /// Read-only: getters only.
    pub immutable: bool,
    /// The constructors to write by hand — empty with Lombok, which writes them as annotations.
    pub constructors: EntityConstructors,
    /// `equals` / `hashCode` to write over the id; absent when none are.
    pub equality: Option<EntityEquality>,
    /// The `@IdClass` of a composite key; absent for a single-column one.
    pub key_class: Option<EntityKeyClass>,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub year: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntityFieldContext {
    /// `firstName`.
    pub name: String,
    /// `FirstName` — what an accessor is named after.
    pub pascal: String,
    /// `String`, `LocalDate`, `Customer`.
    pub type_name: String,
    /// The field's annotations, in order, each written whole: `@Id`, `@Column(name = "…")`, `@ManyToOne(…)`.
    pub annotations: Vec<String>,
    /// A comment to put above it — an association to a table with no entity yet; empty when none.
    pub note: String,
    /// The column it maps — for an association, the join column.
    pub column: String,
    /// Part of the primary key.
    pub id: bool,
    /// A `@ManyToOne` made from a foreign key.
    pub association: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntityConstructors {
    /// The protected no-args constructor JPA instantiates through, needed once another is written.
    pub no_args: bool,
    /// One taking every field, in field order.
    pub all_args: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntityEquality {
    /// The id fields compared.
    pub fields: Vec<String>,
    /// A composite key: compared and hashed by its parts. A single id is compared only once
    /// persisted, and hashed by class so a set survives the persist.
    pub composite: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntityKeyClass {
    /// `OrderItemKey`.
    pub name: String,
    /// Its fields: the key's columns again, `name` and `type_name`.
    pub fields: Vec<EntityKeyField>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntityKeyField {
    pub name: String,
    pub type_name: String,
}

impl EntityContext {
    /// With today's date filled in.
    pub fn dated(mut self) -> Self {
        let (date, year) = today();
        self.date = date;
        self.year = year;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contexts::builtins;
    use crate::engine::render_code;
    use crate::facts::TemplateFacts;
    use crate::kind::TemplateKind;

    fn facts(blank_line: bool, final_params: bool) -> TemplateFacts {
        let mut facts = TemplateFacts::default();
        facts.style.blank_line_between_members = blank_line;
        facts.style.final_params = final_params;
        facts
    }

    fn render(kind: TemplateKind, context: &impl Serialize, facts: &TemplateFacts) -> String {
        render_code(builtins(kind)[0].text, context, facts, None).unwrap().text
    }

    fn repository() -> RepositoryContext {
        RepositoryContext {
            name: "OrderRepository".into(),
            package: "com.acme.repo".into(),
            imports: vec!["com.acme.domain.Order".into(), "org.springframework.data.jpa.repository.JpaRepository".into()],
            entity: RepositoryEntity { name: "Order".into(), fqcn: "com.acme.domain.Order".into(), id_type: "Long".into() },
            base: "JpaRepository".into(),
            methods: vec![
                RepositoryMethodContext { name: "findByCode".into(), declaration: "Optional<Order> findByCode(String code);".into() },
                RepositoryMethodContext { name: "existsByCode".into(), declaration: "boolean existsByCode(String code);".into() },
            ],
            ..RepositoryContext::default()
        }
    }

    #[test]
    fn the_repository_template_lays_out_what_it_is_given() {
        let out = render(TemplateKind::Repository, &repository(), &facts(true, false));
        assert_eq!(
            out,
            "package com.acme.repo;\n\nimport com.acme.domain.Order;\nimport org.springframework.data.jpa.repository.JpaRepository;\n\n\
             public interface OrderRepository extends JpaRepository<Order, Long> {\n    Optional<Order> findByCode(String code);\n\n    boolean existsByCode(String code);\n}\n"
        );
    }

    #[test]
    fn a_repository_with_no_methods_is_an_empty_interface_and_extras_are_written() {
        let context = RepositoryContext { methods: vec![], specification: true, annotate: true, ..repository() };
        let out = render(TemplateKind::Repository, &context, &facts(true, false));
        assert!(out.ends_with(
            "@Repository\npublic interface OrderRepository extends JpaRepository<Order, Long>, JpaSpecificationExecutor<Order> {\n}\n"
        ), "{out}");
    }

    fn entity() -> EntityContext {
        let field = |name: &str, pascal: &str, ty: &str, annotations: &[&str], id: bool| EntityFieldContext {
            name: name.into(),
            pascal: pascal.into(),
            type_name: ty.into(),
            annotations: annotations.iter().map(|a| a.to_string()).collect(),
            column: name.into(),
            id,
            ..EntityFieldContext::default()
        };
        EntityContext {
            name: "Customer".into(),
            package: "com.acme".into(),
            table: "customer".into(),
            imports: vec!["jakarta.persistence.Entity".into()],
            annotations: vec!["@Entity".into(), "@Table(name = \"customer\")".into()],
            fields: vec![
                field("id", "Id", "Long", &["@Id", "@Column(name = \"id\")"], true),
                field("fullName", "FullName", "String", &["@Column(name = \"full_name\")"], false),
            ],
            ..EntityContext::default()
        }
    }

    #[test]
    fn the_entity_template_writes_fields_then_accessors() {
        let out = render(TemplateKind::Entity, &entity(), &facts(true, true));
        assert!(out.starts_with("package com.acme;\n\nimport jakarta.persistence.Entity;\n\n@Entity\n@Table(name = \"customer\")\npublic class Customer {\n\n    @Id\n"), "{out}");
        assert!(out.contains("    private String fullName;\n\n    public Long getId() {\n"), "{out}");
        assert!(out.contains("    public void setFullName(final String fullName) {\n        this.fullName = fullName;\n    }\n}\n"), "{out}");
    }

    #[test]
    fn the_entity_template_writes_the_constructors_and_equality_it_is_told_to() {
        let context = EntityContext {
            lombok: true,
            constructors: EntityConstructors { no_args: true, all_args: true },
            equality: Some(EntityEquality { fields: vec!["id".into()], composite: false }),
            ..entity()
        };
        let out = render(TemplateKind::Entity, &context, &facts(false, false));
        assert!(out.contains("    private String fullName;\n\n    protected Customer() {\n    }\n    public Customer(Long id, String fullName) {\n"), "{out}");
        assert!(!out.contains("getFullName"), "Lombok writes the accessors:\n{out}");
        assert!(out.contains("        return id != null && Objects.equals(id, that.id);\n    }\n    @Override\n    public int hashCode() {\n        return getClass().hashCode();"), "{out}");
    }

    #[test]
    fn a_composite_key_compares_its_parts_and_gets_its_key_class() {
        let context = EntityContext {
            equality: Some(EntityEquality { fields: vec!["a".into(), "b".into()], composite: true }),
            key_class: Some(EntityKeyClass {
                name: "CustomerKey".into(),
                fields: vec![EntityKeyField { name: "a".into(), type_name: "Long".into() }, EntityKeyField { name: "b".into(), type_name: "Long".into() }],
            }),
            ..entity()
        };
        let out = render(TemplateKind::Entity, &context, &facts(true, false));
        assert!(out.contains("return Objects.equals(a, that.a)\n                && Objects.equals(b, that.b);"), "{out}");
        assert!(out.contains("return Objects.hash(a, b);"), "{out}");
        assert!(out.contains("    public static class CustomerKey implements Serializable {\n        private Long a;\n"), "{out}");
    }
}
