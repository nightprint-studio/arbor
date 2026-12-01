//! The one executor: rows in, the answer out. Every question about the project's structure — whatever it is about,
//! however it is filtered, counted, grouped, ordered or cut — is answered here, the same way.
//!
//! A name said with a typo (`@Transactonal`, `OrderServise`) is read as the one the project has, when one alone is near,
//! and the answer says so.

use std::collections::{BTreeMap, HashSet};

use super::model::{Entity, Facet, Filter, GroupKey, Here, Kind, Measure, NameMatch, Op, ProjectQuery, Tests};
use super::rows::{simple, Row};
use super::said;
use crate::outcome::{reason, FoundItem, Outcome, Reason, Silent};

/// At most this many things listed: a question that finds more says so, and asks to be narrowed.
const MAX: usize = 60;
/// At most this many groups said.
const MAX_GROUPS: usize = 40;

/// Where a question is asked from: the project's root (paths are said from there) and the file open in the editor (what
/// `questa classe`, `questa cartella` mean).
#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    pub root: &'a str,
    pub here: Option<&'a str>,
}

/// What the rows say as a whole: which types have a test, which are implemented or extended, where the caret's file is.
struct Facts {
    root: String,
    tested: HashSet<String>,
    implemented: HashSet<String>,
    here: Option<HereInfo>,
}

/// The file open in the editor, as the rows know it.
struct HereInfo {
    file: String,
    dir: String,
    package: Option<String>,
    classes: Vec<String>,
}

fn norm(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

impl Facts {
    fn of(rows: &[&Row], ctx: Context) -> Facts {
        let root = norm(ctx.root);
        let mut tested = HashSet::new();
        let mut implemented = HashSet::new();
        for r in rows.iter().filter(|r| r.entity == Entity::Types) {
            if r.test {
                for suffix in ["Test", "Tests", "IT", "TestCase", "Spec"] {
                    if let Some(base) = r.name.strip_suffix(suffix).filter(|b| !b.is_empty()) {
                        tested.insert(base.to_string());
                    }
                }
            }
            for s in r.extends.iter().chain(&r.implements) {
                implemented.insert(s.clone());
            }
        }
        let here = ctx.here.map(|h| {
            let file = norm(h);
            let in_file: Vec<&Row> = rows.iter().copied().filter(|r| r.entity == Entity::Types && norm(&r.file) == file).collect();
            HereInfo {
                dir: file.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string()),
                package: in_file.first().map(|r| r.package.clone()),
                classes: in_file.iter().filter(|r| r.owner.is_empty()).map(|r| r.name.clone()).collect(),
                file,
            }
        });
        Facts { root, tested, implemented, here }
    }

    /// A path from the project's root, as written (`src/main/webapp/index.jsp`); the root compared case aside.
    fn rel(&self, file: &str) -> String {
        let f = file.replace('\\', "/");
        let cut = self.root.len();
        if f.len() >= cut && f.is_char_boundary(cut) && f[..cut].to_lowercase() == self.root {
            f[cut..].trim_start_matches('/').to_string()
        } else {
            f
        }
    }

    /// The folder a row is in, from the root (a folder's own path, for a folder).
    fn dir(&self, r: &Row) -> String {
        let rel = self.rel(&r.file);
        if r.entity == Entity::Folders { rel } else { rel.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string()) }
    }
}

/// Whether the words of `want` (split at `/`, `\`, `.`) stand in a row in `have`'s, case aside.
fn segments_in(have: &str, want: &str, sep: &[char]) -> bool {
    let have: Vec<String> = have.split(sep).filter(|s| !s.is_empty()).map(str::to_lowercase).collect();
    let want: Vec<String> = want.split(sep).filter(|s| !s.is_empty()).map(str::to_lowercase).collect();
    !want.is_empty() && have.windows(want.len()).any(|w| w == want.as_slice())
}

fn same_name(have: &str, want: &str) -> bool {
    let want = want.trim_start_matches('@');
    have.eq_ignore_ascii_case(want) || simple(have).eq_ignore_ascii_case(simple(want))
}

/// A type as written against one asked by its simple name: `List<Order>` is a `List`, `java.lang.Long` a `Long`.
fn same_type(written: &str, asked: &str) -> bool {
    let w = written.replace(' ', "");
    w.eq_ignore_ascii_case(&asked.replace(' ', "")) || simple(&w).eq_ignore_ascii_case(simple(asked))
}

fn name_matches(name: &str, how: NameMatch, text: &str) -> bool {
    let (n, t) = (name.to_lowercase(), text.to_lowercase());
    match how {
        NameMatch::Starts => n.starts_with(&t),
        NameMatch::Contains => n.contains(&t),
        NameMatch::Ends => n.ends_with(&t) || n.rsplit_once('.').is_some_and(|(stem, _)| stem.ends_with(&t)),
        NameMatch::Equals => n == t || n.rsplit_once('.').is_some_and(|(stem, _)| stem == t),
    }
}

fn has(r: &Row, facet: Facet, facts: &Facts) -> bool {
    match facet {
        Facet::Javadoc | Facet::Body | Facet::Content => r.has.contains(&facet),
        Facet::Constants => r.measures.constants > 0,
        Facet::Methods => r.measures.methods > 0,
        Facet::Fields => r.measures.fields > 0,
        Facet::Params => r.measures.params > 0,
        Facet::Annotations => !r.annotations.is_empty(),
        Facet::Tests => r.test || facts.tested.contains(&r.name) || r.name.strip_suffix("Impl").is_some_and(|b| facts.tested.contains(b)),
        Facet::Implementations => facts.implemented.contains(&r.name),
    }
}

fn keeps(f: &Filter, r: &Row, facts: &Facts) -> bool {
    let package = || if r.entity == Entity::Packages { r.name.as_str() } else { r.package.as_str() };
    match f {
        // an empty method has a body with nothing in it: an abstract one is not empty, it has none
        Filter::Not { filter } if matches!(**filter, Filter::Has { facet: Facet::Content }) && matches!(r.entity, Entity::Methods | Entity::Constructors) => {
            r.has.contains(&Facet::Body) && !r.has.contains(&Facet::Content)
        }
        // a class without a test is a class a test could be written for: not an interface, not an abstract class
        Filter::Not { filter } if matches!(**filter, Filter::Has { facet: Facet::Tests }) && r.entity == Entity::Types => {
            r.kind == Some(Kind::Class) && !r.modifiers.contains(&super::model::Modifier::Abstract) && !has(r, Facet::Tests, facts)
        }
        Filter::Not { filter } => !keeps(filter, r, facts),
        Filter::Kinds { kinds } => r.kind.is_some_and(|k| kinds.contains(&k)),
        Filter::Role { role } => r.roles.contains(role),
        Filter::Within { name } => segments_in(package(), name, &['.']) || segments_in(&facts.dir(r), name, &['/', '\\']),
        Filter::Folder { path } => segments_in(&facts.dir(r), path, &['/', '\\']),
        Filter::Module { name } => segments_in(&facts.dir(r), name, &['/', '\\']),
        Filter::Package { name } => segments_in(package(), name, &['.']),
        Filter::File { name } => name_matches(r.file.rsplit(['/', '\\']).next().unwrap_or(""), NameMatch::Equals, name),
        Filter::Owner { name } => same_name(&r.owner, name),
        Filter::Here { place } => match &facts.here {
            None => false,
            Some(h) => match place {
                Here::File => norm(&r.file) == h.file,
                Here::Folder => norm(&r.file).rsplit_once('/').is_some_and(|(d, _)| d == h.dir) || r.entity == Entity::Folders && norm(&r.file) == h.dir,
                Here::Package => h.package.as_deref().is_some_and(|p| package() == p),
                Here::Class if r.entity == Entity::Types => h.classes.contains(&r.name) || h.classes.contains(&r.owner),
                Here::Class => h.classes.contains(&r.owner),
            },
        },
        Filter::Annotated { name } => r.annotations.iter().any(|a| same_name(a, name)),
        Filter::Name { how, text } => name_matches(&r.name, *how, text),
        Filter::Extends { name } => r.extends.iter().any(|e| same_name(e, name)),
        Filter::Implements { name } => r.implements.iter().any(|e| same_name(e, name)),
        Filter::Subtype { name } => r.extends.iter().chain(&r.implements).any(|e| same_name(e, name)),
        Filter::Modifier { modifier } => r.modifiers.contains(modifier),
        Filter::Has { facet } => has(r, *facet, facts),
        Filter::Extension { ext } => r.ext.eq_ignore_ascii_case(ext.trim_start_matches('.')),
        Filter::OfType { name } => same_type(&r.type_text, name),
        Filter::Param { name, of_type } => r.params.iter().any(|(t, n)| {
            name.as_deref().is_none_or(|x| n.to_lowercase().contains(&x.to_lowercase())) && of_type.as_deref().is_none_or(|x| same_type(t, x))
        }),
        Filter::Measure { measure, cmp, n } => cmp.holds(r.measures.get(*measure), *n),
        // no method mapped: the endpoint answers every one
        Filter::Http { method } => r.http.is_empty() || r.http.iter().any(|m| m.eq_ignore_ascii_case(method)),
        Filter::Path { text } => r.route.to_lowercase().contains(&text.to_lowercase()),
        Filter::Library => r.library,
    }
}

/// The names a filter of this kind can mean, as the project has them.
fn known_names(f: &Filter, rows: &[&Row]) -> Vec<String> {
    let mut out: Vec<String> = match f {
        Filter::Annotated { .. } => rows.iter().flat_map(|r| r.annotations.iter().cloned()).collect(),
        Filter::Owner { .. } => rows.iter().filter(|r| r.entity == Entity::Types).map(|r| r.name.clone()).collect(),
        Filter::Extends { .. } | Filter::Implements { .. } | Filter::Subtype { .. } => {
            rows.iter().flat_map(|r| r.extends.iter().chain(&r.implements).cloned()).chain(rows.iter().filter(|r| r.entity == Entity::Types).map(|r| r.name.clone())).collect()
        }
        _ => Vec::new(),
    };
    out.sort();
    out.dedup();
    out
}

/// A name said with a typo, read as the one name of the project it is near.
fn resolve(f: Filter, rows: &[&Row], why: &mut Vec<Reason>) -> Filter {
    let named = |f: &Filter| match f {
        Filter::Annotated { name } | Filter::Owner { name } | Filter::Extends { name } | Filter::Implements { name } | Filter::Subtype { name } => Some(name.trim_start_matches('@').to_string()),
        _ => None,
    };
    if let Filter::Not { filter } = f {
        return resolve(*filter, rows, why).not();
    }
    let Some(said) = named(&f) else { return f };
    let known = known_names(&f, rows);
    if known.iter().any(|k| same_name(k, &said)) {
        return f;
    }
    let lower: Vec<String> = known.iter().map(|k| k.to_lowercase()).collect();
    let Some(near) = arbor_phrase::prelude::unique_near(&said.to_lowercase(), lower.iter().map(String::as_str)) else { return f };
    let Some(name) = known.iter().find(|k| k.to_lowercase() == near).cloned() else { return f };
    why.push(reason(format!("«{said}» letto come «{name}», il nome del progetto più vicino"), 0.9));
    match f {
        Filter::Annotated { .. } => Filter::Annotated { name },
        Filter::Owner { .. } => Filter::Owner { name },
        Filter::Extends { .. } => Filter::Extends { name },
        Filter::Implements { .. } => Filter::Implements { name },
        Filter::Subtype { .. } => Filter::Subtype { name },
        other => other,
    }
}

/// Whether a row is in the sources a question counts.
fn counted(q: &ProjectQuery, r: &Row) -> bool {
    match q.tests {
        Tests::Exclude => !r.test,
        Tests::Only => r.test,
        Tests::Include => true,
    }
}

/// The packages, made from the top-level types in the sources counted: one row each, with how many types it holds.
fn package_rows(q: &ProjectQuery, rows: &[&Row]) -> Vec<Row> {
    let mut packages: BTreeMap<String, Row> = BTreeMap::new();
    for t in rows.iter().filter(|r| r.entity == Entity::Types && r.owner.is_empty() && counted(q, r)) {
        let p = packages.entry(t.package.clone()).or_insert_with(|| {
            let mut r = Row::new(Entity::Packages, if t.package.is_empty() { "(default)" } else { t.package.as_str() });
            r.file = t.file.clone();
            r.line = t.line;
            r.test = t.test;
            r
        });
        p.measures.types += 1;
    }
    packages
        .into_values()
        .map(|mut p| {
            p.detail = format!("{} tipi", p.measures.types);
            p
        })
        .collect()
}

/// The order asked, or the natural one: by the measure compared (the most first), else by name or path.
fn sort(q: &ProjectQuery, rows: &mut [&Row], facts: &Facts) {
    let compared = q.filters.iter().find_map(|f| if let Filter::Measure { measure, .. } = f { Some(*measure) } else { None });
    let path_like = matches!(q.entity, Entity::Files | Entity::Folders);
    let by_name = |a: &&Row, b: &&Row| if path_like { facts.rel(&a.file).cmp(&facts.rel(&b.file)) } else { a.label.to_lowercase().cmp(&b.label.to_lowercase()) };
    match (q.order, compared) {
        (Some(o), _) => match o.measure {
            Some(m) => rows.sort_by(|a, b| {
                let c = a.measures.get(m).cmp(&b.measures.get(m));
                (if o.descending { c.reverse() } else { c }).then_with(|| by_name(a, b))
            }),
            None => rows.sort_by(|a, b| if o.descending { by_name(b, a) } else { by_name(a, b) }),
        },
        (None, Some(m)) => rows.sort_by(|a, b| b.measures.get(m).cmp(&a.measures.get(m)).then_with(|| by_name(a, b))),
        (None, None) => rows.sort_by(by_name),
    }
}

fn item(r: &Row, facts: &Facts) -> FoundItem {
    let label = match r.entity {
        Entity::Files | Entity::Folders => facts.rel(&r.file).to_string(),
        _ => r.label.clone(),
    };
    let detail = match r.entity {
        Entity::Files => format!("{}{}", size(r.measures.size), if r.measures.lines > 0 { format!(" · {} righe", r.measures.lines) } else { String::new() }),
        Entity::Folders => format!("{} file · {}", r.measures.files, size(r.measures.size)),
        _ => r.detail.clone(),
    };
    // a folder opens nowhere: its first file is not what was asked
    let file = if r.entity == Entity::Folders { String::new() } else { r.file.clone() };
    FoundItem { label, detail, file, line: r.line }
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1024 * 1024 => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
        b if b >= 1024 => format!("{:.1} KB", b as f64 / 1024.0),
        b => format!("{b} byte"),
    }
}

fn kind_word(k: Option<Kind>) -> String {
    match k {
        Some(Kind::Class) => "classi",
        Some(Kind::Interface) => "interfacce",
        Some(Kind::Enum) => "enum",
        Some(Kind::Record) => "record",
        Some(Kind::Annotation) => "annotazioni",
        None => "altro",
    }
    .into()
}

/// The groups a row counts in (an annotation each, a role each — or the one place it is in).
fn groups_of(r: &Row, g: GroupKey, facts: &Facts) -> Vec<String> {
    let none = |v: Vec<String>, what: &str| if v.is_empty() { vec![format!("(nessun{what})")] } else { v };
    match g {
        GroupKey::Package => vec![if r.package.is_empty() { "(default)".into() } else { r.package.clone() }],
        GroupKey::Folder => vec![if facts.dir(r).is_empty() { "(radice)".into() } else { facts.dir(r) }],
        GroupKey::Module => vec![facts.dir(r).split('/').next().filter(|s| !s.is_empty()).unwrap_or("(radice)").to_string()],
        GroupKey::Kind => vec![kind_word(r.kind)],
        GroupKey::Extension => vec![if r.ext.is_empty() { "(senza estensione)".into() } else { format!(".{}", r.ext) }],
        GroupKey::Owner => vec![if r.owner.is_empty() { "(nessuna)".into() } else { r.owner.clone() }],
        GroupKey::Annotation => none(r.annotations.iter().map(|a| format!("@{a}")).collect(), "a annotazione"),
        GroupKey::Role => none(r.roles.iter().map(|x| format!("{x:?}").to_lowercase()).collect(), " ruolo"),
    }
}

fn grouped(q: &ProjectQuery, rows: &[&Row], g: GroupKey, facts: &Facts, why: Vec<Reason>) -> Outcome {
    let mut groups: BTreeMap<String, Vec<&Row>> = BTreeMap::new();
    for r in rows {
        for key in groups_of(r, g, facts) {
            groups.entry(key).or_default().push(r);
        }
    }
    let mut ranked: Vec<(String, Vec<&Row>)> = groups.into_iter().collect();
    ranked.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    let mut lines: Vec<String> = ranked
        .iter()
        .take(MAX_GROUPS)
        .map(|(key, members)| {
            let names: Vec<&str> = members.iter().take(3).map(|r| r.name.as_str()).collect();
            let more = if members.len() > 3 { ", …" } else { "" };
            format!("{key} — {} ({}{more})", members.len(), names.join(", "))
        })
        .collect();
    if ranked.len() > MAX_GROUPS {
        lines.push(format!("… e altri {} gruppi", ranked.len() - MAX_GROUPS));
    }
    Outcome::Answer { title: said::group_title(q, ranked.len(), rows.len()), lines, learn: None, why }
}

/// The answer to `q` over `rows`.
pub fn run(q: &ProjectQuery, rows: &[&Row], ctx: Context) -> Outcome {
    let mut why: Vec<Reason> = vec![reason(format!("dal codice del progetto: {}", said::understood(q)), 0.95)];
    if ctx.here.is_none() && q.filters.iter().any(|f| matches!(f, Filter::Here { .. }) || matches!(f, Filter::Not { filter } if matches!(**filter, Filter::Here { .. }))) {
        return Outcome::Silent(Silent::plain("«questa classe», «questo file», «questa cartella» si chiedono dall’editor, con un file aperto"));
    }
    let filters: Vec<Filter> = q.filters.iter().cloned().map(|f| resolve(f, rows, &mut why)).collect();
    let q = ProjectQuery { filters, ..q.clone() };
    let facts = Facts::of(rows, ctx);
    // the packages are made from the types; everything else is a row of its own
    let packages = if q.entity == Entity::Packages { package_rows(&q, rows) } else { Vec::new() };
    let population: Vec<&Row> = if q.entity == Entity::Packages { packages.iter().collect() } else { rows.iter().copied().filter(|r| r.entity == q.entity && counted(&q, r)).collect() };
    let mut kept: Vec<&Row> = population.into_iter().filter(|r| q.filters.iter().all(|f| keeps(f, r, &facts))).collect();
    sort(&q, &mut kept, &facts);
    if let Some(g) = q.group {
        return grouped(&q, &kept, g, &facts, why);
    }
    if let (Some(l), Op::List) = (q.limit, q.op) {
        let n = (l.n as usize).min(kept.len());
        kept = if l.last { kept[kept.len() - n..].to_vec() } else { kept[..n].to_vec() };
    }
    let total = kept.len();
    if total == 0 {
        let title = if q.op == Op::Count { said::count_title(&q, 0) } else { said::none_title(&q) };
        return Outcome::Answer { title, lines: vec![format!("Cercato: {}.", said::understood(&q))], learn: None, why };
    }
    let mut title = if q.op == Op::Count { said::count_title(&q, total) } else { said::list_title(&q, total) };
    if total > MAX {
        title.push_str(&format!(" — i primi {MAX}: restringi la domanda per vederli tutti"));
    }
    let items = kept.iter().take(MAX).map(|r| item(r, &facts)).collect();
    Outcome::Found { title, items, why }
}

/// The measure a question needs counted that the rows do not carry unless asked (a file's lines): the backend counts
/// it then.
pub fn needs(q: &ProjectQuery, m: Measure) -> bool {
    let in_filter = |f: &Filter| matches!(f, Filter::Measure { measure, .. } if *measure == m) || matches!(f, Filter::Not { filter } if matches!(**filter, Filter::Measure { measure, .. } if measure == m));
    q.filters.iter().any(in_filter) || q.order.is_some_and(|o| o.measure == Some(m))
}
