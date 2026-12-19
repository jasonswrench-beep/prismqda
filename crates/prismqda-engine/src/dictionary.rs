//! A dictionary of one's own (decisions 223 and 224, idea 5 of `docs/planning/AI-AND-TEXT-IDEAS.md`): categories such as *Money* that
//! gather words, phrases and patterns (*fare*, *cost of living*, *pric\**), with entries that rule a match out (*free* in Money, but not in
//! *free time*). Kept in the project (format 17), read and written as CSV, and filled from a SKOS vocabulary in a Turtle file.
//!
//! A category is not tied to a code. Its counts are counts of matched words, shown by document and case and, when the person asks, kept
//! as variables of cases; Auto Code can take its entries as a search, and the person chooses the code and decides each suggestion. What a
//! person coded is never mixed with what a list of words matched.
//!
//! Matching reads words as the word count does (letters and digits, in lower case), so it needs no dictionary of English and works the
//! same in any language written with spaces. Changes to the dictionary are recorded in the log but are not undone with Undo: a category
//! is edited back the way it was edited.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::event;
use crate::project::Project;
use crate::search::SearchFilter;
use crate::text_analytics::{wanted_words, Wanted};
use crate::variables::{CellChange, VariableSpec};
use crate::{Error, Result};

/// The most categories and the most entries of one category, so a pasted file of the wrong kind cannot fill the project.
pub const MAX_CATEGORIES: usize = 500;
pub const MAX_ENTRIES: usize = 2_000;
/// What a variable made from a category's counts is called: this, then the category's name.
pub const VARIABLE_PREFIX: &str = "Dictionary: ";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DictEntry {
    pub id: i64,
    pub entry: String,
    /// `word`, `phrase`, or `pattern` (with * or ?).
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DictCategory {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub entries: Vec<DictEntry>,
    /// Entries that rule a match out.
    pub rule_out: Vec<DictEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dictionary {
    /// By name.
    pub categories: Vec<DictCategory>,
    /// The project's own words and phrases to leave out of a count of words, phrases and topics.
    pub leave_out: Vec<String>,
}

/// A category as the person writes it: the whole of it, which replaces what it was.
#[derive(Debug, Clone, Deserialize)]
pub struct CategorySpec {
    /// The category to change; none for a new one.
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub entries: Vec<String>,
    #[serde(default)]
    pub rule_out: Vec<String>,
}

/// What a file of categories would add, or added.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct DictImport {
    pub categories: Vec<ImportedCategory>,
    /// Lines or concepts that could not be read, in words.
    pub problems: Vec<String>,
    /// True when it was added to the project; false for a look before adding.
    pub applied: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportedCategory {
    pub name: String,
    /// True when the project has no category of that name yet.
    pub new: bool,
    /// Entries it would add, and entries the category has already.
    pub entries: usize,
    pub known: usize,
    pub rule_out: usize,
}

fn yes() -> bool {
    true
}

/// What to count.
#[derive(Debug, Clone, Deserialize)]
pub struct DictCountSpec {
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Only these categories; every one by default.
    #[serde(default)]
    pub category_ids: Vec<i64>,
    /// Read only the passages that can be coded (the default).
    #[serde(default = "yes")]
    pub codable_only: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CategoryCount {
    pub id: i64,
    pub name: String,
    /// How many times its entries matched, and in how many passages, documents and cases.
    pub matches: usize,
    pub passages: usize,
    pub documents: usize,
    pub cases: usize,
    /// Matches left out because they lay inside an entry that rules them out.
    pub ruled_out: usize,
    /// Each entry that matched and how often, the commonest first.
    pub by_entry: Vec<(String, usize)>,
}

/// One document or case: its words, and the matches of each category in the order of `DictCounts::categories`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CountRow {
    pub id: i64,
    pub name: String,
    pub words: usize,
    pub matches: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DictCounts {
    pub categories: Vec<CategoryCount>,
    pub documents: Vec<CountRow>,
    /// Only cases that hold something that was read.
    pub cases: Vec<CountRow>,
    pub passages: usize,
    pub words: usize,
}

/// What became of making variables of cases from the counts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DictVariables {
    /// The variables made or brought up to date, by name.
    pub variables: Vec<String>,
    pub cases: usize,
}

/// The kind of an entry, from how it is written.
fn kind_of(entry: &str) -> &'static str {
    if entry.contains(['*', '?']) {
        "pattern"
    } else if entry.split_whitespace().count() > 1 {
        "phrase"
    } else {
        "word"
    }
}

/// An entry as kept: its words with single spaces, or a refusal in words.
fn clean_entry(raw: &str) -> Result<Option<String>> {
    let entry = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if entry.is_empty() {
        return Ok(None);
    }
    let words = wanted_words(&entry).map_err(|e| Error::Invalid(format!("{entry}: {e}")))?;
    if words.is_empty() {
        return Err(Error::Invalid(format!("{entry} has no letters or digits to match")));
    }
    if words.len() > 8 {
        return Err(Error::Invalid(format!("{entry} is longer than eight words; an entry is a word or a short phrase")));
    }
    Ok(Some(entry))
}

/// Entries cleaned, each once whatever its capitals.
fn clean_list(raw: &[String]) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for r in raw {
        if let Some(e) = clean_entry(r)? {
            if seen.insert(e.to_lowercase()) {
                out.push(e);
            }
        }
    }
    if out.len() > MAX_ENTRIES {
        return Err(Error::Invalid(format!("a category holds at most {MAX_ENTRIES} entries")));
    }
    Ok(out)
}

/// A category ready to match: each entry as a run of wanted words.
pub(crate) struct Matcher {
    entries: Vec<(String, Vec<Wanted>)>,
    rule_out: Vec<Vec<Wanted>>,
}

impl Matcher {
    pub(crate) fn new(c: &DictCategory) -> Matcher {
        let compile = |e: &DictEntry| wanted_words(&e.entry).unwrap_or_default();
        Matcher { entries: c.entries.iter().map(|e| (e.entry.clone(), compile(e))).filter(|(_, w)| !w.is_empty()).collect(), rule_out: c.rule_out.iter().map(compile).filter(|w| !w.is_empty()).collect() }
    }

    fn at(run: &[Wanted], words: &[String], i: usize) -> bool {
        i + run.len() <= words.len() && run.iter().zip(&words[i..]).all(|(w, word)| w.is(word))
    }

    /// The matches in a run of words: for each, the entry and where it starts and ends. A match inside a longer match of the same category
    /// is counted once, as the longer one; a match inside an entry that rules it out is not counted. Returns the matches and how many were
    /// ruled out.
    pub(crate) fn find(&self, words: &[String]) -> (Vec<(usize, usize, usize)>, usize) {
        let mut spans: Vec<(usize, usize, usize)> = Vec::new();
        for (n, (_, run)) in self.entries.iter().enumerate() {
            for i in 0..words.len() {
                if Self::at(run, words, i) {
                    spans.push((i, i + run.len(), n));
                }
            }
        }
        let mut ruled: Vec<(usize, usize)> = Vec::new();
        for run in &self.rule_out {
            for i in 0..words.len() {
                if Self::at(run, words, i) {
                    ruled.push((i, i + run.len()));
                }
            }
        }
        let before = spans.len();
        spans.retain(|(a, b, _)| !ruled.iter().any(|(ra, rb)| ra <= a && b <= rb));
        let ruled_out = before - spans.len();
        // The longest first, so a shorter match inside it is dropped.
        spans.sort_by(|x, y| (y.1 - y.0).cmp(&(x.1 - x.0)).then(x.0.cmp(&y.0)));
        let mut kept: Vec<(usize, usize, usize)> = Vec::new();
        for s in spans {
            if !kept.iter().any(|k| k.0 <= s.0 && s.1 <= k.1) {
                kept.push(s);
            }
        }
        kept.sort_unstable();
        (kept, ruled_out)
    }

    pub(crate) fn entry(&self, n: usize) -> &str {
        &self.entries[n].0
    }
}

/// The fields of one line of a CSV file. A field in double quotes may hold commas, line breaks and doubled quotes.
fn csv_records(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') if field.is_empty() => quoted = true,
            (false, ',') | (false, ';') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|f| !f.trim().is_empty()));
    rows
}

fn csv_field(s: &str) -> String {
    if s.contains([',', ';', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// One category gathered from a file before it is added.
#[derive(Default)]
struct Gathered {
    description: String,
    entries: Vec<String>,
    rule_out: Vec<String>,
}

impl Project {
    /// The dictionary, its categories by name, and the saved list of words to leave out.
    pub fn dictionary(&self) -> Result<Dictionary> {
        let mut categories: Vec<DictCategory> = {
            let mut stmt = self.conn.prepare("SELECT id, name, description FROM dict_category ORDER BY name COLLATE NOCASE")?;
            let rows = stmt.query_map([], |r| Ok(DictCategory { id: r.get(0)?, name: r.get(1)?, description: r.get(2)?, entries: Vec::new(), rule_out: Vec::new() }))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let mut stmt = self.conn.prepare("SELECT id, entry, rule_out FROM dict_entry WHERE category_id = ?1 ORDER BY entry COLLATE NOCASE")?;
        for c in &mut categories {
            for row in stmt.query_map([c.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
                let (id, entry, rule_out) = row?;
                let e = DictEntry { id, kind: kind_of(&entry).to_string(), entry };
                if rule_out == 0 {
                    c.entries.push(e);
                } else {
                    c.rule_out.push(e);
                }
            }
        }
        let leave_out = {
            let mut stmt = self.conn.prepare("SELECT phrase FROM text_leave_out ORDER BY phrase COLLATE NOCASE")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        Ok(Dictionary { categories, leave_out })
    }

    fn category(&self, id: i64) -> Result<DictCategory> {
        self.dictionary()?.categories.into_iter().find(|c| c.id == id).ok_or(Error::NotFound { what: "dictionary category", id })
    }

    /// Adds a category, or replaces one with what the person wrote: its name, description, entries and the entries that rule a match out.
    pub fn save_category(&mut self, spec: &CategorySpec) -> Result<DictCategory> {
        self.ensure_writable()?;
        let name = spec.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(Error::Invalid("a category needs a name".to_string()));
        }
        let entries = clean_list(&spec.entries)?;
        let rule_out = clean_list(&spec.rule_out)?;
        if entries.is_empty() {
            return Err(Error::Invalid(format!("{name} needs at least one word, phrase or pattern to match")));
        }
        let clash: Option<i64> = self.conn.query_row("SELECT id FROM dict_category WHERE name = ?1 COLLATE NOCASE", [&name], |r| r.get(0)).ok();
        if clash.is_some() && clash != spec.id {
            return Err(Error::Invalid(format!("the dictionary has a category named {name} already")));
        }
        if let Some(id) = spec.id {
            self.category(id)?;
        } else {
            let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM dict_category", [], |r| r.get(0))?;
            if n as usize >= MAX_CATEGORIES {
                return Err(Error::Invalid(format!("a dictionary holds at most {MAX_CATEGORIES} categories")));
            }
        }
        let tx = self.conn.transaction()?;
        let id = match spec.id {
            Some(id) => {
                tx.execute("UPDATE dict_category SET name = ?2, description = ?3 WHERE id = ?1", params![id, name, spec.description.trim()])?;
                tx.execute("DELETE FROM dict_entry WHERE category_id = ?1", [id])?;
                id
            }
            None => {
                tx.execute("INSERT INTO dict_category (name, description, created_at) VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))", params![name, spec.description.trim()])?;
                tx.last_insert_rowid()
            }
        };
        for (list, flag) in [(&entries, 0), (&rule_out, 1)] {
            for e in list {
                tx.execute("INSERT OR IGNORE INTO dict_entry (category_id, entry, rule_out) VALUES (?1, ?2, ?3)", params![id, e, flag])?;
            }
        }
        event::insert(
            &tx,
            &self.actor,
            &self.session,
            "dict.change",
            Some(("dict_category", id)),
            None,
            Some(&json!({ "change": if spec.id.is_some() { "edit" } else { "add" }, "name": name, "entries": entries.len(), "rule_out": rule_out.len() })),
        )?;
        tx.commit()?;
        self.category(id)
    }

    /// Removes a category and its entries.
    pub fn delete_category(&mut self, id: i64) -> Result<()> {
        self.ensure_writable()?;
        let c = self.category(id)?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM dict_category WHERE id = ?1", [id])?;
        event::insert(&tx, &self.actor, &self.session, "dict.change", Some(("dict_category", id)), None, Some(&json!({ "change": "remove", "name": c.name, "entries": c.entries.len() })))?;
        tx.commit()?;
        Ok(())
    }

    /// Keeps the person's own list of words and phrases to leave out of a count, in place of the one kept before.
    pub fn set_leave_out(&mut self, list: &[String]) -> Result<Vec<String>> {
        self.ensure_writable()?;
        let mut seen = HashSet::new();
        let clean: Vec<String> = list.iter().map(|w| w.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|w| !w.is_empty() && seen.insert(w.to_lowercase())).collect();
        if clean.len() > MAX_ENTRIES {
            return Err(Error::Invalid(format!("the list holds at most {MAX_ENTRIES} words and phrases")));
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM text_leave_out", [])?;
        for w in &clean {
            tx.execute("INSERT INTO text_leave_out (phrase) VALUES (?1)", [w])?;
        }
        event::insert(&tx, &self.actor, &self.session, "text.leave_out", None, None, Some(&json!({ "count": clean.len() })))?;
        tx.commit()?;
        Ok(self.dictionary()?.leave_out)
    }

    /// The dictionary as a CSV file: one line for each entry, with its category, the category's description, and whether it rules a
    /// match out.
    pub fn dictionary_csv(&self) -> Result<String> {
        let mut out = String::from("category,description,entry,rules_out\r\n");
        for c in self.dictionary()?.categories {
            for (list, flag) in [(&c.entries, "no"), (&c.rule_out, "yes")] {
                for e in list {
                    out.push_str(&format!("{},{},{},{}\r\n", csv_field(&c.name), csv_field(&c.description), csv_field(&e.entry), flag));
                }
            }
        }
        Ok(out)
    }

    /// Reads a CSV file of categories (as `dictionary_csv` writes it: category, description, entry, rules_out; only the first and third
    /// are needed). With `apply`, adds what it holds to the dictionary: a new category is made, and a category of the same name gains the
    /// entries it lacks. Without, says what would be added.
    pub fn import_dictionary_csv(&mut self, text: &str, apply: bool) -> Result<DictImport> {
        let rows = csv_records(text);
        let mut problems = Vec::new();
        let mut gathered: BTreeMap<String, Gathered> = BTreeMap::new();
        let header = rows.first().map(|r| r.iter().map(|f| f.trim().to_lowercase()).collect::<Vec<_>>()).unwrap_or_default();
        let col = |names: &[&str]| header.iter().position(|h| names.contains(&h.as_str()));
        let (has_header, cat, desc, entry, rule) = match (col(&["category"]), col(&["entry", "word"])) {
            (Some(c), Some(e)) => (true, c, col(&["description"]), e, col(&["rules_out", "rule_out", "rules out"])),
            _ => (false, 0, None, 1, None),
        };
        for (i, r) in rows.iter().enumerate().skip(usize::from(has_header)) {
            let get = |n: Option<usize>| n.and_then(|n| r.get(n)).map(|s| s.trim().to_string()).unwrap_or_default();
            let (name, word) = (get(Some(cat)), get(Some(entry)));
            if name.is_empty() || word.is_empty() {
                problems.push(format!("line {}: it needs a category and an entry", i + 1));
                continue;
            }
            let g = gathered.entry(name).or_default();
            let d = get(desc);
            if g.description.is_empty() && !d.is_empty() {
                g.description = d;
            }
            if matches!(get(rule).to_lowercase().as_str(), "yes" | "y" | "true" | "1") {
                g.rule_out.push(word);
            } else {
                g.entries.push(word);
            }
        }
        if rows.is_empty() {
            return Err(Error::Invalid("the file holds no lines to read".to_string()));
        }
        self.add_gathered(gathered, problems, apply)
    }

    /// Reads a SKOS vocabulary written in Turtle. Each concept with a preferred label becomes a category of that name, holding its
    /// preferred, alternative and hidden labels (in `language`, or with none, when the file has labels in several languages). With
    /// `group_by_top`, only the concepts with no broader concept become categories, each holding the labels of every concept below it.
    pub fn import_skos(&mut self, text: &str, language: &str, group_by_top: bool, apply: bool) -> Result<DictImport> {
        let triples = crate::dictionary::turtle::parse(text)?;
        const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
        let p = |local: &str| format!("{SKOS}{local}");
        let mut labels: HashMap<String, Vec<(String, String, String)>> = HashMap::new(); // concept -> (kind, text, language)
        let mut broader: HashMap<String, Vec<String>> = HashMap::new();
        let mut definition: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for t in &triples {
            for kind in ["prefLabel", "altLabel", "hiddenLabel"] {
                if t.predicate == p(kind) {
                    if let turtle::Object::Literal(text, lang) = &t.object {
                        if !labels.contains_key(&t.subject) {
                            order.push(t.subject.clone());
                        }
                        labels.entry(t.subject.clone()).or_default().push((kind.to_string(), text.clone(), lang.clone()));
                    }
                }
            }
            if t.predicate == p("definition") {
                if let turtle::Object::Literal(text, lang) = &t.object {
                    definition.entry(t.subject.clone()).or_default().push((text.clone(), lang.clone()));
                }
            }
            if let turtle::Object::Iri(o) = &t.object {
                if t.predicate == p("broader") {
                    broader.entry(t.subject.clone()).or_default().push(o.clone());
                } else if t.predicate == p("narrower") {
                    broader.entry(o.clone()).or_default().push(t.subject.clone());
                }
            }
        }
        if labels.is_empty() {
            return Err(Error::Invalid("the file has no SKOS concept with a label (skos:prefLabel) to read".to_string()));
        }
        let wanted = language.trim().to_lowercase();
        // The label in the language asked for, else one with no language, else the first.
        let pick = |list: &[(String, String)]| -> Option<String> {
            list.iter()
                .find(|(_, l)| l.to_lowercase() == wanted || l.to_lowercase().starts_with(&format!("{wanted}-")))
                .or_else(|| list.iter().find(|(_, l)| l.is_empty()))
                .or_else(|| list.first())
                .map(|(t, _)| t.clone())
        };
        let in_language = |l: &str| l.is_empty() || l.to_lowercase() == wanted || l.to_lowercase().starts_with(&format!("{wanted}-"));
        let mut problems = Vec::new();
        let name_of = |c: &str| -> Option<String> {
            let prefs: Vec<(String, String)> = labels.get(c)?.iter().filter(|(k, _, _)| k == "prefLabel").map(|(_, t, l)| (t.clone(), l.clone())).collect();
            pick(&prefs)
        };
        let words_of = |c: &str| -> Vec<String> { labels.get(c).map(|l| l.iter().filter(|(_, _, lang)| in_language(lang)).map(|(_, t, _)| t.clone()).collect()).unwrap_or_default() };
        let known: HashSet<&String> = labels.keys().collect();
        let mut gathered: BTreeMap<String, Gathered> = BTreeMap::new();
        let add = |name: String, words: Vec<String>, description: String, gathered: &mut BTreeMap<String, Gathered>| {
            let g = gathered.entry(name).or_default();
            if g.description.is_empty() {
                g.description = description;
            }
            g.entries.extend(words);
        };
        for c in &order {
            let Some(name) = name_of(c) else {
                problems.push(format!("{c} has no preferred label and was left out"));
                continue;
            };
            let description = definition.get(c).and_then(|d| pick(d)).unwrap_or_default();
            if !group_by_top {
                add(name, words_of(c), description, &mut gathered);
                continue;
            }
            // The top concept above this one, through broader concepts the file holds (a loop is cut where it closes).
            let mut top = c.clone();
            let mut seen: HashSet<String> = HashSet::from([top.clone()]);
            while let Some(up) = broader.get(&top).and_then(|b| b.iter().find(|u| known.contains(u))) {
                if !seen.insert(up.clone()) {
                    break;
                }
                top = up.clone();
            }
            let top_name = name_of(&top).unwrap_or(name);
            let top_description = definition.get(&top).and_then(|d| pick(d)).unwrap_or_default();
            add(top_name, words_of(c), top_description, &mut gathered);
        }
        self.add_gathered(gathered, problems, apply)
    }

    /// Adds gathered categories to the dictionary (or only says what would be added).
    fn add_gathered(&mut self, gathered: BTreeMap<String, Gathered>, mut problems: Vec<String>, apply: bool) -> Result<DictImport> {
        if apply {
            self.ensure_writable()?;
        }
        let existing = self.dictionary()?.categories;
        let mut report = DictImport { applied: apply, ..Default::default() };
        let mut specs: Vec<CategorySpec> = Vec::new();
        for (raw_name, g) in gathered {
            let name = raw_name.split_whitespace().collect::<Vec<_>>().join(" ");
            let clean = |list: &[String], problems: &mut Vec<String>| -> Vec<String> {
                list.iter()
                    .filter_map(|e| match clean_entry(e) {
                        Ok(e) => e,
                        Err(why) => {
                            problems.push(format!("{name}: {why}"));
                            None
                        }
                    })
                    .collect()
            };
            let entries = clean(&g.entries, &mut problems);
            let rule_out = clean(&g.rule_out, &mut problems);
            let before = existing.iter().find(|c| c.name.to_lowercase() == name.to_lowercase());
            let had: HashSet<String> = before.map(|c| c.entries.iter().chain(&c.rule_out).map(|e| e.entry.to_lowercase()).collect()).unwrap_or_default();
            let fresh = |list: &[String]| -> Vec<String> {
                let mut seen = had.clone();
                list.iter().filter(|e| seen.insert(e.to_lowercase())).cloned().collect()
            };
            let (new_entries, new_rules) = (fresh(&entries), fresh(&rule_out));
            let known = entries.len() + rule_out.len() - new_entries.len() - new_rules.len();
            if before.is_none() && new_entries.is_empty() {
                problems.push(format!("{name} has no entry that can be matched and was left out"));
                continue;
            }
            report.categories.push(ImportedCategory { name: name.clone(), new: before.is_none(), entries: new_entries.len(), known, rule_out: new_rules.len() });
            if new_entries.is_empty() && new_rules.is_empty() {
                continue;
            }
            specs.push(match before {
                Some(c) => CategorySpec {
                    id: Some(c.id),
                    name: c.name.clone(),
                    description: if c.description.is_empty() { g.description.clone() } else { c.description.clone() },
                    entries: c.entries.iter().map(|e| e.entry.clone()).chain(new_entries).collect(),
                    rule_out: c.rule_out.iter().map(|e| e.entry.clone()).chain(new_rules).collect(),
                },
                None => CategorySpec { id: None, name, description: g.description.clone(), entries: new_entries, rule_out: new_rules },
            });
        }
        if existing.len() + report.categories.iter().filter(|c| c.new).count() > MAX_CATEGORIES {
            return Err(Error::Invalid(format!("a dictionary holds at most {MAX_CATEGORIES} categories, and the file would make more")));
        }
        if apply {
            for s in &specs {
                self.save_category(s)?;
            }
        }
        report.problems = problems;
        Ok(report)
    }

    /// The search that finds what a category matches, in the search language of Auto Code: its entries joined with OR, and the entries
    /// that rule a match out after NOT. A NOT leaves out a whole passage, which is more than the count leaves out, and the page says so.
    pub fn category_search(&self, id: i64) -> Result<String> {
        let c = self.category(id)?;
        let term = |e: &DictEntry| if e.kind == "phrase" { format!("\"{}\"", e.entry.replace('"', "")) } else { e.entry.clone() };
        let any = c.entries.iter().map(term).collect::<Vec<_>>().join(" OR ");
        Ok(if c.rule_out.is_empty() { format!("({any})") } else { format!("({any}) NOT ({})", c.rule_out.iter().map(term).collect::<Vec<_>>().join(" OR ")) })
    }

    /// How often each category matches, in all, by document and by case.
    pub fn dictionary_counts(&self, spec: &DictCountSpec) -> Result<DictCounts> {
        let mut categories = self.dictionary()?.categories;
        if !spec.category_ids.is_empty() {
            for id in &spec.category_ids {
                if !categories.iter().any(|c| c.id == *id) {
                    return Err(Error::NotFound { what: "dictionary category", id: *id });
                }
            }
            categories.retain(|c| spec.category_ids.contains(&c.id));
        }
        if categories.is_empty() {
            return Err(Error::Invalid("the dictionary has no category to count; make one first".to_string()));
        }
        let matchers: Vec<Matcher> = categories.iter().map(Matcher::new).collect();
        let passages = self.phrase_passages(&SearchFilter { source_ids: spec.source_ids.clone(), case_id: spec.case_id, ..Default::default() }, spec.codable_only)?;
        let case_names = self.case_map()?.names;
        let source_names: HashMap<i64, String> = self.scoped_sources(&SearchFilter::default())?.into_iter().collect();

        let k = categories.len();
        let mut totals = vec![(0usize, 0usize, HashSet::<i64>::new(), HashSet::<i64>::new(), 0usize, HashMap::<String, usize>::new()); k];
        let mut docs: BTreeMap<i64, (usize, Vec<usize>)> = BTreeMap::new();
        let mut cases: BTreeMap<i64, (usize, Vec<usize>)> = BTreeMap::new();
        let mut doc_order: Vec<i64> = Vec::new();
        let mut words = 0;
        for p in &passages {
            words += p.words.len();
            if !docs.contains_key(&p.source_id) {
                doc_order.push(p.source_id);
            }
            let d = docs.entry(p.source_id).or_insert_with(|| (0, vec![0; k]));
            d.0 += p.words.len();
            for c in &p.cases {
                cases.entry(*c).or_insert_with(|| (0, vec![0; k])).0 += p.words.len();
            }
            for (n, m) in matchers.iter().enumerate() {
                let (found, ruled) = m.find(&p.words);
                let t = &mut totals[n];
                t.4 += ruled;
                if found.is_empty() {
                    continue;
                }
                t.0 += found.len();
                t.1 += 1;
                t.2.insert(p.source_id);
                t.3.extend(p.cases.iter().copied());
                for (_, _, e) in &found {
                    *t.5.entry(m.entry(*e).to_string()).or_default() += 1;
                }
                docs.get_mut(&p.source_id).expect("added above").1[n] += found.len();
                for c in &p.cases {
                    cases.get_mut(c).expect("added above").1[n] += found.len();
                }
            }
        }
        let counts = categories
            .iter()
            .zip(totals)
            .map(|(c, (matches, passages, documents, cases, ruled_out, by))| {
                let mut by_entry: Vec<(String, usize)> = by.into_iter().collect();
                by_entry.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                CategoryCount { id: c.id, name: c.name.clone(), matches, passages, documents: documents.len(), cases: cases.len(), ruled_out, by_entry }
            })
            .collect();
        let documents = doc_order
            .iter()
            .map(|id| {
                let (w, m) = docs.remove(id).expect("each document read is in the map");
                CountRow { id: *id, name: source_names.get(id).cloned().unwrap_or_default(), words: w, matches: m }
            })
            .collect();
        let mut case_rows: Vec<CountRow> = cases.into_iter().map(|(id, (w, m))| CountRow { id, name: case_names.get(&id).cloned().unwrap_or_default(), words: w, matches: m }).collect();
        case_rows.sort_by_key(|r| r.name.to_lowercase());
        Ok(DictCounts { categories: counts, documents, cases: case_rows, passages: passages.len(), words })
    }

    /// Keeps the counts of the chosen categories as variables of cases, one for each category, named "Dictionary: " and the category's
    /// name: the number of matches in each case, or with `per_thousand` the matches for every 1,000 words. A variable of that name is
    /// brought up to date; a case with nothing read is left blank. Each variable is a change of its own, so Undo takes them back one by one.
    pub fn dictionary_variables(&mut self, spec: &DictCountSpec, per_thousand: bool) -> Result<DictVariables> {
        self.ensure_writable()?;
        let counts = self.dictionary_counts(&DictCountSpec { case_id: None, source_ids: None, ..spec.clone() })?;
        let all_cases: Vec<i64> = {
            let mut stmt = self.conn.prepare("SELECT id FROM research_case ORDER BY id")?;
            let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        if all_cases.is_empty() {
            return Err(Error::Invalid("the project has no cases to keep the counts for".to_string()));
        }
        let defs: Vec<String> = self.case_data()?.variables.into_iter().map(|v| v.name).collect();
        let mut made = Vec::new();
        for (n, c) in counts.categories.iter().enumerate() {
            let name = format!("{VARIABLE_PREFIX}{}", c.name);
            let level = "ratio".to_string();
            self.define_variable(&VariableSpec { name: name.clone(), level, value_labels: BTreeMap::new(), missing_codes: Vec::new() }, defs.contains(&name).then_some(name.as_str()))?;
            let changes: Vec<CellChange> = all_cases
                .iter()
                .map(|case_id| {
                    let row = counts.cases.iter().find(|r| r.id == *case_id);
                    let value = row.map(|r| {
                        if per_thousand {
                            let rate = if r.words == 0 { 0.0 } else { r.matches[n] as f64 * 1000.0 / r.words as f64 };
                            format!("{:.2}", rate)
                        } else {
                            r.matches[n].to_string()
                        }
                    });
                    CellChange { case_id: *case_id, value }
                })
                .collect();
            self.set_values(&name, &changes)?;
            made.push(name);
        }
        Ok(DictVariables { variables: made, cases: all_cases.len() })
    }
}

/// Enough of Turtle to read a SKOS vocabulary: prefixes, IRIs, prefixed names, `a`, string literals with a language or a datatype, and
/// the `;` and `,` that share a subject or a predicate. Blank nodes and collections are passed over.
pub(crate) mod turtle {
    use std::collections::HashMap;

    use crate::{Error, Result};

    #[derive(Debug, Clone, PartialEq)]
    pub(crate) enum Object {
        Iri(String),
        /// The text and its language (empty when it has none).
        Literal(String, String),
    }

    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Triple {
        pub(crate) subject: String,
        pub(crate) predicate: String,
        pub(crate) object: Object,
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Tok {
        Iri(String),
        Name(String),
        Lit(String, String),
        Punct(char),
        Other,
    }

    fn lex(text: &str) -> Result<Vec<Tok>> {
        let c: Vec<char> = text.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < c.len() {
            let ch = c[i];
            if ch.is_whitespace() {
                i += 1;
            } else if ch == '#' {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            } else if ch == '<' {
                let start = i + 1;
                while i < c.len() && c[i] != '>' {
                    i += 1;
                }
                out.push(Tok::Iri(c[start..i.min(c.len())].iter().collect()));
                i += 1;
            } else if ch == '"' || ch == '\'' {
                let long = i + 2 < c.len() && c[i + 1] == ch && c[i + 2] == ch;
                i += if long { 3 } else { 1 };
                let mut s = String::new();
                loop {
                    if i >= c.len() {
                        return Err(Error::Invalid("the file has a quoted text that is never closed".to_string()));
                    }
                    if c[i] == '\\' && i + 1 < c.len() {
                        s.push(match c[i + 1] {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        i += 2;
                        continue;
                    }
                    if long && i + 2 < c.len() && c[i] == ch && c[i + 1] == ch && c[i + 2] == ch {
                        i += 3;
                        break;
                    }
                    if !long && c[i] == ch {
                        i += 1;
                        break;
                    }
                    s.push(c[i]);
                    i += 1;
                }
                let mut lang = String::new();
                if i < c.len() && c[i] == '@' {
                    i += 1;
                    while i < c.len() && (c[i].is_alphanumeric() || c[i] == '-') {
                        lang.push(c[i]);
                        i += 1;
                    }
                } else if i + 1 < c.len() && c[i] == '^' && c[i + 1] == '^' {
                    i += 2;
                    // The datatype: an IRI or a prefixed name, not needed here.
                    if i < c.len() && c[i] == '<' {
                        while i < c.len() && c[i] != '>' {
                            i += 1;
                        }
                        i += 1;
                    } else {
                        while i < c.len() && !c[i].is_whitespace() && !matches!(c[i], ';' | ',' | '.' | ']') {
                            i += 1;
                        }
                    }
                }
                out.push(Tok::Lit(s, lang));
            } else if matches!(ch, ';' | ',' | '[' | ']' | '(' | ')') {
                out.push(Tok::Punct(ch));
                i += 1;
            } else if ch == '.' && (i + 1 >= c.len() || c[i + 1].is_whitespace() || c[i + 1] == '#') {
                out.push(Tok::Punct('.'));
                i += 1;
            } else {
                let start = i;
                while i < c.len() && !c[i].is_whitespace() && !matches!(c[i], ';' | ',' | '<' | '"' | '[' | ']' | '(' | ')') {
                    // A full stop ends a name when what follows it is not part of the name.
                    if c[i] == '.' && (i + 1 >= c.len() || c[i + 1].is_whitespace() || c[i + 1] == '#') {
                        break;
                    }
                    i += 1;
                }
                let word: String = c[start..i].iter().collect();
                if word.is_empty() {
                    out.push(Tok::Other);
                    i += 1;
                } else {
                    out.push(Tok::Name(word));
                }
            }
        }
        Ok(out)
    }

    /// The triples of a Turtle file.
    pub(crate) fn parse(text: &str) -> Result<Vec<Triple>> {
        let toks = lex(text)?;
        let mut prefixes: HashMap<String, String> = HashMap::new();
        let mut out = Vec::new();
        let mut i = 0;
        let expand = |prefixes: &HashMap<String, String>, t: &Tok| -> Option<String> {
            match t {
                Tok::Iri(s) => Some(s.clone()),
                Tok::Name(n) if n == "a" => Some("http://www.w3.org/1999/02/22-rdf-syntax-ns#type".to_string()),
                Tok::Name(n) => {
                    let (p, local) = n.split_once(':')?;
                    prefixes.get(p).map(|base| format!("{base}{local}"))
                }
                _ => None,
            }
        };
        while i < toks.len() {
            // @prefix p: <iri> .  or  PREFIX p: <iri>
            if let Tok::Name(n) = &toks[i] {
                if n == "@prefix" || n.eq_ignore_ascii_case("prefix") {
                    if let (Some(Tok::Name(p)), Some(Tok::Iri(iri))) = (toks.get(i + 1), toks.get(i + 2)) {
                        prefixes.insert(p.trim_end_matches(':').to_string(), iri.clone());
                    }
                    i += 3;
                    if toks.get(i) == Some(&Tok::Punct('.')) {
                        i += 1;
                    }
                    continue;
                }
                if n == "@base" || n.eq_ignore_ascii_case("base") {
                    i += 2;
                    if toks.get(i) == Some(&Tok::Punct('.')) {
                        i += 1;
                    }
                    continue;
                }
            }
            // A statement: subject, then predicates and objects up to the full stop. One that cannot be read is passed over to its end.
            let Some(subject) = expand(&prefixes, &toks[i]) else {
                while i < toks.len() && toks[i] != Tok::Punct('.') {
                    i += 1;
                }
                i += 1;
                continue;
            };
            i += 1;
            let mut predicate: Option<String> = None;
            let mut depth = 0;
            while i < toks.len() {
                let t = &toks[i];
                i += 1;
                match t {
                    Tok::Punct('[') | Tok::Punct('(') => depth += 1,
                    Tok::Punct(']') | Tok::Punct(')') => depth -= 1,
                    _ if depth > 0 => {}
                    Tok::Punct('.') => break,
                    Tok::Punct(';') => predicate = None,
                    Tok::Punct(',') => {}
                    other => match &predicate {
                        None => predicate = expand(&prefixes, other),
                        Some(p) => {
                            let object = match other {
                                Tok::Lit(s, l) => Some(Object::Literal(s.clone(), l.clone())),
                                _ => expand(&prefixes, other).map(Object::Iri),
                            };
                            if let Some(object) = object {
                                out.push(Triple { subject: subject.clone(), predicate: p.clone(), object });
                            }
                        }
                    },
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        crate::text_analytics::tokens(s).into_iter().map(|t| t.word).collect()
    }

    fn category(entries: &[&str], rule_out: &[&str]) -> DictCategory {
        let e = |list: &[&str]| list.iter().enumerate().map(|(i, x)| DictEntry { id: i as i64, entry: x.to_string(), kind: kind_of(x).to_string() }).collect();
        DictCategory { id: 1, name: "Money".into(), description: String::new(), entries: e(entries), rule_out: e(rule_out) }
    }

    #[test]
    fn a_longer_match_counts_once_and_a_ruled_out_match_not_at_all() {
        let m = Matcher::new(&category(&["cost", "cost of living", "pric*", "free"], &["free time"]));
        let (found, ruled) = m.find(&words("The cost of living and the prices, but free time is free."));
        let what: Vec<&str> = found.iter().map(|(_, _, e)| m.entry(*e)).collect();
        assert_eq!(what, ["cost of living", "pric*", "free"]);
        assert_eq!(ruled, 1);
    }

    #[test]
    fn a_csv_file_is_read_with_quotes_and_either_separator() {
        let rows = csv_records("\u{feff}category,entry\r\nMoney,\"cost, of living\"\r\n\"Say \"\"hi\"\"\";hello\n\n");
        assert_eq!(rows, vec![vec!["category", "entry"], vec!["Money", "cost, of living"], vec!["Say \"hi\"", "hello"]]);
        assert_eq!(csv_field("a,b"), "\"a,b\"");
    }

    #[test]
    fn turtle_is_read_with_prefixes_lists_and_languages() {
        let t = turtle::parse(
            "@prefix skos: <http://www.w3.org/2004/02/skos/core#> .\n@prefix ex: <http://example.org/> .\n# a comment\nex:money a skos:Concept ;\n  skos:prefLabel \"Money\"@en, \"Geld\"@de ;\n  skos:altLabel \"cash\"@en .\nex:fare skos:broader ex:money ; skos:prefLabel 'fare' .\n",
        )
        .unwrap();
        let labels: Vec<(&str, &str)> = t
            .iter()
            .filter_map(|x| match &x.object {
                turtle::Object::Literal(s, l) => Some((s.as_str(), l.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(labels, [("Money", "en"), ("Geld", "de"), ("cash", "en"), ("fare", "")]);
        assert!(t.iter().any(|x| x.subject == "http://example.org/fare" && x.object == turtle::Object::Iri("http://example.org/money".into())));
    }
}
