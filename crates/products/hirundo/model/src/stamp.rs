//! Dates and timestamps as the `.http` filters see them: `2026-12-10`, `2026-12-10T10:00:00Z`, or seconds since 1970.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stamp {
    /// Days since 1970-01-01.
    Date(i64),
    /// Seconds since 1970, written as an ISO timestamp.
    Iso(i64),
    /// Seconds since 1970, written as a number.
    Epoch(i64),
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn parse(s: &str) -> Option<Stamp> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
        let y: i64 = s.get(0..4)?.parse().ok()?;
        let m: i64 = s.get(5..7)?.parse().ok()?;
        let d: i64 = s.get(8..10)?.parse().ok()?;
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        let days = days_from_civil(y, m, d);
        if b.len() == 10 {
            return Some(Stamp::Date(days));
        }
        let time = s.get(11..)?.trim_end_matches('Z');
        let mut parts = time.split(':');
        let h: i64 = parts.next()?.parse().ok()?;
        let mi: i64 = parts.next()?.parse().ok()?;
        let sec: i64 = parts.next().and_then(|x| x.split('.').next()).and_then(|x| x.parse().ok()).unwrap_or(0);
        return Some(Stamp::Iso(days * 86_400 + h * 3600 + mi * 60 + sec));
    }
    (b.len() >= 9 && b.iter().all(u8::is_ascii_digit)).then(|| s.parse().ok().map(Stamp::Epoch)).flatten()
}

/// `7d`, `-2h`, `30m`, `10s`, `1w` as seconds. `None` when there is no unit: a bare number is not a duration.
pub(crate) fn duration_secs(s: &str) -> Option<i64> {
    let s = s.trim();
    let unit = s.chars().last().filter(|c| c.is_ascii_alphabetic())?;
    let n: i64 = s[..s.len() - 1].trim().parse().ok()?;
    let per = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86_400,
        'w' => 604_800,
        _ => return None,
    };
    Some(n * per)
}

pub(crate) fn epoch_secs(st: Stamp) -> i64 {
    match st {
        Stamp::Date(d) => d * 86_400,
        Stamp::Iso(s) | Stamp::Epoch(s) => s,
    }
}

pub(crate) fn day_text(st: Stamp) -> String {
    crate::httpfile::iso_from_ms(epoch_secs(st).div_euclid(86_400) * 86_400_000)[..10].to_string()
}

/// The stamp moved by `secs`, written the way it was (a date moves by whole days).
pub(crate) fn shifted(st: Stamp, secs: i64) -> String {
    match st {
        Stamp::Date(d) => day_text(Stamp::Date(d + secs.div_euclid(86_400))),
        Stamp::Iso(s) => crate::httpfile::iso_from_ms((s + secs) * 1000),
        Stamp::Epoch(s) => (s + secs).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_spellings_are_read() {
        assert_eq!(parse("1970-01-02"), Some(Stamp::Date(1)));
        assert_eq!(parse("1970-01-01T00:01:00Z"), Some(Stamp::Iso(60)));
        assert_eq!(parse("1700000000"), Some(Stamp::Epoch(1_700_000_000)));
        assert_eq!(parse("hello"), None);
        assert_eq!(parse("2026-13-01"), None);
    }

    #[test]
    fn a_duration_needs_its_unit() {
        assert_eq!(duration_secs("-7d"), Some(-604_800));
        assert_eq!(duration_secs("90m"), Some(5400));
        assert_eq!(duration_secs("5"), None);
    }

    #[test]
    fn a_date_moves_by_days_and_a_timestamp_by_seconds() {
        assert_eq!(shifted(Stamp::Date(days_from_civil(2026, 3, 1)), -86_400), "2026-02-28");
        assert_eq!(shifted(Stamp::Iso(0), 3600), "1970-01-01T01:00:00Z");
    }
}
