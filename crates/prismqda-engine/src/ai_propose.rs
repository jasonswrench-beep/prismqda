//! Codes proposed by several models from the same passages, through a prompt packet (decision 219, idea 9 of
//! `docs/planning/AI-AND-TEXT-IDEAS.md`). The packet holds passages of the documents (those no one has coded yet, by default) and, when the
//! person wants, the names of the codes they already have. A model is asked for a short list of codes the passages call for, each with a
//! name, a definition another person could apply, and a few quotations that show it. The same packet can be taken to several models, as
//! any packet can (decision 209), and their codes are laid side by side; codes of different models with the same name, read loosely, are
//! shown together.
//!
//! Every quotation is checked word for word against the passage it names; one that is not there is refused, and so is a code left with
//! none. Nothing is made on a model's word: the person reads each proposed code, may rename it and change its definition, chooses where it
//! goes in the codebook, and makes it. A code is made empty, with no codings; its quotations open at their places so the person can code
//! them by hand. Each code made is one entry in the history, which Undo takes back.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai::{answer_items, cut, find_quote, PacketLeftOut, Rejected, DEFAULT_PASSAGES, MAX_ANSWERS, MAX_PASSAGES};
use crate::ai_compare::answer_labels;
use crate::ai_summary::{KeptQuote, SummaryQuote, MIN_QUOTE_WORDS};
use crate::event;
use crate::ops::sha256_hex;
use crate::project::Project;
use crate::search::SearchFilter;
use crate::{Error, Result};

/// The most codes one answer may propose.
pub const MAX_PROPOSED_CODES: usize = 12;
/// Fewer passages than this give a model too little to propose codes from.
pub const MIN_PROPOSE_PASSAGES: usize = 5;
/// The most quotations kept for one proposed code.
const MAX_QUOTES: usize = 3;
/// The most names of existing codes a packet tells the model.
const MAX_TOLD_CODES: usize = 300;
const MAX_NAME_CHARS: usize = 80;
const MAX_DEFINITION_CHARS: usize = 600;
const TASK: &str = "propose_codes";

fn yes() -> bool {
    true
}

/// Which passages to send, and whether to tell the model the codes there are already.
#[derive(Debug, Clone, Deserialize)]
pub struct ProposeSpec {
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Leave out passages the person has already coded (the default).
    #[serde(default = "yes")]
    pub only_uncoded: bool,
    /// How many passages (at most 200; 40 by default).
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub skip: usize,
    /// Tell the model the names of the codes there are already, so it proposes others (the default).
    #[serde(default = "yes")]
    pub tell_codes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProposePacket {
    pub run_id: i64,
    /// Exactly the text to take to a chatbot.
    pub prompt: String,
    pub characters: usize,
    pub passages: usize,
    /// How many names of existing codes the packet tells.
    pub told_codes: usize,
    pub left_out: PacketLeftOut,
    /// Passages after these, for another packet.
    pub more_after: usize,
    pub next_skip: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProposeOutcome {
    pub run_id: i64,
    pub packet_id: i64,
    /// Codes the answer proposed.
    pub read: usize,
    /// Codes kept, with at least one quotation found.
    pub codes: usize,
    pub quotes: usize,
    pub rejected: Vec<Rejected>,
    pub answers: usize,
    pub same_as: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptCode {
    name: String,
    definition: String,
    quotes: Vec<KeptQuote>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProposedCode {
    /// Names the proposal for making it: the run of its answer and its place there.
    pub key: String,
    pub name: String,
    pub definition: String,
    pub quotes: Vec<SummaryQuote>,
    /// An active code of the codebook with this name, when there is one.
    pub existing: Option<i64>,
    /// The code made from it, while it is there.
    pub made: Option<i64>,
    /// Proposals of the other answers with the same name, read loosely, by their keys.
    pub alike: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProposeAnswer {
    pub run_id: i64,
    pub label: String,
    pub model: String,
    pub created_at: String,
    pub codes: Vec<ProposedCode>,
    pub refused: Vec<Rejected>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProposedCodes {
    pub packet_id: i64,
    pub passages: usize,
    pub told_codes: usize,
    pub built_at: String,
    pub answers: Vec<ProposeAnswer>,
    pub room: usize,
}

/// A proposed code the person makes, with the name, definition and place they settled on.
#[derive(Debug, Clone, Deserialize)]
pub struct ProposeChoice {
    pub run_id: i64,
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub definition: String,
    #[serde(default)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub color: Option<String>,
}

/// A name read loosely: lower case, each word in its stem, so "Cost of fares" and "costs of fare" are alike.
fn loose(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(crate::stem::stem)
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_prompt(passages: &[(String, String)], told: &[String]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "You are helping a researcher build the codebook of a qualitative study. Read the passages below and propose codes they call for: \
         at most {MAX_PROPOSED_CODES}, each about one thing, with a short name, a definition another person could apply, and up to \
         {MAX_QUOTES} quotations that show it. Propose a code only when a passage bears it out. Judge only what the passages are about; do \
         not judge the people in them.\n\n"
    ));
    if !told.is_empty() {
        out.push_str("CODES THE CODEBOOK HAS ALREADY\nDo not propose these again; propose codes for what they leave out.\n");
        for name in told {
            out.push_str(&format!("- {name}\n"));
        }
        out.push('\n');
    }
    out.push_str("PASSAGES\n");
    for (label, words) in passages {
        out.push_str(&format!("[{label}] \"{words}\"\n"));
    }
    out.push_str(&format!(
        "\nANSWER\nReply with only a JSON list of at most {MAX_PROPOSED_CODES} codes, in exactly this form:\n\
         [{{\"name\": \"a short name\", \"definition\": \"one or two sentences\", \"quotes\": [{{\"passage\": \"P1\", \"quote\": \"the exact words from the passage\"}}]}}]\n\
         Copy each quote from its passage word for word, at least {MIN_QUOTE_WORDS} words long; do not change, join, shorten with dots, or \
         correct the words. Name passages by their labels in brackets. Add nothing outside the list.\n"
    ));
    out
}

impl Project {
    /// Builds a packet that asks a model to propose codes from passages of the documents, and records the run. Nothing is sent.
    pub fn build_propose_packet(&mut self, spec: &ProposeSpec, coder_id: i64) -> Result<ProposePacket> {
        self.ensure_writable()?;
        self.refuse_if_offline("no prompt packet can be built for an AI service")?;
        if !self.ai_mode_is_on()? {
            return Err(Error::Invalid("AI is off in this project, so no packet can be built; it can be turned back on in Settings".to_string()));
        }
        let limit = spec.limit.unwrap_or(DEFAULT_PASSAGES).clamp(1, MAX_PASSAGES);
        let filter = SearchFilter { source_ids: spec.source_ids.clone(), case_id: spec.case_id, ..Default::default() };
        let (candidates, left_out) = self.packet_candidates(&filter, coder_id, spec.only_uncoded, false, crate::ai::MAX_PASSAGE_CHARS)?;
        let total = candidates.len();
        if spec.skip >= total && total > 0 {
            return Err(Error::Invalid(format!("there are only {total} passages to send, so there is nothing after the first {}", spec.skip)));
        }
        let chosen: Vec<_> = candidates.iter().skip(spec.skip).take(limit).collect();
        if chosen.len() < MIN_PROPOSE_PASSAGES {
            return Err(Error::Invalid(format!(
                "there are {} passages that may be sent, and proposing codes needs at least {MIN_PROPOSE_PASSAGES}; choose more documents, or include passages already coded",
                chosen.len()
            )));
        }
        let scrubber = self.export_scrubber()?;
        let scrub = |s: &str| scrubber.as_ref().map_or_else(|| s.to_string(), |x| x.scrub(s).into_owned());
        let told: Vec<String> = if spec.tell_codes {
            self.list_codes()?
                .into_iter()
                .filter(|c| c.status == "active" && c.kind == "code" && !c.do_not_share)
                .take(MAX_TOLD_CODES)
                .map(|c| scrub(&c.name))
                .collect()
        } else {
            Vec::new()
        };
        let shown: Vec<(String, String)> = chosen.iter().enumerate().map(|(i, c)| (format!("P{}", i + 1), scrub(&c.text))).collect();
        let prompt = build_prompt(&shown, &told);
        let units: Vec<Value> = chosen
            .iter()
            .zip(&shown)
            .map(|(c, (label, words))| json!({ "ref": label, "source_id": c.source_id, "unit_id": c.unit_id, "start": c.start, "end": c.end, "words": words }))
            .collect();
        let next_skip = spec.skip + chosen.len();
        let settings = json!({
            "task": TASK, "source_ids": spec.source_ids, "case_id": spec.case_id, "only_uncoded": spec.only_uncoded, "limit": limit, "skip": spec.skip,
            "tell_codes": spec.tell_codes, "told_codes": told.len(), "coder_id": coder_id, "names_replaced": scrubber.is_some(),
        });
        let hash = sha256_hex(prompt.as_bytes());
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO ai_run (route, model, settings_json, prompt, prompt_hash, units_sent_json, created_at)
             VALUES ('packet', '', ?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![settings.to_string(), prompt, hash, Value::Array(units).to_string()],
        )?;
        let run_id = tx.last_insert_rowid();
        event::insert(&tx, &self.actor, &self.session, "ai.packet", Some(("ai_run", run_id)), None, Some(&json!({ "task": TASK, "codes": told.len(), "passages": chosen.len(), "prompt_hash": hash })))?;
        tx.commit()?;
        Ok(ProposePacket {
            run_id,
            characters: prompt.chars().count(),
            prompt,
            passages: chosen.len(),
            told_codes: told.len(),
            left_out,
            more_after: total - next_skip.min(total),
            next_skip,
        })
    }

    /// The settings of a packet that asked for codes, and the passages it holds.
    fn propose_run(&self, run_id: i64) -> Result<(Value, Vec<Value>, String)> {
        let (route, settings, units, created): (String, String, String, String) = self
            .conn
            .query_row("SELECT route, settings_json, units_sent_json, created_at FROM ai_run WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?
            .ok_or(Error::NotFound { what: "AI run", id: run_id })?;
        let settings: Value = serde_json::from_str(&settings)?;
        if route != "packet" || settings["task"] != TASK {
            return Err(Error::Invalid("this is not a packet that asked for codes".to_string()));
        }
        let units: Value = serde_json::from_str(&units)?;
        Ok((settings, units.as_array().cloned().unwrap_or_default(), created))
    }

    /// Checks the codes pasted back for a packet and keeps those with a name of their own and a quotation found word for word. With
    /// `another`, a packet that already has an answer takes a further one. Nothing in the codebook changes.
    pub fn answer_propose_packet(&mut self, run_id: i64, model: &str, answer: &str, another: bool) -> Result<ProposeOutcome> {
        self.ensure_writable()?;
        let root = self.packet_root(run_id)?;
        let (_, units, _) = self.propose_run(root)?;
        let had = self.check_room(root, another)?;
        let model = model.trim();
        if model.is_empty() {
            return Err(Error::Invalid("say which model gave the answer (for example the chatbot's name and version); it is kept with the run".to_string()));
        }
        let model: String = model.chars().take(100).collect();
        let items = answer_items(answer)?;
        let sent: Vec<(String, String)> =
            units.iter().map(|u| (u["ref"].as_str().unwrap_or("").to_uppercase(), u["words"].as_str().unwrap_or("").to_string())).collect();
        let mut kept: Vec<KeptCode> = Vec::new();
        let mut names: HashSet<String> = HashSet::new();
        let mut rejected: Vec<Rejected> = Vec::new();
        let mut quotes_kept = 0;
        for (i, item) in items.iter().enumerate() {
            let number = i + 1;
            let refuse = |rejected: &mut Vec<Rejected>, passage: &str, code: &str, why: String| rejected.push(Rejected { number, passage: passage.to_string(), code: code.to_string(), why });
            if !item.is_object() {
                refuse(&mut rejected, "", "", "it is not an object with a name, a definition and quotes".to_string());
                continue;
            }
            let name = cut(item["name"].as_str().or_else(|| item["code"].as_str()).unwrap_or(""), MAX_NAME_CHARS);
            if name.is_empty() {
                refuse(&mut rejected, "", "", "a code has no name".to_string());
                continue;
            }
            if !names.insert(name.to_lowercase()) {
                refuse(&mut rejected, "", &name, "two codes of the answer have this name".to_string());
                continue;
            }
            if kept.len() >= MAX_PROPOSED_CODES {
                refuse(&mut rejected, "", &name, format!("the packet asked for at most {MAX_PROPOSED_CODES} codes"));
                continue;
            }
            let mut quotes: Vec<KeptQuote> = Vec::new();
            let mut seen: HashSet<(String, String)> = HashSet::new();
            for q in item["quotes"].as_array().into_iter().flatten() {
                let label = q["passage"].as_str().map(str::to_string).or_else(|| q["passage"].as_i64().map(|n| format!("P{n}"))).unwrap_or_default();
                let label = label.trim().trim_matches(|c| c == '[' || c == ']').trim().to_uppercase();
                let words = q["quote"].as_str().unwrap_or("").trim().trim_matches(|c: char| c == '"' || c == '\u{201C}' || c == '\u{201D}').trim();
                let Some((_, passage)) = sent.iter().find(|(l, _)| *l == label) else {
                    refuse(&mut rejected, &label, &name, if label.is_empty() { "a quote does not say which passage it is from".to_string() } else { format!("there is no passage {label} in the packet") });
                    continue;
                };
                if words.split_whitespace().count() < MIN_QUOTE_WORDS {
                    refuse(&mut rejected, &label, &name, format!("a quote of fewer than {MIN_QUOTE_WORDS} words shows nothing: \"{}\"", cut(words, 80)));
                    continue;
                }
                let Some((s, e)) = find_quote(passage, words) else {
                    refuse(&mut rejected, &label, &name, format!("these words are not in passage {label} word for word: \"{}\"", cut(words, 120)));
                    continue;
                };
                if quotes.len() >= MAX_QUOTES {
                    continue;
                }
                let found: String = passage.chars().skip(s).take(e - s).collect();
                if seen.insert((label.clone(), found.clone())) {
                    quotes.push(KeptQuote { item: label, quote: found });
                }
            }
            if quotes.is_empty() {
                refuse(&mut rejected, "", &name, "the code has no quote that was found in the passages, so it is not kept".to_string());
                continue;
            }
            quotes_kept += quotes.len();
            kept.push(KeptCode { name, definition: cut(item["definition"].as_str().unwrap_or(""), MAX_DEFINITION_CHARS), quotes });
        }
        let same_as = self.same_answer(root, answer)?;
        let run_id = self.run_for_answer(root, had == 0, &model, answer)?;
        let outcome = ProposeOutcome { run_id, packet_id: root, read: items.len(), codes: kept.len(), quotes: quotes_kept, rejected: rejected.clone(), answers: had + 1, same_as };
        let result = json!({ "task": TASK, "read": items.len(), "suggested": kept.len(), "rejected": rejected, "codes": kept });
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE ai_run SET model = ?1, raw_output = ?2, parsed_result_json = ?3 WHERE id = ?4", params![model, answer, result.to_string(), run_id])?;
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "ai.answer",
            Some(("ai_run", run_id)),
            None,
            Some(&json!({ "task": TASK, "model": model, "read": items.len(), "suggested": kept.len(), "rejected": rejected.len() })),
        )?;
        tx.commit()?;
        Ok(outcome)
    }

    /// The codes made from a packet and still there, by the key of the proposal each was made from.
    fn made_from_proposals(&self, root: i64) -> Result<HashMap<String, i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT json_extract(after_json, '$.key'), target_id FROM event
             WHERE action = 'code.add' AND json_extract(after_json, '$.ai_task') = ?2 AND json_extract(after_json, '$.ai_run') = ?1
               AND id NOT IN (SELECT CAST(json_extract(after_json, '$.undone_event') AS INTEGER) FROM event WHERE action = 'undo')",
        )?;
        let rows: Vec<(Option<String>, i64)> = stmt.query_map(params![root, TASK], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        let mut out = HashMap::new();
        for (key, id) in rows {
            let there: Option<String> = self.conn.query_row("SELECT status FROM code WHERE id = ?1", [id], |r| r.get(0)).optional()?;
            if let (Some(key), Some(_)) = (key, there) {
                out.insert(key, id);
            }
        }
        Ok(out)
    }

    /// Every answer to a packet that asked for codes, each proposed code with its quotations placed in the documents as they are now, and
    /// the proposals of other answers with the same name. Any run of the packet may be named.
    pub fn proposed_codes(&self, run_id: i64) -> Result<ProposedCodes> {
        let root = self.packet_root(run_id)?;
        let (settings, units, built_at) = self.propose_run(root)?;
        let made = self.made_from_proposals(root)?;
        let existing: HashMap<String, i64> =
            self.list_codes()?.into_iter().filter(|c| c.status == "active").map(|c| (c.name.trim().to_lowercase(), c.id)).collect();
        let mut models = Vec::new();
        let mut answers: Vec<ProposeAnswer> = Vec::new();
        for id in self.packet_answers(root)? {
            let (model, parsed, created_at): (String, String, String) =
                self.conn.query_row("SELECT model, parsed_result_json, created_at FROM ai_run WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            let parsed: Value = serde_json::from_str(&parsed).unwrap_or(Value::Null);
            let kept: Vec<KeptCode> = serde_json::from_value(parsed["codes"].clone()).unwrap_or_default();
            let refused: Vec<Rejected> = serde_json::from_value(parsed["rejected"].clone()).unwrap_or_default();
            let mut codes = Vec::with_capacity(kept.len());
            for (i, k) in kept.into_iter().enumerate() {
                let key = format!("{id}.{}", i + 1);
                let mut quotes = Vec::new();
                for q in &k.quotes {
                    if let Some(u) = units.iter().find(|u| u["ref"].as_str().is_some_and(|r| r.eq_ignore_ascii_case(&q.item))) {
                        quotes.push(self.place_quote(q, u)?);
                    }
                }
                codes.push(ProposedCode {
                    made: made.get(&key).copied(),
                    existing: existing.get(&k.name.trim().to_lowercase()).copied(),
                    key,
                    name: k.name,
                    definition: k.definition,
                    quotes,
                    alike: Vec::new(),
                });
            }
            models.push(model.clone());
            answers.push(ProposeAnswer { run_id: id, label: String::new(), model, created_at, codes, refused });
        }
        for (a, label) in answers.iter_mut().zip(answer_labels(&models)) {
            a.label = label;
        }
        // Proposals of different answers whose names read alike.
        let by_name: Vec<(usize, String, String)> = answers.iter().enumerate().flat_map(|(n, a)| a.codes.iter().map(move |c| (n, loose(&c.name), c.key.clone()))).collect();
        for a in answers.iter_mut().enumerate() {
            let (n, a) = a;
            for c in &mut a.codes {
                let me = loose(&c.name);
                c.alike = by_name.iter().filter(|(m, l, _)| *m != n && *l == me).map(|(_, _, k)| k.clone()).collect();
            }
        }
        Ok(ProposedCodes {
            packet_id: root,
            passages: units.len(),
            told_codes: settings["told_codes"].as_u64().unwrap_or(0) as usize,
            built_at,
            room: MAX_ANSWERS.saturating_sub(answers.len()),
            answers,
        })
    }

    /// Makes one proposed code, with the name, definition and place the person settled on. It is made with no codings. One Undo takes
    /// it back.
    pub fn make_proposed_code(&mut self, choice: &ProposeChoice) -> Result<i64> {
        self.ensure_writable()?;
        let check = self.proposed_codes(choice.run_id)?;
        let root = check.packet_id;
        let proposed = check
            .answers
            .iter()
            .flat_map(|a| &a.codes)
            .find(|c| c.key == choice.key)
            .ok_or_else(|| Error::Invalid(format!("there is no proposed code {} in the answers to this packet", choice.key)))?;
        if proposed.made.is_some() {
            return Err(Error::Invalid(format!("{} was already made from this proposal", proposed.name)));
        }
        let name = choice.name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("a code needs a name".to_string()));
        }
        let name: String = name.chars().take(200).collect();
        if let Some(parent) = choice.parent_id {
            let status: Option<String> = self.conn.query_row("SELECT status FROM code WHERE id = ?1", [parent], |r| r.get(0)).optional()?;
            match status.as_deref() {
                None => return Err(Error::NotFound { what: "parent code", id: parent }),
                Some("active") => {}
                Some(other) => return Err(Error::Invalid(format!("the code to put it under is {other}"))),
            }
        }
        let clash: Option<i64> = self
            .conn
            .query_row("SELECT id FROM code WHERE status = 'active' AND parent_id IS ?1 AND lower(name) = lower(?2)", params![choice.parent_id, name], |r| r.get(0))
            .optional()?;
        if clash.is_some() {
            return Err(Error::Invalid(format!("there is already a code named '{name}' at this place in the codebook")));
        }
        let definition = cut(&choice.definition, 4000);
        let tx = self.conn.transaction()?;
        let id = crate::ids::next_id(&tx, crate::ids::Kind::Code)?;
        tx.execute(
            "INSERT INTO code (id, name, parent_id, kind, color, definition, inclusion_criteria, exclusion_criteria, exclusive_group, rated, rating_label, rating_low, rating_high, created_at)
             VALUES (?1, ?2, ?3, 'code', COALESCE(?4, '#808080'), ?5, '', '', '', 0, '', '', '', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![id, name, choice.parent_id, choice.color, definition],
        )?;
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "code.add",
            Some(("code", id)),
            None,
            Some(&json!({ "name": name, "parent_id": choice.parent_id, "kind": "code", "definition": definition, "ai_task": TASK, "ai_run": root, "key": choice.key })),
        )?;
        tx.commit()?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::loose;

    #[test]
    fn names_that_differ_only_in_case_and_word_endings_read_alike() {
        assert_eq!(loose("Cost of fares"), loose("costs of fare"));
        assert_ne!(loose("Cost of fares"), loose("Cost of parking"));
    }
}
