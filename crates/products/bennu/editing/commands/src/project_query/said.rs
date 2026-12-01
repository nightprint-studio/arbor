//! A question said back in Italian — what the field shows it understood, and the title of the answer: `12 interfacce nel
//! package service`, `Metodi pubblici senza javadoc: 40`, `Classi per package`. Adjectives agree with the noun (`classi
//! astratte`, `metodi astratti`, `1 metodo pubblico`).

use super::model::{Cmp, Entity, Facet, Filter, GroupKey, Here, Kind, Measure, Modifier, NameMatch, Op, ProjectQuery, Role, Tests};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gender {
    M,
    F,
}

/// A noun in the singular and the plural, and its gender.
struct Noun {
    one: String,
    many: String,
    gender: Gender,
}

impl Noun {
    fn new(one: &str, many: &str, gender: Gender) -> Noun {
        Noun { one: one.into(), many: many.into(), gender }
    }

    fn of(&self, plural: bool) -> &str {
        if plural { &self.many } else { &self.one }
    }
}

fn kind_noun(k: Kind) -> Noun {
    match k {
        Kind::Class => Noun::new("classe", "classi", Gender::F),
        Kind::Interface => Noun::new("interfaccia", "interfacce", Gender::F),
        Kind::Enum => Noun::new("enum", "enum", Gender::M),
        Kind::Record => Noun::new("record", "record", Gender::M),
        Kind::Annotation => Noun::new("annotazione", "annotazioni", Gender::F),
    }
}

fn role_word(r: Role) -> &'static str {
    match r {
        Role::Service => "service",
        Role::Controller => "controller",
        Role::Repository => "repository",
        Role::Dao => "dao",
        Role::Mapper => "mapper",
        Role::Entity => "entità",
        Role::Dto => "dto",
        Role::Config => "configurazione",
        Role::Component => "componenti",
        Role::Exception => "eccezioni",
        Role::Action => "action",
        Role::Util => "utilità",
    }
}

/// A role as the noun a type is (`i service`, `le entità`, `le eccezioni`).
fn role_noun(r: Role) -> Noun {
    match r {
        Role::Entity => Noun::new("entità", "entità", Gender::F),
        Role::Config => Noun::new("classe di configurazione", "classi di configurazione", Gender::F),
        Role::Component => Noun::new("componente", "componenti", Gender::M),
        Role::Exception => Noun::new("eccezione", "eccezioni", Gender::F),
        Role::Util => Noun::new("classe di utilità", "classi di utilità", Gender::F),
        other => Noun::new(role_word(other), role_word(other), Gender::M),
    }
}

/// The roles a question asks for, as filters (not negated).
fn roles(q: &ProjectQuery) -> Vec<Role> {
    q.filters.iter().filter_map(|f| if let Filter::Role { role } = f { Some(*role) } else { None }).collect()
}

/// What the question counts, as a noun.
fn noun(q: &ProjectQuery) -> Noun {
    let mut n = match q.entity {
        Entity::Types => {
            let kinds = q.kinds();
            match (kinds, roles(q).as_slice()) {
                ([], [r, ..]) => role_noun(*r),
                ([], []) => Noun::new("tipo", "tipi", Gender::M),
                ([k], _) => kind_noun(*k),
                (many, _) => {
                    let nouns: Vec<Noun> = many.iter().map(|k| kind_noun(*k)).collect();
                    let gender = if nouns.iter().all(|n| n.gender == Gender::F) { Gender::F } else { Gender::M };
                    let join = |plural: bool| nouns.iter().map(|n| n.of(plural).to_string()).collect::<Vec<_>>().join(" e ");
                    Noun { one: join(false), many: join(true), gender }
                }
            }
        }
        Entity::Methods => Noun::new("metodo", "metodi", Gender::M),
        Entity::Constructors => Noun::new("costruttore", "costruttori", Gender::M),
        Entity::Fields => Noun::new("campo", "campi", Gender::M),
        Entity::Constants => Noun::new("costante", "costanti", Gender::F),
        Entity::Endpoints => Noun::new("endpoint", "endpoint", Gender::M),
        Entity::Beans => Noun::new("bean", "bean", Gender::M),
        Entity::Files => Noun::new("file", "file", Gender::M),
        Entity::Folders => Noun::new("cartella", "cartelle", Gender::F),
        Entity::Packages => Noun::new("package", "package", Gender::M),
    };
    if q.tests == Tests::Only {
        n.one.push_str(" di test");
        n.many.push_str(" di test");
    }
    n
}

/// An adjective in the form the noun wants: `pubblic` + `o`/`a`/`i`/`he`.
fn agree(stem: &str, endings: [&str; 4], g: Gender, plural: bool) -> String {
    let e = match (g, plural) {
        (Gender::M, false) => endings[0],
        (Gender::F, false) => endings[1],
        (Gender::M, true) => endings[2],
        (Gender::F, true) => endings[3],
    };
    format!("{stem}{e}")
}

fn modifier_said(m: Modifier, g: Gender, plural: bool) -> String {
    const O: [&str; 4] = ["o", "a", "i", "e"];
    match m {
        Modifier::Public => agree("pubblic", ["o", "a", "i", "he"], g, plural),
        Modifier::Private => agree("privat", O, g, plural),
        Modifier::Protected => agree("protett", O, g, plural),
        Modifier::Static => agree("static", ["o", "a", "i", "he"], g, plural),
        Modifier::Abstract => agree("astratt", O, g, plural),
        Modifier::Final => "final".into(),
        Modifier::Default => "default".into(),
        Modifier::Package => "package-private".into(),
    }
}

fn measure_unit(m: Measure) -> &'static str {
    match m {
        Measure::Lines => "righe",
        Measure::Methods => "metodi",
        Measure::Fields => "campi",
        Measure::Params => "parametri",
        Measure::Constants => "costanti",
        Measure::Size => "KB",
        Measure::Files => "file",
        Measure::Types => "classi",
        Measure::Modified => "data di modifica",
    }
}

fn amount(m: Measure, n: u64) -> String {
    match m {
        Measure::Size if n >= 1024 && n % 1024 == 0 => format!("{} KB", n / 1024),
        Measure::Size => format!("{n} byte"),
        other => format!("{n} {}", measure_unit(other)),
    }
}

fn facet_said(f: Facet, present: bool, g: Gender, plural: bool) -> String {
    let word = match f {
        Facet::Javadoc => "javadoc",
        Facet::Constants => "costanti",
        Facet::Methods => "metodi",
        Facet::Fields => "campi",
        Facet::Tests => "test",
        Facet::Params => "parametri",
        Facet::Annotations => "annotazioni",
        Facet::Implementations => "implementazioni",
        Facet::Body => "corpo",
        Facet::Content => return if present { format!("non {}", agree("vuot", ["o", "a", "i", "e"], g, plural)) } else { agree("vuot", ["o", "a", "i", "e"], g, plural) },
    };
    format!("{} {word}", if present { "con" } else { "senza" })
}

fn filter_said(f: &Filter, q: &ProjectQuery, g: Gender, plural: bool) -> Option<String> {
    let (inner, negated) = match f {
        Filter::Not { filter } => (filter.as_ref(), true),
        other => (other, false),
    };
    let not = if negated { "non " } else { "" };
    Some(match inner {
        Filter::Kinds { .. } => return None,
        // a role is the noun of a question about types (`i service`), or where members are (`nei service`)
        Filter::Role { role } if q.entity == Entity::Types && !negated => {
            if q.kinds().is_empty() && roles(q).first() == Some(role) {
                return None;
            }
            role_word(*role).to_string()
        }
        Filter::Role { role } => format!("{}nei {}", if negated { "non " } else { "" }, role_noun(*role).many),
        Filter::Within { name } => format!("{not}in {name}"),
        Filter::Folder { path } => format!("{not}nella cartella {path}"),
        Filter::Package { name } => format!("{not}nel package {name}"),
        Filter::Module { name } => format!("{not}nel modulo {name}"),
        Filter::File { name } => format!("{not}nel file {name}"),
        Filter::Owner { name } if q.entity == Entity::Types => format!("{not}dentro {name}"),
        Filter::Owner { name } => format!("{not}di {name}"),
        Filter::Here { place } => {
            let here = match place {
                Here::Class => "di questa classe",
                Here::File => "in questo file",
                Here::Folder => "in questa cartella",
                Here::Package => "in questo package",
            };
            format!("{not}{here}")
        }
        Filter::Annotated { name } => format!("{} @{name}", if negated { "senza" } else { "con" }),
        Filter::Name { how, text } => {
            let verb = match how {
                NameMatch::Starts => "iniziano con",
                NameMatch::Contains => "contengono",
                NameMatch::Ends => "finiscono con",
                NameMatch::Equals => return Some(format!("{not}di nome «{text}»")),
            };
            format!("che {not}{verb} «{text}»")
        }
        Filter::Extends { name } => format!("che {not}estendono {name}"),
        Filter::Implements { name } => format!("che {not}implementano {name}"),
        Filter::Subtype { name } => format!("che {not}estendono o implementano {name}"),
        Filter::Modifier { modifier } => format!("{not}{}", modifier_said(*modifier, g, plural)),
        Filter::Has { facet } => facet_said(*facet, !negated, g, plural),
        Filter::Extension { ext } if negated => format!("non .{ext}"),
        Filter::Extension { ext } => format!(".{ext}"),
        Filter::OfType { name } if q.entity == Entity::Methods => format!("che {not}restituiscono {name}"),
        Filter::OfType { name } => format!("{not}di tipo {name}"),
        Filter::Param { name, of_type } => {
            let what = match (name, of_type) {
                (Some(n), Some(t)) => format!("un parametro {n} di tipo {t}"),
                (Some(n), None) => format!("un parametro {n}"),
                (None, Some(t)) => format!("un parametro di tipo {t}"),
                (None, None) => "parametri".into(),
            };
            format!("{} {what}", if negated { "senza" } else { "con" })
        }
        Filter::Measure { measure, cmp, n } => {
            let how = match cmp {
                Cmp::Gt => "più di ",
                Cmp::Ge => "almeno ",
                Cmp::Lt => "meno di ",
                Cmp::Le => "al massimo ",
                Cmp::Eq => "",
            };
            format!("{not}con {how}{}", amount(*measure, *n))
        }
        Filter::Http { method } => format!("{not}{method}"),
        Filter::Path { text } => format!("{not}su {text}"),
        Filter::Library if negated => "del progetto".into(),
        Filter::Library => "delle librerie".into(),
        Filter::Not { .. } => return None,
    })
}

fn group_said(g: GroupKey) -> &'static str {
    match g {
        GroupKey::Package => "per package",
        GroupKey::Folder => "per cartella",
        GroupKey::Module => "per modulo",
        GroupKey::Kind => "per tipo",
        GroupKey::Extension => "per estensione",
        GroupKey::Owner => "per classe",
        GroupKey::Annotation => "per annotazione",
        GroupKey::Role => "per ruolo",
    }
}

/// The noun and its filters: `interfacce pubbliche nel package service senza javadoc`, in the number asked.
fn described(q: &ProjectQuery, plural: bool) -> String {
    let n = noun(q);
    let mut parts = vec![n.of(plural).to_string()];
    // what is said right after the noun first: the extension, the method, the modifiers, a role of the type
    let first = |f: &Filter| matches!(f, Filter::Extension { .. } | Filter::Http { .. } | Filter::Modifier { .. } | Filter::Role { .. });
    for f in q.filters.iter().filter(|f| first(f)).chain(q.filters.iter().filter(|f| !first(f))) {
        if let Some(s) = filter_said(f, q, n.gender, plural) {
            parts.push(s);
        }
    }
    if let Some(o) = q.order {
        let from = if n.gender == Gender::F { "dalle più" } else { "dai più" };
        let adjective = |stem: &str, endings: [&str; 4]| format!("{from} {}", agree(stem, endings, n.gender, true));
        parts.push(match (o.measure, o.descending) {
            (None, _) => "in ordine alfabetico".into(),
            (Some(Measure::Lines), true) => adjective("lungh", ["o", "a", "i", "e"]),
            (Some(Measure::Lines), false) => adjective("cort", ["o", "a", "i", "e"]),
            (Some(Measure::Size), true) => adjective("grand", ["e", "e", "i", "i"]),
            (Some(Measure::Size), false) => adjective("piccol", ["o", "a", "i", "e"]),
            (Some(Measure::Modified), true) => adjective("recent", ["e", "e", "i", "i"]),
            (Some(Measure::Modified), false) => adjective("vecch", ["io", "ia", "i", "ie"]),
            (Some(m), true) => format!("per numero di {}", measure_unit(m)),
            (Some(m), false) => format!("per numero di {}, dal più basso", measure_unit(m)),
        });
    }
    // a file is counted test or not: said only of the code
    if q.tests == Tests::Include && !matches!(q.entity, Entity::Files | Entity::Folders) {
        parts.push("(test inclusi)".into());
    }
    parts.join(" ")
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// `i primi 10`, `le ultime 5`: a cut, agreeing with the noun.
fn cut(q: &ProjectQuery) -> String {
    let f = noun(q).gender == Gender::F;
    q.limit
        .map(|l| {
            let words = match (l.last, f) {
                (false, false) => "i primi",
                (false, true) => "le prime",
                (true, false) => "gli ultimi",
                (true, true) => "le ultime",
            };
            format!("{words} {} ", l.n)
        })
        .unwrap_or_default()
}

/// What was understood, as the field says it: `conta: interfacce nel package service`, `elenca: metodi pubblici senza
/// javadoc`, `elenca: i primi 10 file dai più grandi`.
pub fn understood(q: &ProjectQuery) -> String {
    let what = described(q, true);
    let cut = cut(q);
    let group = q.group.map(|g| format!(" {}", group_said(g))).unwrap_or_default();
    match q.op {
        Op::Count => format!("conta: {cut}{what}{group}"),
        Op::List => format!("elenca: {cut}{what}{group}"),
    }
}

/// The title of a count: `12 interfacce nel package service`, `1 metodo pubblico`.
pub fn count_title(q: &ProjectQuery, n: usize) -> String {
    format!("{n} {}", described(q, n != 1))
}

/// The title of a list: `Interfacce nel package service: 12`.
pub fn list_title(q: &ProjectQuery, n: usize) -> String {
    let cut = cut(q);
    if cut.is_empty() { format!("{}: {n}", capital(&described(q, true))) } else { capital(&format!("{cut}{}", described(q, true))) }
}

/// The title of a grouped count: `Classi per package — 8 package, 120 classi`.
pub fn group_title(q: &ProjectQuery, groups: usize, n: usize) -> String {
    let g = q.group.map(group_said).unwrap_or("");
    format!("{} {g} — {groups} gruppi, {n} in tutto", capital(&described(q, true)))
}

/// What a question that found nothing says.
pub fn none_title(q: &ProjectQuery) -> String {
    format!("Nessun risultato: {}", described(q, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_query::model::{Limit, Order};

    #[test]
    fn titles_agree_with_their_noun() {
        let q = ProjectQuery::new(Entity::Types, Op::Count).with(Filter::Kinds { kinds: vec![Kind::Interface] }).with(Filter::Package { name: "service".into() });
        assert_eq!(count_title(&q, 12), "12 interfacce nel package service");
        assert_eq!(count_title(&q, 1), "1 interfaccia nel package service");
        let m = ProjectQuery::new(Entity::Methods, Op::List).with(Filter::Modifier { modifier: Modifier::Public }).with(Filter::Has { facet: Facet::Javadoc }.not());
        assert_eq!(list_title(&m, 40), "Metodi pubblici senza javadoc: 40");
        assert_eq!(count_title(&m, 1), "1 metodo pubblico senza javadoc");
        let c = ProjectQuery::new(Entity::Types, Op::List).with(Filter::Kinds { kinds: vec![Kind::Class] }).with(Filter::Modifier { modifier: Modifier::Abstract });
        assert_eq!(list_title(&c, 3), "Classi astratte: 3");
    }

    #[test]
    fn roles_are_the_noun_or_the_place() {
        let s = ProjectQuery::new(Entity::Types, Op::Count).with(Filter::Role { role: Role::Service });
        assert_eq!(count_title(&s, 4), "4 service");
        let m = ProjectQuery::new(Entity::Methods, Op::List).with(Filter::Role { role: Role::Service }).with(Filter::Measure { measure: Measure::Lines, cmp: Cmp::Gt, n: 80 });
        assert_eq!(list_title(&m, 2), "Metodi nei service con più di 80 righe: 2");
        let e = ProjectQuery::new(Entity::Types, Op::List).with(Filter::Role { role: Role::Entity }).with(Filter::Has { facet: Facet::Tests }.not());
        assert_eq!(list_title(&e, 2), "Entità senza test: 2");
    }

    #[test]
    fn files_extensions_orders_and_cuts() {
        let mut f = ProjectQuery::new(Entity::Files, Op::List).with(Filter::Extension { ext: "jsp".into() }).with(Filter::Within { name: "webapp".into() });
        assert_eq!(count_title(&f, 3), "3 file .jsp in webapp");
        f.order = Some(Order { measure: Some(Measure::Size), descending: true });
        f.limit = Some(Limit { n: 10, last: false });
        assert_eq!(list_title(&f, 10), "I primi 10 file .jsp in webapp dai più grandi");
        assert_eq!(understood(&f), "elenca: i primi 10 file .jsp in webapp dai più grandi");
        let mut c = ProjectQuery::new(Entity::Types, Op::List).with(Filter::Kinds { kinds: vec![Kind::Class] });
        c.order = Some(Order { measure: Some(Measure::Lines), descending: true });
        assert_eq!(list_title(&c, 4), "Classi dalle più lunghe: 4");
        c.order = Some(Order { measure: Some(Measure::Methods), descending: true });
        assert_eq!(list_title(&c, 4), "Classi per numero di metodi: 4");
        c.limit = Some(Limit { n: 2, last: false });
        assert_eq!(list_title(&c, 2), "Le prime 2 classi per numero di metodi");
    }
}
