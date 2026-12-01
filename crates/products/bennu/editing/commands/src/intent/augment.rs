//! A sentence said the ways people actually type it: with a typo or two, in chat shorthand (`x` for `per`, `nn`, `qnd`,
//! `xké`), without its articles, without accents or apostrophes, with a `per favore` or a `grazie` around it. Every
//! sentence of the corpus is learned in these forms too, so the classifier has seen them before the user types them.
//!
//! Deterministic: a fixed seed, so the same corpus always trains the same model.

/// A small, seeded generator: xorshift, enough to pick letters and words.
pub(super) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

/// Chat shorthand: the word as written in full, and how it is typed short.
const SHORT: &[(&str, &str)] = &[
    ("per", "x"),
    ("non", "nn"),
    ("che", "k"),
    ("quando", "qnd"),
    ("perché", "xké"),
    ("perche", "xke"),
    ("come", "cm"),
    ("questo", "qsto"),
    ("questa", "qsta"),
    ("tutti", "tt"),
    ("messaggi", "msg"),
    ("comunque", "cmq"),
    ("più", "+"),
    ("anche", "anke"),
    ("please", "pls"),
    ("you", "u"),
    ("are", "r"),
];

/// Words a hurried sentence drops.
const DROPPABLE: &[&str] = &["il", "lo", "la", "i", "gli", "le", "un", "una", "uno", "di", "del", "della", "dei", "the", "a", "an", "of", "mi", "me"];

const BEFORE: &[&str] = &["per favore", "puoi", "ehi", "mi serve", "vorrei", "please", "can you", "ok"];
const AFTER: &[&str] = &["grazie", "pls", "per favore", "thanks", "subito"];

/// Keys next to each other on a keyboard: the letters a slip gives instead.
const NEAR: &[(char, &str)] = &[
    ('a', "sqz"), ('b', "vn"), ('c', "xv"), ('d', "sf"), ('e', "wr"), ('f', "dg"), ('g', "fh"), ('h', "gj"), ('i', "uo"), ('l', "kp"),
    ('m', "n"), ('n', "bm"), ('o', "ip"), ('p', "ol"), ('r', "et"), ('s', "ad"), ('t', "ry"), ('u', "yi"), ('v', "cb"),
];

/// One typing slip in a word of four letters or more: two letters swapped, one lost, one doubled, a neighbour's key.
fn typo(word: &str, rng: &mut Rng) -> String {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() < 4 || !chars.iter().all(|c| c.is_alphabetic()) {
        return word.to_string();
    }
    let i = 1 + rng.below(chars.len() - 2);
    let mut out = chars.clone();
    match rng.below(4) {
        0 => out.swap(i, i + 1),
        1 => {
            out.remove(i);
        }
        2 => out.insert(i, chars[i]),
        _ => {
            if let Some((_, near)) = NEAR.iter().find(|(c, _)| *c == chars[i]) {
                let n: Vec<char> = near.chars().collect();
                out[i] = n[rng.below(n.len())];
            } else {
                out.swap(i, i + 1);
            }
        }
    }
    out.into_iter().collect()
}

fn fold_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'á' => 'a',
            'è' | 'é' => 'e',
            'ì' | 'í' => 'i',
            'ò' | 'ó' => 'o',
            'ù' | 'ú' => 'u',
            other => other,
        })
        .collect()
}

/// `count` other ways of typing `sentence`, each a mix of the slips above; the sentence itself is not among them.
pub(super) fn variants(sentence: &str, count: usize, rng: &mut Rng) -> Vec<String> {
    let words: Vec<&str> = sentence.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    for k in 0..count * 3 {
        if out.len() >= count {
            break;
        }
        let mut ws: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        // which slips this variant has: several at once is how a quick message reads
        let kinds = 1 + rng.below(3);
        for _ in 0..kinds {
            match (k + rng.below(7)) % 7 {
                0 | 1 => {
                    let i = rng.below(ws.len());
                    ws[i] = typo(&ws[i], rng);
                }
                2 => {
                    for w in ws.iter_mut() {
                        if let Some((_, short)) = SHORT.iter().find(|(full, _)| w.eq_ignore_ascii_case(full)) {
                            if rng.below(3) > 0 {
                                *w = short.to_string();
                            }
                        }
                    }
                }
                3 => ws.retain(|w| !DROPPABLE.contains(&w.to_lowercase().as_str()) || rng.below(4) == 0),
                4 => {
                    for w in ws.iter_mut() {
                        *w = fold_accents(w).replace('\'', if rng.below(2) == 0 { "" } else { " " });
                    }
                }
                5 => ws.insert(0, BEFORE[rng.below(BEFORE.len())].to_string()),
                _ => ws.push(AFTER[rng.below(AFTER.len())].to_string()),
            }
        }
        if ws.is_empty() {
            continue;
        }
        let v = ws.join(" ");
        if v != sentence && !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typo_changes_one_place_and_keeps_the_rest() {
        let mut rng = Rng::new(7);
        for _ in 0..50 {
            let t = typo("messaggi", &mut rng);
            assert!(t.starts_with('m') && (t.len() as i32 - 8).abs() <= 1, "{t}");
        }
        assert_eq!(typo("per", &mut rng), "per", "too short to slip");
        assert_eq!(typo("a12b", &mut rng), "a12b", "a code is not a word");
    }

    #[test]
    fn variants_are_many_different_and_deterministic() {
        let a = variants("avvisami quando finisce la clean install per favore", 8, &mut Rng::new(42));
        let b = variants("avvisami quando finisce la clean install per favore", 8, &mut Rng::new(42));
        assert_eq!(a, b, "the same seed, the same variants");
        assert_eq!(a.len(), 8, "{a:?}");
        assert!(a.iter().all(|v| v != "avvisami quando finisce la clean install per favore"));
        let mut uniq = a.clone();
        uniq.dedup();
        assert_eq!(uniq.len(), a.len());
    }

    #[test]
    fn shorthand_and_accents_appear() {
        let all: Vec<String> = (0..20).flat_map(|s| variants("perché non è partito il server quando", 6, &mut Rng::new(s + 1))).collect();
        assert!(all.iter().any(|v| v.contains("nn") || v.contains("qnd") || v.contains("xk")), "{all:?}");
        assert!(all.iter().any(|v| v.contains("perche") || v.contains(" e ")), "{all:?}");
    }
}
