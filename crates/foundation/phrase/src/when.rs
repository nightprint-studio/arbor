//! Times to come, as people say them: `tra 30 minuti`, `alle 18`, `domani alle 9:30`, `ogni lunedì alle 9`,
//! `ogni 10 minuti`, `in an hour`, `every day at 6pm`.
//!
//! The counterpart of [`crate::time`], which reads spans of the past. No clock is read here either: a [`When`] is
//! the friendly form a scheduler turns into instants (its JSON is the `when` the scheduler already reads), so
//! "alle 18" stays "18:00, today or the next one" until something that knows the date and the time zone decides.

use serde::{Deserialize, Serialize};

use crate::text::{fold, tokenize, Token};
use crate::time::{count_at, unit_of, TimeUnit};

/// When something should happen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum When {
    /// Once, this many minutes from now: `tra mezz'ora`.
    In { minutes: u64 },
    /// Once, at `time` (`HH:MM`) on `day` — `tomorrow`, a weekday (`mon` … `sun`) — or, with no day, the next time
    /// the clock shows it: `alle 18`.
    Next {
        time: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        day: Option<String>,
    },
    /// Every day at `time`.
    Daily { time: String },
    /// On these weekdays (`mon` … `sun`) at `time`.
    Weekly { days: Vec<String>, time: String },
    /// Every this many minutes.
    Every { minutes: u64 },
}

/// The time in `text` and the text without it: `avvisami alle 18 di fare il push` → `alle 18`, `avvisami di fare
/// il push`. The first time expression found wins; none, `None`.
pub fn read_when(text: &str) -> Option<(When, String)> {
    let tokens = tokenize(text, false);
    (0..tokens.len()).find_map(|at| {
        let (when, used) = when_at(&tokens, text, at)?;
        let (from, to) = (tokens[at].start, tokens[at + used - 1].end);
        let rest = format!("{} {}", &text[..from], &text[to..]);
        Some((when, rest.split_whitespace().collect::<Vec<_>>().join(" ")))
    })
}

const WEEKDAYS: &[(&str, &str)] = &[
    ("lunedi", "mon"), ("martedi", "tue"), ("mercoledi", "wed"), ("giovedi", "thu"), ("venerdi", "fri"), ("sabato", "sat"), ("domenica", "sun"),
    ("monday", "mon"), ("tuesday", "tue"), ("wednesday", "wed"), ("thursday", "thu"), ("friday", "fri"), ("saturday", "sat"), ("sunday", "sun"),
];

fn weekday(w: &str) -> Option<&'static str> {
    let w = w.trim_end_matches('s'); // `mondays`, `sabati` is not a form anyone types
    WEEKDAYS.iter().find(|(name, _)| *name == w).map(|(_, short)| *short)
}

fn word(tokens: &[Token], i: usize) -> String {
    tokens.get(i).map(|t| fold(&t.norm)).unwrap_or_default()
}

fn when_at(tokens: &[Token], text: &str, at: usize) -> Option<(When, usize)> {
    let head = word(tokens, at);
    match head.as_str() {
        "ogni" | "every" => every(tokens, text, at + 1).map(|(w, used)| (w, used + 1)),
        "tutti" | "tutte" if matches!(word(tokens, at + 1).as_str(), "i" | "le" | "gli") => every(tokens, text, at + 2).map(|(w, used)| (w, used + 2)),
        "tra" | "fra" | "in" | "entro" | "within" => after(tokens, at + 1).map(|(w, used)| (w, used + 1)),
        _ => next(tokens, text, at),
    }
}

/// `ogni 10 minuti`, `ogni ora`, `ogni giorno alle 9`, `ogni lunedì e venerdì alle 9`.
fn every(tokens: &[Token], text: &str, at: usize) -> Option<(When, usize)> {
    let mut days = Vec::new();
    let mut i = at;
    while let Some(day) = weekday(&word(tokens, i)) {
        days.push(day.to_string());
        i += 1;
        if matches!(word(tokens, i).as_str(), "e" | "and" | "ed") {
            i += 1;
        }
    }
    if !days.is_empty() {
        // a trailing `e` belongs to the sentence again
        if matches!(word(tokens, i - 1).as_str(), "e" | "and" | "ed") {
            i -= 1;
        }
        let (time, used) = clock_after(tokens, text, i).unwrap_or(("09:00".into(), 0));
        return Some((When::Weekly { days, time }, i + used - at));
    }
    let (n, used) = count_at(tokens, i).unwrap_or((1, 0));
    let unit = unit_of(&word(tokens, i + used))?;
    let end = i + used + 1;
    match unit {
        TimeUnit::Minute => Some((When::Every { minutes: n.max(1) }, end - at)),
        TimeUnit::Hour => Some((When::Every { minutes: n.max(1) * 60 }, end - at)),
        TimeUnit::Day if n == 1 => {
            let (time, used) = clock_after(tokens, text, end).unwrap_or(("09:00".into(), 0));
            Some((When::Daily { time }, end + used - at))
        }
        _ => None,
    }
}

/// `30 minuti`, `2 ore`, `un'ora`, `mezz'ora`, `an hour`, `half an hour`, `3 giorni`.
fn after(tokens: &[Token], at: usize) -> Option<(When, usize)> {
    let (half, used) = match word(tokens, at).as_str() {
        "mezz'" | "mezza" | "mezzo" => (true, 1),
        "half" if matches!(word(tokens, at + 1).as_str(), "an" | "a") => (true, 2),
        "un'" | "un" | "una" | "uno" | "an" | "a" => (false, 1),
        _ => {
            let (n, used) = count_at(tokens, at)?;
            let unit = unit_of(&word(tokens, at + used))?;
            return Some((When::In { minutes: n * minutes_of(unit)? }, used + 1));
        }
    };
    // the unit after `un'` / `mezz'` decides: `un'ora` is 60 minutes, `un minuto` 1, `mezz'ora` 30
    let unit = unit_of(&word(tokens, at + used))?;
    let minutes = if half { (unit == TimeUnit::Hour).then_some(30)? } else { minutes_of(unit)? };
    Some((When::In { minutes }, used + 1))
}

fn minutes_of(unit: TimeUnit) -> Option<u64> {
    match unit {
        TimeUnit::Minute => Some(1),
        TimeUnit::Hour => Some(60),
        TimeUnit::Day => Some(24 * 60),
        TimeUnit::Week => Some(7 * 24 * 60),
        _ => None,
    }
}

/// `domani alle 9`, `alle 18`, `alle 18 di domani`, `lunedì alle 9:30`, `tomorrow at 6pm`, `domani`.
fn next(tokens: &[Token], text: &str, at: usize) -> Option<(When, usize)> {
    if let Some((day, used)) = day_at(tokens, at) {
        // `domani` alone is the morning; `oggi` alone is no time at all
        let (time, more) = match clock_after(tokens, text, at + used) {
            Some(clock) => clock,
            None if day.is_some() => ("09:00".into(), 0),
            None => return None,
        };
        return Some((When::Next { time, day }, used + more));
    }
    let (time, used) = clock_after(tokens, text, at)?;
    // the day after the time: `alle 18 di domani`, `at 6pm tomorrow`
    let lead = usize::from(matches!(word(tokens, at + used).as_str(), "di" | "del" | "on"));
    if let Some((day, more)) = day_at(tokens, at + used + lead) {
        return Some((When::Next { time, day }, used + lead + more));
    }
    Some((When::Next { time, day: None }, used))
}

/// A day: `domani`, `dopodomani`, `oggi` (none: today is the default), `lunedì`, `lunedì prossimo`, `il lunedì`.
fn day_at(tokens: &[Token], at: usize) -> Option<(Option<String>, usize)> {
    let lead = usize::from(matches!(word(tokens, at).as_str(), "il" | "on" | "next" | "this" | "questo"));
    let w = word(tokens, at + lead);
    let day = match w.as_str() {
        "domani" | "tomorrow" => Some("tomorrow".to_string()),
        "dopodomani" => Some("after_tomorrow".to_string()),
        "oggi" | "today" | "stasera" | "tonight" => None,
        other => Some(weekday(other)?.to_string()),
    };
    if lead == 1 && day.is_none() {
        return None; // `il oggi` is nothing anyone says, and `this` before `today` is not a day
    }
    let trailing = usize::from(matches!(word(tokens, at + lead + 1).as_str(), "prossimo" | "prossima"));
    Some((day, lead + 1 + trailing))
}

/// A time of day at `tokens[at]`, introduced (`alle 18`, `all'1`, `ore 9`, `at 6pm`) or written as one (`18:30`).
fn clock_after(tokens: &[Token], text: &str, at: usize) -> Option<(String, usize)> {
    let mut i = at;
    let introduced = matches!(word(tokens, i).as_str(), "alle" | "all'" | "all" | "ore" | "at" | "@");
    if introduced {
        i += 1;
        if word(tokens, i) == "ore" {
            i += 1;
        }
    }
    let t = tokens.get(i)?;
    let (mut hour, mut minute, mut used) = match t.raw.split_once(['.', ':']) {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?, 1),
        None => (t.raw.parse::<u32>().ok()?, 0, 1),
    };
    // `18:30` is two tokens (the colon is a separator): the minutes follow, glued by it
    if t.raw.parse::<u32>().is_ok() {
        if let Some(next) = tokens.get(i + 1) {
            if text.get(t.end..next.start) == Some(":") {
                minute = next.raw.parse().ok()?;
                used += 1;
            }
        }
    }
    if !introduced && used == 1 {
        return None; // a bare number is not a time: `merge della 13`
    }
    // `e mezza`, `e un quarto`, `pm`, `di sera`, `del pomeriggio`
    let after = |used: usize, k: usize| word(tokens, i + used + k);
    if matches!(after(used, 0).as_str(), "e" | "and") {
        match (after(used, 1).as_str(), after(used, 2).as_str()) {
            ("mezza" | "mezzo", _) => (minute, used) = (30, used + 2),
            ("un" | "a", "quarto" | "quarter") => (minute, used) = (15, used + 3),
            _ => {}
        }
    }
    match (after(used, 0).as_str(), after(used, 1).as_str()) {
        ("pm", _) if hour < 12 => (hour, used) = (hour + 12, used + 1),
        ("am", _) => used += 1,
        ("pm", _) => used += 1,
        ("di" | "del" | "della", "sera" | "pomeriggio") if hour < 12 => (hour, used) = (hour + 12, used + 2),
        ("di" | "del" | "della", "mattina" | "mattino") => used += 2,
        _ => {}
    }
    (hour <= 23 && minute <= 59).then(|| (format!("{hour:02}:{minute:02}"), i + used - at))
}
