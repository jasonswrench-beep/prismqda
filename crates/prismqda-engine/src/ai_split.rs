//! Splitting a code that has grown too broad, through a prompt packet (decision 217, the second step of the check of the codebook). The
//! packet holds one code, what the codebook says about it, and the passages coded with it. The model sorts the passages into two to five
//! narrower codes, each with a name, a definition and the passages that belong to it, and leaves out a passage that fits none.
//!
//! Nothing is made on the model's word. The person reads each proposed sub-code, may rename it and change its definition, ticks the passages
//! to move, and makes it. Each sub-code is made under the broad code, and each ticked passage's codings move to it; the passages left go on
//! having the broad code. Everything one press makes is kept in the history as the usual entries (a code added, a coding given another
//! code), all with one token, so one Undo takes the whole split back.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai::{answer_items, cut, Rejected, MAX_ANSWERS};
use crate::ai_compare::answer_labels;
use crate::ai_summary::SummaryLeftOut;
use crate::codebook::CodeRow;
use crate::event;
use crate::ops::sha256_hex;
use crate::project::Project;
use crate::search::SearchFilter;
use crate::{Error, Result};

/// Fewer passages than this give a model too little to sort.
pub const MIN_SPLIT_PASSAGES: usize = 6;
/// The most passages one packet holds; the first ones in document order are sent.
pub const MAX_SPLIT_PASSAGES: usize = 200;
/// The most sub-codes an answer may propose.
pub const MAX_SUBCODES: usize = 5;
const MAX_NAME_CHARS: usize = 80;
const MAX_DEFINITION_CHARS: usize = 600;
const MAX_TEXT_CHARS: usize = 600;
const TASK: &str = "split_code";

/// The code to split, and whose codings to look at.
#[derive(Debug, Clone, Deserialize)]
pub struct SplitSpec {
    pub code_id: i64,
    /// Only this coder's codings; every coder's when none is given.
    #[serde(default)]
    pub coder_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitPacket {
    pub run_id: i64,
    /// Exactly the text to take to a chatbot.
    pub prompt: String,
    pub code_id: i64,
    pub code_name: String,
    pub passages: usize,
    pub characters: usize,
    /// Passages of the code beyond the most one packet holds.
    pub more: usize,
    pub left_out: SummaryLeftOut,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitOutcome {
    pub run_id: i64,
    pub packet_id: i64,
    /// Sub-codes the answer proposed.
    pub read: usize,
    /// Sub-codes kept.
    pub groups: usize,
    pub rejected: Vec<Rejected>,
    pub answers: usize,
    pub same_as: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptGroup {
    name: String,
    definition: String,
    /// The passages it takes, by their labels in the packet.
    passages: Vec<String>,
}

/// A passage of the packet, as it is now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitPassage {
    pub item: String,
    pub source_id: i64,
    pub source_name: String,
    pub start: i64,
    pub end: i64,
    pub words: String,
    /// Still coded with the broad code.
    pub coded: bool,
    /// The sub-codes made from this packet that it has now.
    pub moved_to: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProposedSubcode {
    /// Names the proposed sub-code for making it: the run of its answer and its place there.
    pub key: String,
    pub name: String,
    pub definition: String,
    pub items: Vec<String>,
    /// The code made from it, while it is there.
    pub made: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitAnswer {
    pub run_id: i64,
    pub label: String,
    pub model: String,
    pub created_at: String,
    pub groups: Vec<ProposedSubcode>,
    pub refused: Vec<Rejected>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitCheck {
    pub packet_id: i64,
    pub code_id: i64,
    /// The name now; the name it had when the code is gone.
    pub code_name: String,
    /// `active`, `merged`, `retired`, or `deleted`.
    pub code_status: String,
    /// The name or definition changed after the packet was built.
    pub code_changed: bool,
    pub coder_id: Option<i64>,
    pub built_at: String,
    pub passages: Vec<SplitPassage>,
    pub answers: Vec<SplitAnswer>,
    pub room: usize,
}

/// A proposed sub-code the person makes, with the name and definition they settled on and the passages they ticked.
#[derive(Debug, Clone, Deserialize)]
pub struct SplitChoice {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub definition: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MadeSubcode {
    pub key: String,
    pub code_id: i64,
    pub name: String,
    /// Codings moved to it.
    pub moved: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitDone {
    pub made: Vec<MadeSubcode>,
    pub moved: usize,
    /// Ticked passages that no longer have the broad code, so nothing of them was moved.
    pub not_found: usize,
}

fn build_prompt(code: &CodeRow, name: &str, definition: &str, inclusion: &str, exclusion: &str, passages: &[(String, String)]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "You are helping a researcher who thinks the code \"{name}\" in their qualitative codebook has grown too broad. Below is what the \
         codebook says about it and the passages coded with it. Propose two to {MAX_SUBCODES} narrower codes that would each hold passages \
         about one thing, with a short name, a definition another person could apply, and the passages that belong to it. A passage belongs \
         to one narrower code at most; leave it out of all of them if it fits none, and it stays with \"{name}\". Judge only what the passages \
         are about; do not judge the people in them.\n\n"
    ));
    out.push_str(&format!("CODE\n{name}\n"));
    if code.kind == "theme" {
        out.push_str("  (a theme)\n");
    }
    if !definition.is_empty() {
        out.push_str(&format!("  Definition: {definition}\n"));
    }
    if !inclusion.is_empty() {
        out.push_str(&format!("  Use it when: {inclusion}\n"));
    }
    if !exclusion.is_empty() {
        out.push_str(&format!("  Do not use it when: {exclusion}\n"));
    }
    out.push_str("\nPASSAGES\n");
    for (label, words) in passages {
        out.push_str(&format!("[{label}] \"{words}\"\n"));
    }
    out.push_str(&format!(
        "\nANSWER\nReply with only a JSON list of {MAX_SUBCODES} narrower codes at most, in exactly this form:\n\
         [{{\"name\": \"a short name\", \"definition\": \"one or two sentences\", \"passages\": [\"P1\", \"P4\"]}}]\n\
         Name passages by their labels in brackets. Add nothing outside the list.\n"
    ));
    out
}

impl Project {
    /// Builds a packet that asks a model to split one code into narrower ones, and records the run. Nothing is sent.
    pub fn build_split_packet(&mut self, spec: &SplitSpec) -> Result<SplitPacket> {
        self.ensure_writable()?;
        self.refuse_if_offline("no prompt packet can be built for an AI service")?;
        if !self.ai_mode_is_on()? {
            return Err(Error::Invalid("AI is off in this project, so no packet can be built; it can be turned back on in Settings".to_string()));
        }
        let all = self.list_codes()?;
        let code = all.iter().find(|c| c.id == spec.code_id).ok_or(Error::NotFound { what: "code", id: spec.code_id })?;
        if code.status != "active" {
            return Err(Error::Invalid(format!("the code {} is {}, so it is not split", code.name, code.status)));
        }
        if code.kind == "theme" {
            return Err(Error::Invalid(format!("{} is a theme, which groups codes rather than passages; split one of its codes instead", code.name)));
        }
        if code.do_not_share || !code.ai_suggestible {
            return Err(Error::Invalid(format!("{} is marked not to be sent to an AI, so it cannot go in a packet", code.name)));
        }
        if let Some(coder) = spec.coder_id {
            self.conn.query_row("SELECT id FROM coder WHERE id = ?1", [coder], |r| r.get::<_, i64>(0)).optional()?.ok_or(Error::NotFound { what: "coder", id: coder })?;
        }
        let (found, left_out) = self.summary_candidates(&SearchFilter::default(), code.id, spec.coder_id)?;
        if found.len() < MIN_SPLIT_PASSAGES {
            return Err(Error::Invalid(format!(
                "{} has {} passages that may be sent, and a split needs at least {MIN_SPLIT_PASSAGES}; a code with so few is better read than split",
                code.name,
                found.len()
            )));
        }
        let more = found.len().saturating_sub(MAX_SPLIT_PASSAGES);
        let sent: Vec<_> = found.into_iter().take(MAX_SPLIT_PASSAGES).collect();
        let scrubber = self.export_scrubber()?;
        let scrub = |s: &str| scrubber.as_ref().map_or_else(|| s.to_string(), |x| x.scrub(s).into_owned());
        let told: Vec<(String, String)> = sent.iter().enumerate().map(|(i, p)| (format!("P{}", i + 1), scrub(&p.words))).collect();
        let name = scrub(&code.name);
        let prompt = build_prompt(
            code,
            &name,
            &scrub(&cut(&code.definition, MAX_TEXT_CHARS)),
            &scrub(&cut(&code.inclusion_criteria, MAX_TEXT_CHARS)),
            &scrub(&cut(&code.exclusion_criteria, MAX_TEXT_CHARS)),
            &told,
        );
        let units: Vec<Value> = sent
            .iter()
            .zip(&told)
            .map(|(p, (label, words))| json!({ "ref": label, "source_id": p.source_id, "start": p.start, "end": p.end, "words": words }))
            .collect();
        let settings = json!({
            "task": TASK, "code_id": code.id, "version": code.version, "code_name": code.name, "coder_id": spec.coder_id, "names_replaced": scrubber.is_some(),
        });
        let hash = sha256_hex(prompt.as_bytes());
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO ai_run (route, model, settings_json, prompt, prompt_hash, units_sent_json, created_at)
             VALUES ('packet', '', ?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![settings.to_string(), prompt, hash, Value::Array(units).to_string()],
        )?;
        let run_id = tx.last_insert_rowid();
        event::insert(&tx, &self.actor, &self.session, "ai.packet", Some(("ai_run", run_id)), None, Some(&json!({ "task": TASK, "codes": 1, "passages": sent.len(), "prompt_hash": hash })))?;
        tx.commit()?;
        Ok(SplitPacket { run_id, characters: prompt.chars().count(), prompt, code_id: code.id, code_name: code.name.clone(), passages: sent.len(), more, left_out })
    }

    /// The settings of a split packet and the passages it holds.
    fn split_run(&self, run_id: i64) -> Result<(Value, Vec<Value>, String)> {
        let (route, settings, units, created): (String, String, String, String) = self
            .conn
            .query_row("SELECT route, settings_json, units_sent_json, created_at FROM ai_run WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?
            .ok_or(Error::NotFound { what: "AI run", id: run_id })?;
        let settings: Value = serde_json::from_str(&settings)?;
        if route != "packet" || settings["task"] != TASK {
            return Err(Error::Invalid("this is not a packet that asked to split a code".to_string()));
        }
        let units: Value = serde_json::from_str(&units)?;
        Ok((settings, units.as_array().cloned().unwrap_or_default(), created))
    }

    /// Checks proposed sub-codes pasted back for a split packet and keeps those that have a name of their own and passages of the packet.
    /// With `another`, a packet that already has an answer takes a further one. Nothing in the codebook changes.
    pub fn answer_split_packet(&mut self, run_id: i64, model: &str, answer: &str, another: bool) -> Result<SplitOutcome> {
        self.ensure_writable()?;
        let root = self.packet_root(run_id)?;
        let (settings, units, _) = self.split_run(root)?;
        let had = self.check_room(root, another)?;
        let model = model.trim();
        if model.is_empty() {
            return Err(Error::Invalid("say which model gave the answer (for example the chatbot's name and version); it is kept with the run".to_string()));
        }
        let model: String = model.chars().take(100).collect();
        let items = answer_items(answer)?;
        let labels: Vec<String> = units.iter().filter_map(|u| u["ref"].as_str().map(str::to_string)).collect();
        let broad = settings["code_name"].as_str().unwrap_or("").trim().to_lowercase();
        let mut kept: Vec<KeptGroup> = Vec::new();
        let mut taken: HashMap<String, usize> = HashMap::new();
        let mut names: HashSet<String> = HashSet::new();
        let mut rejected: Vec<Rejected> = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let number = i + 1;
            let refuse = |rejected: &mut Vec<Rejected>, passage: &str, code: &str, why: String| rejected.push(Rejected { number, passage: passage.to_string(), code: code.to_string(), why });
            if !item.is_object() {
                refuse(&mut rejected, "", "", "it is not an object with a name, a definition and passages".to_string());
                continue;
            }
            let name = cut(item["name"].as_str().unwrap_or(""), MAX_NAME_CHARS);
            if name.is_empty() {
                refuse(&mut rejected, "", "", "a narrower code has no name".to_string());
                continue;
            }
            if name.to_lowercase() == broad {
                refuse(&mut rejected, "", &name, "a narrower code has the name of the code it would split".to_string());
                continue;
            }
            if names.contains(&name.to_lowercase()) {
                refuse(&mut rejected, "", &name, "two narrower codes have this name".to_string());
                continue;
            }
            if kept.len() >= MAX_SUBCODES {
                refuse(&mut rejected, "", &name, format!("the packet asked for at most {MAX_SUBCODES} narrower codes"));
                continue;
            }
            let named: Vec<String> = match &item["passages"] {
                Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(str::to_string).or_else(|| v.as_i64().map(|n| format!("P{n}")))).collect(),
                Value::String(s) => s.split([',', ' ']).filter(|x| !x.is_empty()).map(str::to_string).collect(),
                _ => Vec::new(),
            };
            let mut passages: Vec<String> = Vec::new();
            for n in &named {
                let bare = n.trim().trim_matches(|c| c == '[' || c == ']').trim();
                let Some(label) = labels.iter().find(|l| l.eq_ignore_ascii_case(bare)).cloned() else {
                    refuse(&mut rejected, bare, &name, format!("there is no passage {} in the packet", if bare.is_empty() { "without a label".to_string() } else { format!("\"{}\"", cut(bare, 30)) }));
                    continue;
                };
                if passages.contains(&label) {
                    continue;
                }
                if let Some(first) = taken.get(&label) {
                    refuse(&mut rejected, &label, &name, format!("{label} is already in {}; a passage goes to one narrower code at most", kept[*first].name));
                    continue;
                }
                passages.push(label);
            }
            if passages.is_empty() {
                refuse(&mut rejected, "", &name, "a narrower code names no passage of the packet".to_string());
                continue;
            }
            for p in &passages {
                taken.insert(p.clone(), kept.len());
            }
            names.insert(name.to_lowercase());
            kept.push(KeptGroup { name, definition: cut(item["definition"].as_str().unwrap_or(""), MAX_DEFINITION_CHARS), passages });
        }
        let same_as = self.same_answer(root, answer)?;
        let run_id = self.run_for_answer(root, had == 0, &model, answer)?;
        let outcome = SplitOutcome { run_id, packet_id: root, read: items.len(), groups: kept.len(), rejected: rejected.clone(), answers: had + 1, same_as };
        let result = json!({ "task": TASK, "read": items.len(), "suggested": kept.len(), "rejected": rejected, "groups": kept });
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

    /// The sub-codes made from a packet and still there, by the key of the proposal each was made from.
    fn made_from(&self, root: i64) -> Result<HashMap<String, i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT json_extract(after_json, '$.key'), target_id FROM event
             WHERE action = 'code.add' AND json_extract(after_json, '$.group_kind') = 'split' AND json_extract(after_json, '$.ai_run') = ?1
               AND id NOT IN (SELECT CAST(json_extract(after_json, '$.undone_event') AS INTEGER) FROM event WHERE action = 'undo')",
        )?;
        let rows: Vec<(Option<String>, i64)> = stmt.query_map([root], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
        let mut out = HashMap::new();
        for (key, id) in rows {
            let there: Option<String> = self.conn.query_row("SELECT status FROM code WHERE id = ?1", [id], |r| r.get(0)).optional()?;
            if let (Some(key), Some(_)) = (key, there) {
                out.insert(key, id);
            }
        }
        Ok(out)
    }

    /// Every answer to a split packet, with each proposed sub-code and the passages of the packet as they are now. Any of its runs may be named.
    pub fn split_check(&self, run_id: i64) -> Result<SplitCheck> {
        let root = self.packet_root(run_id)?;
        let (settings, units, built_at) = self.split_run(root)?;
        let code_id = settings["code_id"].as_i64().unwrap_or(0);
        let coder_id = settings["coder_id"].as_i64();
        let codes: HashMap<i64, CodeRow> = self.list_codes()?.into_iter().map(|c| (c.id, c)).collect();
        let (code_name, code_status, code_changed) = match codes.get(&code_id) {
            Some(c) => (c.name.clone(), c.status.clone(), settings["version"].as_i64() != Some(c.version)),
            None => (settings["code_name"].as_str().unwrap_or("").to_string(), "deleted".to_string(), true),
        };
        let made = self.made_from(root)?;
        let made_ids: Vec<i64> = made.values().copied().collect();
        let mut passages = Vec::with_capacity(units.len());
        for u in &units {
            let (source_id, start, end) = (u["source_id"].as_i64().unwrap_or(0), u["start"].as_i64().unwrap_or(0), u["end"].as_i64().unwrap_or(0));
            let source_name: String = self.conn.query_row("SELECT name FROM source WHERE id = ?1", [source_id], |r| r.get(0)).optional()?.unwrap_or_default();
            let has = |code: i64| -> Result<bool> {
                Ok(self.conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM coding WHERE code_id = ?1 AND source_id = ?2 AND start_offset = ?3 AND end_offset = ?4 AND layer = 'coder' AND (?5 IS NULL OR coder_id = ?5))",
                    params![code, source_id, start, end, coder_id],
                    |r| r.get(0),
                )?)
            };
            let mut moved_to = Vec::new();
            for id in &made_ids {
                if has(*id)? {
                    moved_to.push(codes.get(id).map_or_else(String::new, |c| c.name.clone()));
                }
            }
            passages.push(SplitPassage {
                item: u["ref"].as_str().unwrap_or("").to_string(),
                source_id,
                source_name,
                start,
                end,
                words: u["words"].as_str().unwrap_or("").to_string(),
                coded: has(code_id)?,
                moved_to,
            });
        }
        let mut models = Vec::new();
        let mut answers = Vec::new();
        for id in self.packet_answers(root)? {
            let (model, parsed, created_at): (String, String, String) =
                self.conn.query_row("SELECT model, parsed_result_json, created_at FROM ai_run WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            let parsed: Value = serde_json::from_str(&parsed).unwrap_or(Value::Null);
            let kept: Vec<KeptGroup> = serde_json::from_value(parsed["groups"].clone()).unwrap_or_default();
            let refused: Vec<Rejected> = serde_json::from_value(parsed["rejected"].clone()).unwrap_or_default();
            let groups = kept
                .into_iter()
                .enumerate()
                .map(|(i, g)| {
                    let key = format!("{id}.{}", i + 1);
                    ProposedSubcode { made: made.get(&key).copied(), key, name: g.name, definition: g.definition, items: g.passages }
                })
                .collect();
            models.push(model.clone());
            answers.push(SplitAnswer { run_id: id, label: String::new(), model, created_at, groups, refused });
        }
        for (a, label) in answers.iter_mut().zip(answer_labels(&models)) {
            a.label = label;
        }
        Ok(SplitCheck { packet_id: root, code_id, code_name, code_status, code_changed, coder_id, built_at, passages, room: MAX_ANSWERS.saturating_sub(answers.len()), answers })
    }

    /// Makes the proposed sub-codes the person chose, under the broad code, with the names and definitions they settled on, and moves the
    /// codings of the passages they ticked to them. Everything is checked before anything is made. One Undo takes the whole split back.
    pub fn apply_split(&mut self, run_id: i64, choices: &[SplitChoice]) -> Result<SplitDone> {
        self.ensure_writable()?;
        let check = self.split_check(run_id)?;
        let root = check.packet_id;
        if check.code_status != "active" {
            return Err(Error::Invalid(format!("the code {} is {}, so it is not split", check.code_name, check.code_status)));
        }
        if choices.is_empty() {
            return Err(Error::Invalid("choose at least one narrower code to make".to_string()));
        }
        let proposed: HashMap<&str, &ProposedSubcode> = check.answers.iter().flat_map(|a| &a.groups).map(|g| (g.key.as_str(), g)).collect();
        let passages: HashMap<&str, &SplitPassage> = check.passages.iter().map(|p| (p.item.as_str(), p)).collect();
        let mut names: HashSet<String> = HashSet::new();
        let mut keys: HashSet<&str> = HashSet::new();
        let mut items: HashSet<&str> = HashSet::new();
        for c in choices {
            let Some(g) = proposed.get(c.key.as_str()) else {
                return Err(Error::Invalid(format!("there is no proposed narrower code {} in the answers to this packet", c.key)));
            };
            if g.made.is_some() {
                return Err(Error::Invalid(format!("{} was already made from this proposal", g.name)));
            }
            if !keys.insert(c.key.as_str()) {
                return Err(Error::Invalid(format!("the proposal {} is chosen twice", c.key)));
            }
            let name = c.name.trim();
            if name.is_empty() {
                return Err(Error::Invalid("a narrower code needs a name".to_string()));
            }
            if name.to_lowercase() == check.code_name.trim().to_lowercase() {
                return Err(Error::Invalid(format!("a narrower code cannot have the name of the code it splits, {}", check.code_name)));
            }
            if !names.insert(name.to_lowercase()) {
                return Err(Error::Invalid(format!("two narrower codes are named '{name}'")));
            }
            if c.items.is_empty() {
                return Err(Error::Invalid(format!("tick at least one passage to move to {name}, or leave it out")));
            }
            for item in &c.items {
                if !passages.contains_key(item.as_str()) {
                    return Err(Error::Invalid(format!("there is no passage {item} in this packet")));
                }
                if !items.insert(item.as_str()) {
                    return Err(Error::Invalid(format!("{item} is ticked for two narrower codes; a passage moves to one")));
                }
            }
        }
        let parent_row = self.list_codes()?.into_iter().find(|c| c.id == check.code_id).ok_or(Error::NotFound { what: "code", id: check.code_id })?;
        let coder_id = check.coder_id;
        let tx = self.conn.transaction()?;
        for c in choices {
            let clash: Option<i64> = tx
                .query_row("SELECT id FROM code WHERE status = 'active' AND parent_id = ?1 AND lower(name) = lower(?2)", params![check.code_id, c.name.trim()], |r| r.get(0))
                .optional()?;
            if clash.is_some() {
                return Err(Error::Invalid(format!("there is already a code named '{}' under {}", c.name.trim(), check.code_name)));
            }
        }
        let token: String = tx.query_row("SELECT lower(hex(randomblob(6)))", [], |r| r.get(0))?;
        let mut made = Vec::new();
        let mut ids: Vec<(i64, &SplitChoice)> = Vec::new();
        for c in choices {
            let name = c.name.trim();
            let definition = cut(&c.definition, 4000);
            let id = crate::ids::next_id(&tx, crate::ids::Kind::Code)?;
            // A sub-code takes the broad code's color and rating, so a coding keeps its rating when it moves.
            tx.execute(
                "INSERT INTO code (id, name, parent_id, kind, color, definition, inclusion_criteria, exclusion_criteria, exclusive_group, rated, rating_label, rating_low, rating_high, created_at)
                 VALUES (?1, ?2, ?3, 'code', ?4, ?5, '', '', '', ?6, ?7, ?8, ?9, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
                params![id, name, check.code_id, parent_row.color, definition, parent_row.rated as i64, parent_row.rating_label, parent_row.rating_low, parent_row.rating_high],
            )?;
            event::insert(
                &tx,
                &self.actor,
                &self.session,
                "code.add",
                Some(("code", id)),
                None,
                Some(&json!({ "name": name, "parent_id": check.code_id, "kind": "code", "definition": definition, "group": token, "group_kind": "split", "ai_run": root, "key": c.key })),
            )?;
            ids.push((id, c));
        }
        let mut moved = 0;
        let mut not_found = 0;
        for (id, c) in &ids {
            let mut here = 0;
            for item in &c.items {
                let p = passages[item.as_str()];
                let mut stmt = tx.prepare(
                    "SELECT id FROM coding WHERE code_id = ?1 AND source_id = ?2 AND start_offset = ?3 AND end_offset = ?4 AND layer = 'coder' AND (?5 IS NULL OR coder_id = ?5) ORDER BY id",
                )?;
                let codings: Vec<i64> = stmt.query_map(params![check.code_id, p.source_id, p.start, p.end, coder_id], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
                if codings.is_empty() {
                    not_found += 1;
                    continue;
                }
                for coding in codings {
                    tx.execute("UPDATE coding SET code_id = ?1 WHERE id = ?2", params![id, coding])?;
                    event::insert(
                        &tx,
                        &self.actor,
                        &self.session,
                        "coding.change_code",
                        Some(("coding", coding)),
                        Some(&json!({ "code_id": check.code_id })),
                        Some(&json!({ "code_id": id, "group": token, "group_kind": "split", "ai_run": root })),
                    )?;
                    here += 1;
                }
            }
            moved += here;
            made.push(MadeSubcode { key: c.key.clone(), code_id: *id, name: c.name.trim().to_string(), moved: here });
        }
        if moved == 0 {
            return Err(Error::Invalid(format!("none of the ticked passages has {} any more, so nothing was split", parent_row.name)));
        }
        tx.commit()?;
        Ok(SplitDone { made, moved, not_found })
    }
}
