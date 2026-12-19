//! Readability figures (decision 221, idea 11 of `docs/planning/AI-AND-TEXT-IDEAS.md`): for each document, how long its sentences and
//! words are, and the two Flesch figures drawn from them. They are counts and two old formulas, nothing more. Sentences are found from
//! their end marks and from the ends of lines, and syllables are counted from the groups of vowels in a word, so both are estimates, and
//! the formulas were made for English prose: the page says so. A transcript's turns are lines, so a turn with no end mark still ends a
//! sentence. Documents that are pictures are left out.

use serde::{Deserialize, Serialize};

use crate::project::Project;
use crate::search::SearchFilter;
use crate::text_analytics::tokens;
use crate::Result;

/// Below this many words a figure says little, and the document is marked so.
pub const FEW_WORDS: usize = 100;

/// Words that end with a full stop and do not end a sentence.
const SHORT_FORMS: &[&str] = &["mr", "mrs", "ms", "dr", "prof", "st", "vs", "etc", "eg", "ie", "no", "jr", "sr", "approx", "e.g", "i.e"];

fn yes() -> bool {
    true
}

/// What to read.
#[derive(Debug, Clone, Deserialize)]
pub struct ReadabilitySpec {
    /// Only these documents.
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    /// Only the documents of this case.
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Read only the passages that can be coded: turns left out of coding (an interviewer's), speakers' names, and the heading lines of a
    /// transcript are not read (the default).
    #[serde(default = "yes")]
    pub codable_only: bool,
}

/// The counts and the figures drawn from them.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Figures {
    pub words: usize,
    pub sentences: usize,
    pub syllables: usize,
    /// Words of three syllables or more.
    pub long_words: usize,
    pub words_per_sentence: f64,
    pub syllables_per_word: f64,
    /// Of every 100 words, how many have three syllables or more.
    pub long_word_share: f64,
    /// Flesch reading ease: 206.835 − 1.015 × words per sentence − 84.6 × syllables per word. Higher is easier; most plain writing is 60 to 70.
    pub reading_ease: f64,
    /// Flesch–Kincaid grade level: 0.39 × words per sentence + 11.8 × syllables per word − 15.59, a school grade in the United States.
    pub grade_level: f64,
    /// Fewer than 100 words: too few for the figures to say much.
    pub few_words: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentReadability {
    pub source_id: i64,
    pub name: String,
    #[serde(flatten)]
    pub figures: Figures,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Readability {
    /// In the order of the document list.
    pub documents: Vec<DocumentReadability>,
    /// Every document read, counted together: not an average of the documents' figures.
    pub all: Figures,
    /// Pictures left out, and documents with no words to read.
    pub pictures: usize,
    pub empty: usize,
}

/// The syllables of an English word, estimated from its groups of vowels: a final silent e is not counted (but "-le" after a consonant
/// is, as in "table"), "-ed" after a letter other than t or d is not, and every word has at least one.
pub(crate) fn syllables(word: &str) -> usize {
    let w: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect();
    if w.is_empty() {
        return 0;
    }
    if w.len() <= 3 {
        return 1;
    }
    let vowel = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    let mut n = 0;
    let mut before = false;
    for (i, c) in w.iter().enumerate() {
        // A y that starts a word is a consonant ("yes").
        let v = vowel(*c) && !(i == 0 && *c == 'y');
        if v && !before {
            n += 1;
        }
        before = v;
    }
    let len = w.len();
    let ends = |s: &str| w.iter().rev().take(s.len()).rev().copied().eq(s.chars());
    // A final silent e, an "-le" that follows a vowel, and an "-ed" or "-es" that does not make a syllable of its own.
    let silent = (ends("e") && !ends("le") && !ends("ee") && !ends("ie") && !vowel(w[len - 2]))
        || (ends("le") && vowel(w[len - 3]))
        || (ends("ed") && !matches!(w[len - 3], 't' | 'd') && !vowel(w[len - 3]))
        || (ends("es") && !matches!(w[len - 3], 's' | 'x' | 'z' | 'c' | 'g' | 'h') && !vowel(w[len - 3]));
    if silent {
        n -= 1;
    }
    n.max(1)
}

/// The sentences of a line of text: each end mark (. ! ?) followed by a space or the end, unless it closes a short form or an initial;
/// and the end of the line ends one more when words come after the last mark.
pub(crate) fn sentences(line: &str) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut n = 0;
    let mut words_since = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_alphanumeric() {
            words_since = true;
            i += 1;
            continue;
        }
        if matches!(c, '.' | '!' | '?' | '\u{2026}') {
            let mut j = i;
            while j < chars.len() && matches!(chars[j], '.' | '!' | '?' | '\u{2026}') {
                j += 1;
            }
            // Closing quotes and brackets belong to the sentence.
            while j < chars.len() && matches!(chars[j], '"' | '\'' | ')' | ']' | '\u{201D}' | '\u{2019}') {
                j += 1;
            }
            let at_end = j >= chars.len() || chars[j].is_whitespace();
            if at_end && words_since && !(c == '.' && j == i + 1 && short_form(&chars[..i])) {
                n += 1;
                words_since = false;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    n + usize::from(words_since)
}

/// True when the word just before a full stop is a short form ("Dr") or a single letter ("J. Smith").
fn short_form(before: &[char]) -> bool {
    let start = before.iter().rposition(|c| c.is_whitespace() || matches!(c, '(' | '"' | '\u{201C}')).map_or(0, |p| p + 1);
    let word: String = before[start..].iter().flat_map(|c| c.to_lowercase()).collect();
    if word.chars().count() == 1 && word.chars().all(char::is_alphabetic) {
        return true;
    }
    SHORT_FORMS.contains(&word.as_str())
}

/// The figures of a body of text read as lines.
fn tally(lines: &[&str]) -> Figures {
    let mut f = Figures::default();
    for line in lines {
        let words: Vec<String> = tokens(line).into_iter().map(|t| t.word).filter(|w| w.chars().any(char::is_alphabetic)).collect();
        if words.is_empty() {
            continue;
        }
        f.sentences += sentences(line);
        for w in &words {
            let s = syllables(w);
            f.syllables += s;
            f.long_words += usize::from(s >= 3);
        }
        f.words += words.len();
    }
    finish(f)
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn finish(mut f: Figures) -> Figures {
    if f.words == 0 || f.sentences == 0 {
        return f;
    }
    let wps = f.words as f64 / f.sentences as f64;
    let spw = f.syllables as f64 / f.words as f64;
    f.words_per_sentence = round1(wps);
    f.syllables_per_word = (spw * 100.0).round() / 100.0;
    f.long_word_share = round1(100.0 * f.long_words as f64 / f.words as f64);
    f.reading_ease = round1(206.835 - 1.015 * wps - 84.6 * spw);
    f.grade_level = round1(0.39 * wps + 11.8 * spw - 15.59);
    f.few_words = f.words < FEW_WORDS;
    f
}

impl Project {
    /// The readability figures of each document, and of all of them counted together.
    pub fn readability(&self, spec: &ReadabilitySpec) -> Result<Readability> {
        let filter = SearchFilter { source_ids: spec.source_ids.clone(), case_id: spec.case_id, ..Default::default() };
        let mut out = Readability { documents: Vec::new(), all: Figures::default(), pictures: 0, empty: 0 };
        let mut all = Figures::default();
        for (source_id, name) in self.scoped_sources(&filter)? {
            if self.get_image(source_id)?.is_some() {
                out.pictures += 1;
                continue;
            }
            let text = self.source_text(source_id)?;
            let units = self.list_units(source_id)?;
            // The text to read: every line, or only the lines of the passages that can be coded.
            let pieces: Vec<String> = if spec.codable_only && !units.is_empty() {
                let chars: Vec<char> = text.chars().collect();
                units
                    .iter()
                    .filter(|u| !u.excluded)
                    .map(|u| chars[(u.start.max(0) as usize).min(chars.len())..(u.end.max(0) as usize).min(chars.len())].iter().collect())
                    .collect()
            } else {
                vec![text]
            };
            let lines: Vec<&str> = pieces.iter().flat_map(|p| p.lines()).collect();
            let figures = tally(&lines);
            if figures.words == 0 {
                out.empty += 1;
                continue;
            }
            all.words += figures.words;
            all.sentences += figures.sentences;
            all.syllables += figures.syllables;
            all.long_words += figures.long_words;
            out.documents.push(DocumentReadability { source_id, name, figures });
        }
        out.all = finish(all);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables_are_counted_from_groups_of_vowels() {
        for (word, n) in [("the", 1), ("bus", 1), ("table", 2), ("late", 1), ("waited", 2), ("jumped", 1), ("buses", 2), ("houses", 2), ("yes", 1), ("every", 3), ("transportation", 4), ("really", 2), ("agree", 2), ("people", 2), ("expensive", 3), ("rhythm", 1), ("1999", 0)] {
            assert_eq!(syllables(word), n, "{word}");
        }
    }

    #[test]
    fn sentences_end_at_marks_and_at_the_end_of_a_line() {
        assert_eq!(sentences("The bus was late. It was full!"), 2);
        assert_eq!(sentences("I asked Dr. Smith and Mr. J. Jones about it."), 1, "short forms and initials do not end a sentence");
        assert_eq!(sentences("It cost 3.50 a day... too much?"), 2);
        assert_eq!(sentences("So I just stopped going"), 1, "a turn with no end mark is a sentence");
        assert_eq!(sentences("\"Wait here.\" she said."), 2);
        assert_eq!(sentences("..."), 0);
    }

    #[test]
    fn the_flesch_figures_follow_their_formulas() {
        let f = tally(&["The cat sat on the mat. The dog ran to the park."]);
        assert_eq!((f.words, f.sentences, f.syllables, f.long_words), (12, 2, 12, 0));
        assert_eq!(f.words_per_sentence, 6.0);
        assert_eq!(f.reading_ease, round1(206.835 - 1.015 * 6.0 - 84.6));
        assert_eq!(f.grade_level, round1(0.39 * 6.0 + 11.8 - 15.59));
        assert!(f.few_words);
        assert_eq!(tally(&["", "1 2 3"]), Figures::default(), "no words, no figures");
    }
}
