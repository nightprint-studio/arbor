//! The roles a type plays, by its stereotype annotation, its name or what it extends.

use super::simple;
use crate::project_query::model::Role;

/// Whether a type plays `role`: its stereotype annotation, a name that says it, or (a repository, an exception) what it
/// extends.
pub fn plays(name: &str, annotations: &[String], supertypes: &[String], role: Role) -> bool {
    let ann = |names: &[&str]| annotations.iter().any(|a| names.iter().any(|n| a.trim_start_matches('@').eq_ignore_ascii_case(n)));
    let ends = |suffixes: &[&str]| suffixes.iter().any(|s| name.ends_with(s));
    let extends = |suffixes: &[&str]| supertypes.iter().any(|t| suffixes.iter().any(|s| simple(t).ends_with(s)));
    match role {
        Role::Service => ann(&["Service"]) || ends(&["Service", "ServiceImpl"]),
        Role::Controller => ann(&["Controller", "RestController"]) || ends(&["Controller", "Resource"]),
        Role::Repository => ann(&["Repository"]) || ends(&["Repository", "Repo"]) || extends(&["Repository"]),
        Role::Dao => ann(&["Repository"]) || ends(&["Dao", "DAO", "DaoImpl"]),
        Role::Mapper => ann(&["Mapper"]) || ends(&["Mapper"]),
        Role::Entity => ann(&["Entity", "Table", "Document"]),
        Role::Dto => ends(&["Dto", "DTO"]),
        Role::Config => ann(&["Configuration"]) || ends(&["Config", "Configuration"]),
        Role::Component => ann(&["Component"]),
        Role::Exception => ends(&["Exception", "Error"]) || extends(&["Exception", "Error", "Throwable"]),
        Role::Action => ends(&["Action"]) || extends(&["Action", "DispatchAction"]),
        Role::Util => ends(&["Util", "Utils", "Utility", "Utilities"]),
    }
}

/// Every role a type plays.
pub fn roles_of(name: &str, annotations: &[String], supertypes: &[String]) -> Vec<Role> {
    Role::ALL.into_iter().filter(|r| plays(name, annotations, supertypes, *r)).collect()
}

/// The role a word names (`service`, `controllers`, `entità`), for a host that takes roles as words.
pub fn role_named(word: &str) -> Option<Role> {
    let key = arbor_phrase::prelude::fold(&word.to_lowercase());
    crate::project_query::vocab::lookup(crate::project_query::vocab::ROLES, &key).map(|(r, _)| r)
}
