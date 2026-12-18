//! A check of the codebook through a prompt packet (decision 214). The packet holds codes only: each one's name, where it sits in the tree,
//! its definition and when to use it and when not. A tick adds up to three short passages coded with each code; without it no word of any
//! document is sent, so the check can be used where the documents may not leave the computer.
//!
//! The model answers with findings: two or more codes that overlap, a definition too thin to apply, a code that does not say when not to
//! use it, or one that is unclear. What rules can find without a model (a code with no definition, a code that says nothing about when not
//! to use it) is listed first and is not asked of the model, so a finding that only repeats it is refused. A suggested wording is shown
//! beside the present one and is never put in by itself: the person writes what they want, so the codebook's history says who wrote it.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai::{answer_items, cut, Rejected, MAX_ANSWERS};
use crate::ai_compare::answer_labels;
use crate::codebook::CodeRow;
use crate::event;
use crate::ops::sha256_hex;
use crate::project::Project;
use crate::search::SearchFilter;
use crate::{Error, Result};

/// The most codes one packet holds; a larger codebook is checked a branch at a time.
pub const MAX_CHECK_CODES: usize = 300;
/// The most findings an answer may make; the rest are refused.
pub const MAX_FINDINGS: usize = 40;
/// The coded passages sent with each code when examples are asked for.
pub const EXAMPLES_PER_CODE: usize = 3;
const MAX_EXAMPLE_CHARS: usize = 300;
const MAX_TEXT_CHARS: usize = 600;
const MAX_WHY_CHARS: usize = 600;
const MAX_SUGGESTION_CHARS: usize = 800;
const TASK: &str = "check_codebook";
/// The problems a finding may name.
pub const PROBLEMS: [&str; 4] = ["overlap", "thin", "no_limits", "unclear"];

/// Which codes to check.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CodebookCheckSpec {
    /// Only this code and the codes under it; the whole codebook when none is given.
    #[serde(default)]
    pub parent_id: Option<i64>,
    /// Up to three short passages coded with each code go with it.
    #[serde(default)]
    pub examples: bool,
}

/// A code that rules find wanting, without a model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodebookGap {
    pub code_id: i64,
    pub code_name: String,
    /// `no_definition`, or `no_limits` for a code with a definition that says nothing about when not to use it.
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodebookPacket {
    pub run_id: i64,
    /// Exactly the text to take to a chatbot.
    pub prompt: String,
    pub codes: usize,
    pub characters: usize,
    /// Coded passages sent as examples (none unless they were asked for).
    pub examples: usize,
    /// Codes marked do not share or not for AI, kept out by name.
    pub left_out: Vec<String>,
    /// What rules found without a model, among the codes sent.
    pub gaps: Vec<CodebookGap>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodebookOutcome {
    pub run_id: i64,
    pub packet_id: i64,
    /// Findings the answer made.
    pub read: usize,
    /// Findings kept.
    pub findings: usize,
    pub rejected: Vec<Rejected>,
    pub answers: usize,
    pub same_as: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptFinding {
    /// The codes it names, by their labels in the packet.
    codes: Vec<String>,
    problem: String,
    why: String,
    suggestion: String,
}

/// A code a finding names, as it is now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckedCode {
    pub item: String,
    pub code_id: i64,
    /// The name now; the name it had when the code is gone.
    pub name: String,
    /// `active`, `merged`, `retired`, or `deleted`.
    pub status: String,
    pub definition: String,
    pub inclusion_criteria: String,
    pub exclusion_criteria: String,
    /// The name or definition changed after the packet was built.
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckFinding {
    /// Names the finding for setting it aside: the run of its answer and its place there.
    pub key: String,
    pub problem: String,
    pub why: String,
    /// A wording the model suggests; empty when it gave none. Never put in by itself.
    pub suggestion: String,
    pub codes: Vec<CheckedCode>,
    pub set_aside: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckAnswer {
    pub run_id: i64,
    pub label: String,
    pub model: String,
    pub created_at: String,
    pub findings: Vec<CheckFinding>,
    pub refused: Vec<Rejected>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodebookCheck {
    pub packet_id: i64,
    pub codes: usize,
    pub examples: bool,
    /// The code whose branch was checked; none for the whole codebook.
    pub branch: Option<String>,
    pub built_at: String,
    /// What rules find now among the codes of the packet, without a model.
    pub gaps: Vec<CodebookGap>,
    pub answers: Vec<CheckAnswer>,
    pub room: usize,
}

/// A problem word as a model may write it ("no limits", "No-Limits"), or none when it is not one of the four.
fn problem_word(raw: &str) -> Option<&'static str> {
    let folded = raw.trim().to_lowercase().replace([' ', '-'], "_");
    PROBLEMS.into_iter().find(|p| *p == folded)
}

/// The codes in tree order: each parent before its children, siblings in the order the codebook shows them.
fn tree_order(codes: &[CodeRow]) -> Vec<&CodeRow> {
    let mut children: HashMap<Option<i64>, Vec<&CodeRow>> = HashMap::new();
    let ids: HashSet<i64> = codes.iter().map(|c| c.id).collect();
    for c in codes {
        // A code whose parent is not among these starts a tree of its own.
        let parent = c.parent_id.filter(|p| ids.contains(p));
        children.entry(parent).or_default().push(c);
    }
    for list in children.values_mut() {
        list.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    }
    let mut out = Vec::with_capacity(codes.len());
    let mut stack: Vec<&CodeRow> = children.get(&None).map(|l| l.iter().rev().copied().collect()).unwrap_or_default();
    while let Some(c) = stack.pop() {
        out.push(c);
        if let Some(kids) = children.get(&Some(c.id)) {
            stack.extend(kids.iter().rev().copied());
        }
    }
    out
}

fn gaps_of(codes: &[&CodeRow]) -> Vec<CodebookGap> {
    let mut out = Vec::new();
    for c in codes {
        if c.definition.trim().is_empty() {
            out.push(CodebookGap { code_id: c.id, code_name: c.name.clone(), problem: "no_definition".to_string() });
        } else if c.exclusion_criteria.trim().is_empty() {
            out.push(CodebookGap { code_id: c.id, code_name: c.name.clone(), problem: "no_limits".to_string() });
        }
    }
    out
}

struct Told {
    label: String,
    name: String,
    parent: Option<String>,
    theme: bool,
    definition: String,
    inclusion: String,
    exclusion: String,
    examples: Vec<String>,
}

fn build_prompt(codes: &[Told], examples: bool) -> String {
    let mut out = String::new();
    out.push_str(
        "You are helping a researcher check the codebook of a qualitative study before others use it. Below are the codes, each with what the \
         codebook says about it. Find codes whose definitions overlap, so that one passage could fit either; definitions too thin for another \
         person to apply the code the same way; codes whose limits leave room for passages that belong to another code or to none; and codes \
         that are unclear. Judge only the codebook as written; do not judge the research or the people in it.\n\n",
    );
    out.push_str(
        "Some gaps were already found without you: a code marked (no definition) has none, and a code marked (no limits written) says nothing \
         about when not to use it. Do not report those again; report only what reading the definitions shows.\n\n",
    );
    out.push_str("CODES\n");
    for c in codes {
        out.push_str(&format!("[{}] {}", c.label, c.name));
        if c.theme {
            out.push_str(" (a theme that groups the codes under it)");
        }
        if let Some(p) = &c.parent {
            out.push_str(&format!(" (under {p})"));
        }
        out.push('\n');
        // What is written is sent even when the definition is not; the marks say what rules found.
        if c.definition.is_empty() {
            out.push_str("  (no definition)\n");
        } else {
            out.push_str(&format!("  Definition: {}\n", c.definition));
        }
        if !c.inclusion.is_empty() {
            out.push_str(&format!("  Use it when: {}\n", c.inclusion));
        }
        if !c.exclusion.is_empty() {
            out.push_str(&format!("  Do not use it when: {}\n", c.exclusion));
        } else if !c.definition.is_empty() {
            out.push_str("  (no limits written)\n");
        }
        for e in &c.examples {
            out.push_str(&format!("  Coded example: \"{e}\"\n"));
        }
    }
    if examples {
        out.push_str("\nThe coded examples are passages the researcher coded with the code; they show how it has been used so far.\n");
    }
    out.push_str(&format!(
        "\nANSWER\nReply with only a JSON list of at most {MAX_FINDINGS} findings, in exactly this form:\n\
         [{{\"codes\": [\"C1\", \"C2\"], \"problem\": \"overlap\", \"why\": \"one or two sentences\", \"suggestion\": \"a better wording, or how to tell them apart\"}}]\n\
         \"problem\" is one of: overlap (name two or more codes), thin, no_limits, unclear (name one code each). Name codes by their labels in \
         brackets. \"suggestion\" may be empty. Reply with [] if you find nothing. Add nothing outside the list.\n"
    ));
    out
}

impl Project {
    /// The active codes a check would hold: the whole codebook, or one code and the codes under it.
    fn check_scope(&self, parent_id: Option<i64>) -> Result<(Vec<CodeRow>, Option<String>)> {
        let all = self.list_codes()?;
        let Some(top) = parent_id else {
            return Ok((all.into_iter().filter(|c| c.status == "active").collect(), None));
        };
        let root = all.iter().find(|c| c.id == top).ok_or(Error::NotFound { what: "code", id: top })?;
        if root.status != "active" {
            return Err(Error::Invalid(format!("the code {} is {}, so its branch is not checked", root.name, root.status)));
        }
        let name = root.name.clone();
        let mut wanted: HashSet<i64> = HashSet::from([top]);
        loop {
            let before = wanted.len();
            for c in &all {
                if c.parent_id.is_some_and(|p| wanted.contains(&p)) {
                    wanted.insert(c.id);
                }
            }
            if wanted.len() == before {
                break;
            }
        }
        Ok((all.into_iter().filter(|c| c.status == "active" && wanted.contains(&c.id)).collect(), Some(name)))
    }

    /// What rules find without a model: codes with no definition, and codes that say nothing about when not to use them.
    pub fn codebook_gaps(&self, parent_id: Option<i64>) -> Result<Vec<CodebookGap>> {
        let (codes, _) = self.check_scope(parent_id)?;
        Ok(gaps_of(&tree_order(&codes)))
    }

    /// Builds a packet that asks a model to check the codebook, and records the run. Nothing is sent.
    pub fn build_codebook_packet(&mut self, spec: &CodebookCheckSpec) -> Result<CodebookPacket> {
        self.ensure_writable()?;
        self.refuse_if_offline("no prompt packet can be built for an AI service")?;
        if !self.ai_mode_is_on()? {
            return Err(Error::Invalid("AI is off in this project, so no packet can be built; it can be turned back on in Settings".to_string()));
        }
        let (scope, branch) = self.check_scope(spec.parent_id)?;
        let ordered = tree_order(&scope);
        let (sent, left_out): (Vec<&CodeRow>, Vec<&CodeRow>) = ordered.into_iter().partition(|c| !c.do_not_share && c.ai_suggestible);
        if sent.len() < 2 {
            return Err(Error::Invalid(if branch.is_some() {
                "a branch needs at least two codes that may be put in a packet to be checked".to_string()
            } else {
                "the codebook needs at least two codes that may be put in a packet to be checked".to_string()
            }));
        }
        if sent.len() > MAX_CHECK_CODES {
            return Err(Error::Invalid(format!("the codebook has {} codes to send, more than the {MAX_CHECK_CODES} one packet holds; check it a branch at a time", sent.len())));
        }
        let scrubber = self.export_scrubber()?;
        let scrub = |s: &str| scrubber.as_ref().map_or_else(|| s.to_string(), |x| x.scrub(s).into_owned());
        let names: HashMap<i64, &str> = scope.iter().map(|c| (c.id, c.name.as_str())).collect();
        let shared: HashSet<i64> = sent.iter().map(|c| c.id).collect();
        let mut told = Vec::with_capacity(sent.len());
        let mut example_count = 0;
        for (i, c) in sent.iter().enumerate() {
            let mut examples = Vec::new();
            if spec.examples && c.kind != "theme" {
                let (passages, _) = self.summary_candidates(&SearchFilter::default(), c.id, None)?;
                for p in passages.into_iter().filter(|p| p.words.chars().count() <= MAX_EXAMPLE_CHARS).take(EXAMPLES_PER_CODE) {
                    examples.push(scrub(&p.words));
                }
            }
            example_count += examples.len();
            told.push(Told {
                label: format!("C{}", i + 1),
                name: scrub(&c.name),
                // A parent marked do not share is not named.
                parent: c.parent_id.filter(|p| shared.contains(p)).and_then(|p| names.get(&p)).map(|n| scrub(n)),
                theme: c.kind == "theme",
                definition: scrub(&cut(&c.definition, MAX_TEXT_CHARS)),
                inclusion: scrub(&cut(&c.inclusion_criteria, MAX_TEXT_CHARS)),
                exclusion: scrub(&cut(&c.exclusion_criteria, MAX_TEXT_CHARS)),
                examples,
            });
        }
        let prompt = build_prompt(&told, spec.examples);
        let units: Vec<Value> = sent
            .iter()
            .zip(&told)
            .map(|(c, t)| {
                json!({
                    "ref": t.label, "code_id": c.id, "version": c.version, "name": c.name, "sent_name": t.name,
                    "no_definition": t.definition.is_empty(), "no_limits": t.exclusion.is_empty(), "examples": t.examples.len(),
                })
            })
            .collect();
        let code_ids: Vec<i64> = sent.iter().map(|c| c.id).collect();
        let settings = json!({
            "task": TASK, "code_ids": code_ids, "parent_id": spec.parent_id, "examples": spec.examples, "names_replaced": scrubber.is_some(),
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
            Some(&json!({ "task": TASK, "codes": sent.len(), "passages": example_count, "prompt_hash": hash })),
        )?;
        tx.commit()?;
        Ok(CodebookPacket {
            run_id,
            characters: prompt.chars().count(),
            prompt,
            codes: sent.len(),
            examples: example_count,
            left_out: left_out.iter().map(|c| c.name.clone()).collect(),
            gaps: gaps_of(&sent),
        })
    }

    /// The settings of a codebook packet and the codes it holds.
    fn codebook_run(&self, run_id: i64) -> Result<(Value, Vec<Value>, String)> {
        let (route, settings, units, created): (String, String, String, String) = self
            .conn
            .query_row("SELECT route, settings_json, units_sent_json, created_at FROM ai_run WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?
            .ok_or(Error::NotFound { what: "AI run", id: run_id })?;
        let settings: Value = serde_json::from_str(&settings)?;
        if route != "packet" || settings["task"] != TASK {
            return Err(Error::Invalid("this is not a packet that asked for a check of the codebook".to_string()));
        }
        let units: Value = serde_json::from_str(&units)?;
        Ok((settings, units.as_array().cloned().unwrap_or_default(), created))
    }

    /// Checks findings pasted back for a codebook packet and keeps those that name codes of the packet and a known problem. With `another`,
    /// a packet that already has an answer takes a further one. Nothing in the codebook changes.
    pub fn answer_codebook_packet(&mut self, run_id: i64, model: &str, answer: &str, another: bool) -> Result<CodebookOutcome> {
        self.ensure_writable()?;
        let root = self.packet_root(run_id)?;
        let (_, units, _) = self.codebook_run(root)?;
        let had = self.check_room(root, another)?;
        let model = model.trim();
        if model.is_empty() {
            return Err(Error::Invalid("say which model gave the answer (for example the chatbot's name and version); it is kept with the run".to_string()));
        }
        let model: String = model.chars().take(100).collect();
        let items = answer_items(answer)?;
        // A code is named by its label, or by its name as the packet sent it when that name is the only one of its kind.
        let labels: Vec<String> = units.iter().filter_map(|u| u["ref"].as_str().map(str::to_string)).collect();
        let mut by_name: HashMap<String, Option<String>> = HashMap::new();
        for u in &units {
            if let (Some(label), Some(name)) = (u["ref"].as_str(), u["sent_name"].as_str()) {
                by_name.entry(name.trim().to_lowercase()).and_modify(|v| *v = None).or_insert_with(|| Some(label.to_string()));
            }
        }
        let flag = |label: &str, what: &str| units.iter().any(|u| u["ref"].as_str() == Some(label) && u[what] == true);
        let sent_name = |label: &str| units.iter().find(|u| u["ref"].as_str() == Some(label)).and_then(|u| u["sent_name"].as_str()).unwrap_or(label).to_string();
        let mut kept: Vec<KeptFinding> = Vec::new();
        let mut seen: HashSet<(String, Vec<String>)> = HashSet::new();
        let mut rejected: Vec<Rejected> = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let number = i + 1;
            let refuse = |rejected: &mut Vec<Rejected>, code: &str, why: String| rejected.push(Rejected { number, passage: String::new(), code: code.to_string(), why });
            if !item.is_object() {
                refuse(&mut rejected, "", "it is not an object with codes, a problem and why".to_string());
                continue;
            }
            let raw_problem = item["problem"].as_str().unwrap_or("");
            let Some(problem) = problem_word(raw_problem) else {
                refuse(&mut rejected, "", format!("\"{}\" is not one of the problems the packet named (overlap, thin, no_limits, unclear)", cut(raw_problem, 60)));
                continue;
            };
            let named: Vec<String> = match &item["codes"] {
                Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                Value::String(s) => vec![s.clone()],
                _ => Vec::new(),
            };
            let mut codes: Vec<String> = Vec::new();
            let mut unknown = None;
            for n in &named {
                let bare = n.trim().trim_matches(|c| c == '[' || c == ']').trim();
                let label = labels.iter().find(|l| l.eq_ignore_ascii_case(bare)).cloned().or_else(|| by_name.get(&bare.to_lowercase()).cloned().flatten());
                match label {
                    Some(l) if !codes.contains(&l) => codes.push(l),
                    Some(_) => {}
                    None => {
                        unknown = Some(bare.to_string());
                        break;
                    }
                }
            }
            if let Some(u) = unknown {
                refuse(&mut rejected, &u, format!("there is no code {} in the packet", if u.is_empty() { "without a name".to_string() } else { format!("\"{}\"", cut(&u, 60)) }));
                continue;
            }
            if codes.is_empty() {
                refuse(&mut rejected, "", "a finding does not name a code".to_string());
                continue;
            }
            if problem == "overlap" && codes.len() < 2 {
                refuse(&mut rejected, &codes[0], "an overlap names two codes or more".to_string());
                continue;
            }
            if problem != "overlap" && codes.len() > 1 {
                refuse(&mut rejected, &codes[0], format!("a finding of {problem} names one code; give each code a finding of its own"));
                continue;
            }
            if problem == "thin" && flag(&codes[0], "no_definition") {
                refuse(&mut rejected, &codes[0], format!("{} has no definition; that was already found without a model", sent_name(&codes[0])));
                continue;
            }
            if problem == "no_limits" && (flag(&codes[0], "no_limits") || flag(&codes[0], "no_definition")) {
                refuse(&mut rejected, &codes[0], format!("{} says nothing about when not to use it; that was already found without a model", sent_name(&codes[0])));
                continue;
            }
            let why = cut(item["why"].as_str().unwrap_or(""), MAX_WHY_CHARS);
            if why.is_empty() {
                refuse(&mut rejected, &codes[0], "a finding does not say why".to_string());
                continue;
            }
            let mut key = codes.clone();
            key.sort();
            if !seen.insert((problem.to_string(), key)) {
                refuse(&mut rejected, &codes[0], "the same finding was made twice".to_string());
                continue;
            }
            if kept.len() >= MAX_FINDINGS {
                refuse(&mut rejected, &codes[0], format!("the packet asked for at most {MAX_FINDINGS} findings"));
                continue;
            }
            kept.push(KeptFinding { codes, problem: problem.to_string(), why, suggestion: cut(item["suggestion"].as_str().unwrap_or(""), MAX_SUGGESTION_CHARS) });
        }
        let same_as = self.same_answer(root, answer)?;
        let run_id = self.run_for_answer(root, had == 0, &model, answer)?;
        let outcome = CodebookOutcome { run_id, packet_id: root, read: items.len(), findings: kept.len(), rejected: rejected.clone(), answers: had + 1, same_as };
        let result = json!({ "task": TASK, "read": items.len(), "suggested": kept.len(), "rejected": rejected, "findings": kept });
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

    /// Every answer to a codebook packet, with each finding beside the codes it names as they are now. Any of its runs may be named.
    pub fn codebook_check(&self, run_id: i64) -> Result<CodebookCheck> {
        let root = self.packet_root(run_id)?;
        let (settings, units, built_at) = self.codebook_run(root)?;
        let root_parsed: String = self.conn.query_row("SELECT parsed_result_json FROM ai_run WHERE id = ?1", [root], |r| r.get(0))?;
        let root_parsed: Value = serde_json::from_str(&root_parsed).unwrap_or(Value::Null);
        let aside: HashSet<String> = root_parsed["set_aside"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_string)).collect();
        let all: HashMap<i64, CodeRow> = self.list_codes()?.into_iter().map(|c| (c.id, c)).collect();
        let code_now = |item: &str| -> Option<CheckedCode> {
            let u = units.iter().find(|u| u["ref"].as_str() == Some(item))?;
            let code_id = u["code_id"].as_i64()?;
            Some(match all.get(&code_id) {
                Some(c) => CheckedCode {
                    item: item.to_string(),
                    code_id,
                    name: c.name.clone(),
                    status: c.status.clone(),
                    definition: c.definition.clone(),
                    inclusion_criteria: c.inclusion_criteria.clone(),
                    exclusion_criteria: c.exclusion_criteria.clone(),
                    changed: u["version"].as_i64() != Some(c.version),
                },
                None => CheckedCode {
                    item: item.to_string(),
                    code_id,
                    name: u["name"].as_str().unwrap_or("").to_string(),
                    status: "deleted".to_string(),
                    definition: String::new(),
                    inclusion_criteria: String::new(),
                    exclusion_criteria: String::new(),
                    changed: true,
                },
            })
        };
        let mut models = Vec::new();
        let mut answers = Vec::new();
        for id in self.packet_answers(root)? {
            let (model, parsed, created_at): (String, String, String) =
                self.conn.query_row("SELECT model, parsed_result_json, created_at FROM ai_run WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            let parsed: Value = serde_json::from_str(&parsed).unwrap_or(Value::Null);
            let kept: Vec<KeptFinding> = serde_json::from_value(parsed["findings"].clone()).unwrap_or_default();
            let refused: Vec<Rejected> = serde_json::from_value(parsed["rejected"].clone()).unwrap_or_default();
            let findings = kept
                .into_iter()
                .enumerate()
                .map(|(i, f)| {
                    let key = format!("{id}.{}", i + 1);
                    CheckFinding {
                        set_aside: aside.contains(&key),
                        key,
                        problem: f.problem,
                        why: f.why,
                        suggestion: f.suggestion,
                        codes: f.codes.iter().filter_map(|c| code_now(c)).collect(),
                    }
                })
                .collect();
            models.push(model.clone());
            answers.push(CheckAnswer { run_id: id, label: String::new(), model, created_at, findings, refused });
        }
        for (a, label) in answers.iter_mut().zip(answer_labels(&models)) {
            a.label = label;
        }
        let in_packet: Vec<&CodeRow> = units.iter().filter_map(|u| u["code_id"].as_i64()).filter_map(|id| all.get(&id)).filter(|c| c.status == "active").collect();
        let branch = settings["parent_id"].as_i64().map(|id| all.get(&id).map_or_else(|| format!("code {id}"), |c| c.name.clone()));
        Ok(CodebookCheck {
            packet_id: root,
            codes: units.len(),
            examples: settings["examples"] == true,
            branch,
            built_at,
            gaps: gaps_of(&in_packet),
            room: MAX_ANSWERS.saturating_sub(answers.len()),
            answers,
        })
    }

    /// Notes that the person looked at a finding and sets it aside, or (with `aside` false) that it is open again. The codebook is not touched.
    pub fn set_aside_finding(&mut self, run_id: i64, key: &str, aside: bool) -> Result<CodebookCheck> {
        self.ensure_writable()?;
        let check = self.codebook_check(run_id)?;
        let root = check.packet_id;
        if !check.answers.iter().flat_map(|a| &a.findings).any(|f| f.key == key) {
            return Err(Error::Invalid(format!("there is no finding {key} in the answers to this packet")));
        }
        let parsed: String = self.conn.query_row("SELECT parsed_result_json FROM ai_run WHERE id = ?1", [root], |r| r.get(0))?;
        let mut parsed: Value = serde_json::from_str(&parsed)?;
        let mut keys: Vec<String> = parsed["set_aside"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_string)).filter(|k| k != key).collect();
        if aside {
            keys.push(key.to_string());
        }
        parsed["set_aside"] = json!(keys);
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE ai_run SET parsed_result_json = ?1 WHERE id = ?2", params![parsed.to_string(), root])?;
        // The answer's own event kind, which Undo leaves alone: the mark is taken off with the same button that put it on.
        event::insert(&tx, &self.actor, &self.session, "ai.answer", Some(("ai_run", root)), None, Some(&json!({ "task": TASK, "decision": if aside { "set_aside" } else { "open" }, "item": key })))?;
        tx.commit()?;
        self.codebook_check(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_word_is_read_as_a_model_may_write_it() {
        assert_eq!(problem_word("No limits"), Some("no_limits"));
        assert_eq!(problem_word(" no-limits "), Some("no_limits"));
        assert_eq!(problem_word("OVERLAP"), Some("overlap"));
        assert_eq!(problem_word("vague"), None);
        assert_eq!(problem_word(""), None);
    }
}
