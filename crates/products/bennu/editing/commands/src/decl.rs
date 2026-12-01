//! The project's declarations, as far as a command needs them: classes with their methods, fields, enum constants, builders and
//! supertypes. Read from source with tree-sitter — what a command names is almost always the project's own code — and kept as
//! plain data, so the engine runs on a hand-written `Decls` in tests just as well.

use std::collections::HashMap;

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use crate::words::subwords;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Class,
    Interface,
    Enum,
    Record,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Method {
    pub name: String,
    /// `(type, name)`; the type simple, a collection keeping its element (`List<Segment>`).
    pub params: Vec<(String, String)>,
    /// The return type, simple (`List`, `long`).
    pub ret: String,
    /// The return type as written (`List<Message>`).
    pub full_ret: String,
    pub is_static: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Class {
    pub name: String,
    /// `demo.MessageService`; nested types `demo.CustomerQuery.Builder`.
    pub fqcn: String,
    /// The enclosing type of a nested one (`CustomerQuery` for its `Builder`).
    pub outer: Option<String>,
    pub kind: Kind,
    pub constants: Vec<String>,
    /// `static final` fields (an interface's fields are all of them): `(type, name)` — the constants legacy code passes
    /// where newer code passes an enum (`Costanti.STATO_BOZZA`).
    pub statics: Vec<(String, String)>,
    pub methods: Vec<Method>,
    /// `(type, name)`, static fields left out (a record's components included).
    pub fields: Vec<(String, String)>,
    pub annotations: Vec<String>,
    /// Superclass and interfaces as written: `JpaRepository<Message, Long>`.
    pub supertypes: Vec<String>,
    pub file: String,
    /// Words the project says a member with, beside its name: a field's, a method's or a constant's javadoc, an enum
    /// constant's label (`SOSPESA("Sospesa temporaneamente")`), a text constant's value, a column's name, a label file's text.
    pub aliases: HashMap<String, Vec<String>>,
    /// An enum constant's literal arguments, as written (`AMMINISTRATIVA("AMM", 3)` → `AMM`): the codes the data holds, which
    /// a command names as often as the constant itself. Numbers alone are left out — too many words are numbers.
    pub values: HashMap<String, Vec<String>>,
    /// Read from a jar, not from the project's sources: it has the members a call needs (a builder's setters, an enum's
    /// constants), but it is no service of the project unless the project holds one.
    pub library: bool,
}

impl Class {
    pub fn is_enum(&self) -> bool {
        self.kind == Kind::Enum
    }

    pub fn lombok_builder(&self) -> bool {
        self.annotations.iter().any(|a| a == "Builder" || a == "SuperBuilder")
    }
}

/// Words that say what a class is for, not what it is about: `MessageService` is about `message`.
const ROLE_WORDS: &[&str] = &[
    "service", "services", "impl", "controller", "repository", "repo", "dao", "client", "manager", "api", "facade", "adapter", "helper", "port", "gateway",
    "mapper", "converter", "handler", "provider", "store", "bean", "ejb", "business", "logic", "bo", "bl",
];

/// The words of a class's name that say what it is about.
pub fn subject_of(class: &str) -> Vec<String> {
    subwords(class).into_iter().filter(|w| !ROLE_WORDS.contains(&w.as_str())).collect()
}

#[derive(Debug, Default, Clone)]
pub struct Decls {
    /// By simple name; a nested type is also reachable as `Outer.Inner`.
    /// Ordered by name, so whatever walks them ([`Decls::all`]) meets them in the same order every run: a command must not
    /// answer one way today and another tomorrow because a hash map was seeded differently.
    pub classes: std::collections::BTreeMap<String, Vec<Class>>,
    /// Lookups built once from the classes (every change resets them): a command reads every word against them.
    pub(crate) caches: Caches,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Caches {
    pub(crate) constants: std::sync::OnceLock<ConstIndex>,
    pub(crate) vocabulary: std::sync::OnceLock<std::collections::HashSet<String>>,
    /// The vocabulary by lemma: `uomo` → the project's words that are a form of it (see `fuzzy::by_lemma`).
    pub(crate) lemmas: std::sync::OnceLock<HashMap<String, Vec<String>>>,
}

/// Every constant a value can be (enum constants, `static final` of a value type), found by the forms a word may take.
#[derive(Debug, Default, Clone)]
pub(crate) struct ConstIndex {
    /// (owner, constant, the type it is a value of)
    pub(crate) entries: Vec<(String, String, String)>,
    /// the constant's name without underscores, lower case — and its singular and Italian stem
    pub(crate) by_key: HashMap<String, Vec<usize>>,
    /// the last word of a name of several (`bozza` for `STATO_BOZZA`)
    pub(crate) by_tail: HashMap<String, Vec<usize>>,
    /// an enum constant's literal value ([`value_key`] of `"AMM"` for `AMMINISTRATIVA("AMM")`): said, it names the constant
    /// as surely as its name
    pub(crate) by_value: HashMap<String, Vec<usize>>,
}

impl ConstIndex {
    fn build(decls: &Decls) -> Self {
        const VALUE_TYPES: &[&str] = &["String", "int", "long", "short", "Integer", "Long", "Short", "char", "Character"];
        let mut ix = ConstIndex::default();
        for c in decls.all() {
            let enums = c.constants.iter().filter(|_| c.is_enum()).map(|k| (k.clone(), c.name.clone()));
            let statics = c
                .statics
                .iter()
                .filter(|(t, n)| VALUE_TYPES.contains(&t.as_str()) && n.chars().all(|x| x.is_ascii_uppercase() || x.is_ascii_digit() || x == '_'))
                .map(|(t, n)| (n.clone(), t.clone()));
            for (k, ty) in enums.chain(statics) {
                let i = ix.entries.len();
                let plain = k.to_lowercase().replace('_', "");
                for key in [plain.clone(), crate::words::singular(&plain), crate::words::stem_it(&plain).to_string()] {
                    let v = ix.by_key.entry(key).or_default();
                    if v.last() != Some(&i) {
                        v.push(i);
                    }
                }
                if k.contains('_') {
                    if let Some(last) = subwords(&k).last() {
                        ix.by_tail.entry(last.clone()).or_default().push(i);
                    }
                }
                // the words the project says it with (its label, its value, its documentation), and their stems
                for w in c.aliases.get(&k).into_iter().flatten() {
                    for key in [w.clone(), crate::words::stem_it(w).to_string()] {
                        let v = ix.by_tail.entry(key).or_default();
                        if v.last() != Some(&i) {
                            v.push(i);
                        }
                    }
                }
                for v in c.values.get(&k).into_iter().flatten() {
                    let key = value_key(v);
                    // a number alone is no value said: `ultimi 7 giorni`, `primi 10`
                    if key.chars().count() >= 2 && !key.chars().all(|x| x.is_ascii_digit()) {
                        let e = ix.by_value.entry(key).or_default();
                        if e.last() != Some(&i) {
                            e.push(i);
                        }
                    }
                }
                ix.entries.push((c.name.clone(), k, ty));
            }
        }
        ix
    }
}

impl Decls {
    pub fn class(&self, name: &str) -> Option<&Class> {
        self.classes.get(name).and_then(|v| v.first())
    }

    pub fn all(&self) -> impl Iterator<Item = &Class> {
        // nested types are stored twice (simple and qualified): walk the simple-name entries only
        self.classes.iter().filter(|(k, _)| !k.contains('.')).flat_map(|(_, v)| v.iter())
    }

    pub(crate) fn constants(&self) -> &ConstIndex {
        self.caches.constants.get_or_init(|| ConstIndex::build(self))
    }

    /// Takes out every type declared in `file`.
    /// The words the project says `member` of `class` with, beside its name.
    pub fn aliases_of(&self, class: &str, member: &str) -> &[String] {
        self.class(class).and_then(|c| c.aliases.get(member)).map_or(&[], Vec::as_slice)
    }

    /// A label file (`messages.properties`): a key whose last part is a constant's name (`stato.SOSPESA=Sospesa`) gives that
    /// constant the label's words.
    pub fn add_labels(&mut self, text: &str) {
        let mut labels: Vec<(String, Vec<String>)> = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#') && !l.starts_with('!')) {
            let Some((key, value)) = line.split_once('=').or_else(|| line.split_once(':')) else { continue };
            let last = key.trim().rsplit('.').next().unwrap_or("").to_string();
            let words = words_of_text(value);
            if !last.is_empty() && !words.is_empty() {
                labels.push((last, words));
            }
        }
        if labels.is_empty() {
            return;
        }
        for list in self.classes.values_mut() {
            for c in list.iter_mut() {
                for (k, words) in &labels {
                    let hit = c.constants.iter().chain(c.statics.iter().map(|s| &s.1)).find(|x| x.eq_ignore_ascii_case(k)).cloned();
                    if let Some(name) = hit {
                        let v = c.aliases.entry(name).or_default();
                        v.extend(words.iter().cloned());
                        v.dedup();
                    }
                }
            }
        }
        self.caches = Caches::default();
    }

    pub fn remove_file(&mut self, file: &str) {
        for list in self.classes.values_mut() {
            list.retain(|c| c.file != file);
        }
        self.classes.retain(|_, v| !v.is_empty());
        self.caches = Caches::default();
    }

    pub fn add(&mut self, c: Class) {
        self.caches = Caches::default();
        if let Some(outer) = &c.outer {
            self.classes.entry(format!("{outer}.{}", c.name)).or_default().push(c.clone());
        }
        self.classes.entry(c.name.clone()).or_default().push(c);
    }

    /// Every type declared in `src` (nested ones included).
    pub fn add_source(&mut self, file: &str, src: &str) {
        for c in classes_in(file, src) {
            self.add(c);
        }
    }

    pub fn from_sources<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut d = Decls::default();
        for (f, s) in files {
            d.add_source(f, s);
        }
        d
    }

    /// The setters of the builder of `ty`, with the type each takes: Lombok's `@Builder` (one per field), or a static
    /// `builder()` returning a class whose single-argument methods return the builder itself.
    pub fn builder_setters(&self, ty: &str) -> Option<Vec<(String, String)>> {
        let c = self.class(ty)?;
        if c.lombok_builder() {
            return Some(c.fields.iter().map(|(t, n)| (n.clone(), t.clone())).collect());
        }
        let m = c.methods.iter().find(|m| m.name == "builder" && m.is_static)?;
        let b = self.class(&format!("{}.{}", c.name, m.ret)).or_else(|| self.class(&m.ret))?;
        Some(b.methods.iter().filter(|x| x.ret == b.name && x.params.len() == 1 && x.name != "build" && !x.name.starts_with('<')).map(|x| (x.name.clone(), x.params[0].0.clone())).collect())
    }

    /// The fully qualified name of a simple type the project declares (`MessageStatus` → `demo.MessageStatus`).
    pub fn fqcn(&self, simple: &str) -> Option<&str> {
        self.class(simple).map(|c| c.fqcn.as_str()).filter(|f| !f.is_empty())
    }
}

/// A type as code writes it here: every qualified name simple (`java.util.List<demo.Message>` → `List<Message>`).
pub fn simple_generic(ty: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for ch in ty.chars().chain(std::iter::once(' ')) {
        if ch.is_alphanumeric() || ch == '_' || ch == '.' {
            word.push(ch);
        } else {
            out.push_str(word.rsplit('.').next().unwrap_or(&word));
            word.clear();
            if ch != ' ' || !out.is_empty() {
                out.push(ch);
            }
        }
    }
    out.trim_end().to_string()
}

/// `java.util.List<demo.Message>` → `List`; `Map.Entry` → `Entry`.
pub fn simple_type(ty: &str) -> String {
    let base = ty.split('<').next().unwrap_or(ty).trim();
    base.rsplit('.').next().unwrap_or(base).to_string()
}

/// A field's or a parameter's type, simple; a collection keeps its element (`List<Segment>`), which is how a setter taking
/// several values of an enum is recognised.
pub fn decl_type(ty: &str) -> String {
    let base = simple_type(ty);
    let inner = ty.split_once('<').and_then(|(_, r)| r.rsplit_once('>')).map(|(i, _)| simple_type(i.trim()));
    match inner {
        Some(el) if matches!(base.as_str(), "List" | "Set" | "Collection" | "Iterable") && !el.contains(',') => format!("{base}<{el}>"),
        _ => base,
    }
}

/// A field's type: like [`decl_type`], and a wrapper of one value keeps it too (`PredicateFilter<OrderState>`,
/// `Criteria<String>`) — a builder made from the fields takes the value through it, and without it the value's type is lost.
pub fn field_type(ty: &str) -> String {
    let base = simple_type(ty);
    let inner = ty.split_once('<').and_then(|(_, r)| r.rsplit_once('>')).map(|(i, _)| i.trim().to_string());
    match inner {
        Some(i) if !i.contains([',', '<', '?']) && !matches!(base.as_str(), "Optional" | "Class") => format!("{base}<{}>", simple_type(&i)),
        _ => decl_type(ty),
    }
}

pub(crate) fn text<'a>(src: &'a str, n: &Node) -> &'a str {
    &src[n.start_byte()..n.end_byte()]
}

pub(crate) fn kids<'t>(n: &Node<'t>) -> Vec<Node<'t>> {
    let mut c = n.walk();
    n.children(&mut c).collect()
}

pub(crate) fn annotations(n: &Node, src: &str) -> Vec<String> {
    kids(n)
        .into_iter()
        .filter(|m| m.kind() == "modifiers")
        .flat_map(|m| kids(&m))
        .filter(|a| matches!(a.kind(), "marker_annotation" | "annotation"))
        .filter_map(|a| a.child_by_field_name("name").map(|nm| text(src, &nm).rsplit('.').next().unwrap_or("").to_string()))
        .collect()
}

fn modifiers(n: &Node, src: &str) -> String {
    kids(n).into_iter().find(|m| m.kind() == "modifiers").map_or(String::new(), |m| text(src, &m).to_string())
}

pub(crate) const TYPE_KINDS: &[&str] = &["class_declaration", "interface_declaration", "enum_declaration", "record_declaration"];

fn package_of(src: &str, root: &Node) -> String {
    kids(root)
        .into_iter()
        .find(|n| n.kind() == "package_declaration")
        .map(|p| text(src, &p).trim_start_matches("package").trim().trim_end_matches(';').trim().to_string())
        .unwrap_or_default()
}

/// Every type declared in a source file, nested ones with their enclosing type.
pub fn classes_in(file: &str, src: &str) -> Vec<Class> {
    let Some(tree) = parse_java(src) else { return Vec::new() };
    let root = tree.root_node();
    let package = package_of(src, &root);
    let mut out = Vec::new();
    let mut stack: Vec<(Node, Option<String>, String)> = vec![(root, None, package.clone())];
    while let Some((n, outer, prefix)) = stack.pop() {
        if TYPE_KINDS.contains(&n.kind()) {
            let mut c = class_of(&n, src);
            c.file = file.to_string();
            c.outer = outer.clone();
            c.fqcn = if prefix.is_empty() { c.name.clone() } else { format!("{prefix}.{}", c.name) };
            let (name, fq) = (c.name.clone(), c.fqcn.clone());
            out.push(c);
            if let Some(body) = n.child_by_field_name("body") {
                for k in kids(&body) {
                    stack.push((k, Some(name.clone()), fq.clone()));
                }
            }
            continue;
        }
        for k in kids(&n) {
            stack.push((k, outer.clone(), prefix.clone()));
        }
    }
    out
}

/// Words that say nothing about what a member is: a documentation's grammar and boilerplate.
const UNSAID: &[&str] = &[
    "il", "lo", "la", "le", "gli", "un", "una", "uno", "di", "del", "della", "dei", "delle", "degli", "che", "per", "con", "nel", "nella", "sono", "viene",
    "restituisce", "ritorna", "torna", "metodo", "campo", "valore", "dato", "questo", "questa", "se", "non", "una", "alla", "allo", "dal", "dalla",
    "the", "this", "that", "returns", "return", "method", "field", "value", "for", "with", "from", "and", "are", "its", "param", "throws", "link", "code",
    "see", "since", "author", "true", "false", "null", "all", "given", "list", "lista", "elenco",
];

/// The words of a comment or a label, lower case, without the ones that say nothing: what a command may name a member by.
pub(crate) fn words_of_text(text: &str) -> Vec<String> {
    // a javadoc's tags after its description say how, not what
    let text = text.split("@param").next().unwrap_or(text).split("@return").next().unwrap_or(text);
    let mut out: Vec<String> = Vec::new();
    for w in text.split(|c: char| !c.is_alphabetic()).filter(|w| w.chars().count() >= 3) {
        for part in subwords(w) {
            if part.chars().count() >= 3 && !UNSAID.contains(&part.as_str()) && !out.contains(&part) {
                out.push(part);
            }
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// The text inside the quotes of a literal (or of the first literal of an argument list).
fn quoted(s: &str) -> String {
    let mut parts = s.split('"');
    parts.next();
    parts.next().unwrap_or("").to_string()
}

/// Every string literal of an argument list (`("AMM", "Amministrativa", 3)` → `AMM`, `Amministrativa`), the short ones
/// included: a value is a code as much as a label.
pub(crate) fn string_literals(args: &str) -> Vec<String> {
    args.split('"').skip(1).step_by(2).map(str::trim).filter(|v| !v.is_empty() && v.chars().count() <= 40).map(str::to_string).collect()
}

/// The key a value is found by: lower case, letters and digits only (`A-11` → `a11`, `In bozza` → `inbozza`).
pub(crate) fn value_key(v: &str) -> String {
    v.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// `name` of a field's `@Column` / `@JoinColumn`.
fn column_name(field: &Node, src: &str) -> String {
    let Some(mods) = kids(field).into_iter().find(|m| m.kind() == "modifiers") else { return String::new() };
    for a in kids(&mods) {
        let t = text(src, &a);
        if (t.starts_with("@Column") || t.starts_with("@JoinColumn")) && t.contains("name") {
            let after = &t[t.find("name").unwrap_or(0)..];
            return quoted(after);
        }
    }
    String::new()
}

fn class_of(n: &Node, src: &str) -> Class {
    let mut c = Class { name: n.child_by_field_name("name").map_or(String::new(), |x| text(src, &x).to_string()), ..Default::default() };
    c.kind = match n.kind() {
        "interface_declaration" => Kind::Interface,
        "enum_declaration" => Kind::Enum,
        "record_declaration" => Kind::Record,
        _ => Kind::Class,
    };
    c.annotations = annotations(n, src);
    for k in kids(n) {
        match k.kind() {
            "superclass" | "super_interfaces" | "extends_interfaces" => {
                if let Some(list) = kids(&k).into_iter().find(|x| x.kind() == "type_list") {
                    c.supertypes.extend(kids(&list).into_iter().filter(|t| t.is_named()).map(|t| text(src, &t).to_string()));
                } else {
                    c.supertypes.extend(kids(&k).into_iter().filter(|t| t.is_named()).map(|t| text(src, &t).to_string()));
                }
            }
            "formal_parameters" if c.kind == Kind::Record => {
                for p in kids(&k).into_iter().filter(|p| p.kind() == "formal_parameter") {
                    if let (Some(t), Some(nm)) = (p.child_by_field_name("type"), p.child_by_field_name("name")) {
                        c.fields.push((field_type(text(src, &t)), text(src, &nm).to_string()));
                    }
                }
            }
            _ => {}
        }
    }
    let Some(body) = n.child_by_field_name("body") else { return c };
    let mut members = kids(&body);
    // an enum's members after its constants sit in `enum_body_declarations`
    if let Some(i) = members.iter().position(|m| m.kind() == "enum_body_declarations") {
        let decls = kids(&members[i]);
        members.extend(decls);
    }
    // the comment just before a member is its documentation
    let mut doc: Option<String> = None;
    for k in members {
        let said = doc.take();
        let alias = |c: &mut Class, member: &str, words: Vec<String>| {
            if !words.is_empty() {
                let v = c.aliases.entry(member.to_string()).or_default();
                v.extend(words);
                v.dedup();
            }
        };
        match k.kind() {
            "block_comment" | "line_comment" => doc = Some(text(src, &k).to_string()),
            "enum_constant" => {
                if let Some(x) = k.child_by_field_name("name") {
                    let name = text(src, &x).to_string();
                    let label: String = k.child_by_field_name("arguments").map(|a| text(src, &a).to_string()).unwrap_or_default();
                    alias(&mut c, &name, words_of_text(&format!("{} {}", said.unwrap_or_default(), quoted(&label))));
                    let values = string_literals(&label);
                    if !values.is_empty() {
                        c.values.insert(name.clone(), values);
                    }
                    c.constants.push(name);
                }
            }
            // an interface's fields: tree-sitter calls them constant declarations
            "constant_declaration" => {
                let ty = k.child_by_field_name("type").map_or(String::new(), |t| decl_type(text(src, &t)));
                for d in kids(&k).into_iter().filter(|d| d.kind() == "variable_declarator") {
                    if let Some(x) = d.child_by_field_name("name") {
                        c.statics.push((ty.clone(), text(src, &x).to_string()));
                    }
                }
            }
            "field_declaration" => {
                let mods = modifiers(&k, src);
                let ty = k.child_by_field_name("type").map_or(String::new(), |t| decl_type(text(src, &t)));
                if mods.contains("static") || c.kind == Kind::Interface {
                    if mods.contains("final") || c.kind == Kind::Interface {
                        for d in kids(&k).into_iter().filter(|d| d.kind() == "variable_declarator") {
                            if let Some(x) = d.child_by_field_name("name") {
                                let name = text(src, &x).to_string();
                                // a text constant's value says what it is (`STATO_SOSPESA = "Sospesa"`)
                                let value = d.child_by_field_name("value").filter(|v| v.kind() == "string_literal").map(|v| text(src, &v).to_string()).unwrap_or_default();
                                alias(&mut c, &name, words_of_text(&format!("{} {}", said.clone().unwrap_or_default(), quoted(&value))));
                                c.statics.push((ty.clone(), name));
                            }
                        }
                    }
                    continue;
                }
                // the column it is stored in (`@Column(name = "DT_CREAZIONE")`) is a name people use for it
                let column = column_name(&k, src);
                // an instance field keeps a wrapper's type argument: a builder made from the fields takes values through it
                let ty = k.child_by_field_name("type").map_or(ty, |t| field_type(text(src, &t)));
                for d in kids(&k).into_iter().filter(|d| d.kind() == "variable_declarator") {
                    if let Some(x) = d.child_by_field_name("name") {
                        let name = text(src, &x).to_string();
                        alias(&mut c, &name, words_of_text(&format!("{} {}", said.clone().unwrap_or_default(), column.replace('_', " "))));
                        c.fields.push((ty.clone(), name));
                    }
                }
            }
            // a public constructor, as a static `<init>` giving the class: what makes a value of it (`new ExactFilter<>(v)`)
            "constructor_declaration" if modifiers(&k, src).contains("public") => {
                let params = k
                    .child_by_field_name("parameters")
                    .map(|p| {
                        kids(&p)
                            .into_iter()
                            .filter(|f| f.kind() == "formal_parameter")
                            .filter_map(|f| Some((field_type(text(src, &f.child_by_field_name("type")?)), text(src, &f.child_by_field_name("name")?).to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                c.methods.push(Method { name: "<init>".into(), params, ret: c.name.clone(), full_ret: c.name.clone(), is_static: true });
            }
            "method_declaration" => {
                let name = k.child_by_field_name("name").map_or(String::new(), |x| text(src, &x).to_string());
                let full_ret = k.child_by_field_name("type").map_or(String::new(), |t| text(src, &t).split_whitespace().collect::<Vec<_>>().join(""));
                let params = k
                    .child_by_field_name("parameters")
                    .map(|p| {
                        kids(&p)
                            .into_iter()
                            .filter(|f| f.kind() == "formal_parameter")
                            .filter_map(|f| Some((field_type(text(src, &f.child_by_field_name("type")?)), text(src, &f.child_by_field_name("name")?).to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                alias(&mut c, &name, words_of_text(&said.unwrap_or_default()));
                c.methods.push(Method { name, params, ret: simple_type(&full_ret), full_ret: full_ret.replace(',', ", ").replace(",  ", ", "), is_static: modifiers(&k, src).contains("static") });
            }
            _ => {}
        }
    }
    c
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The sandbox the engine is tested on: neutral domain, every shape a command meets.
    pub(crate) const SANDBOX: &[(&str, &str)] = &[
        ("MessageStatus.java", "package demo;\npublic enum MessageStatus { DRAFT, SENT, ARCHIVED, FAILED }"),
        ("MessageKind.java", "package demo;\npublic enum MessageKind { A11, B20, REMINDER }"),
        ("Visibility.java", "package demo;\npublic enum Visibility { PUBLIC, PRIVATE, ARCHIVED }"),
        ("Priority.java", "package demo;\npublic enum Priority { HIGH, NORMAL, LOW }"),
        ("Segment.java", "package demo;\npublic enum Segment { RETAIL, RETAILER, BUSINESS, PUBLIC }"),
        ("Message.java", "package demo;\nimport java.time.LocalDate;\n@Entity\n@Data\npublic class Message { private Long id; private MessageStatus status; private MessageKind kind; private String sender; private LocalDate createdAt; private Priority priority; }"),
        ("MessageDto.java", "package demo;\npublic record MessageDto(Long id, String sender) {}"),
        ("Customer.java", "package demo;\npublic class Customer { private Long id; private String city; private boolean active; }"),
        ("MessageFilter.java", "package demo;\nimport lombok.Builder;\n@Builder\npublic class MessageFilter {\n  private MessageStatus status;\n  private MessageKind kind;\n  private Visibility visibility;\n  private Priority priority;\n  private String sender;\n  private MessageStatus statusNot;\n}"),
        ("CustomerQuery.java", "package demo;\nimport java.util.List;\npublic class CustomerQuery {\n  public static Builder builder() { return new Builder(); }\n  public static class Builder {\n    public Builder city(String city) { return this; }\n    public Builder segment(Segment segment) { return this; }\n    public Builder active(boolean active) { return this; }\n    public Builder segmentIn(List<Segment> segments) { return this; }\n    public CustomerQuery build() { return new CustomerQuery(); }\n  }\n}"),
        ("MessageService.java", "package demo;\nimport java.util.List;\npublic interface MessageService {\n  List<Message> list(MessageFilter filter);\n  Page<Message> list(MessageFilter filter, Pageable page);\n  long count(MessageFilter filter);\n  void deleteAll(MessageFilter filter);\n}"),
        ("MessageArchiveService.java", "package demo;\nimport java.util.List;\npublic interface MessageArchiveService {\n  List<Message> search(MessageFilter filter);\n}"),
        ("CustomerService.java", "package demo;\nimport java.util.List;\npublic interface CustomerService {\n  List<Customer> find(CustomerQuery query);\n  long count(CustomerQuery query);\n}"),
        ("MessageMapper.java", "package demo;\npublic interface MessageMapper { MessageDto toDto(Message message); }"),
        ("MessageRepository.java", "package demo;\nimport org.springframework.data.jpa.repository.JpaRepository;\npublic interface MessageRepository extends JpaRepository<Message, Long> {\n  List<Message> findByStatus(MessageStatus status);\n  List<Message> findBySenderAndKind(String sender, MessageKind kind);\n}"),
        ("Page.java", "package demo;\npublic interface Page<T> {}"),
        ("OrderStatus.java", "package demo;\npublic enum OrderStatus { OPEN, PAID, SHIPPED }"),
        ("CustomerRef.java", "package demo;\nimport lombok.Builder;\n@Builder\npublic class CustomerRef { private String city; private Segment segment; private boolean active; }"),
        ("OrderFilter.java", "package demo;\nimport lombok.Builder;\n@Builder\npublic class OrderFilter { private OrderStatus status; private CustomerRef customer; private Priority priority; }"),
        ("OrderService.java", "package demo;\nimport java.util.List;\npublic interface OrderService { List<Order> list(OrderFilter filter); }"),
        ("Order.java", "package demo;\npublic class Order { private Long id; private OrderStatus status; }"),
        ("Pageable.java", "package demo;\npublic interface Pageable {}"),
    ];

    pub(crate) fn sandbox() -> Decls {
        Decls::from_sources(SANDBOX.iter().copied())
    }

    #[test]
    fn enums_records_and_lombok_builders_are_read() {
        let d = sandbox();
        assert_eq!(d.class("MessageStatus").unwrap().constants, ["DRAFT", "SENT", "ARCHIVED", "FAILED"]);
        assert_eq!(d.class("MessageStatus").unwrap().fqcn, "demo.MessageStatus");
        assert_eq!(d.class("MessageDto").unwrap().fields, [("Long".to_string(), "id".to_string()), ("String".into(), "sender".into())]);
        let setters = d.builder_setters("MessageFilter").unwrap();
        assert_eq!(setters[0], ("status".to_string(), "MessageStatus".to_string()));
        assert_eq!(setters.len(), 6);
    }

    #[test]
    fn an_explicit_builder_is_found_through_builder() {
        let d = sandbox();
        let setters = d.builder_setters("CustomerQuery").unwrap();
        assert!(setters.contains(&("segmentIn".to_string(), "List<Segment>".to_string())));
        assert!(setters.contains(&("active".to_string(), "boolean".to_string())));
        assert_eq!(d.class("CustomerQuery.Builder").unwrap().fqcn, "demo.CustomerQuery.Builder");
    }

    #[test]
    fn supertypes_keep_their_type_arguments() {
        let d = sandbox();
        assert_eq!(d.class("MessageRepository").unwrap().supertypes, ["JpaRepository<Message, Long>"]);
        assert_eq!(d.class("MessageRepository").unwrap().kind, Kind::Interface);
    }

    #[test]
    fn methods_keep_their_written_return_type() {
        let d = sandbox();
        let list = &d.class("MessageService").unwrap().methods[0];
        assert_eq!((list.name.as_str(), list.ret.as_str(), list.full_ret.as_str()), ("list", "List", "List<Message>"));
        assert_eq!(list.params, [("MessageFilter".to_string(), "filter".to_string())]);
    }

    #[test]
    fn subject_drops_role_words() {
        assert_eq!(subject_of("MessageArchiveService"), ["message", "archive"]);
        assert_eq!(subject_of("ComunicazioneServiceImpl"), ["comunicazione"]);
    }

    #[test]
    fn enum_constants_keep_their_literal_values() {
        let d = Decls::from_sources([("Tipo.java", "package demo;\npublic enum Tipo { AMMINISTRATIVA(\"XXX\", 3), TECNICA(\"T-01\"), ALTRO }")]);
        let c = d.class("Tipo").unwrap();
        assert_eq!(c.values.get("AMMINISTRATIVA").unwrap(), &["XXX".to_string()]);
        assert_eq!(c.values.get("TECNICA").unwrap(), &["T-01".to_string()]);
        assert!(!c.values.contains_key("ALTRO"));
        assert_eq!(value_key("T-01"), "t01");
        assert_eq!(string_literals("(\"a\", 1, \"b c\")"), ["a", "b c"]);
    }

    #[test]
    fn decl_type_keeps_a_collections_element() {
        assert_eq!(decl_type("java.util.List<demo.Segment>"), "List<Segment>");
        assert_eq!(decl_type("Map<String, Long>"), "Map");
        assert_eq!(decl_type("Page<Message>"), "Page");
        assert_eq!(field_type("com.acme.PredicateFilter<com.acme.OrderState>"), "PredicateFilter<OrderState>");
        assert_eq!(field_type("Map<String, Long>"), "Map");
        assert_eq!(field_type("Optional<Order>"), "Optional");
    }
}
