//! Questions about the project's structure, read by one generic layer instead of one reader each:
//!
//! - **what** — classes, interfaces, enums, records, annotation types, methods, constructors, fields, constants,
//!   endpoints, beans, files, folders, packages; and the roles a type plays (`service`, `controller`, `entità`), tests;
//! - **what to do** — count, list, the first or last few (`i primi 10`), grouped (`per package`), in an order (`i più
//!   lunghi`, `con più metodi`);
//! - **filtered how** — composable filters: where (`nella cartella X`, `nel package X`, `nel modulo X`, `di OrderService`,
//!   `questa classe`), annotations carried or lacking, names that start, contain or end with something, supertypes,
//!   modifiers, what a declaration has or lacks (javadoc, constants, tests, parameters…), an extension, a type, a size.
//!
//! [`read`] takes a sentence (Italian or English, typos and shorthand included) to a [`ProjectQuery`] — or to nothing
//! when a word is left it does not understand, so the readers after it have the sentence. The question crosses the seam
//! as `Lookup::Query`; the backend makes the [`Row`]s (from the parsed Java files, the file list, the endpoint index, the
//! beans) and [`run`] answers.
//!
//! Examples: `contami la lista di interfacce`, `conta i file nella cartella docs`, `quante interfacce nel package service`,
//! `elenca gli enum senza costanti`, `conta i file .jsp in webapp`, `classi che estendono BaseService nel modulo core`,
//! `metodi pubblici senza javadoc`, `how many interfaces are there`, `le 5 classi con più metodi`, `classi per package`.

mod fits;
mod model;
mod read;
mod rows;
mod run;
mod said;
pub(crate) mod vocab;

#[cfg(test)]
mod tests;

pub use fits::fits;
pub use model::{Cmp, Entity, Facet, Filter, GroupKey, Here, Kind, Limit, Measure, Modifier, NameMatch, Op, Order, ProjectQuery, Role, Tests};
pub use read::{read, read_with, unread, Reading};
pub use rows::{bean_row, endpoint_row, file_row, folder_row, java_rows, plays, role_named, roles_of, BeanFacts, EndpointFacts, Measures, Row};
pub use run::{needs, run, Context};
pub use said::understood;
pub use vocab::names_structure;
