//! Text scanning shared by the template, filter and condition parsers: splitting at a separator that is not
//! inside a string or a bracket.

/// Byte offset of the first `pat` in `s` that is outside a `"…"` string and outside `()` `[]` `{}`.
pub(crate) fn find_top(s: &str, pat: &str) -> Option<usize> {
    let (mut depth, mut quoted, mut escaped) = (0i32, false, false);
    for (i, c) in s.char_indices() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                continue;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 && s[i..].starts_with(pat) {
            return Some(i);
        }
    }
    None
}

/// `s` cut at every top-level `pat` (see [`find_top`]). Always at least one piece.
pub(crate) fn split_top<'a>(s: &'a str, pat: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(at) = find_top(rest, pat) {
        out.push(&rest[..at]);
        rest = &rest[at + pat.len()..];
    }
    out.push(rest);
    out
}

/// A `"quoted"` or `'quoted'` text without its quotes (and with `\"`, `\\`, `\n`, `\t` undone); anything else as is.
pub(crate) fn unquote(s: &str) -> String {
    let s = s.trim();
    let inner = match (s.chars().next(), s.chars().last()) {
        (Some('"'), Some('"')) if s.len() >= 2 => &s[1..s.len() - 1],
        (Some('\''), Some('\'')) if s.len() >= 2 => return s[1..s.len() - 1].to_string(),
        _ => return s.to_string(),
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_separator_inside_a_string_or_a_bracket_does_not_split() {
        assert_eq!(split_top("a, \"b,c\", f(1,2), [3,4]", ","), ["a", " \"b,c\"", " f(1,2)", " [3,4]"]);
        assert_eq!(split_top("x ?? 1 | upper", "|"), ["x ?? 1 ", " upper"]);
        assert_eq!(find_top("a ?? b", "??"), Some(2));
        assert_eq!(find_top("\"??\"", "??"), None);
    }

    #[test]
    fn quotes_are_removed_and_escapes_undone() {
        assert_eq!(unquote("\"a \\\"b\\\" \\\\ \\n\""), "a \"b\" \\ \n");
        assert_eq!(unquote("'x y'"), "x y");
        assert_eq!(unquote("  plain "), "plain");
    }
}
