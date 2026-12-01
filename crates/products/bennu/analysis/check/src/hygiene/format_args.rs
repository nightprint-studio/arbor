//! A format string and its arguments that disagree:
//!
//! - `String.format` / `printf` / `formatted`: fewer arguments than `%` specifiers throws
//!   `MissingFormatArgumentException`; more are silently dropped;
//! - a logger's `{}` placeholders (SLF4J, Log4j 2, Logback): a value given with no `{}` for it never shows. One argument
//!   more than the placeholders is allowed — the last may be the exception, logged with its stack trace.
//!
//! Only a format written as a literal is read, and a format with indexed (`%1$s`) or relative (`%<s`) specifiers is left
//! alone.

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;


const LOG_LEVELS: &[&str] = &["trace", "debug", "info", "warn", "error", "fatal"];

pub fn format_args_warnings_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for call in nodes.iter().copied().filter(|n| n.kind() == "method_invocation") {
        let Some(name) = call.child_by_field_name("name").and_then(|n| n.utf8_text(bytes).ok()) else { continue };
        let Some(args) = call.child_by_field_name("arguments") else { continue };
        let mut c = args.walk();
        let args: Vec<Node> = args.named_children(&mut c).collect();
        let receiver = call.child_by_field_name("object").and_then(|o| o.utf8_text(bytes).ok()).unwrap_or("");
        let (format, given) = match name {
            // `String.format(fmt, …)`, `out.printf(fmt, …)`, and the Locale-first forms
            "format" | "printf" if receiver == "String" || name == "printf" => {
                let first_is_format = args.first().is_some_and(|a| a.kind() == "string_literal");
                let at = if first_is_format { 0 } else { 1 };
                match args.get(at) {
                    Some(f) if f.kind() == "string_literal" => (*f, args.len() - at - 1),
                    _ => continue,
                }
            }
            // `MessageFormat.format("{0} …", …)`: its own placeholders, and its own way of quoting
            "format" if receiver.rsplit('.').next() == Some("MessageFormat") => {
                if let Some(d) = message_format(call, &args, bytes) {
                    out.push(d);
                }
                continue;
            }
            // `"…".formatted(…)`
            "formatted" => match call.child_by_field_name("object") {
                Some(f) if f.kind() == "string_literal" => (f, args.len()),
                _ => continue,
            },
            _ if LOG_LEVELS.contains(&name) && looks_like_logger(receiver) => {
                match args.first() {
                    Some(f) if f.kind() == "string_literal" => {
                        let Some(text) = literal(*f, bytes) else { continue };
                        let wanted = text.matches("{}").count() - text.matches("\\{}").count();
                        let given = args.len() - 1;
                        if given < wanted {
                            out.push(CheckId::FormatArguments.at(call, format!("the message has {wanted} `{{}}` but {given} value{} given: the rest print as `{{}}`", if given == 1 { " is" } else { "s are" })));
                        } else if given > wanted + 1 {
                            out.push(CheckId::FormatArguments.at(call, format!("{given} values for {wanted} `{{}}`: {} never show{}", given - wanted, if given - wanted == 1 { "s" } else { "" })));
                        }
                        continue;
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        let Some(text) = literal(format, bytes) else { continue };
        let Some(wanted) = specifiers(&text) else { continue };
        if given < wanted {
            out.push(CheckId::FormatArguments.at(call, format!("the format has {wanted} specifier{} but {given} argument{} given: this throws MissingFormatArgumentException", plural(wanted), if given == 1 { " is" } else { "s are" })));
        } else if given > wanted {
            out.push(CheckId::FormatArguments.at(call, format!("{given} arguments for {wanted} specifier{}: the extra ones are ignored", plural(wanted))));
        }
    }
    out
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// `log`, `logger`, `LOG`, `LOGGER`, `this.log`: what a logger field is called.
fn looks_like_logger(receiver: &str) -> bool {
    let last = receiver.rsplit('.').next().unwrap_or(receiver).to_lowercase();
    matches!(last.as_str(), "log" | "logger" | "slf4jlogger" | "audit" | "auditlog")
}

/// A string literal's text without its quotes; `None` for a text block or a concatenation.
fn literal(n: Node, bytes: &[u8]) -> Option<String> {
    let t = n.utf8_text(bytes).ok()?;
    (t.len() >= 2 && t.starts_with('"') && !t.starts_with("\"\"\"")).then(|| t[1..t.len() - 1].to_string())
}

/// `MessageFormat.format(pattern, args…)`: a `{n}` with no argument for it (printed as `{n}`), arguments no `{n}` uses,
/// and the apostrophe trap — a single `'` (Italian `l'ordine`) starts a quoted part, and every `{n}` after it is printed
/// as written. Only a literal pattern with plain `{n}` / `{n,type…}` placeholders and arguments passed one by one.
fn message_format(call: Node, args: &[Node], bytes: &[u8]) -> Option<Diagnostic> {
    let pattern = literal(*args.first()?, bytes)?;
    // an `Object[]` passed whole is counted by its length only when written in place
    let given = match args.get(1) {
        Some(a) if args.len() == 2 && a.kind() == "array_creation_expression" => {
            let init = (0..a.named_child_count()).filter_map(|i| a.named_child(i)).find(|n| n.kind() == "array_initializer")?;
            init.named_child_count()
        }
        // one name: an `Object[]` spreads into the arguments, anything else is one — told by its declaration, or not at all
        Some(a) if args.len() == 2 && a.kind() == "identifier" => match declared_type(call, a.utf8_text(bytes).ok()?, bytes)? {
            t if t.contains('[') || t.contains("...") => return None,
            _ => 1,
        },
        _ => args.len() - 1,
    };
    let read = read_message_pattern(&pattern)?;
    if let Some(quoted) = read.quoted.first() {
        return Some(CheckId::FormatArguments.at(call, format!("`{{{quoted}}}` is inside a quoted part (an apostrophe opened it) and is printed as written — double the apostrophe: `''`")));
    }
    let wanted = read.indices.iter().max().map_or(0, |m| m + 1);
    if given < wanted {
        let missing = wanted - 1;
        return Some(CheckId::FormatArguments.at(call, format!("the pattern uses `{{{missing}}}` but {given} argument{} given: it is printed as `{{{missing}}}`", if given == 1 { " is" } else { "s are" })));
    }
    (given > wanted).then(|| CheckId::FormatArguments.at(call, format!("{given} arguments for a pattern that uses {wanted}: the extra ones never show")))
}

/// How `name` is declared where the call is: a parameter or a local of its method, else a field of its class (the type,
/// with `[]` / `...` when it is an array). `None` when the declaration is not in this file.
fn declared_type(at: Node, name: &str, bytes: &[u8]) -> Option<String> {
    let method = crate::flow::locals::enclosing_method(at)?;
    let named = |n: Node| n.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()) == Some(name);
    let text = |n: Node| n.utf8_text(bytes).unwrap_or("").to_string();
    for n in crate::flow::locals::descendants(method) {
        match n.kind() {
            "formal_parameter" | "spread_parameter" if n.named_children(&mut n.walk()).any(|c| c.kind() == "variable_declarator" && named(c)) || named(n) => return Some(text(n)),
            "variable_declarator" if named(n) => return n.parent().map(text),
            _ => {}
        }
    }
    let body = method.parent()?;
    let mut c = body.walk();
    let field = body.named_children(&mut c).filter(|f| f.kind() == "field_declaration").find(|f| f.named_children(&mut f.walk()).any(|v| v.kind() == "variable_declarator" && named(v)));
    field.map(text)
}

struct MessagePattern {
    /// The argument indices used outside quotes.
    indices: Vec<usize>,
    /// The ones written inside a quoted part — printed as text.
    quoted: Vec<usize>,
}

/// The placeholders of a `MessageFormat` pattern; `None` for one this does not read (a nested pattern, a name).
fn read_message_pattern(text: &str) -> Option<MessagePattern> {
    let mut out = MessagePattern { indices: Vec::new(), quoted: Vec::new() };
    let chars: Vec<char> = text.chars().collect();
    let (mut i, mut quoted) = (0, false);
    while i < chars.len() {
        match chars[i] {
            '\'' if chars.get(i + 1) == Some(&'\'') => i += 1,
            '\'' => quoted = !quoted,
            '{' => {
                let start = i + 1;
                let mut j = start;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                if j == start || !matches!(chars.get(j), Some('}') | Some(',')) {
                    if !quoted {
                        return None;
                    }
                } else {
                    let index: usize = chars[start..j].iter().collect::<String>().parse().ok()?;
                    if quoted { out.quoted.push(index) } else { out.indices.push(index) }
                    // a `{n,choice,…}` may nest patterns: skip to its balanced end
                    let mut depth = 0;
                    while j < chars.len() {
                        match chars[j] {
                            '{' => depth += 1,
                            '}' if depth == 0 => break,
                            '}' => depth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    i = j;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Some(out)
}

/// How many arguments a `java.util.Formatter` format takes; `None` when it numbers them (`%1$s`, `%<s`).
fn specifiers(text: &str) -> Option<usize> {
    let mut count = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        // the flags, width and precision, then the conversion
        let mut spec = String::new();
        while let Some(&n) = chars.peek() {
            chars.next();
            spec.push(n);
            if n.is_ascii_alphabetic() || n == '%' {
                break;
            }
        }
        match spec.chars().last() {
            Some('%') | Some('n') => {}
            Some(_) if spec.contains('$') || spec.starts_with('<') => return None,
            // `%tY`: the `t` is followed by its own letter
            Some('t') | Some('T') => {
                chars.next();
                count += 1;
            }
            Some(_) => count += 1,
            None => {}
        }
    }
    Some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warnings(body: &str) -> Vec<String> {
        let src = format!("class C {{\n  void m(Object a, Object b, Exception e, Object[] values) {{\n    {body}\n  }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        format_args_warnings_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn too_few_or_too_many_format_arguments() {
        assert_eq!(warnings("String s = String.format(\"%s and %d\", a);"), ["the format has 2 specifiers but 1 argument is given: this throws MissingFormatArgumentException"]);
        assert_eq!(warnings("String s = String.format(\"%s\", a, b);").len(), 1);
        assert_eq!(warnings("System.out.printf(\"%s %s%n\", a);").len(), 1);
        assert_eq!(warnings("String s = \"%s-%s\".formatted(a);").len(), 1);
        assert_eq!(warnings("String s = String.format(java.util.Locale.ROOT, \"%s %s\", a);").len(), 1, "the Locale first");
    }

    #[test]
    fn formats_that_agree_or_are_not_read() {
        assert!(warnings("String s = String.format(\"%s is 100%% and %n\", a);").is_empty(), "%% and %n take nothing");
        assert!(warnings("String s = String.format(\"%1$s %1$s\", a);").is_empty(), "indexed: not counted");
        assert!(warnings("String s = String.format(\"%-10s|%5.2f|%tY\", a, b, a);").is_empty(), "flags, width, precision, dates");
        assert!(warnings("String s = String.format(fmt, a);").is_empty(), "a format that is not a literal");
        assert!(warnings("String s = other.format(\"%s %s\", a);").is_empty(), "not String.format");
    }

    #[test]
    fn message_format_placeholders() {
        assert_eq!(warnings("String s = MessageFormat.format(\"{0} e {1}\", a);"), ["the pattern uses `{1}` but 1 argument is given: it is printed as `{1}`"]);
        assert_eq!(warnings("String s = java.text.MessageFormat.format(\"{0}\", a, b);").len(), 1, "an extra argument");
        assert!(warnings("String s = MessageFormat.format(\"{1} prima di {0}\", a, b);").is_empty(), "any order");
        assert!(warnings("String s = MessageFormat.format(\"{0} e ancora {0}\", a);").is_empty(), "used twice");
        assert!(warnings("String s = MessageFormat.format(\"{0,number,#.##} su {1,date,short}\", a, b);").is_empty(), "with a type and a style");
        assert!(warnings("String s = MessageFormat.format(\"{0,choice,0#nessuno|1#uno|1<{0} tanti}\", a);").is_empty(), "a nested pattern");
        assert!(warnings("String s = MessageFormat.format(\"{0} e {1}\", new Object[] { a, b });").is_empty(), "an array written in place");
        assert_eq!(warnings("String s = MessageFormat.format(\"{0} e {1}\", new Object[] { a });").len(), 1);
        assert!(warnings("String s = MessageFormat.format(\"{0} e {1}\", values);").is_empty(), "an array variable: its length is unknown");
        assert!(warnings("String s = MessageFormat.format(pattern, a);").is_empty(), "a pattern that is not a literal");
    }

    #[test]
    fn the_apostrophe_quotes_what_follows() {
        let d = warnings("String s = MessageFormat.format(\"l'ordine {0} è chiuso\", a);");
        assert_eq!(d, ["`{0}` is inside a quoted part (an apostrophe opened it) and is printed as written — double the apostrophe: `''`"]);
        assert!(warnings("String s = MessageFormat.format(\"l''ordine {0} è chiuso\", a);").is_empty(), "a doubled apostrophe is one apostrophe");
        assert!(warnings("String s = MessageFormat.format(\"'{literal}' e {0}\", a);").is_empty(), "a quoted brace on purpose, the placeholder outside");
    }

    #[test]
    fn logger_placeholders() {
        assert_eq!(warnings("log.info(\"{} and {}\", a);").len(), 1);
        assert_eq!(warnings("LOGGER.debug(\"{}\", a, b, e);").len(), 1, "two values never show");
        assert!(warnings("log.error(\"failed for {}\", a, e);").is_empty(), "the last may be the exception");
        assert!(warnings("log.info(\"{} and {}\", a, b);").is_empty());
        assert!(warnings("this.log.warn(\"done\");").is_empty());
        assert!(warnings("list.info(\"{}\");").is_empty(), "not a logger");
    }
}
