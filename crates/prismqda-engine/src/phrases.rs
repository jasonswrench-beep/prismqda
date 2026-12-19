//! Phrases (decision 222, the first part of idea 5 in `docs/planning/AI-AND-TEXT-IDEAS.md`): runs of two to five words that come up in at
//! least a chosen number of passages, so that *cost of living* is counted as one thing. A phrase never crosses the end of a passage. A
//! phrase that only ever appears inside a longer one that is listed is left out, so *cost of* does not stand beside *cost of living*. A
//! phrase that starts or ends with a common English word (*of the*, *and I*) says little and is left out unless the person asks.
//!
//! The counting goes up one length at a time and only looks at a run whose shorter parts were common enough, so a large project is not
//! turned into every run of five words it holds.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::project::Project;
use crate::search::SearchFilter;
use crate::text_analytics::{left_out_words, tokens, COMMON_WORDS};
use crate::{Error, Result};

pub const MAX_PHRASE_WORDS: usize = 5;
pub const MAX_PHRASES: usize = 2_000;

fn yes() -> bool {
    true
}
fn two() -> usize {
    2
}
fn five() -> usize {
    5
}
fn three() -> usize {
    3
}
fn hundred() -> usize {
    100
}

/// What to look for.
#[derive(Debug, Clone, Deserialize)]
pub struct PhraseSpec {
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// The fewest and most words in a phrase (2 to 5).
    #[serde(default = "two")]
    pub min_words: usize,
    #[serde(default = "five")]
    pub max_words: usize,
    /// List only phrases used in at least this many passages (3 by default).
    #[serde(default = "three")]
    pub min_passages: usize,
    /// Leave out a phrase that starts or ends with a common English word (the default).
    #[serde(default = "yes")]
    pub trim_common: bool,
    /// Words and phrases of the person's own: a phrase that holds one is left out.
    #[serde(default)]
    pub leave_out: Vec<String>,
    /// Read only the passages that can be coded (the default).
    #[serde(default = "yes")]
    pub codable_only: bool,
    #[serde(default = "hundred")]
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhraseCount {
    pub phrase: String,
    pub words: usize,
    pub count: usize,
    pub passages: usize,
    pub documents: usize,
    pub cases: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Phrases {
    /// The phrases used in most passages first, then the longer, then alphabetically.
    pub phrases: Vec<PhraseCount>,
    /// How many phrases met the rule, whether or not all are listed.
    pub found: usize,
    /// How many were left out because they only appear inside a longer phrase that is listed.
    pub inside_longer: usize,
    pub passages: usize,
    pub documents: usize,
}

#[derive(Default)]
struct Tally {
    count: usize,
    passages: HashSet<usize>,
    documents: HashSet<i64>,
    cases: HashSet<i64>,
}

/// One passage read: its words, its document, and its cases.
pub(crate) struct Passage {
    pub(crate) words: Vec<String>,
    pub(crate) source_id: i64,
    pub(crate) cases: Vec<i64>,
}

impl Project {
    /// The phrases the passages share.
    pub fn phrases(&self, spec: &PhraseSpec) -> Result<Phrases> {
        let (lo, hi) = (spec.min_words, spec.max_words);
        if lo < 2 || hi > MAX_PHRASE_WORDS || lo > hi {
            return Err(Error::Invalid(format!("a phrase has from 2 to {MAX_PHRASE_WORDS} words, and the fewest cannot be more than the most")));
        }
        let min_passages = spec.min_passages.max(1);
        let common: HashSet<&str> = COMMON_WORDS.split_whitespace().collect();
        // The person's own: a single word is left out wherever it is, and a phrase is matched as a run of words.
        let own_runs: Vec<String> = spec.leave_out.iter().map(|p| tokens(p).into_iter().map(|t| t.word).collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).collect();
        let own = left_out_words(false, false, &own_runs.iter().filter(|p| !p.contains(' ')).cloned().collect::<Vec<_>>());
        let own_phrases: Vec<String> = own_runs.into_iter().filter(|p| p.contains(' ')).collect();
        let passages = self.phrase_passages(&SearchFilter { source_ids: spec.source_ids.clone(), case_id: spec.case_id, ..Default::default() }, spec.codable_only)?;
        let documents: HashSet<i64> = passages.iter().map(|p| p.source_id).collect();

        // Level by level: the runs of n words whose two runs of n - 1 words were common enough.
        let mut kept: HashMap<usize, HashMap<String, Tally>> = HashMap::new();
        let mut frequent_below: Option<HashSet<String>> = None;
        for n in 1..=hi {
            let mut level: HashMap<String, Tally> = HashMap::new();
            for (i, p) in passages.iter().enumerate() {
                if p.words.len() < n {
                    continue;
                }
                for w in p.words.windows(n) {
                    if let Some(below) = &frequent_below {
                        if !below.contains(&w[..n - 1].join(" ")) || !below.contains(&w[1..].join(" ")) {
                            continue;
                        }
                    }
                    let t = level.entry(w.join(" ")).or_default();
                    t.count += 1;
                    t.passages.insert(i);
                    t.documents.insert(p.source_id);
                    t.cases.extend(p.cases.iter().copied());
                }
            }
            level.retain(|_, t| t.passages.len() >= min_passages);
            frequent_below = Some(level.keys().cloned().collect());
            if level.is_empty() {
                break;
            }
            if n >= 2 {
                kept.insert(n, level);
            }
        }

        // What the person would not want: a common word at either end, or a word or phrase of their own.
        let wanted = |phrase: &str| {
            let words: Vec<&str> = phrase.split(' ').collect();
            if spec.trim_common && (common.contains(words[0]) || common.contains(words[words.len() - 1])) {
                return false;
            }
            if words.iter().any(|w| own.contains(*w)) {
                return false;
            }
            let padded = format!(" {phrase} ");
            !own_phrases.iter().any(|o| padded.contains(&format!(" {o} ")))
        };
        let mut listed: HashMap<usize, HashMap<String, Tally>> = HashMap::new();
        for (n, level) in kept {
            if n < lo {
                continue;
            }
            listed.insert(n, level.into_iter().filter(|(p, _)| wanted(p)).collect());
        }
        // A phrase that is used exactly as often as a longer listed phrase that holds it never appears without it.
        let mut inside: HashSet<String> = HashSet::new();
        for n in lo..hi {
            let (Some(short), Some(long)) = (listed.get(&n), listed.get(&(n + 1))) else { continue };
            for (phrase, t) in long {
                let words: Vec<&str> = phrase.split(' ').collect();
                for part in [words[..n].join(" "), words[1..].join(" ")] {
                    if short.get(&part).is_some_and(|s| s.count == t.count) {
                        inside.insert(part);
                    }
                }
            }
        }
        let mut out: Vec<PhraseCount> = listed
            .into_iter()
            .flat_map(|(n, level)| level.into_iter().map(move |(phrase, t)| (n, phrase, t)))
            .filter(|(_, phrase, _)| !inside.contains(phrase))
            .map(|(words, phrase, t)| PhraseCount { phrase, words, count: t.count, passages: t.passages.len(), documents: t.documents.len(), cases: t.cases.len() })
            .collect();
        out.sort_by(|a, b| b.passages.cmp(&a.passages).then(b.words.cmp(&a.words)).then_with(|| a.phrase.cmp(&b.phrase)));
        let found = out.len();
        out.truncate(spec.limit.clamp(1, MAX_PHRASES));
        Ok(Phrases { phrases: out, found, inside_longer: inside.len(), passages: passages.len(), documents: documents.len() })
    }

    /// The passages to read, in order: each unit that can be coded, or each line of a document that has no units. Pictures are left out.
    pub(crate) fn phrase_passages(&self, filter: &SearchFilter, codable_only: bool) -> Result<Vec<Passage>> {
        let cases = self.case_map()?;
        let mut out = Vec::new();
        for (source_id, _) in self.scoped_sources(filter)? {
            if self.get_image(source_id)?.is_some() {
                continue;
            }
            let text: Vec<char> = self.source_text(source_id)?.chars().collect();
            let mut units = self.list_units(source_id)?;
            units.sort_by_key(|u| u.start);
            let mut pieces: Vec<(Option<i64>, usize, String)> = Vec::new();
            if units.is_empty() {
                let mut at = 0;
                for line in text.iter().collect::<String>().split('\n') {
                    pieces.push((None, at, line.to_string()));
                    at += line.chars().count() + 1;
                }
            } else {
                for u in units.iter().filter(|u| !(codable_only && u.excluded)) {
                    let (a, b) = ((u.start.max(0) as usize).min(text.len()), (u.end.max(0) as usize).min(text.len()));
                    pieces.push((Some(u.id), a, text[a..b.max(a)].iter().collect()));
                }
            }
            for (unit, at, piece) in pieces {
                // A line break inside a passage ends a run of words, as the end of the passage does.
                for line in piece.split('\n') {
                    let words: Vec<String> = tokens(line).into_iter().map(|t| t.word).collect();
                    if words.len() < 2 {
                        continue;
                    }
                    out.push(Passage { words, source_id, cases: cases.cases_at(source_id, unit, at as i64) });
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use crate::text_analytics::tokens;

    #[test]
    fn a_word_is_what_the_word_count_reads() {
        let words: Vec<String> = tokens("The cost-of-living, isn't it?").into_iter().map(|t| t.word).collect();
        assert_eq!(words, ["the", "cost-of-living", "isn't", "it"]);
    }
}
