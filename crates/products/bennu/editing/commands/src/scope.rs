//! What is around the caret: the class it is in (its fields, its supertypes), the method (its parameters and the variables declared
//! before the caret), and where a new member, a new field and a new import would go.

use bennu_java::prelude::parse_java;
use tree_sitter::Node;

use crate::decl::{annotations, decl_type, kids, text, TYPE_KINDS};

/// A constructor, for adding a dependency to it: a parameter before its `)`, an assignment after its last statement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Constructor {
    /// Byte offset of its parameter list's closing `)`.
    pub params_close: usize,
    pub has_params: bool,
    /// Byte offset after its last statement (or after its body's `{`), and the indentation its statements use.
    pub body_end: usize,
    pub statement_indent: String,
    /// Every parameter is stored in a field of the same name (`this.repo = repo;`): the shape a dependency is added to.
    pub assigns_params: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    pub class: String,
    pub is_interface: bool,
    /// Superclass and interfaces as written.
    pub supertypes: Vec<String>,
    /// The class's fields, `(type, name)`.
    pub fields: Vec<(String, String)>,
    /// The class's annotations (`RequiredArgsConstructor`, `Service`).
    pub annotations: Vec<String>,
    /// The annotation its fields are injected with (`Autowired`, `Inject`), when it injects fields: how this class takes its
    /// dependencies. Already imported, since the file uses it.
    pub field_injection: Option<String>,
    /// The class's constructors, as far as injecting one more dependency through them needs.
    pub constructors: Vec<Constructor>,
    /// Parameters and locals visible at the caret, `(type, name)`, in declaration order.
    pub vars: Vec<(String, String)>,
    /// A local's other words: the ones of the call that fills it (`comunicazioniService.lista_comunicazioni(…)` → `comunicazioni`,
    /// `lista`), so a command can name a `List<WInvComEntity> result` by what it holds.
    pub var_words: Vec<(String, Vec<String>)>,
    /// A local filled by a call on a variable or a field: `(local, receiver, method)` — what types a `var`/`val` local.
    pub var_calls: Vec<(String, String, String)>,
    /// Inside a method (or constructor) body.
    pub in_body: bool,
    pub in_static: bool,
    /// Byte offset right after the method the caret is in (or before the class's closing brace): where a new member goes.
    pub member_at: usize,
    /// Byte offset after the last field (or after the class's opening brace): where an injected field goes.
    pub field_at: usize,
    /// Byte offset where a new import line goes.
    pub import_at: usize,
    /// Imports as written, `java.util.List` / `demo.*`.
    pub imports: Vec<String>,
    pub package: String,
    /// The indentation of the caret's line, and of the class's members.
    pub indent: String,
    pub member_indent: String,
}

impl Scope {
    /// Gives a `var` / `val` local the type its call returns (`val comunicazioni = service.list(…)` is the method's `List<…>`).
    pub fn infer_locals(&mut self, decls: &crate::decl::Decls) {
        for i in 0..self.vars.len() {
            if !matches!(self.vars[i].0.as_str(), "var" | "val" | "") {
                continue;
            }
            let name = self.vars[i].1.clone();
            let Some((_, receiver, method)) = self.var_calls.iter().find(|(v, _, _)| *v == name) else { continue };
            let Some((rt, _)) = self.fields.iter().chain(&self.vars).find(|(_, n)| n == receiver) else { continue };
            let ret = decls.class(rt).and_then(|c| c.methods.iter().find(|m| m.name == *method)).map(|m| crate::decl::simple_generic(&m.full_ret));
            if let Some(ret) = ret.filter(|r| !r.is_empty() && r != "void") {
                self.vars[i].0 = ret;
            }
        }
    }

    /// Whether a simple type name needs no import here.
    pub fn sees(&self, fqcn: &str) -> bool {
        let pkg = fqcn.rsplit_once('.').map_or("", |p| p.0);
        pkg.is_empty() || pkg == "java.lang" || pkg == self.package || self.imports.iter().any(|i| i == fqcn || i.strip_suffix(".*") == Some(pkg))
    }
}

fn line_indent(src: &str, offset: usize) -> String {
    let start = src[..offset.min(src.len())].rfind('\n').map_or(0, |i| i + 1);
    src[start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

/// The innermost node of `kind` containing `offset`.
fn enclosing<'t>(root: Node<'t>, offset: usize, kinds: &[&str]) -> Option<Node<'t>> {
    let mut best = None;
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.start_byte() <= offset && offset <= n.end_byte() {
            if kinds.contains(&n.kind()) {
                best = Some(n);
            }
            stack.extend(kids(&n));
        }
    }
    best
}

/// Variables declared in `n` before `offset`, without entering nested methods or classes.
/// Words of code that say nothing about what a value is.
const PLUMBING: &[&str] = &["stream", "collect", "collectors", "list", "to", "get", "map", "filter", "of", "new", "this", "build", "builder", "and", "or", "by", "all", "find", "the"];

/// For each local declared before `offset` and filled by a call: the words of the calls and receivers of its initializer.
fn filled_by(n: Node, src: &str, offset: usize, out: &mut Vec<(String, Vec<String>)>, calls: &mut Vec<(String, String, String)>) {
    for k in kids(&n) {
        if k.start_byte() >= offset {
            break;
        }
        if k.kind() == "local_variable_declaration" && k.end_byte() <= offset {
            for d in kids(&k).into_iter().filter(|d| d.kind() == "variable_declarator") {
                let (Some(name), Some(value)) = (d.child_by_field_name("name"), d.child_by_field_name("value")) else { continue };
                if value.kind() == "method_invocation" {
                    if let (Some(o), Some(m)) = (value.child_by_field_name("object"), value.child_by_field_name("name")) {
                        let receiver = text(src, &o).trim_start_matches("this.");
                        if receiver.chars().all(|c| c.is_alphanumeric() || c == '_') {
                            calls.push((text(src, &name).to_string(), receiver.to_string(), text(src, &m).to_string()));
                        }
                    }
                }
                if !text(src, &value).contains('(') {
                    continue;
                }
                let mut words: Vec<String> = text(src, &value)
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .filter(|w| w.starts_with(|c: char| c.is_ascii_lowercase()))
                    .flat_map(crate::words::subwords)
                    .filter(|w| w.chars().count() > 2 && !PLUMBING.contains(&w.as_str()))
                    .collect();
                words.dedup();
                if !words.is_empty() {
                    out.push((text(src, &name).to_string(), words));
                }
            }
        } else if k.end_byte() >= offset && !matches!(k.kind(), "class_body" | "method_declaration" | "lambda_expression" | "class_declaration") {
            filled_by(k, src, offset, out, calls);
        }
    }
}

fn locals_before(n: Node, src: &str, offset: usize, out: &mut Vec<(String, String)>) {
    for k in kids(&n) {
        if k.start_byte() >= offset {
            break;
        }
        match k.kind() {
            "local_variable_declaration" if k.end_byte() <= offset => {
                let ty = k.child_by_field_name("type").map(|t| text(src, &t).to_string()).unwrap_or_default();
                for d in kids(&k).into_iter().filter(|d| d.kind() == "variable_declarator") {
                    if let Some(name) = d.child_by_field_name("name") {
                        out.push((written(&ty), text(src, &name).to_string()));
                    }
                }
            }
            "class_body" | "method_declaration" | "lambda_expression" | "class_declaration" => {}
            // a block, a for, a try the caret is inside: its own declarations are visible
            _ if k.end_byte() >= offset => {
                if k.kind() == "enhanced_for_statement" {
                    if let (Some(t), Some(nm)) = (k.child_by_field_name("type"), k.child_by_field_name("name")) {
                        out.push((written(text(src, &t)), text(src, &nm).to_string()));
                    }
                }
                if k.kind() == "catch_clause" {
                    if let Some(p) = kids(&k).into_iter().find(|p| p.kind() == "catch_formal_parameter") {
                        if let Some(nm) = p.child_by_field_name("name") {
                            let ty = kids(&p).into_iter().find(|t| t.kind() == "catch_type").map(|t| text(src, &t).to_string()).unwrap_or_default();
                            out.push((ty, text(src, &nm).to_string()));
                        }
                    }
                }
                locals_before(k, src, offset, out);
            }
            _ => {}
        }
    }
}

/// A local's type as the engine compares it: `var` stays `var`, generics kept (`List<Message>`), packages dropped.
fn written(ty: &str) -> String {
    let t: String = ty.split_whitespace().collect::<Vec<_>>().join("");
    match t.split_once('<') {
        Some((base, rest)) => format!("{}<{}", base.rsplit('.').next().unwrap_or(base), rest.replace(',', ", ")),
        None => decl_type(&t),
    }
}

fn constructor_of(k: &Node, src: &str, unit: &str) -> Constructor {
    let params = k.child_by_field_name("parameters");
    let names: Vec<String> = params
        .map(|p| kids(&p).into_iter().filter(|f| f.kind() == "formal_parameter").filter_map(|f| f.child_by_field_name("name").map(|n| text(src, &n).to_string())).collect())
        .unwrap_or_default();
    let body = k.child_by_field_name("body");
    let statements: Vec<Node> = body.map(|b| kids(&b).into_iter().filter(|x| x.is_named() && !x.kind().ends_with("comment")).collect()).unwrap_or_default();
    let assigned = |name: &str| {
        statements.iter().any(|st| {
            let t: String = text(src, st).split_whitespace().collect();
            t == format!("this.{name}={name};")
        })
    };
    let ctor_indent = line_indent(src, k.start_byte());
    Constructor {
        params_close: params.map_or(0, |p| p.end_byte().saturating_sub(1)),
        has_params: !names.is_empty(),
        body_end: statements.last().map(|st| st.end_byte()).or_else(|| body.map(|b| b.start_byte() + 1)).unwrap_or(0),
        statement_indent: statements.first().map(|st| line_indent(src, st.start_byte())).unwrap_or_else(|| format!("{ctor_indent}{unit}")),
        assigns_params: !names.is_empty() && names.iter().all(|n| assigned(n)),
    }
}

pub fn scope_at(src: &str, offset: usize) -> Scope {
    let offset = offset.min(src.len());
    let mut s = Scope { indent: line_indent(src, offset), ..Default::default() };
    let Some(tree) = parse_java(src) else { return s };
    let root = tree.root_node();
    for k in kids(&root) {
        match k.kind() {
            "package_declaration" => {
                s.package = text(src, &k).trim_start_matches("package").trim().trim_end_matches(';').trim().to_string();
                s.import_at = k.end_byte();
            }
            "import_declaration" => {
                let t = text(src, &k).trim_start_matches("import").trim().trim_end_matches(';').trim().trim_start_matches("static ").to_string();
                s.imports.push(t);
                s.import_at = k.end_byte();
            }
            _ => {}
        }
    }
    let Some(class) = enclosing(root, offset, TYPE_KINDS) else { return s };
    s.class = class.child_by_field_name("name").map(|n| text(src, &n).to_string()).unwrap_or_default();
    s.is_interface = class.kind() == "interface_declaration";
    s.annotations = annotations(&class, src);
    for k in kids(&class) {
        if matches!(k.kind(), "superclass" | "super_interfaces" | "extends_interfaces") {
            let list = kids(&k).into_iter().find(|x| x.kind() == "type_list");
            let items = list.map(|l| kids(&l)).unwrap_or_else(|| kids(&k));
            s.supertypes.extend(items.into_iter().filter(|t| t.is_named()).map(|t| text(src, &t).to_string()));
        }
    }
    let Some(body) = class.child_by_field_name("body") else { return s };
    s.field_at = body.start_byte() + 1;
    s.member_at = body.end_byte().saturating_sub(1);
    s.member_indent = kids(&body).into_iter().find(|m| m.is_named() && m.kind() != "line_comment" && m.kind() != "block_comment").map(|m| line_indent(src, m.start_byte())).unwrap_or_else(|| format!("{}    ", line_indent(src, class.start_byte())));
    let unit = s.member_indent.strip_prefix(&line_indent(src, class.start_byte())).unwrap_or("    ").to_string();
    for k in kids(&body) {
        if k.kind() == "constructor_declaration" {
            s.constructors.push(constructor_of(&k, src, &unit));
        }
        if k.kind() == "field_declaration" {
            s.field_at = k.end_byte();
            let anns = annotations(&k, src);
            if let Some(a) = anns.into_iter().find(|a| a == "Autowired" || a == "Inject") {
                s.field_injection.get_or_insert(a);
            }
            if text(src, &k).contains("static ") {
                continue;
            }
            let ty = k.child_by_field_name("type").map_or(String::new(), |t| written(text(src, &t)));
            for d in kids(&k).into_iter().filter(|d| d.kind() == "variable_declarator") {
                if let Some(x) = d.child_by_field_name("name") {
                    s.fields.push((ty.clone(), text(src, &x).to_string()));
                }
            }
        }
    }
    if let Some(m) = enclosing(body, offset, &["method_declaration", "constructor_declaration"]).filter(|m| m.parent().map(|p| p.id()) == Some(body.id())) {
        s.member_at = m.end_byte();
        s.in_static = kids(&m).into_iter().any(|x| x.kind() == "modifiers" && text(src, &x).contains("static"));
        if let Some(params) = m.child_by_field_name("parameters") {
            for p in kids(&params).into_iter().filter(|p| p.kind() == "formal_parameter") {
                if let (Some(t), Some(nm)) = (p.child_by_field_name("type"), p.child_by_field_name("name")) {
                    s.vars.push((written(text(src, &t)), text(src, &nm).to_string()));
                }
            }
        }
        if let Some(b) = m.child_by_field_name("body").filter(|b| b.start_byte() < offset && offset < b.end_byte()) {
            s.in_body = true;
            locals_before(b, src, offset, &mut s.vars);
            filled_by(b, src, offset, &mut s.var_words, &mut s.var_calls);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "package demo;\n\nimport java.util.List;\nimport demo.other.*;\n\npublic class InboxScreen {\n    private final MessageService messageService;\n    private final MessageMapper messageMapper;\n    private static final int MAX = 3;\n\n    void show(List<Message> messages, MessageStatus a, MessageStatus b) {\n        long n = 3;\n        for (Message m : messages) {\n            String s = m.toString();\n            \n        }\n        int late = 1;\n    }\n\n    void other() {}\n}\n";

    fn at(marker_line: usize) -> usize {
        // offset at the end of the given 1-based line
        SRC.lines().take(marker_line).map(|l| l.len() + 1).sum::<usize>() - 1
    }

    #[test]
    fn fields_params_and_locals_before_the_caret() {
        let s = scope_at(SRC, at(15));
        assert_eq!(s.class, "InboxScreen");
        assert_eq!(s.fields, [("MessageService".to_string(), "messageService".to_string()), ("MessageMapper".into(), "messageMapper".into())]);
        let names: Vec<&str> = s.vars.iter().map(|v| v.1.as_str()).collect();
        assert_eq!(names, ["messages", "a", "b", "n", "m", "s"], "late is declared after the caret");
        assert_eq!(s.vars[0].0, "List<Message>");
        assert!(s.in_body);
        assert_eq!(s.indent, "            ");
        assert_eq!(s.member_indent, "    ");
    }

    #[test]
    fn where_members_fields_and_imports_go() {
        let s = scope_at(SRC, at(15));
        assert!(SRC[..s.member_at].ends_with("int late = 1;\n    }"), "after the method the caret is in");
        assert!(SRC[..s.field_at].ends_with("MAX = 3;"));
        assert!(SRC[..s.import_at].ends_with("import demo.other.*;"));
        assert_eq!(s.package, "demo");
    }

    #[test]
    fn visibility_of_types_by_package_and_imports() {
        let s = scope_at(SRC, at(15));
        assert!(s.sees("java.util.List"));
        assert!(s.sees("demo.MessageFilter"), "same package");
        assert!(s.sees("demo.other.Thing"), "wildcard");
        assert!(s.sees("java.lang.String"));
        assert!(!s.sees("java.util.stream.Collectors"));
    }

    #[test]
    fn interfaces_and_their_supertypes() {
        let src = "package demo;\npublic interface MessageRepository extends JpaRepository<Message, Long> {\n    \n}\n";
        let s = scope_at(src, src.find("{\n").unwrap() + 3);
        assert!(s.is_interface);
        assert_eq!(s.supertypes, ["JpaRepository<Message, Long>"]);
        assert!(!s.in_body);
    }
}
