//! Related words in search (idea 7 of the AI and text ideas, decision 215): beside a search, the words the project's own documents use in
//! the same places as a word searched for, and the other forms of that word, offered for a person to tick. Nothing is sent anywhere and no
//! model of language is used; a word is added to the search only when it is ticked.
//!
//! Each passage is told by its words in order (three letters or more, the common English words left out, the forms of an English word
//! counted as one). Two words are *near* when at most [`WINDOW`] such words lie between them in one passage. Each word is described by the
//! words it is near, weighted by positive pointwise mutual information (how much more often they are near than chance would make them, the
//! chance of a word as a neighbour smoothed to the power 0.75), and two words are alike when those descriptions are (cosine). So a word is
//! offered because it keeps the same company, and the company it shares is named so the reason can be checked by eye.
//!
//! That finds words of like meaning, and also opposites and words of the same kind (*cheap* beside *expensive*, *Tuesday* beside *Monday*):
//! they keep the same company too. The page says so, and no score is shown, only the order.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::project::Project;
use crate::search::{plain_words, Query};
use crate::text_analytics::{left_out_words, tokens};
use crate::{Error, Result};

/// How many words either side of a word count as near it, and how many times two words must be near each other to count.
pub const WINDOW: usize = 5;
const MIN_NEAR: f64 = 2.0;
/// A word used in fewer passages than this is neither offered nor described: there is too little to say what it is like.
pub const MIN_PASSAGES: usize = 3;
/// Below this many passages a word searched for is used in, the list is rough, and it says so.
const THIN: usize = 10;
/// The most related words listed for each word searched for, and how many when nothing is said.
pub const MAX_RELATED: usize = 30;
const DEFAULT_RELATED: usize = 10;
/// The most words of one search that are looked at.
pub const MAX_TERMS: usize = 5;
/// How many shared neighbours are named for each related word, and how many other forms are listed.
const NEAR_SHOWN: usize = 4;
const FORMS_SHOWN: usize = 6;

/// A word that keeps some of the same company: how alike it is, the word, and each neighbour both share with what it adds.
type Ranked = (f64, u32, Vec<(f64, u32)>);

fn default_limit() -> usize {
    DEFAULT_RELATED
}

/// The search to find related words for, and where to look.
#[derive(Debug, Clone, Deserialize)]
pub struct RelatedSpec {
    pub query: String,
    /// Where to look; every document when left out.
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// How many related words to list for each word searched for, from 1 to [`MAX_RELATED`].
    #[serde(default = "default_limit")]
    pub limit: usize,
}

impl RelatedSpec {
    pub fn new(query: &str) -> Self {
        Self { query: query.to_string(), source_ids: None, case_id: None, limit: DEFAULT_RELATED }
    }
}

/// A word offered: as it is written most often, how many passages use it, how many of those the word searched for is not in, and (for a
/// related word) the words both are often near.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RelatedWord {
    pub word: String,
    pub passages: usize,
    pub without_term: usize,
    pub near: Vec<String>,
}

/// One plain word of the search, where it is in the search (UTF-16 code units, as the interface counts), and what is offered for it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RelatedTerm {
    pub term: String,
    pub from: usize,
    pub to: usize,
    /// How many passages the word itself is in.
    pub passages: usize,
    /// Other forms of the word that the documents use and the search does not find (*costs* beside *cost*).
    pub forms: Vec<RelatedWord>,
    pub related: Vec<RelatedWord>,
    /// Why nothing, or only a rough list, could be offered.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RelatedWords {
    pub query: String,
    /// True when the search is only terms joined by OR, so a word ticked can be added at its end.
    pub only_or: bool,
    pub terms: Vec<RelatedTerm>,
    /// How many passages were looked at.
    pub passages: usize,
    pub notes: Vec<String>,
}

/// The words of the passages, as numbers, and what is needed to describe them.
struct Words {
    ids: HashMap<String, u32>,
    keys: Vec<String>,
    /// For each word, how many passages use it, and how it is written.
    df: Vec<usize>,
    forms: Vec<BTreeMap<String, usize>>,
}

impl Words {
    fn id(&mut self, key: &str) -> u32 {
        if let Some(id) = self.ids.get(key) {
            return *id;
        }
        let id = self.keys.len() as u32;
        self.ids.insert(key.to_string(), id);
        self.keys.push(key.to_string());
        self.df.push(0);
        self.forms.push(BTreeMap::new());
        id
    }

    /// The form a word is written in most often (the first in alphabetical order of those written as often).
    fn shown(&self, id: u32) -> String {
        self.forms[id as usize].iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(w, _)| w.clone()).unwrap_or_else(|| self.keys[id as usize].clone())
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

impl Project {
    /// Words used in the same places as the plain words of a search, and their other forms, for a person to add to it.
    pub fn related_words(&self, spec: &RelatedSpec) -> Result<RelatedWords> {
        if !(1..=MAX_RELATED).contains(&spec.limit) {
            return Err(Error::Invalid(format!("ask for from 1 to {MAX_RELATED} related words")));
        }
        Query::parse(&spec.query)?;
        let (plain, only_or) = plain_words(&spec.query)?;
        if plain.is_empty() {
            return Err(Error::Invalid(
                "the search has no plain word to find related words for; a phrase, a pattern with * or ?, and a regular expression are left as they are".to_string(),
            ));
        }

        let passages = self.text_passages(&spec.source_ids, spec.case_id)?;
        let left_out = left_out_words(true, false, &[]);
        let mut words = Words { ids: HashMap::new(), keys: Vec::new(), df: Vec::new(), forms: Vec::new() };
        let mut streams: Vec<Vec<u32>> = Vec::with_capacity(passages.len());
        for p in &passages {
            let mut stream = Vec::new();
            let mut seen: HashSet<u32> = HashSet::new();
            for t in tokens(&p.text) {
                if t.word.chars().count() < 3 || left_out.contains(&t.word) || t.word.chars().all(|c| c.is_numeric()) {
                    continue;
                }
                let id = words.id(&crate::stem::stem(&t.word));
                *words.forms[id as usize].entry(t.word).or_default() += 1;
                if seen.insert(id) {
                    words.df[id as usize] += 1;
                }
                stream.push(id);
            }
            streams.push(stream);
        }

        // How often each word is near each other word, for words used in enough passages.
        let kept = |id: u32| words.df[id as usize] >= MIN_PASSAGES;
        let mut near: Vec<HashMap<u32, f64>> = vec![HashMap::new(); words.keys.len()];
        for s in &streams {
            for (i, a) in s.iter().enumerate() {
                if !kept(*a) {
                    continue;
                }
                for b in s.iter().skip(i + 1).take(WINDOW) {
                    if *b == *a || !kept(*b) {
                        continue;
                    }
                    *near[*a as usize].entry(*b).or_default() += 1.0;
                    *near[*b as usize].entry(*a).or_default() += 1.0;
                }
            }
        }
        // Two words near each other only once say nothing about either: one sentence would make them alike.
        for m in near.iter_mut() {
            m.retain(|_, n| *n >= MIN_NEAR);
        }
        let total: f64 = near.iter().flat_map(|m| m.values()).sum();
        let row: Vec<f64> = near.iter().map(|m| m.values().sum()).collect();
        let smoothed: Vec<f64> = row.iter().map(|n| n.powf(0.75)).collect();
        let smoothed_total: f64 = smoothed.iter().sum();
        // Each word's neighbours, weighted, and the length of that description.
        let mut weights: Vec<HashMap<u32, f64>> = Vec::with_capacity(near.len());
        let mut lengths: Vec<f64> = Vec::with_capacity(near.len());
        for (w, m) in near.iter().enumerate() {
            let v: HashMap<u32, f64> = m
                .iter()
                .filter_map(|(c, n)| {
                    let pmi = ((n / total) / ((row[w] / total) * (smoothed[*c as usize] / smoothed_total))).ln();
                    (pmi > 0.0).then_some((*c, pmi))
                })
                .collect();
            lengths.push(v.values().map(|x| x * x).sum::<f64>().sqrt());
            weights.push(v);
        }

        // Every word of the search, as a stem, so no word already searched for is offered.
        let searched: HashSet<String> = plain.iter().flat_map(|p| tokens(&p.word)).map(|t| crate::stem::stem(&t.word)).collect();
        let texts: Vec<&str> = passages.iter().map(|p| p.text.as_str()).collect();
        let finds = |q: &Query| -> Vec<bool> { texts.iter().map(|t| q.find_in(t).is_some()).collect() };

        let mut terms = Vec::new();
        for p in plain.iter().take(MAX_TERMS) {
            let term_query = Query::parse(&p.word)?;
            let has_term = finds(&term_query);
            let term_passages = has_term.iter().filter(|x| **x).count();
            let mut out = RelatedTerm { term: p.word.clone(), from: p.from, to: p.to, passages: term_passages, forms: Vec::new(), related: Vec::new(), note: None };
            // A word offered: how many passages use it, and how many of those the word searched for is not in.
            let offer = |word: String, near: Vec<String>| -> Result<RelatedWord> {
                let found = finds(&Query::parse(&word)?);
                let passages = found.iter().filter(|x| **x).count();
                let without_term = found.iter().zip(&has_term).filter(|(f, h)| **f && !**h).count();
                Ok(RelatedWord { word, passages, without_term, near })
            };

            let toks = tokens(&p.word);
            let [only] = toks.as_slice() else {
                out.note = Some(format!("{} is not one word, so nothing is offered for it.", p.word));
                terms.push(out);
                continue;
            };
            if only.word.chars().count() < 3 || left_out.contains(&only.word) {
                out.note = Some(format!("{} is a short or common word, which is left out of the words compared, so nothing is offered for it.", p.word));
                terms.push(out);
                continue;
            }
            let Some(&id) = words.ids.get(&crate::stem::stem(&only.word)) else {
                out.note = Some(format!("{} is not in the documents looked at.", p.word));
                terms.push(out);
                continue;
            };

            // Other forms of the word, those used most first, that the search does not find already.
            let mut forms: Vec<(&String, &usize)> = words.forms[id as usize].iter().filter(|(f, _)| **f != only.word).collect();
            forms.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (f, _) in forms.into_iter().take(FORMS_SHOWN) {
                let w = offer(f.clone(), Vec::new())?;
                if w.without_term > 0 {
                    out.forms.push(w);
                }
            }

            if words.df[id as usize] < MIN_PASSAGES {
                out.note = Some(format!(
                    "{} (in any of its forms) is used in {}, too few to say which words are used like it.",
                    p.word,
                    plural(words.df[id as usize], "passage", "passages")
                ));
                terms.push(out);
                continue;
            }
            let t = &weights[id as usize];
            let mut ranked: Vec<Ranked> = Vec::new();
            for (w, v) in weights.iter().enumerate() {
                let w = w as u32;
                if w == id || lengths[w as usize] == 0.0 || searched.contains(&words.keys[w as usize]) || !kept(w) {
                    continue;
                }
                let mut shared: Vec<(f64, u32)> = v.iter().filter_map(|(c, x)| t.get(c).map(|y| (x * y, *c))).collect();
                let dot: f64 = shared.iter().map(|(x, _)| x).sum();
                if dot <= 0.0 {
                    continue;
                }
                shared.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
                ranked.push((dot / lengths[w as usize], w, shared));
            }
            ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(words.keys[a.1 as usize].cmp(&words.keys[b.1 as usize])));
            // A word that would find no passage the word searched for does not find is not offered: it would add nothing to the search.
            for (_, w, shared) in ranked {
                if out.related.len() == spec.limit {
                    break;
                }
                let near: Vec<String> = shared.iter().take(NEAR_SHOWN).map(|(_, c)| words.shown(*c)).collect();
                let offered = offer(words.shown(w), near)?;
                if offered.without_term > 0 {
                    out.related.push(offered);
                }
            }
            if out.related.is_empty() {
                out.note = Some(format!("No word is used near the same words as {}.", p.word));
            } else if words.df[id as usize] < THIN {
                out.note = Some(format!(
                    "{} (in any of its forms) is used in only {}, so this list is rough. It says more when there is more text.",
                    p.word,
                    plural(words.df[id as usize], "passage", "passages")
                ));
            }
            terms.push(out);
        }

        let mut notes = vec![
            "A word is offered because the documents use it near the same words as the word searched for. That is often a word of like meaning, and sometimes its opposite or a word of the same kind (cheap beside expensive). Nothing is added to the search until you tick it.".to_string(),
        ];
        if plain.len() > MAX_TERMS {
            notes.push(format!("Only the first {MAX_TERMS} words of the search were looked at."));
        }
        Ok(RelatedWords { query: spec.query.clone(), only_or, terms, passages: passages.len(), notes })
    }
}
