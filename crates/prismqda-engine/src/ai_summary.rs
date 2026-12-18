//! A summary of one code's passages, through a prompt packet (decision 213). The packet holds one code, what the codebook says about it, and
//! the passages coded with it. A model writes a few points, each with the words of the passages that bear it out. Every quotation is
//! checked word for word against the passage it names; a quotation that is not there is refused, and so is a point left with none. What
//! passes is kept with the run and shown with each quotation opening at its place in the document.
//!
//! A summary changes nothing in the project. It is a reading aid: the person reads the passages and writes their own analysis.

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai::{answer_items, cut, describe_codes, find_quote, Rejected, MAX_ANSWERS, MAX_PASSAGES};
use crate::ai_compare::answer_labels;
use crate::event;
use crate::ops::sha256_hex;
use crate::project::Project;
use crate::search::{CharCounter, SearchFilter};
use crate::{Error, Result};

const DEFAULT_PASSAGES: usize = 40;
const MAX_CHARS: usize = 1500;
const MAX_POINT_CHARS: usize = 600;
/// The most points an answer may make; the rest are refused.
pub const MAX_SUMMARY_POINTS: usize = 12;
/// The fewest words a quotation may have: shorter ones are found almost anywhere and show nothing.
pub const MIN_QUOTE_WORDS: usize = 3;
const TASK: &str = "summarize_code";

/// Which passages of which code to summarize.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SummarySpec {
    pub code_id: i64,
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Only this coder's codings; every coder's when none is given.
    #[serde(default)]
    pub coder_id: Option<i64>,
    /// How many passages (at most 200; 40 by default).
    #[serde(default)]
    pub limit: Option<usize>,
    /// How many passages to pass over first, to go on from an earlier packet.
    #[serde(default)]
    pub skip: usize,
}

/// What was kept out of a summary packet, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct SummaryLeftOut {
    /// Documents marked do not share that hold passages of the code.
    pub documents_not_shared: usize,
    /// Passages on words marked do not share.
    pub passages_not_shared: usize,
    pub too_long: usize,
    pub pictures: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryPacket {
    pub run_id: i64,
    /// Exactly the text to take to a chatbot.
    pub prompt: String,
    pub code_id: i64,
    pub code_name: String,
    pub passages: usize,
    pub characters: usize,
    pub left_out: SummaryLeftOut,
    pub more_after: usize,
    pub next_skip: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryOutcome {
    pub run_id: i64,
    pub packet_id: i64,
    /// Points the answer made.
    pub read: usize,
    /// Points kept, each with at least one quotation found.
    pub points: usize,
    /// Quotations found word for word.
    pub quotes: usize,
    /// Points and quotations the check refused.
    pub rejected: Vec<Rejected>,
    pub answers: usize,
    pub same_as: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptQuote {
    item: String,
    /// The words as the packet sent them (with listed names replaced).
    quote: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptPoint {
    point: String,
    quotes: Vec<KeptQuote>,
}

/// One quotation of a summary, where it is in the document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryQuote {
    /// The passage of the packet it was taken from.
    pub item: String,
    /// The words as they are in the document, or as they were sent when they cannot be found there now.
    pub text: String,
    pub source_id: i64,
    pub source_name: String,
    pub start: i64,
    pub end: i64,
    /// True when `start` and `end` are the quotation's own words; false when they are the whole passage, because the quotation holds a
    /// name that was replaced, or the document was edited after the packet was built.
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryPoint {
    pub point: String,
    pub quotes: Vec<SummaryQuote>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryAnswer {
    pub run_id: i64,
    pub label: String,
    pub model: String,
    pub created_at: String,
    pub points: Vec<SummaryPoint>,
    /// Points and quotations the check refused.
    pub refused: Vec<Rejected>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AiCodeSummary {
    /// The run of the packet.
    pub packet_id: i64,
    pub code_id: i64,
    pub code_name: String,
    /// The coder whose codings were sent; none when every coder's were.
    pub coder_name: Option<String>,
    pub passages: usize,
    pub built_at: String,
    pub answers: Vec<SummaryAnswer>,
    /// How many more answers the packet can take.
    pub room: usize,
}

pub(crate) struct Coded {
    pub(crate) source_id: i64,
    pub(crate) start: i64,
    pub(crate) end: i64,
    pub(crate) words: String,
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn build_prompt(code: &(String, String), passages: &[(String, String)]) -> String {
    let mut out = String::new();
    out.push_str(
        "You are helping a researcher who has coded qualitative data. Below is one code from their codebook and passages they coded with it. \
         Summarize what these passages say about the code: the main points, and where the passages differ or disagree. Use only what the passages \
         say; do not add what you know from elsewhere, and do not judge the people who said it. For every point, quote the words of the passages \
         that bear it out.\n\n",
    );
    out.push_str("CODE\n");
    if code.1.is_empty() {
        out.push_str(&format!("{} (no description was written)\n", code.0));
    } else {
        out.push_str(&format!("{}: {}\n", code.0, code.1));
    }
    out.push_str("\nPASSAGES\n");
    for (label, text) in passages {
        out.push_str(&format!("[{label}] {text}\n"));
    }
    out.push_str(&format!(
        "\nANSWER\nReply with only a JSON list of at most {MAX_SUMMARY_POINTS} points, in exactly this form:\n\
         [{{\"point\": \"one or two sentences\", \"quotes\": [{{\"passage\": \"P1\", \"quote\": \"the exact words from the passage\"}}]}}]\n\
         Give every point at least one quote. Copy each quote from its passage word for word, at least {MIN_QUOTE_WORDS} words long; do not change, \
         join, shorten with dots, or correct it. A quote that is not found word for word in the passage it names is thrown away, and so is a point \
         left with no quote. Add nothing outside the list.\n"
    ));
    out
}

impl Project {
    /// The passages of a code that could go in a summary packet, in document order, and what was kept out. A passage coded the same way
    /// by more than one coder is sent once.
    pub(crate) fn summary_candidates(&self, filter: &SearchFilter, code_id: i64, coder_id: Option<i64>) -> Result<(Vec<Coded>, SummaryLeftOut)> {
        let mut out = Vec::new();
        let mut left = SummaryLeftOut::default();
        for (source_id, _) in self.scoped_sources(filter)? {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT start_offset, end_offset FROM coding
                 WHERE source_id = ?1 AND code_id = ?2 AND layer = 'coder' AND (?3 IS NULL OR coder_id = ?3) AND end_offset > start_offset
                 ORDER BY start_offset, end_offset",
            )?;
            let rows: Vec<(i64, i64)> = stmt.query_map(params![source_id, code_id, coder_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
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
            let mut counter = CharCounter::new(&text);
            for (start, end) in rows {
                if closed.iter().any(|(a, b)| *a < end && *b > start) {
                    left.passages_not_shared += 1;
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
                out.push(Coded { source_id, start, end, words });
            }
        }
        Ok((out, left))
    }

    /// Builds a packet that asks a model to summarize the passages of one code, and records the run. Nothing is sent.
    pub fn build_summary_packet(&mut self, spec: &SummarySpec) -> Result<SummaryPacket> {
        self.ensure_writable()?;
        self.refuse_if_offline("no prompt packet can be built for an AI service")?;
        if !self.ai_mode_is_on()? {
            return Err(Error::Invalid("AI is off in this project, so no packet can be built; it can be turned back on in Settings".to_string()));
        }
        let limit = spec.limit.unwrap_or(DEFAULT_PASSAGES).clamp(1, MAX_PASSAGES);
        let all = self.list_codes()?;
        let code = all.iter().find(|c| c.id == spec.code_id).ok_or(Error::NotFound { what: "code", id: spec.code_id })?;
        if code.status != "active" {
            return Err(Error::Invalid(format!("the code {} is {}, so its passages are not summarized", code.name, code.status)));
        }
        if let Some(coder) = spec.coder_id {
            self.conn.query_row("SELECT id FROM coder WHERE id = ?1", [coder], |r| r.get::<_, i64>(0)).optional()?.ok_or(Error::NotFound { what: "coder", id: coder })?;
        }
        let scrubber = self.export_scrubber()?;
        let scrub = |s: &str| scrubber.as_ref().map_or_else(|| s.to_string(), |x| x.scrub(s).into_owned());
        let (_, described, left_codes) = describe_codes(&[code], scrubber.as_ref());
        if !left_codes.is_empty() {
            return Err(Error::Invalid(format!("the code {} is marked do not share or not for AI, so it cannot be put in a packet", code.name)));
        }
        let filter = SearchFilter { source_ids: spec.source_ids.clone(), case_id: spec.case_id, ..Default::default() };
        let (candidates, left) = self.summary_candidates(&filter, code.id, spec.coder_id)?;
        let total = candidates.len();
        if total == 0 {
            return Err(Error::Invalid(format!("there is no passage of {} to send: none was found with these choices, or they are marked do not share or too long", code.name)));
        }
        if spec.skip >= total {
            return Err(Error::Invalid(format!("there are only {total} passages to send, so there is nothing after the first {}", spec.skip)));
        }
        let chosen: Vec<&Coded> = candidates.iter().skip(spec.skip).take(limit).collect();
        let passages: Vec<(String, String)> = chosen.iter().enumerate().map(|(i, c)| (format!("P{}", i + 1), scrub(&c.words))).collect();
        let prompt = build_prompt(&described[0], &passages);
        let sent: Vec<Value> = chosen
            .iter()
            .zip(&passages)
            .map(|(c, (label, words))| json!({ "ref": label, "source_id": c.source_id, "start": c.start, "end": c.end, "sent": words }))
            .collect();
        let settings = json!({
            "task": TASK, "code_id": code.id, "code_ids": [code.id], "coder_id": spec.coder_id,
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
            Some(&json!({ "task": TASK, "passages": chosen.len(), "codes": 1, "code_id": code.id, "prompt_hash": hash })),
        )?;
        tx.commit()?;
        Ok(SummaryPacket {
            run_id,
            characters: prompt.chars().count(),
            prompt,
            code_id: code.id,
            code_name: code.name.clone(),
            passages: chosen.len(),
            left_out: left,
            more_after: total - (spec.skip + chosen.len()),
            next_skip: spec.skip + chosen.len(),
        })
    }

    /// The settings of a summary packet and the passages it holds.
    fn summary_run(&self, run_id: i64) -> Result<(Value, Vec<Value>, String)> {
        let (route, settings, units, created): (String, String, String, String) = self
            .conn
            .query_row("SELECT route, settings_json, units_sent_json, created_at FROM ai_run WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?
            .ok_or(Error::NotFound { what: "AI run", id: run_id })?;
        let settings: Value = serde_json::from_str(&settings)?;
        if route != "packet" || settings["task"] != TASK {
            return Err(Error::Invalid("this is not a packet that asked for a summary of a code".to_string()));
        }
        let units: Value = serde_json::from_str(&units)?;
        Ok((settings, units.as_array().cloned().unwrap_or_default(), created))
    }

    /// Checks a summary pasted back for a summary packet and keeps the points whose quotations are found. With `another`, a packet that
    /// already has an answer takes a further one. Nothing in the project changes but the record of the run.
    pub fn answer_summary_packet(&mut self, run_id: i64, model: &str, answer: &str, another: bool) -> Result<SummaryOutcome> {
        self.ensure_writable()?;
        let root = self.packet_root(run_id)?;
        let (_, units, _) = self.summary_run(root)?;
        let had = self.check_room(root, another)?;
        let model = model.trim();
        if model.is_empty() {
            return Err(Error::Invalid("say which model gave the answer (for example the chatbot's name and version); it is kept with the run".to_string()));
        }
        let model: String = model.chars().take(100).collect();
        let items = answer_items(answer)?;
        let sent: Vec<(String, String)> = units.iter().filter_map(|u| Some((u["ref"].as_str()?.to_string(), u["sent"].as_str()?.to_string()))).collect();
        let mut kept: Vec<KeptPoint> = Vec::new();
        let mut rejected: Vec<Rejected> = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let number = i + 1;
            let point = cut(item["point"].as_str().unwrap_or(""), MAX_POINT_CHARS);
            let refuse = |rejected: &mut Vec<Rejected>, passage: &str, why: String| rejected.push(Rejected { number, passage: passage.to_string(), code: String::new(), why });
            if point.is_empty() {
                refuse(&mut rejected, "", "it is not an object with a point and its quotes".to_string());
                continue;
            }
            if kept.len() >= MAX_SUMMARY_POINTS {
                refuse(&mut rejected, "", format!("the packet asked for at most {MAX_SUMMARY_POINTS} points"));
                continue;
            }
            let mut quotes: Vec<KeptQuote> = Vec::new();
            let mut seen: HashSet<(String, String)> = HashSet::new();
            for q in item["quotes"].as_array().into_iter().flatten() {
                let label = q["passage"].as_str().unwrap_or("").trim().trim_matches(|c| c == '[' || c == ']').trim().to_uppercase();
                let words = q["quote"].as_str().unwrap_or("").trim().trim_matches(|c: char| c == '"' || c == '\u{201C}' || c == '\u{201D}').trim();
                let Some((_, passage)) = sent.iter().find(|(l, _)| *l == label) else {
                    refuse(&mut rejected, &label, if label.is_empty() { "a quote does not say which passage it is from".to_string() } else { format!("there is no passage {label} in the packet") });
                    continue;
                };
                if words.split_whitespace().count() < MIN_QUOTE_WORDS {
                    refuse(&mut rejected, &label, format!("a quote of fewer than {MIN_QUOTE_WORDS} words shows nothing: \"{}\"", cut(words, 80)));
                    continue;
                }
                let Some((s, e)) = find_quote(passage, words) else {
                    refuse(&mut rejected, &label, format!("these words are not in passage {label} word for word: \"{}\"", cut(words, 120)));
                    continue;
                };
                let found: String = passage.chars().skip(s).take(e - s).collect();
                if seen.insert((label.clone(), found.clone())) {
                    quotes.push(KeptQuote { item: label, quote: found });
                }
            }
            if quotes.is_empty() {
                refuse(&mut rejected, "", format!("point {number} has no quote that was found in the passages, so it is not kept: \"{}\"", cut(&point, 120)));
                continue;
            }
            kept.push(KeptPoint { point, quotes });
        }
        let same_as = self.same_answer(root, answer)?;
        let run_id = self.run_for_answer(root, had == 0, &model, answer)?;
        let quotes = kept.iter().map(|p| p.quotes.len()).sum();
        let outcome = SummaryOutcome { run_id, packet_id: root, read: items.len(), points: kept.len(), quotes, rejected: rejected.clone(), answers: had + 1, same_as };
        let result = json!({ "task": TASK, "read": items.len(), "suggested": kept.len(), "quotes": quotes, "rejected": rejected, "points": kept });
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

    /// Every summary pasted back for a summary packet, with each quotation placed in its document as it is now. Any of its runs may be named.
    pub fn code_summary(&self, run_id: i64) -> Result<AiCodeSummary> {
        let root = self.packet_root(run_id)?;
        let (settings, units, built_at) = self.summary_run(root)?;
        let code_id = settings["code_id"].as_i64().unwrap_or(0);
        let code_name: String = self.conn.query_row("SELECT name FROM code WHERE id = ?1", [code_id], |r| r.get(0)).optional()?.unwrap_or_else(|| format!("code {code_id}"));
        let coder_name: Option<String> = match settings["coder_id"].as_i64() {
            Some(id) => self.conn.query_row("SELECT name FROM coder WHERE id = ?1", [id], |r| r.get(0)).optional()?,
            None => None,
        };
        let mut models = Vec::new();
        let mut answers = Vec::new();
        for id in self.packet_answers(root)? {
            let (model, parsed, created_at): (String, String, String) =
                self.conn.query_row("SELECT model, parsed_result_json, created_at FROM ai_run WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            let parsed: Value = serde_json::from_str(&parsed).unwrap_or(Value::Null);
            let kept: Vec<KeptPoint> = serde_json::from_value(parsed["points"].clone()).unwrap_or_default();
            let refused: Vec<Rejected> = serde_json::from_value(parsed["rejected"].clone()).unwrap_or_default();
            let mut points = Vec::with_capacity(kept.len());
            for p in kept {
                let mut quotes = Vec::with_capacity(p.quotes.len());
                for q in p.quotes {
                    if let Some(u) = units.iter().find(|u| u["ref"].as_str() == Some(q.item.as_str())) {
                        quotes.push(self.place_quote(&q, u)?);
                    }
                }
                points.push(SummaryPoint { point: p.point, quotes });
            }
            models.push(model.clone());
            answers.push(SummaryAnswer { run_id: id, label: String::new(), model, created_at, points, refused });
        }
        for (a, label) in answers.iter_mut().zip(answer_labels(&models)) {
            a.label = label;
        }
        Ok(AiCodeSummary { packet_id: root, code_id, code_name, coder_name, passages: units.len(), built_at, room: MAX_ANSWERS.saturating_sub(answers.len()), answers })
    }

    /// Where a quotation is in its document now: its own words when they are still in the passage as they were, or else the whole passage.
    fn place_quote(&self, q: &KeptQuote, unit: &Value) -> Result<SummaryQuote> {
        let source_id = unit["source_id"].as_i64().unwrap_or(0);
        let (start, end) = (unit["start"].as_i64().unwrap_or(0), unit["end"].as_i64().unwrap_or(0));
        let source_name: Option<String> = self.conn.query_row("SELECT name FROM source WHERE id = ?1", [source_id], |r| r.get(0)).optional()?;
        let here = match &source_name {
            Some(_) => self.text_of_span(source_id, start, end).unwrap_or_default(),
            None => String::new(),
        };
        let quote = |text: String, start: i64, end: i64, exact: bool| SummaryQuote {
            item: q.item.clone(),
            text,
            source_id,
            source_name: source_name.clone().unwrap_or_default(),
            start,
            end,
            exact,
        };
        Ok(match find_quote(&here, &q.quote) {
            Some((s, e)) => quote(one_line(&here.chars().skip(s).take(e - s).collect::<String>()), start + s as i64, start + e as i64, true),
            None => quote(q.quote.clone(), start, end, false),
        })
    }
}
