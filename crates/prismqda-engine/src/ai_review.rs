//! A second look at codings the person already made, through a prompt packet (decision 210). The packet holds the codebook and some coded
//! passages, each with the code it was given, and asks a model to call each one a match, a mismatch, or questionable against what the
//! codebook says. The answer is checked, kept with the run, and shown beside the codings, the doubtful ones first.
//!
//! A judgment never changes a coding. The person looks again and keeps the coding, changes its code, or removes it, in the ordinary way.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai::{answer_items, cut, describe_codes, PacketCode, Rejected, MAX_ANSWERS, MAX_PASSAGES};
use crate::ai_compare::answer_labels;
use crate::event;
use crate::ops::sha256_hex;
use crate::project::Project;
use crate::search::{CharCounter, SearchFilter};
use crate::{Error, Result};

const DEFAULT_CODINGS: usize = 40;
const MAX_CHARS: usize = 1500;
const MAX_REASON_CHARS: usize = 300;
const TASK: &str = "review_codings";

/// Which codings to ask about.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReviewSpec {
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Codings with these codes; empty means every active code that may be sent.
    #[serde(default)]
    pub code_ids: Vec<i64>,
    /// How many codings (at most 200; 40 by default).
    #[serde(default)]
    pub limit: Option<usize>,
    /// How many codings to pass over first, to go on from an earlier packet.
    #[serde(default)]
    pub skip: usize,
    /// Whose codings; the person using the project by default.
    #[serde(default)]
    pub coder_id: Option<i64>,
}

/// What was kept out of a review packet, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ReviewLeftOut {
    /// Documents marked do not share that hold codings asked for.
    pub documents_not_shared: usize,
    /// Codings on words marked do not share.
    pub codings_not_shared: usize,
    pub too_long: usize,
    pub pictures: usize,
    /// Codes that may not be sent.
    pub codes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewPacket {
    pub run_id: i64,
    /// Exactly the text to take to a chatbot.
    pub prompt: String,
    pub codings: usize,
    pub characters: usize,
    pub codes: Vec<PacketCode>,
    pub left_out: ReviewLeftOut,
    pub more_after: usize,
    pub next_skip: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewOutcome {
    pub run_id: i64,
    pub packet_id: i64,
    pub read: usize,
    pub matches: usize,
    pub mismatches: usize,
    pub questionable: usize,
    pub rejected: Vec<Rejected>,
    /// Codings the answer said nothing about.
    pub not_judged: usize,
    /// How many answers the packet now has.
    pub answers: usize,
    /// Another model whose answer to this packet is word for word the same.
    pub same_as: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Judgment {
    item: String,
    judgment: String,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewAnswer {
    pub run_id: i64,
    pub label: String,
    pub matches: usize,
    pub mismatches: usize,
    pub questionable: usize,
    pub not_judged: usize,
    pub checker_rejected: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewVoice {
    pub run_id: i64,
    /// `match`, `mismatch`, or `questionable`.
    pub judgment: String,
    pub reason: String,
}

/// One coding that was looked at again.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewItem {
    pub item: String,
    pub coding_id: i64,
    /// The code it had when the packet was built.
    pub code_id: i64,
    pub code_name: String,
    /// The code it has now, when that is another.
    pub now_code: Option<String>,
    /// `open`, `kept` (the person looked and kept it), `changed` (it has another code now), or `removed`.
    pub state: String,
    pub source_id: i64,
    pub source_name: String,
    pub start: i64,
    pub end: i64,
    /// The coded words as they are now, or as they were sent when the coding is gone.
    pub text: String,
    pub voices: Vec<ReviewVoice>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodingReview {
    /// The run of the packet.
    pub packet_id: i64,
    pub coder_id: i64,
    pub coder_name: String,
    pub answers: Vec<ReviewAnswer>,
    pub items: Vec<ReviewItem>,
    /// How many more answers the packet can take.
    pub room: usize,
}

struct Coded {
    id: i64,
    source_id: i64,
    unit_id: Option<i64>,
    start: i64,
    end: i64,
    code_id: i64,
    created_at: String,
    words: String,
    /// The passage round the coded words, when they are only part of one.
    passage: Option<String>,
}

/// One coding as the packet tells it.
struct Told {
    label: String,
    code: String,
    words: String,
    passage: Option<String>,
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn build_prompt(codes: &[(String, String)], items: &[Told]) -> String {
    let mut out = String::new();
    out.push_str(
        "You are helping a researcher check their own qualitative coding. Below are a codebook and some passages the researcher has coded. For each item, \
         compare the coded words with what the codebook says the code means, and judge whether the code fits. Judge only the code that was given; do not \
         suggest other codes. Say \"match\" when the words fit the code's description, \"mismatch\" when they do not, and \"questionable\" when it could be \
         argued either way or the description is too thin to tell. Do not assume that the coding is right, or that it is wrong.\n\n",
    );
    out.push_str("CODEBOOK\n");
    for (name, description) in codes {
        if description.is_empty() {
            out.push_str(&format!("- {name} (no description was written)\n"));
        } else {
            out.push_str(&format!("- {name}: {description}\n"));
        }
    }
    out.push_str("\nCODED PASSAGES\n");
    for t in items {
        out.push_str(&format!("[{}] Code: {}\n  Coded words: {}\n", t.label, t.code, t.words));
        if let Some(p) = &t.passage {
            out.push_str(&format!("  The passage they are in: {p}\n"));
        }
    }
    out.push_str(
        "\nANSWER\nReply with only a JSON list, one object for every item, in exactly this form:\n\
         [{\"item\": \"C1\", \"judgment\": \"match\", \"reason\": \"one short sentence\"}]\n\
         The judgment is one of \"match\", \"mismatch\", or \"questionable\". Judge every item once. Add nothing outside the list.\n",
    );
    out
}

impl Project {
    /// The codings that could go in a review packet, in document order, and what was kept out.
    fn review_candidates(&self, filter: &SearchFilter, coder_id: i64, codes: &HashSet<i64>) -> Result<(Vec<Coded>, ReviewLeftOut)> {
        type Row = (i64, i64, i64, i64, Option<i64>, String);
        let mut out = Vec::new();
        let mut left = ReviewLeftOut::default();
        for (source_id, _) in self.scoped_sources(filter)? {
            let mut stmt = self.conn.prepare(
                "SELECT id, start_offset, end_offset, code_id, unit_id, created_at FROM coding
                 WHERE source_id = ?1 AND coder_id = ?2 AND layer = 'coder' ORDER BY start_offset, end_offset, id",
            )?;
            let mut rows: Vec<Row> =
                stmt.query_map(params![source_id, coder_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect::<std::result::Result<_, _>>()?;
            rows.retain(|r| codes.contains(&r.3));
            if rows.is_empty() {
                continue;
            }
            let (closed, text): (i64, String) = self.conn.query_row("SELECT do_not_share, text FROM source WHERE id = ?1", [source_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            if closed != 0 {
                left.documents_not_shared += 1;
                continue;
            }
            if self.get_image(source_id)?.is_some() {
                left.pictures += 1;
                continue;
            }
            let mut stmt = self.conn.prepare("SELECT start_offset, end_offset FROM unit WHERE source_id = ?1 AND do_not_share = 1")?;
            let closed: Vec<(i64, i64)> = stmt.query_map([source_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
            let scopes = self.scopes_of(source_id, &text)?;
            let mut counter = CharCounter::new(&text);
            for (id, start, end, code_id, unit_id, created_at) in rows {
                if closed.iter().any(|(a, b)| *a < end && *b > start) {
                    left.codings_not_shared += 1;
                    continue;
                }
                let (b0, b1) = (counter.byte_of(start), counter.byte_of(end));
                let words = one_line(text.get(b0..b1).unwrap_or(""));
                if words.is_empty() {
                    continue;
                }
                if words.chars().count() > MAX_CHARS {
                    left.too_long += 1;
                    continue;
                }
                // Units do not overlap, so a passage that holds the whole coding is not one marked do not share: that was refused above.
                let passage = scopes
                    .iter()
                    .find(|(_, a, b)| *a <= b0 && *b >= b1)
                    .map(|(_, a, b)| one_line(&text[*a..*b]))
                    .filter(|p| *p != words && p.chars().count() <= MAX_CHARS);
                out.push(Coded { id, source_id, unit_id, start, end, code_id, created_at, words, passage });
            }
        }
        Ok((out, left))
    }

    /// Builds a packet that asks a model for a second look at codings the person made, and records the run. Nothing is sent.
    pub fn build_review_packet(&mut self, spec: &ReviewSpec, coder_id: i64) -> Result<ReviewPacket> {
        self.ensure_writable()?;
        self.refuse_if_offline("no prompt packet can be built for an AI service")?;
        if !self.ai_mode_is_on()? {
            return Err(Error::Invalid("AI is off in this project, so no packet can be built; it can be turned back on in Settings".to_string()));
        }
        let limit = spec.limit.unwrap_or(DEFAULT_CODINGS).clamp(1, MAX_PASSAGES);
        let scrubber = self.export_scrubber()?;
        let scrub = |s: &str| scrubber.as_ref().map_or_else(|| s.to_string(), |x| x.scrub(s).into_owned());
        let filter = SearchFilter { source_ids: spec.source_ids.clone(), case_id: spec.case_id, ..Default::default() };
        let all = self.list_codes()?;
        if let Some(id) = spec.code_ids.iter().find(|id| !all.iter().any(|c| c.id == **id)) {
            return Err(Error::NotFound { what: "code", id: *id });
        }
        let wanted: Vec<&crate::codebook::CodeRow> = all.iter().filter(|c| c.status == "active" && (spec.code_ids.is_empty() || spec.code_ids.contains(&c.id))).collect();
        let (sendable, described, codes_left_out) = describe_codes(&wanted, scrubber.as_ref());
        if sendable.is_empty() {
            return Err(Error::Invalid("there is no code that can be sent: every code chosen is marked do not share or not suggestible".to_string()));
        }
        let (candidates, mut left) = self.review_candidates(&filter, coder_id, &sendable.iter().map(|c| c.id).collect())?;
        left.codes = codes_left_out;
        let total = candidates.len();
        if total == 0 {
            return Err(Error::Invalid("there is no coding to send: none was found with these choices, or they are marked do not share or too long".to_string()));
        }
        if spec.skip >= total {
            return Err(Error::Invalid(format!("there are only {total} codings to send, so there is nothing after the first {}", spec.skip)));
        }
        let chosen: Vec<&Coded> = candidates.iter().skip(spec.skip).take(limit).collect();
        // Only the codes these codings use are described: the model judges nothing else.
        let used: HashSet<i64> = chosen.iter().map(|c| c.code_id).collect();
        let (codes, described): (Vec<PacketCode>, Vec<(String, String)>) = sendable.into_iter().zip(described).filter(|(c, _)| used.contains(&c.id)).unzip();
        let said: HashMap<i64, &str> = codes.iter().zip(&described).map(|(c, (name, _))| (c.id, name.as_str())).collect();
        let items: Vec<Told> = chosen
            .iter()
            .enumerate()
            .map(|(i, c)| Told { label: format!("C{}", i + 1), code: said[&c.code_id].to_string(), words: scrub(&c.words), passage: c.passage.as_deref().map(scrub) })
            .collect();
        let prompt = build_prompt(&described, &items);
        let sent: Vec<Value> = chosen
            .iter()
            .zip(&items)
            .map(|(c, t)| {
                json!({
                    "ref": t.label, "coding_id": c.id, "source_id": c.source_id, "unit_id": c.unit_id, "start": c.start, "end": c.end,
                    "code_id": c.code_id, "created_at": c.created_at, "sent": t.words,
                })
            })
            .collect();
        let settings = json!({
            "task": TASK, "coder_id": coder_id, "code_ids": codes.iter().map(|c| c.id).collect::<Vec<_>>(),
            "limit": limit, "skip": spec.skip, "names_replaced": scrubber.is_some(),
        });
        let hash = sha256_hex(prompt.as_bytes());
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO ai_run (route, model, settings_json, prompt, prompt_hash, units_sent_json, created_at)
             VALUES ('packet', '', ?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![settings.to_string(), prompt, hash, Value::Array(sent).to_string()],
        )?;
        let run_id = tx.last_insert_rowid();
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "ai.packet",
            Some(("ai_run", run_id)),
            None,
            Some(&json!({ "task": TASK, "passages": chosen.len(), "codes": codes.len(), "prompt_hash": hash })),
        )?;
        tx.commit()?;
        Ok(ReviewPacket {
            run_id,
            characters: prompt.chars().count(),
            prompt,
            codings: chosen.len(),
            codes,
            left_out: left,
            more_after: total - (spec.skip + chosen.len()),
            next_skip: spec.skip + chosen.len(),
        })
    }

    /// The settings of a review packet and the codings it holds.
    fn review_run(&self, run_id: i64) -> Result<(Value, Value)> {
        let (route, settings, units): (String, String, String) = self
            .conn
            .query_row("SELECT route, settings_json, units_sent_json FROM ai_run WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?
            .ok_or(Error::NotFound { what: "AI run", id: run_id })?;
        let settings: Value = serde_json::from_str(&settings)?;
        if route != "packet" || settings["task"] != TASK {
            return Err(Error::Invalid("this is not a packet that asked for a second look at codings".to_string()));
        }
        Ok((settings, serde_json::from_str(&units)?))
    }

    /// Checks the answer pasted back for a review packet and keeps the judgments that pass. With `another`, a packet that already has an
    /// answer takes a further one. No coding is changed.
    pub fn answer_review_packet(&mut self, run_id: i64, model: &str, answer: &str, another: bool) -> Result<ReviewOutcome> {
        self.ensure_writable()?;
        let root = self.packet_root(run_id)?;
        let (_, units) = self.review_run(root)?;
        let had = self.check_room(root, another)?;
        let model = model.trim();
        if model.is_empty() {
            return Err(Error::Invalid("say which model gave the answer (for example the chatbot's name and version); it is kept with the run".to_string()));
        }
        let model: String = model.chars().take(100).collect();
        let items = answer_items(answer)?;
        let sent: HashSet<String> = units.as_array().into_iter().flatten().filter_map(|u| u["ref"].as_str().map(str::to_string)).collect();
        let mut judged: Vec<Judgment> = Vec::new();
        let mut rejected: Vec<Rejected> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (i, item) in items.iter().enumerate() {
            let label = item["item"].as_str().unwrap_or("").trim().trim_matches(|c| c == '[' || c == ']').trim().to_uppercase();
            let judgment = item["judgment"].as_str().unwrap_or("").trim().to_lowercase();
            let mut refuse = |why: String| rejected.push(Rejected { number: i + 1, passage: label.clone(), code: String::new(), why });
            if label.is_empty() {
                refuse("it is not an object with an item and a judgment".to_string());
            } else if !sent.contains(&label) {
                refuse(format!("there is no item {label} in the packet"));
            } else if !["match", "mismatch", "questionable"].contains(&judgment.as_str()) {
                refuse("the judgment is not match, mismatch, or questionable".to_string());
            } else if !seen.insert(label.clone()) {
                refuse(format!("item {label} was already judged in the answer"));
            } else {
                judged.push(Judgment { item: label, judgment, reason: cut(item["reason"].as_str().unwrap_or(""), MAX_REASON_CHARS) });
            }
        }
        let same_as = self.same_answer(root, answer)?;
        let run_id = self.run_for_answer(root, had == 0, &model, answer)?;
        let n = |what: &str| judged.iter().filter(|j| j.judgment == what).count();
        let outcome = ReviewOutcome {
            run_id,
            packet_id: root,
            read: items.len(),
            matches: n("match"),
            mismatches: n("mismatch"),
            questionable: n("questionable"),
            not_judged: sent.len() - judged.len(),
            rejected: rejected.clone(),
            answers: had + 1,
            same_as,
        };
        let result = json!({ "task": TASK, "read": items.len(), "suggested": judged.len(), "rejected": rejected, "judgments": judged });
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE ai_run SET model = ?1, raw_output = ?2, parsed_result_json = ?3 WHERE id = ?4", params![model, answer, result.to_string(), run_id])?;
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "ai.answer",
            Some(("ai_run", run_id)),
            None,
            Some(&json!({ "task": TASK, "model": model, "read": items.len(), "suggested": judged.len(), "rejected": rejected.len() })),
        )?;
        tx.commit()?;
        Ok(outcome)
    }

    /// The judgments of every answer to a review packet beside the codings as they are now. Any of its runs may be named.
    pub fn coding_review(&self, run_id: i64) -> Result<CodingReview> {
        let root = self.packet_root(run_id)?;
        let (settings, units) = self.review_run(root)?;
        let total = units.as_array().map_or(0, Vec::len);
        let mut voices: HashMap<String, Vec<ReviewVoice>> = HashMap::new();
        let mut models: Vec<String> = Vec::new();
        let mut answers: Vec<ReviewAnswer> = Vec::new();
        let mut kept: HashSet<String> = HashSet::new();
        for id in self.packet_answers(root)? {
            let (model, parsed): (String, String) = self.conn.query_row("SELECT model, parsed_result_json FROM ai_run WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let parsed: Value = serde_json::from_str(&parsed).unwrap_or(Value::Null);
            let judged: Vec<Judgment> = serde_json::from_value(parsed["judgments"].clone()).unwrap_or_default();
            if id == root {
                kept = parsed["kept"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_string)).collect();
            }
            let n = |what: &str| judged.iter().filter(|j| j.judgment == what).count();
            answers.push(ReviewAnswer {
                run_id: id,
                label: String::new(),
                matches: n("match"),
                mismatches: n("mismatch"),
                questionable: n("questionable"),
                not_judged: total.saturating_sub(judged.len()),
                checker_rejected: parsed["rejected"].as_array().map_or(0, Vec::len),
            });
            models.push(model);
            for j in judged {
                voices.entry(j.item).or_default().push(ReviewVoice { run_id: id, judgment: j.judgment, reason: j.reason });
            }
        }
        for (a, label) in answers.iter_mut().zip(answer_labels(&models)) {
            a.label = label;
        }
        let names: HashMap<i64, String> = self.list_codes()?.into_iter().map(|c| (c.id, c.name)).collect();
        let name = |id: i64| names.get(&id).cloned().unwrap_or_else(|| format!("code {id}"));
        let coder_id = settings["coder_id"].as_i64().unwrap_or(0);
        let mut items = Vec::with_capacity(total);
        for u in units.as_array().into_iter().flatten() {
            let (Some(item), Some(coding_id), Some(source_id), Some(code_id)) = (u["ref"].as_str(), u["coding_id"].as_i64(), u["source_id"].as_i64(), u["code_id"].as_i64()) else {
                continue;
            };
            // A number freed by removing the last coding can be given again, so a coding counts as the same one only when it was made at the
            // same moment, or (put back by Undo, which gives it a new time) when it still has the same code.
            let now: Option<(i64, i64, i64)> = self
                .conn
                .query_row(
                    "SELECT start_offset, end_offset, code_id FROM coding
                     WHERE id = ?1 AND source_id = ?2 AND coder_id = ?3 AND layer = 'coder' AND (created_at = ?4 OR code_id = ?5)",
                    params![coding_id, source_id, coder_id, u["created_at"].as_str(), code_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let state = match now {
                None => "removed",
                Some((_, _, c)) if c != code_id => "changed",
                Some(_) if kept.contains(item) => "kept",
                Some(_) => "open",
            };
            let (start, end) = now.map_or((u["start"].as_i64().unwrap_or(0), u["end"].as_i64().unwrap_or(0)), |(s, e, _)| (s, e));
            items.push(ReviewItem {
                item: item.to_string(),
                coding_id,
                code_id,
                code_name: name(code_id),
                now_code: now.filter(|(_, _, c)| *c != code_id).map(|(_, _, c)| name(c)),
                state: state.to_string(),
                source_id,
                source_name: self.conn.query_row("SELECT name FROM source WHERE id = ?1", [source_id], |r| r.get(0)).optional()?.unwrap_or_default(),
                start,
                end,
                text: if now.is_some() { one_line(&self.text_of_span(source_id, start, end)?) } else { u["sent"].as_str().unwrap_or("").to_string() },
                voices: voices.remove(item).unwrap_or_default(),
            });
        }
        Ok(CodingReview {
            packet_id: root,
            coder_id,
            coder_name: self.conn.query_row("SELECT name FROM coder WHERE id = ?1", [coder_id], |r| r.get(0)).optional()?.unwrap_or_default(),
            room: MAX_ANSWERS.saturating_sub(answers.len()),
            answers,
            items,
        })
    }

    /// Notes that the person looked at a coding again and keeps it, or (with `keep` false) that it is open again. The coding is not touched.
    pub fn keep_reviewed(&mut self, run_id: i64, item: &str, keep: bool) -> Result<CodingReview> {
        self.ensure_writable()?;
        let review = self.coding_review(run_id)?;
        let root = review.packet_id;
        let found = review.items.iter().find(|i| i.item.eq_ignore_ascii_case(item)).ok_or_else(|| Error::Invalid(format!("there is no item {item} in the packet")))?;
        if review.answers.is_empty() {
            return Err(Error::Invalid("this packet has no answer yet".to_string()));
        }
        let parsed: String = self.conn.query_row("SELECT parsed_result_json FROM ai_run WHERE id = ?1", [root], |r| r.get(0))?;
        let mut parsed: Value = serde_json::from_str(&parsed)?;
        let mut kept: Vec<String> = parsed["kept"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_string)).filter(|k| *k != found.item).collect();
        if keep {
            kept.push(found.item.clone());
        }
        parsed["kept"] = json!(kept);
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE ai_run SET parsed_result_json = ?1 WHERE id = ?2", params![parsed.to_string(), root])?;
        // The answer's own event kind, which Undo leaves alone: the mark is taken off with the same button that put it on.
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "ai.answer",
            Some(("ai_run", root)),
            None,
            Some(&json!({ "task": TASK, "decision": if keep { "kept" } else { "open" }, "item": found.item, "coding_id": found.coding_id })),
        )?;
        tx.commit()?;
        self.coding_review(root)
    }
}
