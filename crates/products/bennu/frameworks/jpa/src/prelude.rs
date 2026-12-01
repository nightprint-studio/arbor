//! Canonical entry point for `bennu-jpa`'s public API.
//!
//! Workspace convention: call sites reach this crate's surface through
//! `bennu_jpa::prelude::...`. In practice a host needs [`JpaExtension`] and the generators;
//! everything else is reached through the [`FrameworkExtension`] trait.
//!
//! [`FrameworkExtension`]: bennu_ext::prelude::FrameworkExtension

// The extension itself — what a host registers.
pub use crate::ext::JpaExtension;
pub use crate::intel::native_sites;

// The model a query answers from.
pub use crate::model::{
    capitalize, decapitalize, line_at, simple_name, strip_generics, type_argument, Entity,
    EntityField, JpaModel, MethodParam, NamedQuery, NamedUse, QueryDef, RepoMethod, Repository,
};

// Named queries — definitions (Java, orm.xml, properties) and the references to them.
pub use crate::named_query::{
    is_named_queries_properties, java_definitions as java_named_queries, properties_definitions as properties_named_queries,
    references as named_query_references, xml_definitions as xml_named_queries, NameRef,
};

// Derived query names: parsing, resolving, describing.
pub use crate::derived::{
    parse as parse_derived, resolve as resolve_derived, DerivedQuery, Issue as DerivedIssue,
    OrderTerm, Predicate, Subject,
};

// The query text inside a `@Query`.
pub use crate::hql::{from_entity, placeholders as query_placeholders, tokens as query_tokens, Placeholder, Token};

// A field renamed in Java, and where its queries write it.
pub use crate::query_nav::field_spans as query_field_spans;
pub use crate::sql_check::field_rename_spans;

// Building the model.
pub use crate::index::{entities, repositories, JavaUnit};

// Generation — repositories, projections, query methods, and the entity-authoring half.
// Text only; nothing here writes to disk.
pub use crate::generate::{
    attribute_ddl, effective_name, entity_attribute, keyword_args, keyword_binds_collection, lifecycle_callback,
    method_name, modify_method, modify_method_name, named_query, named_query_name, imports_for, inserted_imports, projection,
    query_method, AttributeSpec, Condition, Generated, GeneratedFile, Insertion,
    ModifySpec, NamedQuerySpec, QuerySpec, ReturnShape, CASCADE_TYPES,
    KEYWORDS as QUERY_KEYWORDS, LIFECYCLE_EVENTS, SUBJECTS as QUERY_SUBJECTS, VALIDATIONS,
};

// A repository: every decision, for the `repository` template to lay out.
pub use crate::repository_gen::{
    derived_method, repository_defaults, repository_plan, RepositoryDefaults, RepositoryMethod, RepositoryOptions,
    RepositoryPlan, SuggestedMethod, REPOSITORY_BASES,
};

// A projection written from a query.
pub use crate::generate::projection_from_query;
pub use crate::projection_query::{shape as query_shape, QueryColumn, QueryShape};

// Does a query line up with the projection it returns — rows for a modal, findings for the editor.
pub use crate::projection_check::{audit_method, audits as projection_audits, Audit, Edit as AuditEdit, Fix as AuditFix, Level as AuditLevel, Row as AuditRow};
pub use crate::model::{Projection, ProjectionGetter};

// The Projection modal: what it reads, and the plan it writes.
pub use crate::projection_plan::{plan as projection_plan, DtoLink, Lombok, Plan, PlanCheck, PlanEdit, PlanFile, PlanProperty, PlanQuery, PlanSpec, Shape};
pub use crate::projection_link::{write_link, Getter as LinkGetter, LinkSource, LinkWrite, Problem as LinkProblem};
pub use crate::projection_query::unwrap_java as unwrap_query_java;
pub use crate::projection_sources::{analyse as analyse_query, projection_sources, query_sources, AnalysedColumn, Analysis, ProjectionSource, QuerySource, Scope};

// What a buffer is, and the toolbar that follows from it.
pub use crate::roles::{actions as file_actions, role_of, FileRole};

// JPA's annotation catalogue, for a consumer that needs the same origin check.
pub use crate::known::{
    find as find_annotation, has as has_annotation, is as is_annotation, is_any as is_any_annotation,
    RELATIONS,
};

// The scan + JPA's relevance markers.
pub use crate::scan::{looks_jpa_relevant, scan_java, JPA_MARKERS};

// `@Convert` against the type of the field it is put on — the model's rule, reused by the backend for
// a converter that lives in a library.
pub use crate::converter::{attribute_mismatch, mismatch_message, MISMATCH_CODE};
pub use crate::mapping_check::{external_convert_uses, ExternalConvert};
