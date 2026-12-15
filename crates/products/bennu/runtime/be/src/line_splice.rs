//! Replacing, inserting or deleting whole **lines** of a text — the primitive a viewer's inline
//! editing is built on (a table row, a dictionary entry).
//!
//! Pure on purpose: the handler in `project.rs` reads the file, calls this, and writes it back, so
//! everything with an invariant to keep — the file's own line endings, a last line with no
//! terminator, the bounds — is testable without a filesystem. The frontend has a twin
//! (`utils/line-splice.ts`) for a buffer it already holds; the two must agree, which is what the
//! tests on both sides pin.

/// The line terminator of `line`: `"\r\n"`, `"\n"`, or `""` for a last line that has none.
fn terminator(line: &str) -> &'static str {
    if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}

/// The file's own line ending: the first one found, `"\n"` when it has none.
fn dominant_eol(body: &str) -> &'static str {
    body.split_inclusive('\n').map(terminator).find(|t| !t.is_empty()).unwrap_or("\n")
}

/// Splice `replacement` over lines `from..=to` (1-based, inclusive) of `body`.
///
/// * `to == from - 1` **inserts** before line `from`; `from == lines + 1` appends.
/// * `replacement == None` **deletes** the range.
/// * A `to` past the end is clamped to the last line, so "delete from here to the end" needs no count.
/// * The replacement is written with the **file's** line ending whatever it arrived with, and the
///   replaced range's last terminator is kept — so editing the last line of a file that does not end
///   in a newline does not give it one.
pub fn splice_lines(
    body: &str,
    from: u32,
    to: u32,
    replacement: Option<&str>,
) -> Result<String, String> {
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let count = lines.len() as u32;
    let to = to.min(count);
    if from < 1 || from > count + 1 || to + 1 < from {
        return Err(format!("line range {from}..{to} is outside the file ({count} lines)"));
    }
    let eol = dominant_eol(body);
    let (from_i, to_i) = ((from - 1) as usize, to as usize);

    // What closes the new block: the terminator of the line it replaces; a plain insertion gets the
    // file's own.
    let closing = if to >= from { terminator(lines[to_i - 1]) } else { eol };

    let mut out = String::with_capacity(body.len());
    out.extend(lines[..from_i].iter().copied());
    // Appending after a last line that has no terminator needs one to separate the two.
    if from_i > 0 && from == count + 1 && terminator(lines[from_i - 1]).is_empty() && replacement.is_some() {
        out.push_str(eol);
    }
    if let Some(text) = replacement {
        let unified = text.replace("\r\n", "\n");
        out.push_str(&unified.replace('\n', eol));
        out.push_str(closing);
    }
    out.extend(lines[to_i..].iter().copied());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_a_range_keeping_the_terminator() {
        assert_eq!(splice_lines("a\nb\nc\n", 2, 2, Some("B")).unwrap(), "a\nB\nc\n");
        assert_eq!(splice_lines("a\nb\nc\n", 1, 2, Some("X")).unwrap(), "X\nc\n");
    }

    #[test]
    fn writes_in_the_files_own_line_ending() {
        assert_eq!(splice_lines("a\r\nb\r\n", 2, 2, Some("x\ny")).unwrap(), "a\r\nx\r\ny\r\n");
    }

    #[test]
    fn insert_and_append() {
        assert_eq!(splice_lines("a\nc\n", 2, 1, Some("b")).unwrap(), "a\nb\nc\n");
        assert_eq!(splice_lines("a\nb\n", 3, 2, Some("c")).unwrap(), "a\nb\nc\n");
    }

    #[test]
    fn appending_after_a_last_line_without_terminator_separates_them() {
        assert_eq!(splice_lines("a\nb", 3, 2, Some("c")).unwrap(), "a\nb\nc\n");
    }

    #[test]
    fn editing_an_unterminated_last_line_does_not_add_a_newline() {
        assert_eq!(splice_lines("a\nb", 2, 2, Some("B")).unwrap(), "a\nB");
    }

    #[test]
    fn deletes_and_clamps_the_end() {
        assert_eq!(splice_lines("a\nb\nc\n", 2, 2, None).unwrap(), "a\nc\n");
        assert_eq!(splice_lines("a\nb\nc\n", 2, 99, None).unwrap(), "a\n");
    }

    #[test]
    fn out_of_range_is_refused() {
        assert!(splice_lines("a\n", 0, 1, Some("x")).is_err());
        assert!(splice_lines("a\n", 5, 5, Some("x")).is_err());
    }
}
