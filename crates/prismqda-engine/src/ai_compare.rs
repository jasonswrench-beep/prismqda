//! Several models' answers to one packet, side by side (decision 209). The same packet is taken to more than one model (or to one model more
//! than once), each answer is checked and kept as a run of its own, and this module lays them beside each other: for each passage and
//! code, which answers suggested it, in which words, and why.
//!
//! Two models seldom quote exactly the same words, so agreement is counted on the code and the passage and not on the words quoted. It
//! is told as plain counts (both, only the one, only the other). Agreement between models is not evidence that a coding is right, and
//! nothing is accepted because models agree: the person decides each row once, and one undo takes that decision back.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::ai::{answer_items, cut, KeptSuggestion, Rejected, MAX_ANSWERS};
use crate::project::Project;
use crate::proposal::DecisionOutcome;
use crate::{Error, Result};

/// One answer to the packet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedAnswer {
    pub run_id: i64,
    /// The model as the person named it; a name given twice is numbered.
    pub label: String,
    pub created_at: String,
    /// How many suggestions the answer held, and how many the check refused.
    pub read: usize,
    pub checker_rejected: usize,
    /// How many different codings (a code on a passage) it suggested that passed the check.
    pub suggested: usize,
    /// Of the rows decided so far: those it suggested that the person kept, those it suggested that the person turned down, and those
    /// the person kept that it did not suggest.
    pub kept: usize,
    pub turned_down: usize,
    pub missed: usize,
}

/// How two answers compare, over every code on every passage that either suggested.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedPair {
    pub a: i64,
    pub b: i64,
    pub both: usize,
    pub only_a: usize,
    pub only_b: usize,
}

/// What one answer said for a row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedVoice {
    pub run_id: i64,
    /// The words it quoted; empty when it meant the whole passage.
    pub quote: String,
    pub reason: String,
    pub proposal_id: Option<i64>,
    /// True while its wording waits in the review queue, so that it can be accepted.
    pub waiting: bool,
}

/// One code on one passage, with every answer that suggested it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedRow {
    pub passage: String,
    /// The passage as the packet showed it.
    pub text: String,
    pub code_id: i64,
    pub code_name: String,
    /// `pending`, `accepted`, `rejected`, `coded` (the coder already had it), or `withdrawn` (its suggestions were taken back).
    pub status: String,
    pub voices: Vec<ComparedVoice>,
    /// Where it is in the document (source, start, end), when that is still known.
    pub place: Option<(i64, i64, i64)>,
    pub source_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AiComparison {
    /// The run of the packet.
    pub packet_id: i64,
    pub passages: usize,
    pub codes: usize,
    pub answers: Vec<ComparedAnswer>,
    pub pairs: Vec<ComparedPair>,
    pub rows: Vec<ComparedRow>,
    /// How many more answers the packet can take.
    pub room: usize,
}

/// Names for the answers of one packet: a model named twice is numbered in the order its answers came.
pub(crate) fn answer_labels(models: &[String]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let total = |m: &str| models.iter().filter(|x| x.to_lowercase() == m.to_lowercase()).count();
    models
        .iter()
        .map(|m| {
            let n = seen.entry(m.to_lowercase()).or_insert(0);
            *n += 1;
            if total(m) > 1 {
                format!("{m} ({n})")
            } else {
                m.clone()
            }
        })
        .collect()
}

/// The passages of a packet as its text shows them, by label. Each is one line of the packet, so it can be read back from there, and it
/// stays what the model saw when the document is edited later.
fn passages_of(prompt: &str) -> HashMap<String, String> {
    let body = prompt.split_once("\nPASSAGES\n").map_or("", |(_, rest)| rest);
    let body = body.rsplit_once("\nANSWER\n").map_or(body, |(rest, _)| rest);
    body.lines()
        .filter_map(|line| {
            let (label, text) = line.strip_prefix('[')?.split_once("] ")?;
            Some((label.to_string(), text.to_string()))
        })
        .collect()
}

struct Answer {
    run_id: i64,
    model: String,
    created_at: String,
    read: usize,
    refused: usize,
    suggestions: Vec<KeptSuggestion>,
}

/// A suggestion in the queue: how it stands, and where it is (source, start, end).
type Queued = (String, Option<i64>, Option<i64>, Option<i64>);

impl Project {
    /// The answers to one packet, side by side. Any of its runs may be named.
    pub fn ai_comparison(&self, run_id: i64) -> Result<AiComparison> {
        let packet_id = self.packet_root(run_id)?;
        let (route, settings, prompt, units): (String, String, String, String) = self
            .conn
            .query_row("SELECT route, settings_json, prompt, units_sent_json FROM ai_run WHERE id = ?1", [packet_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        let settings: Value = serde_json::from_str(&settings)?;
        if route != "packet" || settings["task"].as_str().unwrap_or("code_with_codebook") != "code_with_codebook" {
            return Err(Error::Invalid("only the answers to a packet that asked for codings can be compared here".to_string()));
        }
        let units: Value = serde_json::from_str(&units)?;
        let mut answers: Vec<Answer> = Vec::new();
        for id in self.packet_answers(packet_id)? {
            answers.push(self.answer_of_run(id)?);
        }
        let labels = answer_labels(&answers.iter().map(|a| a.model.clone()).collect::<Vec<_>>());
        let names: HashMap<i64, String> = self.list_codes()?.into_iter().map(|c| (c.id, c.name)).collect();
        let texts = passages_of(&prompt);
        let order: HashMap<String, usize> = units.as_array().into_iter().flatten().enumerate().filter_map(|(i, u)| Some((u["ref"].as_str()?.to_uppercase(), i))).collect();

        let mut rows: Vec<ComparedRow> = Vec::new();
        let mut states: Vec<Vec<String>> = Vec::new();
        let mut at: HashMap<(String, i64), usize> = HashMap::new();
        for a in &answers {
            for s in &a.suggestions {
                let i = *at.entry((s.passage.clone(), s.code_id)).or_insert_with(|| {
                    rows.push(ComparedRow {
                        passage: s.passage.clone(),
                        text: texts.get(&s.passage).cloned().unwrap_or_default(),
                        code_id: s.code_id,
                        code_name: names.get(&s.code_id).cloned().unwrap_or_else(|| format!("code {}", s.code_id)),
                        status: String::new(),
                        voices: Vec::new(),
                        place: None,
                        source_name: String::new(),
                    });
                    states.push(Vec::new());
                    rows.len() - 1
                });
                let found: Option<Queued> = match s.proposal_id {
                    Some(p) => self
                        .conn
                        .query_row(
                            "SELECT status, json_extract(payload_json, '$.source_id'), json_extract(payload_json, '$.start'), json_extract(payload_json, '$.end') FROM proposal WHERE id = ?1",
                            [p],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                        )
                        .optional()?,
                    None => None,
                };
                let state = match (&found, s.proposal_id) {
                    (Some((status, ..)), _) => status.clone(),
                    (None, None) => "coded".to_string(),
                    (None, Some(_)) => "withdrawn".to_string(),
                };
                if let (None, Some((_, Some(source), Some(start), Some(end)))) = (rows[i].place, &found) {
                    rows[i].place = Some((*source, *start, *end));
                }
                rows[i].voices.push(ComparedVoice { run_id: a.run_id, quote: s.quote.clone(), reason: s.reason.clone(), proposal_id: s.proposal_id, waiting: state == "pending" });
                states[i].push(state);
            }
        }
        for (row, states) in rows.iter_mut().zip(&states) {
            // What the person decided comes first: one accepted wording settles the row even if another still waits in the queue.
            row.status = ["accepted", "pending", "coded", "rejected"].iter().find(|s| states.iter().any(|x| x == *s)).unwrap_or(&"withdrawn").to_string();
            if row.place.is_none() {
                row.place = self.sent_place(&units, &row.passage)?;
            }
            if let Some((source, ..)) = row.place {
                row.source_name = self.conn.query_row("SELECT name FROM source WHERE id = ?1", [source], |r| r.get(0)).optional()?.unwrap_or_default();
            }
        }
        // In the order of the packet, and then of the codes' names.
        rows.sort_by_cached_key(|r| (order.get(&r.passage).copied().unwrap_or(usize::MAX), r.code_name.to_lowercase(), r.code_id));

        let sets: Vec<HashSet<(&str, i64)>> = answers.iter().map(|a| a.suggestions.iter().map(|s| (s.passage.as_str(), s.code_id)).collect()).collect();
        let mut pairs = Vec::new();
        for i in 0..answers.len() {
            for j in i + 1..answers.len() {
                let both = sets[i].intersection(&sets[j]).count();
                pairs.push(ComparedPair { a: answers[i].run_id, b: answers[j].run_id, both, only_a: sets[i].len() - both, only_b: sets[j].len() - both });
            }
        }
        let told = answers
            .iter()
            .zip(labels)
            .zip(&sets)
            .map(|((a, label), set)| {
                let (mut kept, mut turned_down, mut missed) = (0, 0, 0);
                for r in &rows {
                    let said = set.contains(&(r.passage.as_str(), r.code_id));
                    match r.status.as_str() {
                        "accepted" | "coded" if said => kept += 1,
                        "accepted" | "coded" => missed += 1,
                        "rejected" if said => turned_down += 1,
                        _ => {}
                    }
                }
                ComparedAnswer { run_id: a.run_id, label, created_at: a.created_at.clone(), read: a.read, checker_rejected: a.refused, suggested: set.len(), kept, turned_down, missed }
            })
            .collect();
        Ok(AiComparison {
            packet_id,
            passages: units.as_array().map_or(0, Vec::len),
            codes: settings["code_ids"].as_array().map_or(0, Vec::len),
            room: MAX_ANSWERS.saturating_sub(answers.len()),
            answers: told,
            pairs,
            rows,
        })
    }

    /// Decides one row: accepts it in the wording of one answer (`accept` names that answer's run) and sets the other wordings aside, or
    /// turns down what still waits of the row when `accept` is none. One undo takes it back.
    pub fn decide_compared(&mut self, run_id: i64, passage: &str, code_id: i64, accept: Option<i64>) -> Result<DecisionOutcome> {
        let all = self.ai_comparison(run_id)?;
        let row = all
            .rows
            .iter()
            .find(|r| r.passage.eq_ignore_ascii_case(passage) && r.code_id == code_id)
            .ok_or_else(|| Error::Invalid(format!("no answer to this packet suggested that code for passage {passage}")))?;
        // Two answers that quoted the same words share one suggestion in the queue.
        let mut waiting: Vec<i64> = row.voices.iter().filter(|v| v.waiting).filter_map(|v| v.proposal_id).collect();
        waiting.sort_unstable();
        waiting.dedup();
        if waiting.is_empty() {
            return Err(Error::Invalid("this suggestion has already been decided".to_string()));
        }
        let Some(of) = accept else {
            return self.decide_proposals(&waiting, false);
        };
        let chosen = row
            .voices
            .iter()
            .find(|v| v.run_id == of && v.waiting)
            .and_then(|v| v.proposal_id)
            .ok_or_else(|| Error::Invalid("that answer has no wording of this suggestion that still waits".to_string()))?;
        waiting.retain(|id| *id != chosen);
        self.decide_in_favour(chosen, &waiting)
    }

    /// Where a passage of a packet is now: its unit when it has one (a unit moves with the text), or the place it was sent from.
    fn sent_place(&self, units: &Value, passage: &str) -> Result<Option<(i64, i64, i64)>> {
        let Some(u) = units.as_array().into_iter().flatten().find(|u| u["ref"].as_str().is_some_and(|r| r.eq_ignore_ascii_case(passage))) else {
            return Ok(None);
        };
        if let Some(unit) = u["unit_id"].as_i64() {
            return Ok(self.conn.query_row("SELECT source_id, start_offset, end_offset FROM unit WHERE id = ?1", [unit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?);
        }
        let (Some(source), Some(start), Some(end)) = (u["source_id"].as_i64(), u["start"].as_i64(), u["end"].as_i64()) else {
            return Ok(None);
        };
        let fits: Option<i64> = self.conn.query_row("SELECT 1 FROM source WHERE id = ?1 AND char_count >= ?2", params![source, end], |r| r.get(0)).optional()?;
        Ok(fits.map(|_| (source, start, end)))
    }

    fn answer_of_run(&self, run_id: i64) -> Result<Answer> {
        let (model, created_at, raw, settings, parsed): (String, String, String, String, String) = self
            .conn
            .query_row("SELECT model, created_at, raw_output, settings_json, parsed_result_json FROM ai_run WHERE id = ?1", [run_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
        let parsed: Value = serde_json::from_str(&parsed).unwrap_or(Value::Null);
        let refused: Vec<Rejected> = serde_json::from_value(parsed["rejected"].clone()).unwrap_or_default();
        let suggestions = match serde_json::from_value::<Vec<KeptSuggestion>>(parsed["suggestions"].clone()) {
            Ok(s) => s,
            Err(_) => self.suggestions_of_older_run(run_id, &raw, &settings, &refused)?,
        };
        Ok(Answer { run_id, model, created_at, read: parsed["read"].as_u64().unwrap_or(0) as usize, refused: refused.len(), suggestions })
    }

    /// The suggestions of an answer pasted before runs kept them one by one (1.1 and earlier): read again from the answer as it was pasted,
    /// without what the check refused, and tied to the queue by the code and the reason each was given.
    fn suggestions_of_older_run(&self, run_id: i64, raw: &str, settings: &str, refused: &[Rejected]) -> Result<Vec<KeptSuggestion>> {
        let settings: Value = serde_json::from_str(settings)?;
        let refused: HashSet<usize> = refused.iter().map(|r| r.number).collect();
        let mut by_name: HashMap<String, i64> = HashMap::new();
        for id in settings["code_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64) {
            if let Ok(c) = self.get_code(id) {
                by_name.insert(c.name.trim().to_lowercase(), id);
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, CAST(json_extract(payload_json, '$.code_id') AS INTEGER), COALESCE(json_extract(payload_json, '$.rationale'), '') FROM proposal WHERE ai_run_id = ?1 ORDER BY id",
        )?;
        let mut made: Vec<(i64, i64, String)> = stmt.query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        let mut out = Vec::new();
        for (i, item) in answer_items(raw).unwrap_or_default().iter().enumerate() {
            if refused.contains(&(i + 1)) {
                continue;
            }
            let passage = item["passage"].as_str().unwrap_or("").trim().trim_matches(|c| c == '[' || c == ']').trim().to_uppercase();
            let Some(code_id) = by_name.get(&item["code"].as_str().unwrap_or("").trim().to_lowercase()).copied() else {
                continue;
            };
            let reason = cut(item["reason"].as_str().unwrap_or(""), 300);
            let proposal_id = made.iter().position(|(_, c, why)| *c == code_id && (reason.is_empty() || why.ends_with(&reason))).map(|at| made.remove(at).0);
            out.push(KeptSuggestion { passage, code_id, quote: item["quote"].as_str().unwrap_or("").trim().to_string(), reason, proposal_id });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_named_twice_is_numbered_and_others_are_not() {
        let names: Vec<String> = ["Bot", "Other", "bot"].iter().map(|s| s.to_string()).collect();
        assert_eq!(answer_labels(&names), ["Bot (1)", "Other", "bot (2)"]);
    }

    #[test]
    fn passages_are_read_back_from_the_packet() {
        let p = passages_of("intro\n\nCODEBOOK\n- A\n\nPASSAGES\n[P1] One [sic] thing.\n[P2] ANSWER me.\n\nANSWER\nReply\n[P3] no.\n");
        assert_eq!(p.len(), 2);
        assert_eq!(p["P1"], "One [sic] thing.");
        assert_eq!(p["P2"], "ANSWER me.");
    }
}
