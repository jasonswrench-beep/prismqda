//! A summary of one code's passages, through a prompt packet (decision 213). The packet holds one code, what the codebook says about it, and
//! the passages coded with it. A model writes a few points, each with the words of the passages that bear it out. Every quotation is
//! checked word for word against the passage it names; a quotation that is not there is refused, and so is a point left with none. What
//! passes is kept with the run and shown with each quotation opening at its place in the document.
//!
//! A summary changes nothing in the project. It is a reading aid: the person reads the passages and writes their own analysis.
//!
//! The rest of idea 6: the passages may instead be what a search finds (each hit with its paragraph or unit), and either may be compared
//! across the groups a variable makes (decision 218). Then each passage is sent under its group, each point names the groups it is about,
//! and it is kept only when each of them is borne out by a quotation found in that group's own passages.

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai::{answer_items, cut, describe_codes, find_quote, Rejected, MAX_ANSWERS, MAX_PASSAGES};
use crate::ai_compare::answer_labels;
use crate::event;
use crate::ops::sha256_hex;
use crate::project::Project;
use crate::search::{CharCounter, SearchFilter, VariableIs};
use crate::{Error, Result};

const DEFAULT_PASSAGES: usize = 40;
const MAX_CHARS: usize = 1500;
const MAX_POINT_CHARS: usize = 600;
/// The most points an answer may make; the rest are refused.
pub const MAX_SUMMARY_POINTS: usize = 12;
/// The fewest words a quotation may have: shorter ones are found almost anywhere and show nothing.
pub const MIN_QUOTE_WORDS: usize = 3;
const TASK: &str = "summarize_code";
/// The most groups a comparison takes.
pub const MAX_SUMMARY_GROUPS: usize = 6;
const GROUP_LABELS: [&str; MAX_SUMMARY_GROUPS] = ["A", "B", "C", "D", "E", "F"];

/// The variable whose values make the groups of a comparison.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct CompareBy {
    /// `case`, `source`, or `unit`.
    pub applies_to: String,
    pub name: String,
}

/// Which passages to summarize: those of a code, or those a search finds.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SummarySpec {
    #[serde(default)]
    pub code_id: Option<i64>,
    /// A search, in the words of the search box, in place of a code.
    #[serde(default)]
    pub search: Option<String>,
    /// Compare the groups that this variable's values make.
    #[serde(default)]
    pub compare_by: Option<CompareBy>,
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Only this coder's codings; every coder's when none is given.
    #[serde(default)]
    pub coder_id: Option<i64>,
    /// How many passages (at most 200; 40 by default); in a comparison, how many of each group.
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
    /// In a comparison: passages in places with no value of the variable, and passages in places with two of its values.
    pub no_group: usize,
    pub two_groups: usize,
}

/// One group of a comparison: its letter in the packet, the value of the variable, and how many of its passages were sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SummaryGroup {
    pub label: String,
    pub value: String,
    pub passages: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryPacket {
    pub run_id: i64,
    /// Exactly the text to take to a chatbot.
    pub prompt: String,
    pub code_id: Option<i64>,
    /// The code's name; empty for a search.
    pub code_name: String,
    pub search: Option<String>,
    pub compare_by: Option<CompareBy>,
    pub groups: Vec<SummaryGroup>,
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
pub(crate) struct KeptQuote {
    pub(crate) item: String,
    /// The words as the packet sent them (with listed names replaced).
    pub(crate) quote: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptPoint {
    point: String,
    /// In a comparison, the groups the point is about, by their letters.
    #[serde(default)]
    groups: Vec<String>,
    quotes: Vec<KeptQuote>,
}

/// One quotation of a summary, where it is in the document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SummaryQuote {
    /// The passage of the packet it was taken from.
    pub item: String,
    /// The group of that passage, in a comparison.
    pub group: Option<String>,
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
    /// The groups it is about, by their letters, in a comparison.
    pub groups: Vec<String>,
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
    pub code_id: Option<i64>,
    /// The code's name; empty for a search.
    pub code_name: String,
    pub search: Option<String>,
    pub compare_by: Option<CompareBy>,
    pub groups: Vec<SummaryGroup>,
    /// The coder whose codings were sent; none when every coder's were.
    pub coder_name: Option<String>,
    pub passages: usize,
    pub built_at: String,
    pub answers: Vec<SummaryAnswer>,
    /// How many more answers the packet can take.
    pub room: usize,
}

/// A passage's place in its document: start, end, and the unit it is, when it is one.
type Span = (i64, i64, Option<i64>);

pub(crate) struct Coded {
    pub(crate) source_id: i64,
    pub(crate) unit_id: Option<i64>,
    pub(crate) start: i64,
    pub(crate) end: i64,
    pub(crate) words: String,
}

/// A group as an answer names it: "A", "a", "Group A" or "[A]".
fn group_letter(s: &str) -> String {
    let t = s.trim().trim_matches(|c| c == '[' || c == ']').trim();
    let t = t.strip_prefix("Group ").or_else(|| t.strip_prefix("group ")).or_else(|| t.strip_prefix("GROUP ")).unwrap_or(t);
    t.trim().to_uppercase()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a packet summarizes: a code with what the codebook says about it, or a search.
enum Subject<'a> {
    Code(&'a (String, String)),
    Search(&'a str),
}

/// The passages of a packet: one list, or one under each group (its letter and what it is).
struct Sent {
    groups: Vec<(String, String)>,
    /// The label, the group's letter (empty with no groups), and the words.
    passages: Vec<(String, String, String)>,
}

fn build_prompt(subject: &Subject, sent: &Sent) -> String {
    let grouped = !sent.groups.is_empty();
    let mut out = String::new();
    out.push_str(match subject {
        Subject::Code(_) => "You are helping a researcher who has coded qualitative data. Below is one code from their codebook and passages they coded with it. ",
        Subject::Search(_) => "You are helping a researcher with qualitative data. Below are passages their search of the documents found. ",
    });
    if grouped {
        out.push_str(
            "The passages are sorted into groups. Compare what the groups say: what they share, and where they differ or disagree. Use only what \
             the passages say; do not add what you know from elsewhere, and do not judge the people who said it or the groups they belong to. For \
             every point, name the groups it is about by their letters, and quote the words of each of those groups' passages that bear it out.\n\n",
        );
    } else {
        out.push_str(
            "Summarize what these passages say: the main points, and where the passages differ or disagree. Use only what the passages say; do not \
             add what you know from elsewhere, and do not judge the people who said it. For every point, quote the words of the passages that bear \
             it out.\n\n",
        );
    }
    match subject {
        Subject::Code(code) => {
            out.push_str("CODE\n");
            if code.1.is_empty() {
                out.push_str(&format!("{} (no description was written)\n", code.0));
            } else {
                out.push_str(&format!("{}: {}\n", code.0, code.1));
            }
        }
        Subject::Search(query) => out.push_str(&format!("SEARCH\n{query}\n")),
    }
    if grouped {
        out.push_str("\nGROUPS\n");
        for (letter, what) in &sent.groups {
            out.push_str(&format!("{letter}: {what}\n"));
        }
        for (letter, what) in &sent.groups {
            out.push_str(&format!("\nPASSAGES OF GROUP {letter} ({what})\n"));
            for (label, _, text) in sent.passages.iter().filter(|p| &p.1 == letter) {
                out.push_str(&format!("[{label}] {text}\n"));
            }
        }
    } else {
        out.push_str("\nPASSAGES\n");
        for (label, _, text) in &sent.passages {
            out.push_str(&format!("[{label}] {text}\n"));
        }
    }
    let form = if grouped {
        "[{\"point\": \"one or two sentences\", \"groups\": [\"A\", \"B\"], \"quotes\": [{\"passage\": \"P1\", \"quote\": \"the exact words from the passage\"}]}]"
    } else {
        "[{\"point\": \"one or two sentences\", \"quotes\": [{\"passage\": \"P1\", \"quote\": \"the exact words from the passage\"}]}]"
    };
    out.push_str(&format!("\nANSWER\nReply with only a JSON list of at most {MAX_SUMMARY_POINTS} points, in exactly this form:\n{form}\n"));
    if grouped {
        out.push_str("Name in \"groups\" every group a point is about, and give at least one quote from the passages of each group you name. ");
    } else {
        out.push_str("Give every point at least one quote. ");
    }
    out.push_str(&format!(
        "Copy each quote from its passage word for word, at least {MIN_QUOTE_WORDS} words long; do not change, join, shorten with dots, or correct \
         it. A quote that is not found word for word in the passage it names is thrown away, and so is a point left without the quotes it needs. \
         Add nothing outside the list.\n"
    ));
    out
}

impl Project {
    /// The passages of a code that could go in a summary packet, in document order, and what was kept out. A passage coded the same way
    /// by several coders is sent once.
    pub(crate) fn summary_candidates(&self, filter: &SearchFilter, code_id: i64, coder_id: Option<i64>) -> Result<(Vec<Coded>, SummaryLeftOut)> {
        let mut out = Vec::new();
        let mut left = SummaryLeftOut::default();
        for (source_id, _) in self.scoped_sources(filter)? {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT start_offset, end_offset FROM coding
                 WHERE source_id = ?1 AND code_id = ?2 AND layer = 'coder' AND (?3 IS NULL OR coder_id = ?3) AND end_offset > start_offset
                 ORDER BY start_offset, end_offset",
            )?;
            let rows: Vec<Span> =
                stmt.query_map(params![source_id, code_id, coder_id], |r| Ok((r.get(0)?, r.get(1)?, None)))?.collect::<std::result::Result<_, _>>()?;
            self.keep_passages(source_id, &rows, &mut out, &mut left)?;
        }
        Ok((out, left))
    }

    /// The places a search finds (each hit's paragraph or unit, once), as passages that could go in a summary packet.
    fn search_candidates(&self, query: &str, filter: &SearchFilter) -> Result<(Vec<Coded>, SummaryLeftOut)> {
        let found = self.search(query, &SearchFilter { limit: Some(100_000), ..filter.clone() })?;
        let mut out = Vec::new();
        let mut left = SummaryLeftOut::default();
        let mut by_source: Vec<(i64, Vec<Span>)> = Vec::new();
        for hit in found.hits {
            match by_source.last_mut() {
                Some((id, rows)) if *id == hit.source_id => rows.push((hit.scope_start, hit.scope_end, hit.unit_id)),
                _ => by_source.push((hit.source_id, vec![(hit.scope_start, hit.scope_end, hit.unit_id)])),
            }
        }
        for (source_id, mut rows) in by_source {
            rows.sort();
            rows.dedup();
            self.keep_passages(source_id, &rows, &mut out, &mut left)?;
        }
        Ok((out, left))
    }

    /// Adds the passages of one document that may be sent, and counts those that may not: the document or the words marked do not share,
    /// a picture, or a passage too long to quote.
    fn keep_passages(&self, source_id: i64, rows: &[Span], out: &mut Vec<Coded>, left: &mut SummaryLeftOut) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let (closed, text): (i64, String) = self.conn.query_row("SELECT do_not_share, text FROM source WHERE id = ?1", [source_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if closed != 0 {
            left.documents_not_shared += 1;
            return Ok(());
        }
        if self.get_image(source_id)?.is_some() {
            left.pictures += 1;
            return Ok(());
        }
        let mut stmt = self.conn.prepare("SELECT start_offset, end_offset FROM unit WHERE source_id = ?1 AND do_not_share = 1")?;
        let closed: Vec<(i64, i64)> = stmt.query_map([source_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        let mut counter = CharCounter::new(&text);
        for &(start, end, unit_id) in rows {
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
            out.push(Coded { source_id, unit_id, start, end, words });
        }
        Ok(())
    }

    /// Sorts passages into the groups a variable's values make, in the order of the values. A passage in a place with none of the values, or
    /// with two of them, is left out and counted. Groups with no passage are dropped.
    fn group_passages(&self, passages: Vec<Coded>, by: &CompareBy, left: &mut SummaryLeftOut) -> Result<Vec<(String, Vec<Coded>)>> {
        let known = self.place_variables()?.into_iter().find(|v| v.applies_to == by.applies_to && v.name == by.name);
        let Some(known) = known else {
            return Err(Error::Invalid(format!("there is no variable named {} with values to compare", by.name)));
        };
        if known.values.len() > MAX_SUMMARY_GROUPS {
            return Err(Error::Invalid(format!(
                "{} has {} values, and a comparison takes at most {MAX_SUMMARY_GROUPS} groups; choose a variable with fewer values, or group its values first",
                by.name,
                known.values.len()
            )));
        }
        let mut places = Vec::with_capacity(known.values.len());
        for (value, _) in &known.values {
            let filter = SearchFilter { variable: Some(VariableIs { applies_to: by.applies_to.clone(), name: by.name.clone(), value: value.clone() }), ..Default::default() };
            places.push((value.clone(), self.places(&filter)?.expect("a variable was given")));
        }
        let mut groups: Vec<(String, Vec<Coded>)> = known.values.iter().map(|(v, _)| (v.clone(), Vec::new())).collect();
        for p in passages {
            let held: Vec<usize> = places.iter().enumerate().filter(|(_, (_, at))| at.holds(p.source_id, p.unit_id, p.start)).map(|(i, _)| i).collect();
            match held.as_slice() {
                [i] => groups[*i].1.push(p),
                [] => left.no_group += 1,
                _ => left.two_groups += 1,
            }
        }
        groups.retain(|(_, g)| !g.is_empty());
        Ok(groups)
    }

    /// Builds a packet that asks a model to summarize the passages of one code or of a search, or to compare them across groups, and records
    /// the run. Nothing is sent.
    pub fn build_summary_packet(&mut self, spec: &SummarySpec) -> Result<SummaryPacket> {
        self.ensure_writable()?;
        self.refuse_if_offline("no prompt packet can be built for an AI service")?;
        if !self.ai_mode_is_on()? {
            return Err(Error::Invalid("AI is off in this project, so no packet can be built; it can be turned back on in Settings".to_string()));
        }
        let search = spec.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if spec.code_id.is_some() == search.is_some() {
            return Err(Error::Invalid("say what to summarize: a code, or a search".to_string()));
        }
        if let Some(coder) = spec.coder_id {
            self.conn.query_row("SELECT id FROM coder WHERE id = ?1", [coder], |r| r.get::<_, i64>(0)).optional()?.ok_or(Error::NotFound { what: "coder", id: coder })?;
        }
        let scrubber = self.export_scrubber()?;
        let scrub = |s: &str| scrubber.as_ref().map_or_else(|| s.to_string(), |x| x.scrub(s).into_owned());
        let filter = SearchFilter { source_ids: spec.source_ids.clone(), case_id: spec.case_id, ..Default::default() };
        let all = self.list_codes()?;
        let (code, described, candidates, mut left, what) = match (spec.code_id, search) {
            (Some(code_id), _) => {
                let code = all.iter().find(|c| c.id == code_id).ok_or(Error::NotFound { what: "code", id: code_id })?;
                if code.status != "active" {
                    return Err(Error::Invalid(format!("the code {} is {}, so its passages are not summarized", code.name, code.status)));
                }
                let (_, described, left_codes) = describe_codes(&[code], scrubber.as_ref());
                if !left_codes.is_empty() {
                    return Err(Error::Invalid(format!("the code {} is marked do not share or not for AI, so it cannot be put in a packet", code.name)));
                }
                let (candidates, left) = self.summary_candidates(&filter, code.id, spec.coder_id)?;
                (Some(code), described, candidates, left, code.name.clone())
            }
            (None, Some(query)) => {
                let (candidates, left) = self.search_candidates(query, &filter)?;
                (None, Vec::new(), candidates, left, format!("the search {query}"))
            }
            (None, None) => unreachable!("checked above"),
        };
        if candidates.is_empty() {
            return Err(Error::Invalid(format!("there is no passage of {what} to send: none was found with these choices, or they are marked do not share or too long")));
        }
        let grouped: Vec<(String, Vec<Coded>)> = match &spec.compare_by {
            Some(by) => {
                let groups = self.group_passages(candidates, by, &mut left)?;
                if groups.len() < 2 {
                    return Err(Error::Invalid(format!(
                        "the passages of {what} fall in {} of the groups {} makes, and a comparison needs two",
                        groups.len(),
                        by.name
                    )));
                }
                groups
            }
            None => vec![(String::new(), candidates)],
        };
        // In a comparison the limit is for each group, and the packet as a whole stays within the most one packet holds.
        let each = spec.limit.unwrap_or(if grouped.len() > 1 { DEFAULT_PASSAGES / 2 } else { DEFAULT_PASSAGES }).clamp(1, MAX_PASSAGES / grouped.len());
        if grouped.iter().all(|(_, g)| spec.skip >= g.len()) {
            let most = grouped.iter().map(|(_, g)| g.len()).max().unwrap_or(0);
            return Err(Error::Invalid(format!("there are only {most} passages to send, so there is nothing after the first {}", spec.skip)));
        }
        let letters = spec.compare_by.is_some();
        let mut sent = Sent { groups: Vec::new(), passages: Vec::new() };
        let mut chosen: Vec<(&Coded, String)> = Vec::new();
        let mut groups = Vec::new();
        let mut more_after = 0;
        for (i, (value, passages)) in grouped.iter().enumerate() {
            let letter = if letters { GROUP_LABELS[i].to_string() } else { String::new() };
            let taken: Vec<&Coded> = passages.iter().skip(spec.skip).take(each).collect();
            more_after += passages.len().saturating_sub(spec.skip + taken.len());
            if letters {
                let by = spec.compare_by.as_ref().map_or("", |b| b.name.as_str());
                sent.groups.push((letter.clone(), scrub(&format!("{by} is {value}"))));
                groups.push(SummaryGroup { label: letter.clone(), value: value.clone(), passages: taken.len() });
            }
            for c in taken {
                chosen.push((c, letter.clone()));
            }
        }
        for (i, (c, letter)) in chosen.iter().enumerate() {
            sent.passages.push((format!("P{}", i + 1), letter.clone(), scrub(&c.words)));
        }
        let told_search = search.map(scrub);
        let subject = match (&told_search, described.first()) {
            (Some(q), _) => Subject::Search(q),
            (None, Some(d)) => Subject::Code(d),
            (None, None) => unreachable!("a code was described"),
        };
        let prompt = build_prompt(&subject, &sent);
        let units: Vec<Value> = chosen
            .iter()
            .zip(&sent.passages)
            .map(|((c, _), (label, letter, words))| {
                let mut u = json!({ "ref": label, "source_id": c.source_id, "start": c.start, "end": c.end, "sent": words });
                if letters {
                    u["group"] = json!(letter);
                }
                u
            })
            .collect();
        let settings = json!({
            "task": TASK, "code_id": code.map(|c| c.id), "code_ids": code.map(|c| vec![c.id]).unwrap_or_default(), "coder_id": spec.coder_id,
            "search": search, "compare_by": spec.compare_by, "groups": groups,
            "limit": each, "skip": spec.skip, "names_replaced": scrubber.is_some(),
        });
        let hash = sha256_hex(prompt.as_bytes());
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO ai_run (route, model, settings_json, prompt, prompt_hash, units_sent_json, created_at)
             VALUES ('packet', '', ?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![settings.to_string(), prompt, hash, Value::Array(units).to_string()],
        )?;
        let run_id = tx.last_insert_rowid();
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "ai.packet",
            Some(("ai_run", run_id)),
            None,
            Some(&json!({ "task": TASK, "passages": chosen.len(), "codes": usize::from(code.is_some()), "code_id": code.map(|c| c.id), "search": search.is_some(), "groups": groups.len(), "prompt_hash": hash })),
        )?;
        tx.commit()?;
        Ok(SummaryPacket {
            run_id,
            characters: prompt.chars().count(),
            prompt,
            code_id: code.map(|c| c.id),
            code_name: code.map(|c| c.name.clone()).unwrap_or_default(),
            search: search.map(str::to_string),
            compare_by: spec.compare_by.clone(),
            groups,
            passages: chosen.len(),
            left_out: left,
            more_after,
            next_skip: spec.skip + each,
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
            return Err(Error::Invalid("this is not a packet that asked for a summary".to_string()));
        }
        let units: Value = serde_json::from_str(&units)?;
        Ok((settings, units.as_array().cloned().unwrap_or_default(), created))
    }

    /// Checks a summary pasted back for a summary packet and keeps the points whose quotations are found. With `another`, a packet that
    /// already has an answer takes a further one. Nothing in the project changes but the record of the run.
    pub fn answer_summary_packet(&mut self, run_id: i64, model: &str, answer: &str, another: bool) -> Result<SummaryOutcome> {
        self.ensure_writable()?;
        let root = self.packet_root(run_id)?;
        let (settings, units, _) = self.summary_run(root)?;
        let had = self.check_room(root, another)?;
        let letters: Vec<String> = settings["groups"].as_array().into_iter().flatten().filter_map(|g| g["label"].as_str().map(str::to_string)).collect();
        let group_of = |label: &str| units.iter().find(|u| u["ref"].as_str() == Some(label)).and_then(|u| u["group"].as_str()).unwrap_or("").to_string();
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
            // In a comparison a point names its groups; one that names none is taken to be about the groups of its quotes.
            let mut named: Vec<String> = match &item["groups"] {
                Value::Array(a) => a.iter().filter_map(|g| g.as_str()).map(group_letter).collect(),
                Value::String(s) => s.split([',', ' ']).filter(|x| !x.is_empty()).map(group_letter).collect(),
                _ => Vec::new(),
            };
            named.sort();
            named.dedup();
            if !letters.is_empty() {
                if let Some(bad) = named.iter().find(|g| !letters.contains(g)) {
                    refuse(&mut rejected, "", format!("point {number} names a group {bad} that is not in the packet, so it is not kept"));
                    continue;
                }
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
                if !letters.is_empty() && !named.is_empty() && !named.contains(&group_of(&label)) {
                    refuse(&mut rejected, &label, format!("passage {label} is in group {}, which the point does not name", group_of(&label)));
                    continue;
                }
                let found: String = passage.chars().skip(s).take(e - s).collect();
                if seen.insert((label.clone(), found.clone())) {
                    quotes.push(KeptQuote { item: label, quote: found });
                }
            }
            if quotes.is_empty() {
                refuse(&mut rejected, "", format!("point {number} has no quote that was found in the passages, so it is not kept: \"{}\"", cut(&point, 120)));
                continue;
            }
            let mut groups = Vec::new();
            if !letters.is_empty() {
                if named.is_empty() {
                    named = quotes.iter().map(|q| group_of(&q.item)).collect();
                    named.sort();
                    named.dedup();
                }
                if let Some(bare) = named.iter().find(|g| !quotes.iter().any(|q| &group_of(&q.item) == *g)) {
                    refuse(&mut rejected, "", format!("point {number} is about group {bare} but has no quote found in that group's passages, so it is not kept: \"{}\"", cut(&point, 120)));
                    continue;
                }
                groups = letters.iter().filter(|l| named.contains(l)).cloned().collect();
            }
            kept.push(KeptPoint { point, groups, quotes });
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
        let code_id = settings["code_id"].as_i64();
        let code_name: String = match code_id {
            Some(id) => self.conn.query_row("SELECT name FROM code WHERE id = ?1", [id], |r| r.get(0)).optional()?.unwrap_or_else(|| format!("code {id}")),
            None => String::new(),
        };
        let search = settings["search"].as_str().map(str::to_string);
        let compare_by: Option<CompareBy> = serde_json::from_value(settings["compare_by"].clone()).ok();
        let groups: Vec<SummaryGroup> = serde_json::from_value(settings["groups"].clone()).unwrap_or_default();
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
                points.push(SummaryPoint { point: p.point, groups: p.groups, quotes });
            }
            models.push(model.clone());
            answers.push(SummaryAnswer { run_id: id, label: String::new(), model, created_at, points, refused });
        }
        for (a, label) in answers.iter_mut().zip(answer_labels(&models)) {
            a.label = label;
        }
        Ok(AiCodeSummary { packet_id: root, code_id, code_name, search, compare_by, groups, coder_name, passages: units.len(), built_at, room: MAX_ANSWERS.saturating_sub(answers.len()), answers })
    }

    /// Where a quotation is in its document now: its own words when they are still in the passage as they were, or else the whole passage.
    pub(crate) fn place_quote(&self, q: &KeptQuote, unit: &Value) -> Result<SummaryQuote> {
        let source_id = unit["source_id"].as_i64().unwrap_or(0);
        let (start, end) = (unit["start"].as_i64().unwrap_or(0), unit["end"].as_i64().unwrap_or(0));
        let source_name: Option<String> = self.conn.query_row("SELECT name FROM source WHERE id = ?1", [source_id], |r| r.get(0)).optional()?;
        let here = match &source_name {
            Some(_) => self.text_of_span(source_id, start, end).unwrap_or_default(),
            None => String::new(),
        };
        let group = unit["group"].as_str().map(str::to_string);
        let quote = |text: String, start: i64, end: i64, exact: bool| SummaryQuote {
            item: q.item.clone(),
            group: group.clone(),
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
