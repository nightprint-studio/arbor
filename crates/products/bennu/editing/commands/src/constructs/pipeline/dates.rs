//! A span of time on a date field, as two `LocalDate` bounds — `from` inclusive, `to` exclusive — so every span, from
//! `negli ultimi 30 giorni` to `nel 2024` to `il mese scorso`, is written the one way: `!d.isBefore(from) && d.isBefore(to)`.

use arbor_phrase::prelude::{TimeSpan, TimeUnit};

use crate::catalog::render;
use crate::decl::simple_type;

/// Whether a field of type `ty` is a date the pipeline compares.
pub(super) fn is_date(ty: &str) -> bool {
    matches!(simple_type(ty).as_str(), "LocalDate" | "LocalDateTime" | "ZonedDateTime" | "OffsetDateTime")
}

/// The field read as a `LocalDate`: itself, or the date of a date-time.
pub(super) fn as_date(get: &str, ty: &str) -> Option<String> {
    match simple_type(ty).as_str() {
        "LocalDate" => Some(get.to_string()),
        "LocalDateTime" | "ZonedDateTime" | "OffsetDateTime" => Some(render("date.of.datetime", &[("get", get)])),
        _ => None,
    }
}

/// The condition that the date `d` falls in `span`.
pub(super) fn within(d: &str, span: &TimeSpan) -> Result<String, String> {
    let (from, to) = bounds(span)?;
    let mut parts: Vec<String> = Vec::new();
    if let Some(from) = from {
        parts.push(render("date.from", &[("d", d), ("from", &from)]));
    }
    if let Some(to) = to {
        parts.push(render("date.to", &[("d", d), ("to", &to)]));
    }
    Ok(parts.join(&render("cond.and", &[])))
}

/// The key a list grouped by period is grouped on: the month (`YearMonth`) or the year of `d`, and its type.
pub(super) fn period_key(d: &str, unit: TimeUnit) -> Result<(String, &'static str), String> {
    match unit {
        TimeUnit::Month => Ok((render("date.key.month", &[("d", d)]), "YearMonth")),
        TimeUnit::Year => Ok((render("date.key.year", &[("d", d)]), "Integer")),
        _ => Err("raggruppare per giorno, settimana, ora: scrivilo a mano".to_string()),
    }
}

fn bounds(span: &TimeSpan) -> Result<(Option<String>, Option<String>), String> {
    let parse = |iso: String| render("date.parse", &[("iso", &iso)]);
    Ok(match span {
        TimeSpan::Last { n, unit } => (Some(render("date.minus", &[("base", &render("date.start.day", &[])), ("unit", units(*unit)?), ("n", &n.to_string())])), None),
        TimeSpan::Current { unit } => {
            let start = start_of(*unit)?;
            (Some(start.clone()), Some(shifted(&start, 1, *unit)?))
        }
        TimeSpan::Previous { unit } => {
            let start = start_of(*unit)?;
            (Some(shifted(&start, -1, *unit)?), Some(start))
        }
        TimeSpan::Within { date } => (Some(parse(date.iso_start())), Some(parse(date.iso_after()))),
        TimeSpan::MonthOfThisYear { month } => {
            let start = render("date.month", &[("month", &month.to_string())]);
            (Some(start.clone()), Some(shifted(&start, 1, TimeUnit::Month)?))
        }
        TimeSpan::Since { date, inclusive } => (Some(parse(if *inclusive { date.iso_start() } else { date.iso_after() })), None),
        TimeSpan::Until { date, inclusive } => (None, Some(parse(if *inclusive { date.iso_after() } else { date.iso_start() }))),
        TimeSpan::Between { from, to } => (Some(parse(from.iso_start())), Some(parse(to.iso_after()))),
    })
}

/// The first day of the current `unit`.
fn start_of(unit: TimeUnit) -> Result<String, String> {
    Ok(match unit {
        TimeUnit::Day => render("date.start.day", &[]),
        TimeUnit::Week => render("date.start.week", &[]),
        TimeUnit::Month => render("date.start.month", &[]),
        TimeUnit::Year => render("date.start.year", &[]),
        TimeUnit::Hour | TimeUnit::Minute => return Err(hours()),
    })
}

fn shifted(base: &str, n: i64, unit: TimeUnit) -> Result<String, String> {
    let id = if n < 0 { "date.minus" } else { "date.plus" };
    Ok(render(id, &[("base", base), ("unit", units(unit)?), ("n", &n.abs().to_string())]))
}

/// The unit as `LocalDate` names it in `plusDays` / `minusMonths`.
fn units(unit: TimeUnit) -> Result<&'static str, String> {
    Ok(match unit {
        TimeUnit::Day => "Days",
        TimeUnit::Week => "Weeks",
        TimeUnit::Month => "Months",
        TimeUnit::Year => "Years",
        TimeUnit::Hour | TimeUnit::Minute => return Err(hours()),
    })
}

fn hours() -> String {
    "ore e minuti su un campo data: scrivilo a mano".to_string()
}
