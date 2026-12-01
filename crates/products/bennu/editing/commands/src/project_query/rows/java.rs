//! The rows of a Java file, from its symbols: its types, and their methods, constructors, fields and constants.

use bennu_java::prelude::{leading_javadoc, FileSymbols, TypeDecl, TypeKind};

use super::decl::{is_enum_constant, is_named_constant, kind_of, kind_word, method_modifiers, modifier_word, names, visibility, with_annotations};
use super::roles::roles_of;
use super::source::{body_of, enum_constants_end, has_statements, type_modifiers, Lines};
use super::{simple, Measures, Row};
use crate::project_query::model::{Entity, Facet, Kind, Modifier, Role};

/// The rows of one Java file: its types, and their methods, constructors, fields and constants. `path` is the file's,
/// absolute with forward slashes.
pub fn java_rows(path: &str, source: &str, symbols: &FileSymbols) -> Vec<Row> {
    let lines = Lines::of(source);
    let package = symbols.package.clone().unwrap_or_default();
    let test = crate::templates::is_test_path(path);
    let mut out = Vec::new();
    for t in symbols.types.iter().filter(|t| !t.is_anonymous && !t.name.is_empty()) {
        let Some(span) = t.span else { continue };
        let annotations = names(&t.annotations);
        let extends: Vec<String> = t.extends.iter().map(|e| simple(e).to_string()).collect();
        let implements: Vec<String> = t.implements.iter().map(|e| simple(e).to_string()).collect();
        let supertypes: Vec<String> = extends.iter().chain(&implements).cloned().collect();
        let roles = roles_of(&t.name, &annotations, &supertypes);
        let kind = kind_of(t.kind);
        // the class around a nested type: its qualified name, the package and its own name taken off
        let owner = t.fqn.strip_prefix(&format!("{package}.")).unwrap_or(&t.fqn).rsplit_once('.').map(|(o, _)| o.rsplit('.').next().unwrap_or(o).to_string()).unwrap_or_default();
        let at = TypeAt { path, source, lines: &lines, package: &package, test, t, kind, roles };
        let methods = at.method_rows(&mut out);
        let (fields, constants) = at.field_rows(&mut out);
        let mut r = at.base(Entity::Types, &t.name);
        r.owner = owner;
        r.annotations = annotations;
        r.extends = extends;
        r.implements = implements;
        r.modifiers = type_modifiers(t, source);
        r.line = Some(lines.at(span.start));
        r.measures = Measures { lines: lines.span(span.start, span.end), methods, fields, constants, ..Measures::default() };
        if leading_javadoc(source, span.start).is_some() {
            r.has.push(Facet::Javadoc);
        }
        if methods + fields + constants > 0 {
            r.has.push(Facet::Content);
        }
        r.detail = with_annotations(format!("{}{} · {} righe", kind_word(kind), if package.is_empty() { String::new() } else { format!(" · {package}") }, r.measures.lines), &r.annotations);
        out.push(r);
    }
    out
}

/// A type of the file, with what every row of it and of its members shares.
struct TypeAt<'a> {
    path: &'a str,
    source: &'a str,
    lines: &'a Lines,
    package: &'a str,
    test: bool,
    t: &'a TypeDecl,
    kind: Kind,
    roles: Vec<Role>,
}

impl TypeAt<'_> {
    /// A row of the type or of one of its members: its kind, file, package, roles.
    fn base(&self, entity: Entity, name: &str) -> Row {
        let mut r = Row::new(entity, name);
        r.kind = Some(self.kind);
        r.file = self.path.to_string();
        r.package = self.package.to_string();
        r.roles = self.roles.clone();
        r.test = self.test;
        r
    }

    /// The rows of the type's methods and constructors; how many methods.
    fn method_rows(&self, out: &mut Vec<Row>) -> u64 {
        let (t, source, lines) = (self.t, self.source, self.lines);
        let mut methods = 0u64;
        for m in t.methods.iter().filter(|m| m.span.is_some() && !m.name.is_empty()) {
            let s = m.span.expect("filtered");
            let text = source.get(s.start..s.end).unwrap_or("");
            let constructor = m.name == "<init>";
            // a record's accessors and canonical constructor are the language's, at its components: not written
            if t.kind == TypeKind::Record && (t.fields.iter().any(|f| f.span == m.span) || constructor && !text.contains('{')) {
                continue;
            }
            let name = if constructor { t.name.clone() } else { m.name.clone() };
            let mut r = self.base(if constructor { Entity::Constructors } else { Entity::Methods }, &name);
            r.owner = t.name.clone();
            r.annotations = names(&m.annotations);
            r.modifiers = method_modifiers(m);
            r.type_text = m.return_type_text.clone();
            r.params = m.params.iter().map(|p| (p.type_text.clone(), p.name.clone())).collect();
            r.measures.lines = lines.span(s.start, s.end);
            r.measures.params = r.params.len() as u64;
            r.line = Some(lines.at(s.start));
            if leading_javadoc(source, s.start).is_some() {
                r.has.push(Facet::Javadoc);
            }
            let body = if m.is_abstract { None } else { body_of(text, if constructor { &t.name } else { &m.name }) };
            if body.is_some() {
                r.has.push(Facet::Body);
            }
            if body.is_some_and(has_statements) {
                r.has.push(Facet::Content);
            }
            let params: Vec<String> = m.params.iter().map(|p| format!("{} {}", simple(&p.type_text), p.name)).collect();
            r.label = if constructor { format!("{}({})", t.name, params.join(", ")) } else { format!("{}.{}({})", t.name, m.name, params.join(", ")) };
            r.detail = with_annotations(format!("{} · {} righe", modifier_word(r.modifiers[0]), r.measures.lines), &r.annotations);
            if !constructor {
                methods += 1;
            }
            out.push(r);
        }
        methods
    }

    /// The rows of the type's fields and constants; how many fields, how many constants.
    fn field_rows(&self, out: &mut Vec<Row>) -> (u64, u64) {
        let (t, source, lines) = (self.t, self.source, self.lines);
        let (mut fields, mut constants) = (0u64, 0u64);
        let constants_end = if t.kind == TypeKind::Enum { enum_constants_end(t, source) } else { 0 };
        for f in t.fields.iter().filter(|f| f.span.is_some()) {
            let s = f.span.expect("filtered");
            let constant = is_enum_constant(t, f, constants_end);
            let mut r = self.base(if constant { Entity::Constants } else { Entity::Fields }, &f.name);
            r.owner = t.name.clone();
            r.annotations = names(&f.annotations);
            r.modifiers = vec![visibility(f.visibility)];
            if f.is_static {
                r.modifiers.push(Modifier::Static);
            }
            if f.is_final {
                r.modifiers.push(Modifier::Final);
            }
            r.type_text = f.type_text.clone();
            r.line = Some(lines.at(s.start));
            r.measures.lines = lines.span(s.start, s.end);
            if leading_javadoc(source, s.start).is_some() {
                r.has.push(Facet::Javadoc);
            }
            r.label = format!("{}.{}", t.name, f.name);
            r.detail = if constant {
                format!("costante di {}", t.name)
            } else {
                with_annotations(format!("{} {}", modifier_word(r.modifiers[0]), simple(&f.type_text)), &r.annotations)
            };
            if constant {
                constants += 1;
            } else {
                fields += 1;
                // a `static final` named as one is a constant too
                if is_named_constant(f) && t.kind != TypeKind::Enum {
                    constants += 1;
                    let mut c = r.clone();
                    c.entity = Entity::Constants;
                    out.push(c);
                }
            }
            out.push(r);
        }
        (fields, constants)
    }
}
