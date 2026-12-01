//! Edit distance, and the cautious rule for when a typo may be corrected.

/// Damerau–Levenshtein (optimal string alignment) distance, over characters.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=m {
        d[0][j] = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[n][m]
}

/// How many edits a word of this length may be off by and still be the same word.
///
/// Short words are never corrected — `ora` and `ore` are two words, not one typo — and a word with
/// a digit in it is a code, which a typo makes a different code.
pub fn tolerance(word: &str) -> usize {
    if word.chars().any(|c| c.is_ascii_digit()) {
        return 0;
    }
    match word.chars().count() {
        0..=4 => 0,
        5..=8 => 1,
        _ => 2,
    }
}

/// Whether `typed` is `known` with a typo or two, by [`tolerance`].
pub fn near(typed: &str, known: &str) -> bool {
    let t = tolerance(typed).min(tolerance(known));
    t > 0 && distance(typed, known) <= t
}

/// The one candidate `typed` is near, when exactly one is — a tie is no answer.
pub fn unique_near<'a>(typed: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut best: Option<(&str, usize)> = None;
    let mut tied = false;
    for c in candidates {
        if !near(typed, c) {
            continue;
        }
        let d = distance(typed, c);
        match best {
            Some((_, bd)) if d > bd => {}
            Some((_, bd)) if d == bd => tied = true,
            _ => {
                best = Some((c, d));
                tied = false;
            }
        }
    }
    if tied { None } else { best.map(|(c, _)| c) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transposition_is_one_edit() {
        assert_eq!(distance("ordnie", "ordine"), 1);
        assert_eq!(distance("cliente", "cliente"), 0);
    }

    #[test]
    fn short_words_and_codes_are_never_corrected() {
        assert!(!near("ora", "ore"));
        assert!(!near("ab12", "ab13"));
        assert!(near("clinete", "cliente"));
    }

    #[test]
    fn a_tie_suggests_nothing() {
        assert_eq!(unique_near("ordino", ["ordina", "ordine"]), None);
        assert_eq!(unique_near("fatura", ["fattura", "cliente"]), Some("fattura"));
    }
}
