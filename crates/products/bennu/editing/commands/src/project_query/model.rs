//! The shape of a question about the project: what it is about, what to do with it, and the filters — data that crosses
//! the seam to the backend as it is.

use serde::{Deserialize, Serialize};

/// A question about the project's structure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectQuery {
    pub entity: Entity,
    pub op: Op,
    /// All of them hold, in the order said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    /// How many in each package, folder, kind…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Order>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Limit>,
    /// The test sources: left out unless the question says.
    #[serde(default)]
    pub tests: Tests,
}

impl ProjectQuery {
    pub fn new(entity: Entity, op: Op) -> Self {
        ProjectQuery { entity, op, filters: Vec::new(), group: None, order: None, limit: None, tests: Tests::Exclude }
    }

    /// The same question with one more filter.
    pub fn with(mut self, filter: Filter) -> Self {
        self.filters.push(filter);
        self
    }

    /// Whether a filter (or a negated one) asks about `facet`.
    pub fn asks_facet(&self, facet: Facet) -> bool {
        fn has(f: &Filter, facet: Facet) -> bool {
            match f {
                Filter::Has { facet: x } => *x == facet,
                Filter::Not { filter } => has(filter, facet),
                _ => false,
            }
        }
        self.filters.iter().any(|f| has(f, facet))
    }

    /// The type kinds the question narrows to (`classi`, `interfacce e enum`), none when any kind will do.
    pub fn kinds(&self) -> &[Kind] {
        self.filters.iter().find_map(|f| if let Filter::Kinds { kinds } = f { Some(kinds.as_slice()) } else { None }).unwrap_or(&[])
    }
}

/// What a question counts or lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entity {
    /// Classes, interfaces, enums, records, annotation types ([`Filter::Kinds`] narrows).
    Types,
    Methods,
    Constructors,
    Fields,
    /// Enum constants and `static final` constants.
    Constants,
    Endpoints,
    Beans,
    Files,
    Folders,
    Packages,
}

/// The kinds of type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Class,
    Interface,
    Enum,
    Record,
    Annotation,
}

/// What to do with what is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Count,
    List,
}

/// The first or the last few, in the order asked (or the natural one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub n: u32,
    #[serde(default)]
    pub last: bool,
}

/// Which sources count: the code's, the tests', or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tests {
    #[default]
    Exclude,
    Only,
    Include,
}

/// What a type is for, by its stereotype or its name: a service, a controller…
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Service,
    Controller,
    Repository,
    Dao,
    Mapper,
    Entity,
    Dto,
    Config,
    Component,
    Exception,
    Action,
    Util,
}

impl Role {
    pub const ALL: [Role; 12] =
        [Role::Service, Role::Controller, Role::Repository, Role::Dao, Role::Mapper, Role::Entity, Role::Dto, Role::Config, Role::Component, Role::Exception, Role::Action, Role::Util];
}

/// A modifier of a declaration (visibility included).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Public,
    Protected,
    Private,
    /// No visibility written: visible in its package only.
    Package,
    Static,
    Abstract,
    Final,
    /// An interface's `default` method.
    Default,
}

/// What a declaration has or lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facet {
    Javadoc,
    /// An enum's constants.
    Constants,
    Methods,
    Fields,
    /// A test class named after it (`OrderServiceTest`).
    Tests,
    Params,
    Annotations,
    /// Something implements or extends it.
    Implementations,
    /// A method with a body (not abstract).
    Body,
    /// Anything in it: members for a type, statements for a method, files for a folder.
    Content,
}

/// What can be measured, compared and ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    Lines,
    Methods,
    Fields,
    Params,
    Constants,
    /// Bytes.
    Size,
    Files,
    Types,
    /// When it was last modified (seconds since the epoch): an order, not a comparison.
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cmp {
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
}

impl Cmp {
    pub fn holds(self, value: u64, n: u64) -> bool {
        match self {
            Cmp::Gt => value > n,
            Cmp::Ge => value >= n,
            Cmp::Lt => value < n,
            Cmp::Le => value <= n,
            Cmp::Eq => value == n,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameMatch {
    Starts,
    Contains,
    Ends,
    Equals,
}

/// The order: by a measure, or by name when none (`in ordine alfabetico`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure: Option<Measure>,
    #[serde(default)]
    pub descending: bool,
}

/// What a grouped question counts by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKey {
    Package,
    Folder,
    Module,
    Kind,
    Extension,
    /// The declaring class (members), the controller (endpoints).
    Owner,
    Annotation,
    Role,
}

/// Where a question about the place of the caret points: `questa classe`, `questo file`, `questa cartella`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Here {
    Class,
    File,
    Folder,
    Package,
}

/// One condition; a question holds all of its filters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Filter {
    /// The type is one of these kinds — for a member, its class is.
    Kinds { kinds: Vec<Kind> },
    /// The type plays the role — for a member, its class does.
    Role { role: Role },
    /// `in X`: a package or a folder of that name.
    Within { name: String },
    Folder { path: String },
    Package { name: String },
    Module { name: String },
    /// Declared in a file of this name (`nel file OrderService.java`).
    File { name: String },
    /// Members of this class, endpoints of this controller, constants of this enum.
    Owner { name: String },
    /// Where the caret is: resolved by whoever knows the file open in the editor.
    Here { place: Here },
    Annotated { name: String },
    Name { how: NameMatch, text: String },
    Extends { name: String },
    Implements { name: String },
    /// Extends or implements.
    Subtype { name: String },
    Modifier { modifier: Modifier },
    Has { facet: Facet },
    Extension { ext: String },
    /// A field's type, a method's return type, a bean's type, an endpoint's return.
    OfType { name: String },
    /// A parameter named so, of that type, or both.
    Param {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of_type: Option<String>,
    },
    Measure { measure: Measure, cmp: Cmp, n: u64 },
    /// An endpoint answering this HTTP method.
    Http { method: String },
    /// An endpoint whose route has this text.
    Path { text: String },
    /// A bean of a library, not of the project.
    Library,
    Not { filter: Box<Filter> },
}

impl Filter {
    pub fn not(self) -> Filter {
        match self {
            Filter::Not { filter } => *filter,
            other => Filter::Not { filter: Box::new(other) },
        }
    }
}
