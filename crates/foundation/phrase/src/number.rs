//! Numbers written in words, Italian and English.
//!
//! Italian writes a number as one word (`ventitré`, `duemilaventicinque`), English as several
//! (`twenty five`, `two thousand`). Both are read to a value; anything that does not read
//! completely is not a number — `centrale` does not start with `cento`.

const IT_UNITS: &[(&str, u64)] = &[
    ("zero", 0), ("uno", 1), ("una", 1), ("un", 1), ("due", 2), ("tre", 3), ("quattro", 4), ("cinque", 5),
    ("sei", 6), ("sette", 7), ("otto", 8), ("nove", 9), ("dieci", 10), ("undici", 11), ("dodici", 12),
    ("tredici", 13), ("quattordici", 14), ("quindici", 15), ("sedici", 16), ("diciassette", 17),
    ("diciotto", 18), ("diciannove", 19),
];
const IT_TENS: &[(&str, u64)] = &[
    ("venti", 20), ("trenta", 30), ("quaranta", 40), ("cinquanta", 50), ("sessanta", 60),
    ("settanta", 70), ("ottanta", 80), ("novanta", 90),
];
const EN_UNITS: &[(&str, u64)] = &[
    ("zero", 0), ("one", 1), ("a", 1), ("an", 1), ("two", 2), ("three", 3), ("four", 4), ("five", 5),
    ("six", 6), ("seven", 7), ("eight", 8), ("nine", 9), ("ten", 10), ("eleven", 11), ("twelve", 12),
    ("thirteen", 13), ("fourteen", 14), ("fifteen", 15), ("sixteen", 16), ("seventeen", 17),
    ("eighteen", 18), ("nineteen", 19), ("twenty", 20), ("thirty", 30), ("forty", 40), ("fifty", 50),
    ("sixty", 60), ("seventy", 70), ("eighty", 80), ("ninety", 90),
];

/// The value of one Italian number word (`ventitré`, `trecentoquaranta`, `duemila`), or `None`.
pub fn italian(word: &str) -> Option<u64> {
    let w = crate::text::fold(&word.to_lowercase());
    let (value, rest) = it_below_million(&w)?;
    rest.is_empty().then_some(value)
}

fn it_below_million(w: &str) -> Option<(u64, &str)> {
    // `mille` / `duemila`
    if let Some(rest) = w.strip_prefix("mille") {
        let (low, rest) = it_below_thousand(rest).unwrap_or((0, rest));
        return Some((1000 + low, rest));
    }
    if let Some(at) = w.find("mila") {
        let (high, head_rest) = it_below_thousand(&w[..at])?;
        if !head_rest.is_empty() || high < 2 {
            return None;
        }
        let rest = &w[at + 4..];
        let (low, rest) = it_below_thousand(rest).unwrap_or((0, rest));
        return Some((high * 1000 + low, rest));
    }
    it_below_thousand(w)
}

fn it_below_thousand(w: &str) -> Option<(u64, &str)> {
    if w.is_empty() {
        return None;
    }
    let (hundreds, rest) = if let Some(at) = w.find("cento") {
        let head = &w[..at];
        let h = if head.is_empty() { 1 } else { it_unit_exact(head).filter(|h| (2..=9).contains(h))? };
        (h * 100, &w[at + 5..])
    } else {
        (0, w)
    };
    if rest.is_empty() {
        return (hundreds > 0).then_some((hundreds, rest));
    }
    let (low, rest) = it_below_hundred(rest)?;
    Some((hundreds + low, rest))
}

fn it_below_hundred(w: &str) -> Option<(u64, &str)> {
    // Longest match first: `diciassette` before `dieci`, `sei` vs `sette`.
    for (word, value) in IT_UNITS.iter().filter(|(_, v)| *v >= 10) {
        if let Some(rest) = w.strip_prefix(word) {
            return Some((*value, rest));
        }
    }
    for (word, value) in IT_TENS {
        // `ventuno`, `trentotto`: the tens drop their vowel before `uno` and `otto`.
        let stem = &word[..word.len() - 1];
        if let Some(rest) = w.strip_prefix(word).or_else(|| w.strip_prefix(stem).filter(|r| r.starts_with("un") || r.starts_with("ott"))) {
            if rest.is_empty() {
                return Some((*value, rest));
            }
            if let Some((unit, rest)) = it_unit_prefix(rest).filter(|(u, _)| (1..=9).contains(u)) {
                return Some((value + unit, rest));
            }
            return Some((*value, rest));
        }
    }
    it_unit_prefix(w)
}

fn it_unit_prefix(w: &str) -> Option<(u64, &str)> {
    let mut best: Option<(u64, &str, usize)> = None;
    for (word, value) in IT_UNITS {
        if let Some(rest) = w.strip_prefix(word) {
            if best.map_or(true, |(_, _, len)| word.len() > len) {
                best = Some((*value, rest, word.len()));
            }
        }
    }
    best.map(|(v, r, _)| (v, r))
}

fn it_unit_exact(w: &str) -> Option<u64> {
    IT_UNITS.iter().find(|(word, _)| *word == w).map(|(_, v)| *v)
}

/// The value of an English number written as words (`twenty five`, `two hundred`, `a dozen`),
/// reading `words` from the start; returns the value and how many words it took.
pub fn english(words: &[&str]) -> Option<(u64, usize)> {
    let mut total = 0u64;
    let mut current = 0u64;
    let mut used = 0;
    for (i, raw) in words.iter().enumerate() {
        let w = raw.to_lowercase();
        let parts: Vec<&str> = w.split('-').collect();
        let mut word_value = 0u64;
        let mut ok = true;
        for p in &parts {
            match EN_UNITS.iter().find(|(n, _)| n == p) {
                Some((_, v)) => word_value += v,
                None => ok = false,
            }
        }
        if ok && !(i == 0 && matches!(w.as_str(), "a" | "an") && words.get(1).map_or(true, |n| !is_en_scale(n))) {
            current += word_value;
            used = i + 1;
            continue;
        }
        match w.as_str() {
            "hundred" if used == i && i > 0 => {
                current = current.max(1) * 100;
                used = i + 1;
            }
            "dozen" if used == i && i > 0 => {
                current = current.max(1) * 12;
                used = i + 1;
            }
            "thousand" if used == i && i > 0 => {
                total += current.max(1) * 1000;
                current = 0;
                used = i + 1;
            }
            "and" if used == i && i > 0 => {}
            _ => break,
        }
    }
    (used > 0).then_some((total + current, used))
}

fn is_en_scale(w: &str) -> bool {
    matches!(w.to_lowercase().as_str(), "hundred" | "thousand" | "dozen")
}

/// `primo` / `first` → 1, `terzo` / `third` → 3 … up to 20; `ultimo` / `last` is not a number.
pub fn ordinal(word: &str) -> Option<u64> {
    const ORD: &[(&str, u64)] = &[
        ("primo", 1), ("prima", 1), ("primi", 1), ("prime", 1), ("first", 1), ("secondo", 2), ("seconda", 2),
        ("second", 2), ("terzo", 3), ("terza", 3), ("third", 3), ("quarto", 4), ("quarta", 4), ("fourth", 4),
        ("quinto", 5), ("quinta", 5), ("fifth", 5), ("sesto", 6), ("sixth", 6), ("settimo", 7), ("seventh", 7),
        ("ottavo", 8), ("eighth", 8), ("nono", 9), ("ninth", 9), ("decimo", 10), ("tenth", 10),
    ];
    let w = word.to_lowercase();
    ORD.iter().find(|(o, _)| *o == w).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn italian_numbers_are_one_word_however_long() {
        assert_eq!(italian("dieci"), Some(10));
        assert_eq!(italian("ventuno"), Some(21));
        assert_eq!(italian("ventitré"), Some(23));
        assert_eq!(italian("trentotto"), Some(38));
        assert_eq!(italian("cento"), Some(100));
        assert_eq!(italian("trecentoquaranta"), Some(340));
        assert_eq!(italian("mille"), Some(1000));
        assert_eq!(italian("duemilaventicinque"), Some(2025));
        assert_eq!(italian("diciassette"), Some(17));
    }

    #[test]
    fn a_word_that_only_starts_like_a_number_is_not_one() {
        assert_eq!(italian("centrale"), None);
        assert_eq!(italian("settembre"), None);
        assert_eq!(italian("tredicesimo"), None);
    }

    #[test]
    fn english_numbers_take_several_words() {
        assert_eq!(english(&["twenty", "five", "orders"]), Some((25, 2)));
        assert_eq!(english(&["two", "hundred"]), Some((200, 2)));
        assert_eq!(english(&["a", "dozen"]), Some((12, 2)));
        assert_eq!(english(&["twenty-one"]), Some((21, 1)));
        assert_eq!(english(&["a", "customer"]), None);
    }

    #[test]
    fn ordinals_are_numbers_of_their_own() {
        assert_eq!(ordinal("terzo"), Some(3));
        assert_eq!(ordinal("first"), Some(1));
        assert_eq!(ordinal("ultimo"), None);
    }
}
