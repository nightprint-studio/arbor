//! Ghost text for the next accessor of an **interface** that mirrors a class — the getters of a
//! class's fields, written one after the other.
//!
//! ```java
//! public interface Plico {
//!     Integer getNumeroPlico();
//!     String getCodiceFiscale();
//!     |                          ← ghost: String getCodiceOperatore();
//! }
//! ```
//!
//! The same standard as every ghost proposal in Arbor: derived, never predicted, and absent is the
//! fallback. What is derived here is the **next field** of a class the interface is clearly modelled
//! on, in the order the class declares them.
//!
//! ## Which class
//!
//! * The classes that `implements` this interface, when there are any. One accessor already written
//!   that names one of their fields is enough to anchor on.
//! * Otherwise every other class of the project, but then a single accessor is a coincidence
//!   (`getId` matches half the project), so **two** have to match, and the best class has to be the
//!   only one with that many.
//! * The class that matches most accessors wins. Two classes tied for the lead propose only when
//!   they propose the same member — otherwise it is a guess, and the answer is silence.
//!
//! ## Which field
//!
//! The first one **after the last field an accessor already covers**, in declaration order — not the
//! first uncovered one, so a field the user skipped on purpose is not offered again and again. Only
//! fields the class exposes count: a record's components, a field with an explicit accessor, a field
//! under Lombok's `@Getter` (own or class-level). A private cache with no accessor is not part of the
//! contract the interface is spelling out.
//!
//! ## How it is spelled
//!
//! `Type getName();` — no body, no `return`, an interface declares. The spelling follows what the
//! interface already does: bare `name()` where its matched accessors are bare (a record's style),
//! `getName()` / `isName()` (a primitive `boolean`) otherwise. The type is the field's type as
//! written; it is offered only when the interface file could write it unchanged — a type that would
//! need an import there is left out rather than proposed in a form that does not compile.
//!
//! ## Where
//!
//! On a blank line directly in the interface body **after its last member**, or on a line holding
//! only the start of the declaration (two characters or more) that the proposal begins with.

use bennu_intentions::prelude::{accessor_name, Accessor, FieldSpec};
use bennu_java::prelude::{
    extract_symbols, parse_java, type_decl_at, FieldDecl, Import, MethodDecl, TypeDecl, TypeKind,
};

use crate::accessor_completion::{member_position_type, AccessorHint};
use crate::statement_hint::{blank_line_start, indent_of_line, placed};

/// Fewer typed characters than this and a continuation is an accident of arithmetic.
const MIN_TYPED: usize = 2;

/// The classes the proposal may be derived from — the answer to [`InterfaceSite`]'s question.
#[derive(Debug, Clone)]
pub enum Candidates {
    /// The sources of the classes that implement the interface.
    Implementors(Vec<String>),
    /// Sources of classes found by looking, with no implementor known — held to the stricter bar.
    Scanned(Vec<String>),
}

/// What the caret's interface is, for whoever has to find the classes behind it.
#[derive(Debug, Clone)]
pub struct InterfaceSite {
    /// The package the interface is declared in.
    pub package: Option<String>,
    /// The interface's simple name.
    pub name: String,
    members: Vec<String>,
    accessors: Vec<String>,
    typed: Typed,
    indent: String,
}

/// What is already written on the caret's line.
#[derive(Debug, Clone)]
enum Typed {
    Blank { line_start: usize },
    Prefix { start: usize, text: String },
}

impl InterfaceSite {
    /// The JVM binary name the interface is known by (`shop/Plico`). A nested interface is not
    /// anchored: its name alone does not say which outer type it lives in.
    pub fn binary_name(&self) -> String {
        match self.package.as_deref() {
            Some(p) if !p.is_empty() => format!("{}/{}", p.replace('.', "/"), self.name),
            _ => self.name.clone(),
        }
    }

    /// Words every class behind the interface must contain: the property each written accessor names.
    pub fn needles(&self) -> Vec<(String, String)> {
        self.accessors
            .iter()
            .map(|a| {
                let prop = property_of(a);
                (lower_first(&prop), upper_first(&prop))
            })
            .collect()
    }

    /// How many accessors the interface has written — the evidence there is to anchor on.
    pub fn accessor_count(&self) -> usize {
        self.accessors.len()
    }
}

/// The ghost accessor at `offset`, or `None` — the ordinary answer.
///
/// `candidates` is asked only once the caret is certainly in an interface that already has an
/// accessor, so a caller can afford a project-wide look inside it.
pub fn next_getter_hint(
    source: &str,
    offset: usize,
    candidates: impl FnOnce(&InterfaceSite) -> Candidates,
) -> Option<AccessorHint> {
    let site = interface_site(source, offset)?;
    let (classes, min_matches) = match candidates(&site) {
        Candidates::Implementors(c) => (c, 1),
        Candidates::Scanned(c) => (c, 2),
    };
    if site.accessors.len() < min_matches {
        return None;
    }
    let header = extract_symbols(source);
    let text = proposal(&site, &header, &classes, min_matches)?;
    place(source, offset, &site, text)
}

/// Read the caret as the next-member position of an interface that has accessors, or `None`.
pub fn interface_site(source: &str, offset: usize) -> Option<InterfaceSite> {
    if offset > source.len() || !source.is_char_boundary(offset) {
        return None;
    }
    let (typed, parsed) = typed_at(source, offset)?;
    let tree = parse_java(&parsed)?;
    let root = tree.root_node();
    let node = root.named_descendant_for_byte_range(offset, offset)?;
    let decl_node = member_position_type(&node)?;
    if decl_node.kind() != "interface_declaration" || decl_node.has_error() {
        return None;
    }
    let symbols = extract_symbols(&parsed);
    let decl = type_decl_at(&decl_node, &symbols)?;
    if decl.kind != TypeKind::Interface {
        return None;
    }
    let body = decl_node.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let last = body
        .named_children(&mut cursor)
        .filter(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
        .last()?;
    // After every member: a blank line between two of them is not where the next field goes.
    if last.end_byte() > offset {
        return None;
    }
    let accessors: Vec<String> = decl.methods.iter().filter(|m| is_accessor_shape(m)).map(|m| m.name.clone()).collect();
    if accessors.is_empty() {
        return None;
    }
    Some(InterfaceSite {
        package: symbols.package.clone(),
        name: decl.name.clone(),
        members: decl.methods.iter().map(|m| m.name.clone()).collect(),
        accessors,
        typed,
        indent: indent_of_line(&parsed, last.start_byte()),
    })
}

/// What the caret's line holds, and the buffer with the typed word blanked so the tree is clean.
fn typed_at(source: &str, offset: usize) -> Option<(Typed, String)> {
    if let Some(line_start) = blank_line_start(source, offset) {
        return Some((Typed::Blank { line_start }, source.to_string()));
    }
    // What is typed is the whole line so far: `String getC` is the start of the declaration, not
    // just of its last word.
    let line_start = source[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[offset..].find('\n').map_or(source.len(), |i| offset + i);
    let before = &source[line_start..offset];
    let start = line_start + (before.len() - before.trim_start().len());
    let text = source[start..offset].to_string();
    if !source[offset..line_end].trim().is_empty() || text.chars().count() < MIN_TYPED {
        return None;
    }
    let mut blanked = source.to_string();
    blanked.replace_range(start..offset, &" ".repeat(offset - start));
    Some((Typed::Prefix { start, text }, blanked))
}

/// A method that reads like an accessor: nothing in, something out, an instance method.
fn is_accessor_shape(m: &MethodDecl) -> bool {
    m.params.is_empty() && !m.is_static && m.return_type_text.trim() != "void"
}

/// `getNumeroPlico` → `numeroPlico`; `isActive` → `active`; a bare `name` stays itself.
fn property_of(accessor: &str) -> String {
    for prefix in ["get", "is"] {
        if let Some(rest) = accessor.strip_prefix(prefix) {
            if rest.chars().next().is_some_and(|c| c.is_uppercase()) {
                return lower_first(rest);
            }
        }
    }
    accessor.to_string()
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// One class, read for what it offers an interface.
struct Class {
    decl: TypeDecl,
    package: Option<String>,
    imports: Vec<Import>,
}

impl Class {
    /// Whether the class exposes `field`: an accessor it declares (a record's included) or one Lombok
    /// writes.
    fn exposed(&self, field: &FieldDecl) -> bool {
        let spec = spec_of(field, &self.decl);
        let getter = accessor_name(&spec, Accessor::Get);
        let explicit = self.decl.methods.iter().any(|m| is_accessor_shape(m) && (m.name == getter || m.name == field.name));
        explicit || lombok_getter(field, &self.decl)
    }
}

fn spec_of(field: &FieldDecl, decl: &TypeDecl) -> FieldSpec {
    FieldSpec {
        name: field.name.clone(),
        type_text: field.type_text.clone(),
        is_static: field.is_static,
        is_final: field.is_final,
        owner: decl.name.clone(),
    }
}

/// `@Getter` / `@Data` / `@Value` on the class, or `@Getter` on the field — unless it is switched off.
fn lombok_getter(field: &FieldDecl, decl: &TypeDecl) -> bool {
    let off = |a: &bennu_java::prelude::Annotation| {
        a.args.iter().any(|(_, v)| v.contains("NONE")) || a.name == "Getter" && a.qualified.contains("NONE")
    };
    let field_level = field.annotations.iter().any(|a| a.name == "Getter" && !off(a));
    let class_level = decl.annotations.iter().any(|a| matches!(a.name.as_str(), "Getter" | "Data" | "Value") && !off(a));
    field_level || class_level
}

/// The classes (type declarations) the sources hold that could stand behind the interface.
fn read_classes(site: &InterfaceSite, sources: &[String], implementors_only: bool) -> Vec<Class> {
    let mut out = Vec::new();
    for source in sources {
        let symbols = extract_symbols(source);
        for decl in &symbols.types {
            if decl.is_anonymous || matches!(decl.kind, TypeKind::Interface | TypeKind::Annotation) {
                continue;
            }
            if implementors_only && !decl.implements.iter().any(|t| simple_name(t) == site.name) {
                continue;
            }
            out.push(Class { decl: decl.clone(), package: symbols.package.clone(), imports: symbols.imports.clone() });
        }
    }
    out
}

/// `Plico<T>` → `Plico`, `a.b.Plico` → `Plico`.
fn simple_name(text: &str) -> &str {
    let base = text.split('<').next().unwrap_or(text).trim();
    base.rsplit('.').next().unwrap_or(base)
}

/// Which accessor style the interface's matched accessors use.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Getter,
    Bare,
}

/// The member text this class proposes, with how many accessors it matched.
fn propose_from(site: &InterfaceSite, header: &bennu_java::prelude::FileSymbols, class: &Class) -> Option<(usize, String)> {
    let fields = instance_fields(class);
    let hits = matched_fields(site, class);
    let matched = hits.len();
    let last_index = hits.iter().map(|(i, _)| *i).max()?;
    let mut style: Option<Style> = None;
    for (i, acc) in &hits {
        let f = fields[*i];
        let getter = accessor_name(&spec_of(f, &class.decl), Accessor::Get);
        if *acc == &f.name && getter != f.name {
            style = Some(Style::Bare);
        } else if *acc == &getter && getter != f.name {
            style = Some(Style::Getter);
        }
    }
    let style = style.unwrap_or(if class.decl.kind == TypeKind::Record { Style::Bare } else { Style::Getter });
    let next = fields.iter().enumerate().skip(last_index + 1).find_map(|(_, f)| {
        let spec = spec_of(f, &class.decl);
        let name = match style {
            Style::Bare => f.name.clone(),
            Style::Getter => accessor_name(&spec, Accessor::Get),
        };
        (class.exposed(f) && !site.members.contains(&name)).then(|| (name, f))
    })?;
    let (name, field) = next;
    let ty = field.type_text.trim();
    if ty.is_empty() || !writable_in_interface(ty, class, header) {
        return None;
    }
    Some((matched, format!("{ty} {name}();")))
}

/// The best proposal among `classes`, or `None` when there is none or the leaders disagree.
fn proposal(
    site: &InterfaceSite,
    header: &bennu_java::prelude::FileSymbols,
    sources: &[String],
    min_matches: usize,
) -> Option<String> {
    let implementors_only = min_matches == 1;
    let classes = read_classes(site, sources, implementors_only);
    let mut scored: Vec<(usize, String)> = Vec::new();
    for class in &classes {
        // A class that matches but has nothing to propose still counts for the lead: it must not
        // let a worse-matching class speak in its place.
        match propose_from(site, header, class) {
            Some(found) => scored.push(found),
            None => {
                let n = matched_fields(site, class).len();
                if n > 0 {
                    scored.push((n, String::new()));
                }
            }
        }
    }
    let best = scored.iter().map(|(n, _)| *n).max()?;
    if best < min_matches {
        return None;
    }
    let leaders: Vec<&String> = scored.iter().filter(|(n, _)| *n == best).map(|(_, t)| t).collect();
    let first = leaders.first()?;
    (!first.is_empty() && leaders.iter().all(|t| t == first)).then(|| (*first).clone())
}

fn instance_fields(class: &Class) -> Vec<&FieldDecl> {
    class.decl.fields.iter().filter(|f| !f.is_static).collect()
}

/// The written accessors that name a field of `class`, each with that field's position among its
/// instance fields.
fn matched_fields<'s>(site: &'s InterfaceSite, class: &Class) -> Vec<(usize, &'s String)> {
    let fields = instance_fields(class);
    site.accessors
        .iter()
        .filter_map(|acc| {
            let at = fields.iter().position(|f| {
                *acc == f.name || *acc == accessor_name(&spec_of(f, &class.decl), Accessor::Get)
            })?;
            Some((at, acc))
        })
        .collect()
}

const JAVA_LANG: &[&str] = &[
    "String", "Integer", "Long", "Short", "Byte", "Double", "Float", "Boolean", "Character", "Object",
    "Number", "Void", "CharSequence", "Class", "Iterable", "Comparable", "Enum", "Record", "StringBuilder",
    "Throwable", "Exception", "Runnable",
];

/// Whether `ty` can be written unchanged in the interface's file — every class name in it is
/// `java.lang`, in the interface's package alongside the class, or imported the same way there.
fn writable_in_interface(ty: &str, class: &Class, header: &bennu_java::prelude::FileSymbols) -> bool {
    if class.decl.type_params.iter().any(|p| words(ty).any(|w| w == p.as_str())) {
        return false;
    }
    let same_package = class.package == header.package;
    words(ty).filter(|w| w.chars().next().is_some_and(|c| c.is_uppercase())).all(|word| {
        if JAVA_LANG.contains(&word) {
            return true;
        }
        let explicit = class.imports.iter().find(|i| !i.star && !i.static_ && i.path.rsplit('.').next() == Some(word));
        match explicit {
            Some(imp) => {
                let pkg = imp.path.rsplit_once('.').map_or("", |(p, _)| p);
                header.imports.iter().any(|h| !h.static_ && (h.path == imp.path || h.star && h.path == pkg))
                    || header.package.as_deref() == Some(pkg)
            }
            // No import of its own: the class's package, or a star import — either way the interface
            // must stand where the class stands.
            None => {
                same_package
                    && class
                        .imports
                        .iter()
                        .filter(|i| i.star && !i.static_)
                        .all(|s| header.imports.iter().any(|h| h.star && h.path == s.path))
            }
        }
    })
}

/// The identifiers of a type text, skipping any that follow a dot (a qualified name is written whole).
fn words(ty: &str) -> impl Iterator<Item = &str> {
    let mut out = Vec::new();
    let bytes = ty.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let after_dot = start > 0 && bytes[start - 1] == b'.';
            let before_dot = i < bytes.len() && bytes[i] == b'.';
            if !after_dot && !before_dot {
                out.push(&ty[start..i]);
            }
        } else {
            i += 1;
        }
    }
    out.into_iter()
}

/// The hint, drawn where the member will stand.
fn place(source: &str, offset: usize, site: &InterfaceSite, text: String) -> Option<AccessorHint> {
    match &site.typed {
        Typed::Blank { line_start } => Some(placed(source, *line_start, offset, &site.indent, text)),
        Typed::Prefix { start, text: typed } => {
            let rest = text.strip_prefix(typed.as_str()).filter(|r| !r.is_empty())?;
            Some(AccessorHint { preview: rest.to_string(), insert: text.clone(), replace_start: *start, replace_end: offset })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hint's inserted text for the interface in `marked` (`¶` is the caret), over `classes`.
    fn hint(marked: &str, candidates: Candidates) -> Option<String> {
        let offset = marked.find('¶').expect("a caret marker");
        let source = marked.replacen('¶', "", 1);
        next_getter_hint(&source, offset, |_| candidates).map(|h| h.insert)
    }

    fn implementors(sources: &[&str]) -> Candidates {
        Candidates::Implementors(sources.iter().map(|s| s.to_string()).collect())
    }

    fn scanned(sources: &[&str]) -> Candidates {
        Candidates::Scanned(sources.iter().map(|s| s.to_string()).collect())
    }

    const PLICO: &str = "package shop;\npublic class PlicoImpl implements Plico {\n    private Integer numeroPlico;\n    private String codiceFiscale;\n    private String codiceOperatore;\n    private boolean urgente;\n    public Integer getNumeroPlico() { return numeroPlico; }\n    public String getCodiceFiscale() { return codiceFiscale; }\n    public String getCodiceOperatore() { return codiceOperatore; }\n    public boolean isUrgente() { return urgente; }\n}\n";

    fn interface(body: &str) -> String {
        format!("package shop;\npublic interface Plico {{\n{body}\n}}\n")
    }

    #[test]
    fn after_the_first_getter_the_next_field_is_proposed_without_a_body() {
        let src = interface("    Integer getNumeroPlico();\n    ¶");
        assert_eq!(hint(&src, implementors(&[PLICO])).as_deref(), Some("String getCodiceFiscale();"));
    }

    #[test]
    fn the_next_one_follows_the_last_field_covered() {
        let src = interface("    Integer getNumeroPlico();\n    String getCodiceFiscale();\n    ¶");
        assert_eq!(hint(&src, implementors(&[PLICO])).as_deref(), Some("String getCodiceOperatore();"));
    }

    #[test]
    fn a_boolean_field_is_read_with_is() {
        let src = interface("    String getCodiceOperatore();\n    ¶");
        assert_eq!(hint(&src, implementors(&[PLICO])).as_deref(), Some("boolean isUrgente();"));
    }

    #[test]
    fn nothing_is_proposed_when_every_field_is_covered() {
        let src = interface("    Integer getNumeroPlico();\n    String getCodiceFiscale();\n    String getCodiceOperatore();\n    boolean isUrgente();\n    ¶");
        assert_eq!(hint(&src, implementors(&[PLICO])), None);
    }

    #[test]
    fn an_empty_interface_has_nothing_to_anchor_on() {
        assert_eq!(hint(&interface("    ¶"), implementors(&[PLICO])), None);
    }

    #[test]
    fn a_field_skipped_on_purpose_is_not_offered_again() {
        let src = interface("    String getCodiceFiscale();\n    ¶");
        // numeroPlico lies BEFORE the covered field: the next one is the one after it.
        assert_eq!(hint(&src, implementors(&[PLICO])).as_deref(), Some("String getCodiceOperatore();"));
    }

    #[test]
    fn a_field_without_any_accessor_is_not_part_of_the_contract() {
        let class = "package shop;\nclass A implements Plico {\n    private Integer numeroPlico;\n    private String cache;\n    private String codiceFiscale;\n    Integer getNumeroPlico() { return numeroPlico; }\n    String getCodiceFiscale() { return codiceFiscale; }\n}\n";
        let src = interface("    Integer getNumeroPlico();\n    ¶");
        assert_eq!(hint(&src, implementors(&[class])).as_deref(), Some("String getCodiceFiscale();"));
    }

    #[test]
    fn two_implementors_that_agree_propose_and_two_that_differ_stay_silent() {
        let other = "package shop;\nclass B implements Plico {\n    private Integer numeroPlico;\n    private String codiceFiscale;\n    Integer getNumeroPlico() { return numeroPlico; }\n    String getCodiceFiscale() { return codiceFiscale; }\n}\n";
        let src = interface("    Integer getNumeroPlico();\n    ¶");
        assert_eq!(hint(&src, implementors(&[PLICO, other])).as_deref(), Some("String getCodiceFiscale();"));
        let differs = "package shop;\nclass C implements Plico {\n    private Integer numeroPlico;\n    private Long altro;\n    Integer getNumeroPlico() { return numeroPlico; }\n    Long getAltro() { return altro; }\n}\n";
        assert_eq!(hint(&src, implementors(&[PLICO, differs])), None);
    }

    #[test]
    fn the_class_that_matches_most_wins() {
        let thin = "package shop;\nclass C implements Plico {\n    private Integer numeroPlico;\n    private Long altro;\n    Integer getNumeroPlico() { return numeroPlico; }\n    Long getAltro() { return altro; }\n}\n";
        let src = interface("    Integer getNumeroPlico();\n    String getCodiceFiscale();\n    ¶");
        assert_eq!(hint(&src, implementors(&[PLICO, thin])).as_deref(), Some("String getCodiceOperatore();"));
    }

    #[test]
    fn a_record_is_followed_in_the_bare_style_the_interface_uses() {
        let record = "package shop;\nrecord PlicoRec(Integer numeroPlico, String codiceFiscale, String codiceOperatore) implements Plico {}\n";
        let src = interface("    Integer numeroPlico();\n    ¶");
        assert_eq!(hint(&src, implementors(&[record])).as_deref(), Some("String codiceFiscale();"));
    }

    #[test]
    fn lombok_getters_make_the_fields_part_of_the_contract() {
        let class = "package shop;\nimport lombok.Getter;\n@Getter\nclass A implements Plico {\n    private Integer numeroPlico;\n    private String codiceFiscale;\n}\n";
        let src = interface("    Integer getNumeroPlico();\n    ¶");
        assert_eq!(hint(&src, implementors(&[class])).as_deref(), Some("String getCodiceFiscale();"));
        let on_field = "package shop;\nimport lombok.Getter;\nclass A implements Plico {\n    @Getter private Integer numeroPlico;\n    @Getter private String codiceFiscale;\n    private String hidden;\n}\n";
        assert_eq!(hint(&src, implementors(&[on_field])).as_deref(), Some("String getCodiceFiscale();"));
    }

    #[test]
    fn without_implementors_one_accessor_is_a_coincidence_and_two_are_evidence() {
        let free = "package shop;\nclass A {\n    private Integer numeroPlico;\n    private String codiceFiscale;\n    private String codiceOperatore;\n    Integer getNumeroPlico() { return numeroPlico; }\n    String getCodiceFiscale() { return codiceFiscale; }\n    String getCodiceOperatore() { return codiceOperatore; }\n}\n";
        let one = interface("    Integer getNumeroPlico();\n    ¶");
        assert_eq!(hint(&one, scanned(&[free])), None);
        let two = interface("    Integer getNumeroPlico();\n    String getCodiceFiscale();\n    ¶");
        assert_eq!(hint(&two, scanned(&[free])).as_deref(), Some("String getCodiceOperatore();"));
    }

    #[test]
    fn a_type_the_interface_file_cannot_write_is_not_proposed() {
        let class = "package other;\nimport java.time.LocalDate;\nclass A implements Plico {\n    private Integer numeroPlico;\n    private LocalDate data;\n    Integer getNumeroPlico() { return numeroPlico; }\n    LocalDate getData() { return data; }\n}\n";
        let without = interface("    Integer getNumeroPlico();\n    ¶");
        assert_eq!(hint(&without, implementors(&[class])), None);
        let with = "package shop;\nimport java.time.LocalDate;\npublic interface Plico {\n    Integer getNumeroPlico();\n    ¶\n}\n";
        assert_eq!(hint(with, implementors(&[class])).as_deref(), Some("LocalDate getData();"));
    }

    #[test]
    fn the_start_of_the_declaration_is_completed_in_place() {
        let marked = interface("    Integer getNumeroPlico();\n    String getC¶");
        let offset = marked.find('¶').unwrap();
        let source = marked.replacen('¶', "", 1);
        let h = next_getter_hint(&source, offset, |_| implementors(&[PLICO])).expect("a hint");
        assert_eq!(h.insert, "String getCodiceFiscale();");
        assert_eq!(h.preview, "odiceFiscale();");
        assert_eq!(&source[h.replace_start..h.replace_end], "String getC");
    }

    #[test]
    fn silent_inside_a_method_a_class_or_before_the_last_member() {
        let in_class = "package shop;\npublic class Plico {\n    Integer getNumeroPlico() { return 1; }\n    ¶\n}\n";
        assert_eq!(hint(in_class, implementors(&[PLICO])), None);
        let before = interface("    Integer getNumeroPlico();\n    ¶\n    String other(int x);");
        assert_eq!(hint(&before, implementors(&[PLICO])), None);
        let default_body = interface("    default void run() {\n        ¶\n    }");
        assert_eq!(hint(&default_body, implementors(&[PLICO])), None);
    }

    #[test]
    fn an_accessor_the_interface_already_declares_is_never_proposed_again() {
        let src = interface("    Integer getNumeroPlico();\n    String getCodiceOperatore();\n    ¶");
        // The last covered field is codiceOperatore; the next is isUrgente.
        assert_eq!(hint(&src, implementors(&[PLICO])).as_deref(), Some("boolean isUrgente();"));
    }
}
