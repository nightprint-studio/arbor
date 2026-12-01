//! `? commit di Mario della settimana scorsa che toccano pom.xml` — a commit search said in words.
//!
//! `arbor-phrase` reads the sentence; this module turns what it read into a [`CommitFilter`] —
//! author, a time window, files touched, words of the message, merges — and refuses whatever it
//! cannot turn into one, naming it, rather than searching for something else.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone};
use git2::{Commit, DiffOptions, Repository};

use arbor_phrase::prelude::{read, same_word, Cond, DateParts, Op, TimeSpan, TimeUnit, Val};

/// What a commit has to be to match.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommitFilter {
    /// A substring of the author's name or e-mail, lower case.
    pub author: Option<String>,
    /// Committed at or after (seconds since the epoch).
    pub since: Option<i64>,
    /// Committed before.
    pub until: Option<i64>,
    /// Paths the commit must touch (any of them).
    pub paths: Vec<String>,
    /// Substrings of the message, lower case (all of them).
    pub text: Vec<String>,
    /// `Some(true)`: only merges; `Some(false)`: no merges.
    pub merges: Option<bool>,
    pub limit: Option<usize>,
}

/// The typing errors a search in words was read past — `(as typed, as read)` — for the search bar to say "read as". Empty
/// for a plain search, and for one written right.
pub fn corrections(text: &str) -> Vec<(String, String)> {
    if !is_request(text) {
        return Vec::new();
    }
    read(text.trim_start().trim_start_matches('?')).corrected.into_iter().map(|c| (c.from, c.to)).collect()
}

/// Whether `text` is a search in words: it starts with `?`.
pub fn is_request(text: &str) -> bool {
    text.trim_start().starts_with('?')
}

/// Words that say "touches this file": `che toccano pom.xml`, `touching src/main`.
const TOUCH: &[&str] = &[
    "tocca", "toccano", "toccato", "toccati", "modifica", "modificano", "modificato", "modificati", "cambia", "cambiano",
    "touch", "touches", "touching", "touched", "modify", "modifies", "modifying", "change", "changes", "changing",
    "file", "sul", "nel", "su", "in", "on", "che", "that", "which", "il", "the", "di", "of",
];

const COMMIT_WORDS: &[&str] = &["commit", "commits", "modifiche", "modifica", "changes", "change", "revisioni", "cambiamenti"];

/// Read a search in words, against `now`.
pub fn read_filter(text: &str, now: DateTime<Local>) -> Result<CommitFilter, String> {
    let body = text.trim_start().trim_start_matches('?').trim();
    if body.is_empty() {
        return Err("write what you are looking for after the `?` — e.g. `? commit di Mario della settimana scorsa`".into());
    }
    let mut filter = CommitFilter::default();

    // Paths first, out of the raw text: a tokenizer for words would cut `pom.xml` in two.
    let words: Vec<&str> = body.split_whitespace().collect();
    let is_path = |w: &str| {
        let w = w.trim_matches(|c| matches!(c, '\'' | '"' | ',' | ';'));
        (w.contains('.') || w.contains('/')) && w.chars().any(char::is_alphabetic) && !w.ends_with('.')
    };
    let mut kept: Vec<&str> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if is_path(w) {
            filter.paths.push(w.trim_matches(|c| matches!(c, '\'' | '"' | ',' | ';')).to_string());
            // the words that said "touching" go with it
            while kept.last().is_some_and(|k| TOUCH.contains(&k.to_lowercase().as_str())) {
                kept.pop();
            }
            continue;
        }
        let _ = i;
        kept.push(w);
    }
    let rest = kept.join(" ");
    let q = read(&rest);

    if !q.unread.is_empty() {
        return Err(format!(
            "I could not place {} — name an author with a capital (`di Mario`) or in quotes, a period, a file, or words of the message in quotes",
            q.unread.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", ")
        ));
    }
    if let Some(subject) = &q.subject {
        let merge = subject.words.iter().any(|w| matches!(w.as_str(), "merge" | "merges" | "unione" | "unioni"));
        let commitish = subject.words.iter().any(|w| COMMIT_WORDS.contains(&w.as_str()) || w.starts_with("commit"));
        if merge {
            filter.merges = Some(true);
        } else if !commitish {
            return Err(format!("`{}` is not something commits are searched by — start with `? commit …`", subject.text));
        }
    }
    filter.limit = q.limit.map(|n| n as usize);
    if let Some(cond) = &q.filter {
        apply(cond, &mut filter, now)?;
    }
    Ok(filter)
}

fn apply(cond: &Cond, f: &mut CommitFilter, now: DateTime<Local>) -> Result<(), String> {
    match cond {
        Cond::All { of } => {
            for c in of {
                apply(c, f, now)?;
            }
        }
        Cond::Compare { field, op: Op::Eq | Op::Contains, value: Val::Text { text } } => {
            let field_words = field.as_ref().map(|p| p.words.clone()).unwrap_or_default();
            let about = |names: &[&str]| field_words.iter().any(|w| names.iter().any(|n| same_word(w, n)));
            if field.is_none() || about(&["autore", "author", "committer", "utente", "user"]) {
                f.author = Some(text.to_lowercase());
            } else if about(&["messaggio", "message", "testo", "text", "titolo", "title", "descrizione"]) {
                f.text.push(text.to_lowercase());
            } else {
                return Err(format!("commits are not searched by `{}`", field.as_ref().map(|p| p.text.as_str()).unwrap_or("")));
            }
        }
        Cond::Time { span, .. } => {
            let (since, until) = bounds(span, now);
            f.since = since.or(f.since);
            f.until = until.or(f.until);
        }
        Cond::Not { cond } if matches!(**cond, Cond::Flag { ref word } if word.words.iter().any(|w| w.starts_with("merge"))) => {
            f.merges = Some(false);
        }
        Cond::Flag { word } if word.words.iter().any(|w| w.starts_with("merge")) => f.merges = Some(true),
        other => return Err(format!("this condition cannot filter commits: {}", describe(other))),
    }
    Ok(())
}

fn describe(cond: &Cond) -> String {
    match cond {
        Cond::Any { .. } => "an «or» between conditions".into(),
        Cond::CountOf { what, .. } => format!("a count of {}", what.text),
        Cond::Has { what } => format!("«{}»", what.text),
        Cond::Flag { word } => format!("«{}»", word.text),
        Cond::Compare { field: Some(f), .. } => format!("«{}»", f.text),
        Cond::Did { verb, .. } => format!("what was done («{}»)", verb.text),
        _ => "it".into(),
    }
}

/// A span as `[since, until)` in seconds, read against `now` in local time.
fn bounds(span: &TimeSpan, now: DateTime<Local>) -> (Option<i64>, Option<i64>) {
    let today = now.date_naive();
    let start_of = |d: NaiveDate| Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).expect("midnight")).earliest().map(|t| t.timestamp());
    let current_start = |unit: TimeUnit| -> NaiveDate {
        match unit {
            TimeUnit::Year => NaiveDate::from_ymd_opt(today.year(), 1, 1).expect("jan 1"),
            TimeUnit::Month => NaiveDate::from_ymd_opt(today.year(), today.month(), 1).expect("first"),
            TimeUnit::Week => today - Duration::days(i64::from(today.weekday().num_days_from_monday())),
            _ => today,
        }
    };
    let shift = |d: NaiveDate, n: i32, unit: TimeUnit| -> NaiveDate {
        match unit {
            TimeUnit::Year => NaiveDate::from_ymd_opt(d.year() + n, d.month(), 1).unwrap_or(d),
            TimeUnit::Month => {
                let months = d.year() * 12 + d.month0() as i32 + n;
                NaiveDate::from_ymd_opt(months.div_euclid(12), months.rem_euclid(12) as u32 + 1, 1).unwrap_or(d)
            }
            TimeUnit::Week => d + Duration::weeks(i64::from(n)),
            _ => d + Duration::days(i64::from(n)),
        }
    };
    let date = |p: &DateParts| NaiveDate::from_ymd_opt(p.year, p.month.unwrap_or(1), p.day.unwrap_or(1));
    let after = |p: &DateParts| NaiveDate::parse_from_str(&p.iso_after(), "%Y-%m-%d").ok();
    match span {
        TimeSpan::Last { n, unit } => {
            let secs = match unit {
                TimeUnit::Minute => 60,
                TimeUnit::Hour => 3600,
                TimeUnit::Day => 86_400,
                TimeUnit::Week => 7 * 86_400,
                TimeUnit::Month => 30 * 86_400,
                TimeUnit::Year => 365 * 86_400,
            };
            (Some(now.timestamp() - i64::from(*n) * secs), None)
        }
        TimeSpan::Current { unit } => (start_of(current_start(*unit)), None),
        TimeSpan::Previous { unit } => {
            let start = current_start(*unit);
            (start_of(shift(start, -1, *unit)), start_of(start))
        }
        TimeSpan::Within { date: p } => (date(p).and_then(start_of), after(p).and_then(start_of)),
        TimeSpan::MonthOfThisYear { month } => {
            let first = NaiveDate::from_ymd_opt(today.year(), *month, 1);
            (first.and_then(start_of), first.map(|d| shift(d, 1, TimeUnit::Month)).and_then(start_of))
        }
        TimeSpan::Since { date: p, inclusive: true } => (date(p).and_then(start_of), None),
        TimeSpan::Since { date: p, inclusive: false } => (after(p).and_then(start_of), None),
        TimeSpan::Until { date: p, inclusive: true } => (None, after(p).and_then(start_of)),
        TimeSpan::Until { date: p, inclusive: false } => (None, date(p).and_then(start_of)),
        TimeSpan::Between { from, to } => (date(from).and_then(start_of), after(to).and_then(start_of)),
    }
}

/// Whether `commit` passes `filter`. Paths are asked last: they need a diff.
pub fn matches(repo: &Repository, commit: &Commit<'_>, filter: &CommitFilter) -> bool {
    let time = commit.time().seconds();
    if filter.since.is_some_and(|s| time < s) || filter.until.is_some_and(|u| time >= u) {
        return false;
    }
    if let Some(m) = filter.merges {
        if (commit.parent_count() > 1) != m {
            return false;
        }
    }
    if let Some(author) = &filter.author {
        let a = commit.author();
        let name = a.name().unwrap_or("").to_lowercase();
        let email = a.email().unwrap_or("").to_lowercase();
        if !name.contains(author) && !email.contains(author) {
            return false;
        }
    }
    if !filter.text.is_empty() {
        let message = commit.message().unwrap_or("").to_lowercase();
        if !filter.text.iter().all(|t| message.contains(t)) {
            return false;
        }
    }
    if filter.paths.is_empty() {
        return true;
    }
    touches(repo, commit, &filter.paths)
}

fn touches(repo: &Repository, commit: &Commit<'_>, paths: &[String]) -> bool {
    let Ok(tree) = commit.tree() else { return false };
    let parent = commit.parent(0).ok().and_then(|p| p.tree().ok());
    let mut opts = DiffOptions::new();
    for p in paths {
        // a bare name matches it anywhere in the tree: `pom.xml` is every pom
        if p.contains('/') {
            opts.pathspec(p);
        } else {
            opts.pathspec(format!("**/{p}"));
            opts.pathspec(p);
        }
    }
    repo.diff_tree_to_tree(parent.as_ref(), Some(&tree), Some(&mut opts)).is_ok_and(|d| d.deltas().len() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2025, 3, 12, 15, 0, 0).single().expect("a time")
    }

    #[test]
    fn author_period_and_file() {
        let f = read_filter("? commit di Mario della settimana scorsa che toccano pom.xml", now()).expect("reads");
        assert_eq!(f.author.as_deref(), Some("mario"));
        assert_eq!(f.paths, ["pom.xml"]);
        // the week before the one of Wednesday 12 March 2025: Monday 3 to Monday 10
        let monday = |d: u32| Local.with_ymd_and_hms(2025, 3, d, 0, 0, 0).single().expect("a time").timestamp();
        assert_eq!(f.since, Some(monday(3)));
        assert_eq!(f.until, Some(monday(10)));
    }

    #[test]
    fn message_words_and_a_limit() {
        let f = read_filter("? gli ultimi 20 commit con messaggio 'fix'", now()).expect("reads");
        assert_eq!(f.limit, Some(20));
        assert_eq!(f.text, ["fix"]);
    }

    #[test]
    fn english_and_merges() {
        let f = read_filter("? merges from Anna since 2025-01-01", now()).expect("reads");
        assert_eq!(f.merges, Some(true));
        assert_eq!(f.author.as_deref(), Some("anna"));
        assert!(f.since.is_some());
    }

    #[test]
    fn what_cannot_filter_commits_is_refused() {
        assert!(read_filter("? clienti di Milano", now()).is_err());
        assert!(read_filter("?", now()).is_err());
    }

    #[test]
    fn a_typo_in_a_search_is_said() {
        assert_eq!(corrections("? commit della settimana scorsa che toccano pom.xml"), Vec::<(String, String)>::new());
        assert_eq!(corrections("? commit della setimana scorsa"), [("setimana".to_string(), "settimana".to_string())]);
        assert!(corrections("settimna").is_empty(), "a plain search is never read");
    }
}
