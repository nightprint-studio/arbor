//! What is read off a Java file's text rather than its symbols: the line of an offset, a type's modifiers, a method's body,
//! where an enum's constants end.

use bennu_java::prelude::TypeDecl;

use crate::project_query::model::Modifier;

/// The 1-based lines of a file, found by offset.
pub(super) struct Lines(Vec<usize>);

impl Lines {
    pub(super) fn of(source: &str) -> Lines {
        Lines(source.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i).collect())
    }

    pub(super) fn at(&self, offset: usize) -> u32 {
        self.0.partition_point(|&nl| nl < offset) as u32 + 1
    }

    pub(super) fn span(&self, start: usize, end: usize) -> u64 {
        (self.at(end.saturating_sub(1).max(start)) - self.at(start) + 1) as u64
    }
}

/// A type's modifiers, read off its declaration: the words before its keyword, its annotations left out.
pub(super) fn type_modifiers(t: &TypeDecl, source: &str) -> Vec<Modifier> {
    let mut out = Vec::new();
    let head = t.span.and_then(|s| source.get(s.start..s.end)).unwrap_or("");
    // the annotations' text out, so a word inside one (`@Schema(description = "public")`) is not read
    let mut words = String::new();
    let mut depth = 0i32;
    let mut in_annotation = false;
    for c in head.chars() {
        match c {
            '@' if depth == 0 => in_annotation = true,
            '(' if in_annotation => depth += 1,
            ')' if in_annotation => {
                depth -= 1;
                if depth == 0 {
                    in_annotation = false;
                }
            }
            c if c.is_whitespace() && depth == 0 => {
                in_annotation = false;
                words.push(' ');
            }
            '{' => break,
            c if !in_annotation && depth == 0 => words.push(c),
            _ => {}
        }
    }
    let said: Vec<&str> = words.split_whitespace().take_while(|w| !matches!(*w, "class" | "interface" | "enum" | "record" | "@interface")).collect();
    let has = |w: &str| said.contains(&w);
    // no visibility written: the package's
    out.push(if has("public") {
        Modifier::Public
    } else if has("protected") {
        Modifier::Protected
    } else if has("private") {
        Modifier::Private
    } else {
        Modifier::Package
    });
    if has("static") {
        out.push(Modifier::Static);
    }
    if t.is_abstract || has("abstract") {
        out.push(Modifier::Abstract);
    }
    if t.is_final || has("final") {
        out.push(Modifier::Final);
    }
    out
}

/// The body of a method written at `text` (its span): what is between the braces after its parameters.
pub(super) fn body_of<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let open_params = text.find(&format!("{name}(")).map(|i| i + name.len())?;
    let mut depth = 0i32;
    let mut close_params = None;
    for (i, c) in text[open_params..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close_params = Some(open_params + i);
                    break;
                }
            }
            _ => {}
        }
    }
    let rest = &text[close_params? + 1..];
    let open = rest.find('{')?;
    // a `;` before the brace: no body (an abstract or interface method)
    if rest[..open].contains(';') {
        return None;
    }
    let close = rest.rfind('}')?;
    (close > open).then(|| &rest[open + 1..close])
}

/// Whether a body holds anything but whitespace and comments.
pub(super) fn has_statements(body: &str) -> bool {
    let mut rest = body;
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("//") {
            rest = after.split_once('\n').map_or("", |(_, r)| r);
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, r)| r);
        } else {
            return !rest.is_empty();
        }
    }
}

/// Where an enum's constants end: the first `;` of its body outside the constants' arguments and bodies (the end of the
/// body when there is none).
pub(super) fn enum_constants_end(t: &TypeDecl, source: &str) -> usize {
    let Some(span) = t.span else { return 0 };
    let text = source.get(span.start..span.end).unwrap_or("");
    let Some(open) = text.find('{') else { return span.end };
    let (mut depth, mut quoted) = (0i32, false);
    let mut prev = ' ';
    for (i, c) in text[open + 1..].char_indices() {
        match c {
            '"' if prev != '\\' => quoted = !quoted,
            _ if quoted => {}
            '(' | '{' => depth += 1,
            ')' | '}' => depth -= 1,
            ';' if depth == 0 => return span.start + open + 1 + i,
            _ => {}
        }
        prev = c;
    }
    span.end
}

