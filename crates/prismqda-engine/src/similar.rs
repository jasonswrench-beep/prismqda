//! Find more like this (decision 212): "I have coded twelve passages *Cost*; where else does this come up?" The passages already coded with
//! a code make a profile of the words they use, and the passages not yet coded with it are put in order by how close their words are to that
//! profile. Nothing is sent anywhere and no model of language is used.
//!
//! Each passage is told by its words (three letters or more, the common English words left out, the forms of an English word counted as
//! one), each weighted by how few passages use it, as the topics of decision 202 weight them, and the weights of a passage make a vector of
//! length 1. The profile is the average of the coded passages' vectors, less half the average of the vectors of passages a person rejected
//! for the code in the review queue, with what falls below nothing set to nothing. A passage's place in the list is the cosine between its
//! vector and the profile.
//!
//! It finds the same *words*, not the same meaning: a passage that says the same in other words is missed. So no score is given, only the
//! order, and for each passage the words that brought it up, so the reason can be checked by eye.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::project::Project;
use crate::text_analytics::{left_out_words, tokens};
use crate::text_models::cut;
use crate::{Error, Result};

/// The most passages a list may hold, and how many it holds when nothing is said.
pub const MAX_SIMILAR: usize = 200;
const DEFAULT_SIMILAR: usize = 50;
/// Below this many coded passages the profile is thin, and the list says so.
pub const THIN_PROFILE: usize = 5;
/// How many of the words that brought a passage up are named.
const WORDS_SHOWN: usize = 6;
/// How much a rejected passage counts against the profile, against a coded one.
const AGAINST: f64 = 0.5;

/// A passage that shares words with the profile: how close it is, its place among the passages looked at, and each shared word with what
/// it adds.
type Ranked = (f64, usize, Vec<(f64, String)>);

fn default_limit() -> usize {
    DEFAULT_SIMILAR
}

/// What to find passages like, and where to look.
#[derive(Debug, Clone, Deserialize)]
pub struct SimilarSpec {
    /// The code whose passages make the profile, and which the passages found are not yet coded with.
    pub code_id: i64,
    /// Start from these codings of the code only (a coded passage, *More like this*), not from all of them.
    #[serde(default)]
    pub coding_ids: Vec<i64>,
    /// Only this coder's codings make the profile and count as coded. Every coder's when left out.
    #[serde(default)]
    pub coder_id: Option<i64>,
    /// Where to look for passages; every document when left out. The profile is made from every document.
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Only these passages (units) may be listed: what a person ticked.
    #[serde(default)]
    pub unit_ids: Option<Vec<i64>>,
    /// How many passages to list, from 1 to [`MAX_SIMILAR`].
    #[serde(default = "default_limit")]
    pub limit: usize,
}

impl SimilarSpec {
    pub fn new(code_id: i64) -> Self {
        Self { code_id, coding_ids: Vec::new(), coder_id: None, source_ids: None, case_id: None, unit_ids: None, limit: DEFAULT_SIMILAR }
    }
}

/// A passage found, in the order of the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SimilarPassage {
    pub unit_id: i64,
    pub source_id: i64,
    pub source_name: String,
    pub start: i64,
    pub end: i64,
    pub text: String,
    /// The words it shares with the profile that count most, as they are written most often.
    pub words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SimilarReport {
    pub code_id: i64,
    pub code_name: String,
    /// How many coded passages made the profile, and how many rejected ones counted against it.
    pub examples: usize,
    pub against: usize,
    /// True when fewer than [`THIN_PROFILE`] coded passages made the profile.
    pub thin: bool,
    /// The passages looked at (not coded with the code, in the documents chosen), and those with any word of the profile.
    pub looked_at: usize,
    pub matched: usize,
    pub passages: Vec<SimilarPassage>,
    pub notes: Vec<String>,
}

/// The counted words of a text, by key (the stem), with the forms each key was written in.
fn counted(text: &str, left_out: &HashSet<String>, forms: &mut HashMap<String, BTreeMap<String, usize>>) -> BTreeMap<String, u32> {
    let mut out: BTreeMap<String, u32> = BTreeMap::new();
    for t in tokens(text) {
        if t.word.chars().count() < 3 || left_out.contains(&t.word) || t.word.chars().all(|c| c.is_numeric()) {
            continue;
        }
        let key = crate::stem::stem(&t.word);
        *forms.entry(key.clone()).or_default().entry(t.word).or_default() += 1;
        *out.entry(key).or_default() += 1;
    }
    out
}

/// A text's words as weights of length 1: (1 + ln count) * ln(1 + N / df) for each word the passages use.
fn vector(c: &BTreeMap<String, u32>, df: &HashMap<String, usize>, n: usize) -> HashMap<String, f64> {
    let mut v: HashMap<String, f64> = c
        .iter()
        .filter_map(|(w, k)| {
            let d = *df.get(w)?;
            Some((w.clone(), (1.0 + (*k as f64).ln()) * (1.0 + n as f64 / d as f64).ln()))
        })
        .collect();
    let norm = v.values().map(|x| x * x).sum::<f64>().sqrt();
    if norm > 0.0 {
        v.values_mut().for_each(|x| *x /= norm);
    }
    v
}

/// The text of a span of a document, or None when the span no longer fits it.
fn span_text(chars: &[char], start: i64, end: i64) -> Option<String> {
    let (s, e) = (start.max(0) as usize, end.max(0) as usize);
    (s < e && e <= chars.len()).then(|| chars[s..e].iter().collect())
}

impl Project {
    /// The passages most like those coded with a code, that are not coded with it yet.
    pub fn similar_passages(&self, spec: &SimilarSpec) -> Result<SimilarReport> {
        let code: Option<(String, String)> = self
            .conn
            .query_row("SELECT name, status FROM code WHERE id = ?1", [spec.code_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok();
        let (code_name, status) = code.ok_or(Error::NotFound { what: "code", id: spec.code_id })?;
        if status != "active" {
            return Err(Error::Invalid(format!("the code {code_name} is {status}, so nothing can be found for it")));
        }
        if !(1..=MAX_SIMILAR).contains(&spec.limit) {
            return Err(Error::Invalid(format!("ask for from 1 to {MAX_SIMILAR} passages")));
        }

        // The codings of the code (in the coder layer, by the coder when one is named): the profile, and what counts as coded already.
        let mut stmt = self.conn.prepare(
            "SELECT id, source_id, start_offset, end_offset FROM coding WHERE code_id = ?1 AND layer = 'coder' AND (?2 IS NULL OR coder_id = ?2) ORDER BY source_id, start_offset",
        )?;
        let codings: Vec<(i64, i64, i64, i64)> = stmt
            .query_map(params![spec.code_id, spec.coder_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<std::result::Result<_, _>>()?;
        if !spec.coding_ids.is_empty() {
            if let Some(missing) = spec.coding_ids.iter().find(|id| !codings.iter().any(|c| c.0 == **id)) {
                return Err(Error::Invalid(format!("coding {missing} is not a coding of {code_name}, so it cannot be the passage to start from")));
            }
        }
        let seeds: Vec<&(i64, i64, i64, i64)> = codings.iter().filter(|c| spec.coding_ids.is_empty() || spec.coding_ids.contains(&c.0)).collect();
        if seeds.is_empty() {
            return Err(Error::Invalid(format!("no passage is coded {code_name} yet, so there is nothing to find more of; code a few passages first")));
        }

        // Passages a person turned down for this code in the review queue, while the document's text has not changed since.
        let mut stmt = self.conn.prepare(
            "SELECT CAST(json_extract(p.payload_json, '$.source_id') AS INTEGER), CAST(json_extract(p.payload_json, '$.start') AS INTEGER),
                    CAST(json_extract(p.payload_json, '$.end') AS INTEGER)
             FROM proposal p
             WHERE p.status = 'rejected' AND COALESCE(p.decided_by, '') <> 'text edit'
               AND CAST(json_extract(p.payload_json, '$.code_id') AS INTEGER) = ?1
               AND (?2 IS NULL OR CAST(json_extract(p.payload_json, '$.coder_id') AS INTEGER) = ?2)
               AND NOT EXISTS (SELECT 1 FROM event e WHERE e.target_type = 'source' AND e.target_id = json_extract(p.payload_json, '$.source_id')
                               AND e.action IN ('source.edit', 'source.revise') AND e.ts > COALESCE(p.decided_at, ''))",
        )?;
        let rejected: Vec<(i64, i64, i64)> = stmt.query_map(params![spec.code_id, spec.coder_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;

        let mut texts: HashMap<i64, Vec<char>> = HashMap::new();
        let mut text_of = |source_id: i64, start: i64, end: i64| -> Result<Option<String>> {
            if let std::collections::hash_map::Entry::Vacant(slot) = texts.entry(source_id) {
                slot.insert(self.source_text(source_id)?.chars().collect());
            }
            Ok(span_text(&texts[&source_id], start, end))
        };
        let left_out = left_out_words(true, false, &[]);
        let mut forms: HashMap<String, BTreeMap<String, usize>> = HashMap::new();
        let mut positive: Vec<BTreeMap<String, u32>> = Vec::new();
        for (_, source_id, start, end) in &seeds {
            if let Some(t) = text_of(*source_id, *start, *end)? {
                positive.push(counted(&t, &left_out, &mut forms));
            }
        }
        let mut negative: Vec<BTreeMap<String, u32>> = Vec::new();
        for (source_id, start, end) in &rejected {
            if let Some(t) = text_of(*source_id, *start, *end)? {
                negative.push(counted(&t, &left_out, &mut HashMap::new()));
            }
        }

        // The passages to look at: the units of the documents chosen that no coding of the code touches.
        let mut by_source: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
        for (_, source_id, start, end) in &codings {
            by_source.entry(*source_id).or_default().push((*start, *end));
        }
        let all = self.text_passages(&spec.source_ids, spec.case_id)?;
        let wanted: Option<HashSet<i64>> = spec.unit_ids.as_ref().map(|ids| ids.iter().copied().collect());
        let candidates: Vec<_> = all
            .into_iter()
            .filter(|p| !by_source.get(&p.source_id).is_some_and(|spans| spans.iter().any(|(s, e)| *s < p.end && *e > p.start)))
            .filter(|p| wanted.as_ref().is_none_or(|w| w.contains(&p.unit_id)))
            .collect();
        let candidate_words: Vec<BTreeMap<String, u32>> = candidates.iter().map(|p| counted(&p.text, &left_out, &mut forms)).collect();

        // How many passages use each word, over the passages looked at and the coded and rejected ones.
        let mut df: HashMap<String, usize> = HashMap::new();
        for c in candidate_words.iter().chain(&positive).chain(&negative) {
            for w in c.keys() {
                *df.entry(w.clone()).or_default() += 1;
            }
        }
        let n = candidate_words.len() + positive.len() + negative.len();

        let mut profile: HashMap<String, f64> = HashMap::new();
        for c in &positive {
            for (w, x) in vector(c, &df, n) {
                *profile.entry(w).or_default() += x / positive.len() as f64;
            }
        }
        for c in &negative {
            for (w, x) in vector(c, &df, n) {
                *profile.entry(w).or_default() -= AGAINST * x / negative.len() as f64;
            }
        }
        profile.retain(|_, x| *x > 0.0);

        let shown = |key: &str| -> String {
            forms.get(key).and_then(|f| f.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(word, _)| word.clone())).unwrap_or_else(|| key.to_string())
        };
        let mut ranked: Vec<Ranked> = Vec::new();
        for (i, c) in candidate_words.iter().enumerate() {
            let v = vector(c, &df, n);
            let mut shared: Vec<(f64, String)> = v.iter().filter_map(|(w, x)| profile.get(w).map(|y| (x * y, w.clone()))).collect();
            let score: f64 = shared.iter().map(|(x, _)| x).sum();
            if score <= 0.0 {
                continue;
            }
            shared.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
            ranked.push((score, i, shared));
        }
        // The profile's own length does not change the order, so the cosine is the sum above; equal ones keep reading order.
        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
        let matched = ranked.len();
        let passages: Vec<SimilarPassage> = ranked
            .into_iter()
            .take(spec.limit)
            .map(|(_, i, shared)| {
                let p = &candidates[i];
                SimilarPassage {
                    unit_id: p.unit_id,
                    source_id: p.source_id,
                    source_name: p.source_name.clone(),
                    start: p.start,
                    end: p.end,
                    text: cut(&p.text),
                    words: shared.iter().take(WORDS_SHOWN).map(|(_, w)| shown(w)).collect(),
                }
            })
            .collect();

        let examples = positive.len();
        let thin = examples < THIN_PROFILE;
        let mut notes = vec![
            "Passages are put in order by the words they share with the passages already coded, the rarer words counting more. This finds the same words, not the same meaning: a passage that says the same thing in other words is missed, and a passage that uses the words for something else is found. Read each one before you suggest it.".to_string(),
        ];
        if thin {
            notes.push(format!(
                "Only {examples} coded passage{} made the list, which is too few to say much about the words of {code_name}. The order is rough; code a few more passages and look again.",
                if examples == 1 { "" } else { "s" }
            ));
        }
        if !negative.is_empty() {
            notes.push(format!("The words of {} passage{} rejected for {code_name} counted against the list.", negative.len(), if negative.len() == 1 { "" } else { "s" }));
        }
        Ok(SimilarReport { code_id: spec.code_id, code_name, examples, against: negative.len(), thin, looked_at: candidates.len(), matched, passages, notes })
    }
}
