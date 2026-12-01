//! What a question can count, as rows of one shape: a type, a method, a constructor, a field, a constant, an endpoint, a
//! bean, a file, a folder. One executor runs every filter on every kind of row; what differs is only how a row is made,
//! here — from a Java file's symbols, from what the backend knows of endpoints and beans, from the file list.

// Which role a type plays: service, controller, repository, …
mod roles;
// A Java declaration's pieces as a row says them: its kind, modifiers, annotations.
mod decl;
// What is read off a Java file's text: lines, modifiers, bodies, where an enum's constants end.
mod source;
// The rows of a Java file.
mod java;
// The rows of what the backend knows: endpoints, beans, files, folders.
mod facts;
#[cfg(test)]
mod tests;

pub use facts::{bean_row, endpoint_row, file_row, folder_row, BeanFacts, EndpointFacts};
pub use java::java_rows;
pub use roles::{plays, role_named, roles_of};

use super::model::{Entity, Facet, Kind, Measure, Modifier, Role};

/// One thing a question can count.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub entity: Entity,
    /// A type's kind; for a member, an endpoint or a bean, its class's.
    pub kind: Option<Kind>,
    pub name: String,
    pub label: String,
    pub detail: String,
    /// Where it opens: absolute, forward slashes; empty for nowhere (a library's bean).
    pub file: String,
    pub line: Option<u32>,
    pub package: String,
    /// The class a member is declared in, the controller of an endpoint, the class around a nested type.
    pub owner: String,
    /// The roles of the type — for a member, of its class.
    pub roles: Vec<Role>,
    pub annotations: Vec<String>,
    pub extends: Vec<String>,
    pub implements: Vec<String>,
    pub modifiers: Vec<Modifier>,
    /// What it has that is not a count: a javadoc, a body, any content at all.
    pub has: Vec<Facet>,
    /// A field's or a constant's type, a method's return type, a bean's type, an endpoint's return.
    pub type_text: String,
    /// `(type, name)`.
    pub params: Vec<(String, String)>,
    pub measures: Measures,
    /// Under a test source root.
    pub test: bool,
    /// A bean of a library, not of the project.
    pub library: bool,
    /// An endpoint's HTTP methods (none: any) and route.
    pub http: Vec<String>,
    pub route: String,
    /// A file's extension, lower case.
    pub ext: String,
}

impl Row {
    pub fn new(entity: Entity, name: impl Into<String>) -> Row {
        let name = name.into();
        Row {
            entity,
            kind: None,
            label: name.clone(),
            name,
            detail: String::new(),
            file: String::new(),
            line: None,
            package: String::new(),
            owner: String::new(),
            roles: Vec::new(),
            annotations: Vec::new(),
            extends: Vec::new(),
            implements: Vec::new(),
            modifiers: Vec::new(),
            has: Vec::new(),
            type_text: String::new(),
            params: Vec::new(),
            measures: Measures::default(),
            test: false,
            library: false,
            http: Vec::new(),
            route: String::new(),
            ext: String::new(),
        }
    }
}

/// What can be measured of a row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Measures {
    pub lines: u64,
    pub methods: u64,
    pub fields: u64,
    pub params: u64,
    pub constants: u64,
    pub size: u64,
    pub files: u64,
    pub types: u64,
    pub modified: u64,
}

impl Measures {
    pub fn get(&self, m: Measure) -> u64 {
        match m {
            Measure::Lines => self.lines,
            Measure::Methods => self.methods,
            Measure::Fields => self.fields,
            Measure::Params => self.params,
            Measure::Constants => self.constants,
            Measure::Size => self.size,
            Measure::Files => self.files,
            Measure::Types => self.types,
            Measure::Modified => self.modified,
        }
    }
}

/// `java.util.List<demo.Order>` → `List`.
pub(crate) fn simple(ty: &str) -> &str {
    let base = ty.split('<').next().unwrap_or(ty).trim();
    let base = base.trim_end_matches("[]");
    base.rsplit('.').next().unwrap_or(base)
}
