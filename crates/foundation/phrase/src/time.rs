//! Spans of time, as people say them: `negli ultimi 30 giorni`, `la settimana scorsa`, `nel 2025`,
//! `dal 01/03/2025`, `before 2024`.
//!
//! The result is abstract — no clock is read here. A host turns [`TimeSpan`] into whatever its
//! target speaks: `CURRENT_DATE - INTERVAL '30' DAY` for a database, `--since=30.days` for git.

use serde::{Deserialize, Serialize};

use crate::number;
use crate::text::{fold, Shape, Token};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimeUnit {
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

/// A calendar date, as written — `year` always, the rest when given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateParts {
    pub year: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<u32>,
}

impl DateParts {
    /// `YYYY-MM-DD`, filling a missing month or day with the first.
    pub fn iso_start(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month.unwrap_or(1), self.day.unwrap_or(1))
    }

    /// The first day **after** the period the date names: the next year for `2025`, the next
    /// month for `marzo 2025`, the next day for a full date. The exclusive end of a range.
    pub fn iso_after(&self) -> String {
        match (self.month, self.day) {
            (None, _) => format!("{:04}-01-01", self.year + 1),
            (Some(12), None) => format!("{:04}-01-01", self.year + 1),
            (Some(m), None) => format!("{:04}-{:02}-01", self.year, m + 1),
            (Some(m), Some(d)) => {
                let days = days_in(self.year, m);
                if d < days {
                    format!("{:04}-{:02}-{:02}", self.year, m, d + 1)
                } else if m == 12 {
                    format!("{:04}-01-01", self.year + 1)
                } else {
                    format!("{:04}-{:02}-01", self.year, m + 1)
                }
            }
        }
    }
}

fn days_in(year: i32, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// A span of time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TimeSpan {
    /// The last `n` units up to now: `ultimi 30 giorni`, `past 2 weeks`.
    Last { n: u32, unit: TimeUnit },
    /// The current calendar unit: `oggi`, `questa settimana`, `this year`.
    Current { unit: TimeUnit },
    /// The previous calendar unit: `ieri`, `il mese scorso`, `last month`.
    Previous { unit: TimeUnit },
    /// Within a year, a month of a year, or a day: `nel 2025`, `a marzo 2025`, `il 3/5/2025`.
    Within { date: DateParts },
    /// A month with no year — this year's, for whoever binds it.
    MonthOfThisYear { month: u32 },
    /// From a date on (inclusive): `dal 2025-01-01`, `since March 2024`, `dopo il 2024` (exclusive of it).
    Since { date: DateParts, inclusive: bool },
    /// Up to a date: `fino al 31/12/2024` (inclusive), `prima del 2024` (exclusive).
    Until { date: DateParts, inclusive: bool },
    /// Between two dates, both inclusive: `tra gennaio e marzo 2025`, `dal 1/1 al 31/3/2025`.
    Between { from: DateParts, to: DateParts },
}

/// Read a span starting at `tokens[at]`. Returns it and how many tokens it took.
///
/// `lemma` is the reader's lemmatiser, so the vocabulary here works on lemmas like the rest.
pub fn read(tokens: &[Token], at: usize) -> Option<(TimeSpan, usize)> {
    let w = |i: usize| tokens.get(i).map(|t| fold(&t.norm)).unwrap_or_default();
    let mut i = at;
    // leading prepositions and articles: negli, nell', in the, during, of, del, della, il, la…
    while i < tokens.len() && is_lead(&w(i)) {
        i += 1;
    }
    let head = w(i);

    // oggi / ieri / today / yesterday
    match head.as_str() {
        "oggi" | "today" => return Some((TimeSpan::Current { unit: TimeUnit::Day }, i + 1 - at)),
        "ieri" | "yesterday" => return Some((TimeSpan::Previous { unit: TimeUnit::Day }, i + 1 - at)),
        _ => {}
    }

    // ultimi N unità / last N units / past N units / ultimo mese / last week
    if matches!(head.as_str(), "ultimi" | "ultime" | "ultimo" | "ultima" | "last" | "past" | "previous" | "scorsi" | "scorse" | "passati") {
        let (n, used) = count_at(tokens, i + 1).unwrap_or((1, 0));
        let unit_at = i + 1 + used;
        if let Some(unit) = unit_of(&w(unit_at)) {
            let n = u32::try_from(n).unwrap_or(u32::MAX);
            // English "last month" with no number names the previous calendar month; Italian
            // "l'ultimo mese" and every form with a number mean the span up to now.
            let english_calendar = used == 0 && matches!(head.as_str(), "last" | "previous");
            let span = if english_calendar { TimeSpan::Previous { unit } } else { TimeSpan::Last { n, unit } };
            return Some((span, unit_at + 1 - at));
        }
        return None;
    }

    // questa settimana / this month / quest'anno / corrente
    if matches!(head.as_str(), "questa" | "questo" | "quest'" | "quest" | "this" | "current" | "corrente") {
        if let Some(unit) = unit_of(&w(i + 1)) {
            return Some((TimeSpan::Current { unit }, i + 2 - at));
        }
    }
    // settimana scorsa / mese passato / anno corrente
    if let Some(unit) = unit_of(&head) {
        match w(i + 1).as_str() {
            "scorso" | "scorsa" | "passato" | "passata" | "precedente" => {
                return Some((TimeSpan::Previous { unit }, i + 2 - at));
            }
            "corrente" | "attuale" | "in" if w(i + 1) != "in" || w(i + 2) == "corso" => {
                let used = if w(i + 1) == "in" { 3 } else { 2 };
                return Some((TimeSpan::Current { unit }, i + used - at));
            }
            _ => {}
        }
    }
    // la scorsa settimana
    if matches!(head.as_str(), "scorso" | "scorsa") {
        if let Some(unit) = unit_of(&w(i + 1)) {
            return Some((TimeSpan::Previous { unit }, i + 2 - at));
        }
    }

    // dal X (al Y) / da X a Y / since X / from X to Y / dopo X / after X
    let lead = w(at);
    let opener = if at < i { lead.as_str() } else { "" };
    if matches!(opener, "dal" | "dalla" | "dall'" | "dall" | "da" | "from" | "since" | "dopo" | "after") {
        if let Some((from, used)) = date_at(tokens, i) {
            let mut end = i + used;
            // ... al Y / ... a Y / ... to Y / ... until Y
            if matches!(w(end).as_str(), "al" | "alla" | "all'" | "a" | "to" | "until" | "fino") {
                let mut j = end + 1;
                if w(j) == "al" || w(j) == "a" {
                    j += 1;
                }
                if let Some((to, used)) = date_at(tokens, j) {
                    let to = DateParts { year: if to.year == 0 { from.year } else { to.year }, ..to };
                    let from = if from.year == 0 { DateParts { year: to.year, ..from } } else { from };
                    return Some((TimeSpan::Between { from, to }, j + used - at));
                }
            }
            end = i + used;
            let inclusive = !matches!(opener, "dopo" | "after");
            return Some((TimeSpan::Since { date: from, inclusive }, end - at));
        }
    }
    if matches!(opener, "fino" | "until" | "prima" | "before" | "entro" | "al") || (opener.is_empty() && matches!(head.as_str(), "until")) {
        if let Some((date, used)) = date_at(tokens, i) {
            let inclusive = matches!(opener, "fino" | "until" | "entro" | "al");
            return Some((TimeSpan::Until { date, inclusive }, i + used - at));
        }
    }
    // tra gennaio e marzo (2025) / between 2023 and 2024
    if matches!(opener, "tra" | "fra" | "between") {
        if let Some((from, used)) = date_at(tokens, i) {
            let j = i + used;
            if matches!(w(j).as_str(), "e" | "and") {
                if let Some((to, used2)) = date_at(tokens, j + 1) {
                    let year = if to.year != 0 { to.year } else { from.year };
                    let from = if from.year == 0 { DateParts { year, ..from } } else { from };
                    let to = if to.year == 0 { DateParts { year, ..to } } else { to };
                    return Some((TimeSpan::Between { from, to }, j + 1 + used2 - at));
                }
            }
        }
        return None;
    }

    // nel 2025 / a marzo 2025 / in march / il 3/5/2025
    if opener.is_empty() && at == i && !is_date_word(&head, tokens.get(i)) {
        return None;
    }
    let (date, used) = date_at(tokens, i)?;
    if date.year == 0 {
        let month = date.month?;
        return Some((TimeSpan::MonthOfThisYear { month }, i + used - at));
    }
    Some((TimeSpan::Within { date }, i + used - at))
}

fn is_lead(w: &str) -> bool {
    matches!(
        w,
        "negli" | "nei" | "nel" | "nell'" | "nella" | "nelle" | "in" | "the" | "during" | "of" | "del" | "della"
            | "dei" | "degli" | "delle" | "dell'" | "il" | "la" | "lo" | "l'" | "gli" | "le" | "i" | "durante"
            | "a" | "ad" | "di" | "dal" | "dalla" | "dall'" | "da" | "from" | "since" | "dopo" | "after" | "fino"
            | "until" | "prima" | "before" | "entro" | "al" | "tra" | "fra" | "between" | "within" | "for"
            // the elided forms, when a tokenizer upstream dropped the apostrophe: `nell ultimo`
            | "nell" | "dell" | "dall" | "all" | "l"
    )
}

fn is_date_word(w: &str, token: Option<&Token>) -> bool {
    month_of(w).is_some()
        || token.is_some_and(|t| t.shape == Shape::Date || (t.shape == Shape::Number && year_of(&t.raw).is_some()))
}

pub(crate) fn unit_of(w: &str) -> Option<TimeUnit> {
    crate::vocab::UNITS.iter().find(|(u, _)| *u == w).map(|(_, unit)| *unit)
}

fn month_of(w: &str) -> Option<u32> {
    crate::vocab::MONTHS.iter().find(|(m, _)| *m == w).map(|(_, n)| *n)
}

fn year_of(raw: &str) -> Option<i32> {
    let y: i32 = raw.parse().ok()?;
    (1900..=2200).contains(&y).then_some(y)
}

/// A count at `tokens[at]`: digits, or a number in words.
pub(crate) fn count_at(tokens: &[Token], at: usize) -> Option<(u64, usize)> {
    let t = tokens.get(at)?;
    if let Some(n) = t.number() {
        return (n >= 0.0 && n.fract() == 0.0).then_some((n as u64, 1));
    }
    if let Some(n) = number::italian(&t.norm) {
        return Some((n, 1));
    }
    let words: Vec<&str> = tokens[at..].iter().take(4).map(|t| t.norm.as_str()).collect();
    number::english(&words)
}

/// A date at `tokens[at]`: `2025-01-31`, `31/01/2025`, `marzo 2025`, `march`, `2025`, `3 marzo 2025`.
/// A month with no year reads with `year: 0`.
fn date_at(tokens: &[Token], at: usize) -> Option<(DateParts, usize)> {
    let t = tokens.get(at)?;
    if t.shape == Shape::Date {
        let parts: Vec<u32> = t.raw.split(['-', '/']).filter_map(|p| p.parse().ok()).collect();
        let (y, m, d) = if t.raw.split(['-', '/']).next().is_some_and(|p| p.len() == 4) {
            (parts[0], parts[1], parts[2])
        } else {
            (parts[2], parts[1], parts[0])
        };
        return Some((DateParts { year: y as i32, month: Some(m), day: Some(d) }, 1));
    }
    let w = fold(&t.norm);
    if let Some(m) = month_of(&w) {
        let year = tokens.get(at + 1).filter(|n| n.shape == Shape::Number).and_then(|n| year_of(&n.raw));
        return Some((DateParts { year: year.unwrap_or(0), month: Some(m), day: None }, 1 + usize::from(year.is_some())));
    }
    if t.shape == Shape::Number {
        if let Some(y) = year_of(&t.raw) {
            return Some((DateParts { year: y, month: None, day: None }, 1));
        }
        // `3 marzo 2025`
        let day: u32 = t.raw.parse().ok().filter(|d| (1..=31).contains(d))?;
        let m = month_of(&fold(&tokens.get(at + 1)?.norm))?;
        let year = tokens.get(at + 2).filter(|n| n.shape == Shape::Number).and_then(|n| year_of(&n.raw));
        return Some((DateParts { year: year.unwrap_or(0), month: Some(m), day: Some(day) }, 2 + usize::from(year.is_some())));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tokenize;

    fn span(text: &str) -> Option<TimeSpan> {
        read(&tokenize(text, false), 0).map(|(s, _)| s)
    }

    #[test]
    fn relative_spans_in_both_languages() {
        assert_eq!(span("negli ultimi 30 giorni"), Some(TimeSpan::Last { n: 30, unit: TimeUnit::Day }));
        assert_eq!(span("nell'ultimo anno"), Some(TimeSpan::Last { n: 1, unit: TimeUnit::Year }));
        assert_eq!(span("negli ultimi tre mesi"), Some(TimeSpan::Last { n: 3, unit: TimeUnit::Month }));
        assert_eq!(span("in the last 2 weeks"), Some(TimeSpan::Last { n: 2, unit: TimeUnit::Week }));
        assert_eq!(span("last month"), Some(TimeSpan::Previous { unit: TimeUnit::Month }));
        assert_eq!(span("della settimana scorsa"), Some(TimeSpan::Previous { unit: TimeUnit::Week }));
        assert_eq!(span("la scorsa settimana"), Some(TimeSpan::Previous { unit: TimeUnit::Week }));
        assert_eq!(span("di questo mese"), Some(TimeSpan::Current { unit: TimeUnit::Month }));
        assert_eq!(span("this year"), Some(TimeSpan::Current { unit: TimeUnit::Year }));
        assert_eq!(span("di oggi"), Some(TimeSpan::Current { unit: TimeUnit::Day }));
        assert_eq!(span("ieri"), Some(TimeSpan::Previous { unit: TimeUnit::Day }));
    }

    #[test]
    fn calendar_spans_and_bounds() {
        let y2025 = DateParts { year: 2025, month: None, day: None };
        assert_eq!(span("nel 2025"), Some(TimeSpan::Within { date: y2025 }));
        assert_eq!(span("a marzo 2024"), Some(TimeSpan::Within { date: DateParts { year: 2024, month: Some(3), day: None } }));
        assert_eq!(span("a marzo"), Some(TimeSpan::MonthOfThisYear { month: 3 }));
        assert_eq!(
            span("dal 01/02/2025"),
            Some(TimeSpan::Since { date: DateParts { year: 2025, month: Some(2), day: Some(1) }, inclusive: true })
        );
        assert_eq!(span("prima del 2024"), Some(TimeSpan::Until { date: DateParts { year: 2024, month: None, day: None }, inclusive: false }));
        assert_eq!(
            span("tra gennaio e marzo 2025"),
            Some(TimeSpan::Between {
                from: DateParts { year: 2025, month: Some(1), day: None },
                to: DateParts { year: 2025, month: Some(3), day: None }
            })
        );
        assert_eq!(span("since 2023-06-15").map(|s| matches!(s, TimeSpan::Since { .. })), Some(true));
    }

    #[test]
    fn a_number_that_is_not_a_time_is_not_read_as_one() {
        assert_eq!(span("con più di 5 ordini"), None);
        assert_eq!(span("ordini"), None);
    }

    #[test]
    fn the_end_of_a_period_is_the_day_after_it() {
        assert_eq!(DateParts { year: 2025, month: None, day: None }.iso_after(), "2026-01-01");
        assert_eq!(DateParts { year: 2025, month: Some(12), day: None }.iso_after(), "2026-01-01");
        assert_eq!(DateParts { year: 2024, month: Some(2), day: Some(29) }.iso_after(), "2024-03-01");
    }
}
