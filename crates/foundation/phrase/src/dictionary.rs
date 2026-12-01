//! The embedded dictionaries of inflected forms: Morph-it! for Italian, AGID for English (see
//! `data/README.md` for the sources, their licences and what was kept).
//!
//! ## Why not a `HashMap`
//!
//! About 700 000 forms. As a map of boxed strings that is ~70 MB in every process that reads a
//! request — three backends. Here every form lives in one string, sorted, found by binary search,
//! each pointing at an interned (lemma, part of speech): about a quarter of that, and one
//! allocation per table instead of a million.

use std::io::Read;
use std::sync::OnceLock;

use crate::lexicon::Pos;
use crate::text::fold;

static ITALIAN_LEXICON: &[u8] = include_bytes!("../data/it.lex.gz");
static ENGLISH_LEXICON: &[u8] = include_bytes!("../data/en.lex.gz");

/// The language bit of the embedded Italian dictionary ([`Dictionary::languages`]).
pub const ITALIAN: u8 = 1;
/// The language bit of the embedded English dictionary.
pub const ENGLISH: u8 = 2;

/// A form's place in [`Dictionary::text`] and the reading it has.
#[derive(Clone, Copy)]
struct Entry {
    start: u32,
    len: u16,
    reading: u32,
}

/// Forms → readings, read-only once built.
#[derive(Default)]
pub struct Dictionary {
    /// Every form, folded and lowercase, end to end.
    text: String,
    /// Sorted by form; a form with several readings has one entry per reading, side by side.
    entries: Vec<Entry>,
    /// The (lemma, part of speech) pairs entries point at.
    readings: Vec<(Box<str>, Pos)>,
    /// Where each lexicon's readings end: reading `r` belongs to the first lexicon whose end is past it.
    ends: Vec<u32>,
    /// Each reading's forms, as a span of `text` holding them separated by spaces — the lemma → forms
    /// direction (`messaggio` → `messaggi`), which the sorted entries cannot give.
    forms: Vec<(u32, u32)>,
}

impl Dictionary {
    /// Built from lexicon files in the `data/` format: `lemma<TAB>TAG<TAB>form form …` per line,
    /// `#` lines skipped. Lines it cannot read are skipped too.
    pub fn from_lexicons(lexicons: &[&str]) -> Self {
        let mut dict = Dictionary::default();
        for lexicon in lexicons {
            for line in lexicon.lines() {
                if line.starts_with('#') {
                    continue;
                }
                let mut parts = line.splitn(3, '\t');
                let (Some(lemma), Some(tag), Some(forms)) = (parts.next(), parts.next(), parts.next()) else { continue };
                let reading = dict.readings.len() as u32;
                dict.readings.push((fold(lemma).into_boxed_str(), tag_pos(tag)));
                let block = dict.text.len() as u32;
                for form in forms.split(' ').filter(|f| !f.is_empty()) {
                    let form = fold(form);
                    let Ok(len) = u16::try_from(form.len()) else { continue };
                    dict.entries.push(Entry { start: dict.text.len() as u32, len, reading });
                    dict.text.push_str(&form);
                    dict.text.push(' ');
                }
                dict.forms.push((block, dict.text.len() as u32));
            }
            dict.ends.push(dict.readings.len() as u32);
        }
        let text = std::mem::take(&mut dict.text);
        dict.entries.sort_by(|a, b| slice(&text, a).cmp(slice(&text, b)).then(a.reading.cmp(&b.reading)));
        // the same form and the same reading twice (`essere` under VER and AUX is two readings, kept)
        dict.entries.dedup_by(|a, b| a.reading == b.reading && slice(&text, a) == slice(&text, b));
        dict.text = text;
        dict
    }

    /// The readings of `form` (already folded and lowercase), or none.
    pub fn readings(&self, form: &str) -> Vec<(&str, Pos)> {
        self.reading_ids(form)
            .map(|r| {
                let (lemma, pos) = &self.readings[r as usize];
                (lemma.as_ref(), *pos)
            })
            .collect()
    }

    fn reading_ids<'a>(&'a self, form: &'a str) -> impl Iterator<Item = u32> + 'a {
        let from = self.entries.partition_point(|e| slice(&self.text, e) < form);
        self.entries[from..].iter().take_while(move |e| slice(&self.text, e) == form).map(|e| e.reading)
    }

    /// The forms of the lemma `lemma` as a `pos` (the lemma among them, first): `messaggio` as a noun →
    /// `messaggio`, `messaggi`; `child` → `child`, `children`. Empty when no lexicon has that lemma so.
    pub fn forms_of(&self, lemma: &str, pos: Pos) -> Vec<&str> {
        self.forms_in(lemma, pos, u8::MAX)
    }

    /// [`Self::forms_of`], from the lexicons in `languages` only (bits, as [`Self::languages`]).
    pub fn forms_in(&self, lemma: &str, pos: Pos, languages: u8) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for r in self.reading_ids(lemma) {
            let (l, p) = &self.readings[r as usize];
            let language = 1u8 << self.ends.partition_point(|end| *end <= r).min(7);
            if l.as_ref() != lemma || *p != pos || language & languages == 0 {
                continue;
            }
            let (start, end) = self.forms[r as usize];
            for f in self.text[start as usize..end as usize].split(' ').filter(|f| !f.is_empty()) {
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
        out
    }

    /// The lexicons `form` is in, as bits in the order they were given (`from_lexicons`): for the
    /// embedded ones, [`ITALIAN`] and [`ENGLISH`]. `0` for a form none has.
    pub fn languages(&self, form: &str) -> u8 {
        let from = self.entries.partition_point(|e| slice(&self.text, e) < form);
        self.entries[from..]
            .iter()
            .take_while(|e| slice(&self.text, e) == form)
            .map(|e| 1u8 << self.ends.partition_point(|end| *end <= e.reading).min(7))
            .fold(0, |bits, b| bits | b)
    }

    /// How many forms it knows.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn slice<'a>(text: &'a str, e: &Entry) -> &'a str {
    &text[e.start as usize..e.start as usize + e.len as usize]
}

/// A lexicon tag → our part of speech: Morph-it!'s heads (`NOUN`, `VER`, `ARTPRE`…) and AGID's letters.
pub(crate) fn tag_pos(tag: &str) -> Pos {
    match tag {
        "NOUN" | "NPR" | "N" => Pos::Noun,
        "VER" | "AUX" | "MOD" | "CAU" | "ASP" | "V" => Pos::Verb,
        "ADJ" | "A" => Pos::Adj,
        "ADV" => Pos::Adv,
        "DET" | "ART" => Pos::Det,
        "PRE" | "ARTPRE" => Pos::Prep,
        "CON" => Pos::Conj,
        "PRO" | "WH" | "CLI" => Pos::Pron,
        "NUM" | "CARD" => Pos::Num,
        "NEG" => Pos::Neg,
        _ => Pos::Unknown,
    }
}

/// The Italian and English dictionaries, decompressed and indexed on first use. Hundreds of
/// milliseconds the first time — call [`warm_up`] at start-up so no request pays for it.
pub fn embedded() -> &'static Dictionary {
    static DICT: OnceLock<Dictionary> = OnceLock::new();
    DICT.get_or_init(|| {
        // in this order: the language bits above depend on it
        let it = gunzip(ITALIAN_LEXICON);
        let en = gunzip(ENGLISH_LEXICON);
        Dictionary::from_lexicons(&[&it, &en])
    })
}

/// Build [`embedded`] on a thread of its own, so the first request does not wait for it.
pub fn warm_up() {
    std::thread::Builder::new()
        .name("arbor-phrase-lexicon".into())
        .spawn(|| {
            embedded();
        })
        .ok();
}

fn gunzip(bytes: &[u8]) -> String {
    let mut out = String::new();
    // embedded and checked by the tests: a failure here is a build that shipped a broken file, and
    // the reader still works on its rules
    if flate2::read::GzDecoder::new(bytes).read_to_string(&mut out).is_err() {
        out.clear();
    }
    out
}
