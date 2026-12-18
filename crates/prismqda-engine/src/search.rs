//! Searching the text (specification 12.1): exact phrases, Boolean operators, wildcards, regular
//! expressions, and proximity, with every hit shown in context.
//!
//! The query language:
//! * `cost` finds the word, ignoring case. `"first day"` finds a phrase. `welcom*` and `wom?n` use wildcards.
//! * `/regex/` is a regular expression (case-insensitive unless it says otherwise).
//! * `AND`, `OR`, and `NOT` (capitals) combine terms; two terms side by side mean AND; parentheses group.
//! * `cost NEAR/5 access` finds the two within 5 words of each other (`NEAR` alone means 10).
//!
//! Boolean operators are decided inside one **scope**: a unit when the source has units, otherwise a
//! paragraph. So `cost AND access` finds scopes that hold both, not texts that hold both somewhere.

use regex::{Regex, RegexBuilder};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::project::Project;
use crate::{Error, Result};

/// A parsed query that can be run over many texts.
#[derive(Debug)]
pub struct Query {
    root: Node,
    /// Every term's pattern; `Node::Term(i)` refers to `terms[i]`.
    terms: Vec<Regex>,
    uses_near: bool,
}

#[derive(Debug)]
enum Node {
    Term(usize),
    And(Vec<Node>),
    Or(Vec<Node>),
    Not(Box<Node>),
    Near(Box<Node>, Box<Node>, usize),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    LParen,
    RParen,
    And,
    Or,
    Not,
    Near(usize),
    Word(String),
    Phrase(String),
    Regex(String),
}

const MAX_TERMS: usize = 40;

fn lex(q: &str) -> Result<Vec<Tok>> {
    Ok(lex_at(q)?.into_iter().map(|(t, _, _)| t).collect())
}

/// The tokens of a query, each with where it starts and ends, counted in characters.
fn lex_at(q: &str) -> Result<Vec<(Tok, usize, usize)>> {
    let chars: Vec<char> = q.chars().collect();
    let mut toks = Vec::new();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let at = i;
        let before = toks.len();
        match c {
            c if c.is_whitespace() => i += 1,
            '(' => {
                toks.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                toks.push(Tok::RParen);
                i += 1;
            }
            '"' => {
                let start = i + 1;
                let end = chars[start..].iter().position(|c| *c == '"').ok_or_else(|| Error::Invalid("a quotation mark is not closed".to_string()))?;
                toks.push(Tok::Phrase(chars[start..start + end].iter().collect()));
                i = start + end + 1;
            }
            '/' => {
                let mut j = i + 1;
                let mut body = String::new();
                loop {
                    match chars.get(j) {
                        None => return Err(Error::Invalid("a regular expression is not closed with a second /".to_string())),
                        Some('\\') if chars.get(j + 1) == Some(&'/') => {
                            body.push('/');
                            j += 2;
                        }
                        Some('/') => break,
                        Some(ch) => {
                            body.push(*ch);
                            j += 1;
                        }
                    }
                }
                toks.push(Tok::Regex(body));
                i = j + 1;
            }
            _ => {
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() && !matches!(chars[i], '(' | ')' | '"') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                toks.push(match word.as_str() {
                    "AND" => Tok::And,
                    "OR" => Tok::Or,
                    "NOT" => Tok::Not,
                    "NEAR" => Tok::Near(10),
                    w if w.starts_with("NEAR/") => {
                        let n: usize = w[5..].parse().map_err(|_| Error::Invalid(format!("'{w}' should be NEAR/ and a number, such as NEAR/5")))?;
                        Tok::Near(n.clamp(0, 1000))
                    }
                    _ => Tok::Word(word),
                });
            }
        }
        if toks.len() > before {
            out.push((toks.pop().expect("a token was just added"), at, i));
        }
    }
    Ok(out)
}

/// A plain word of a query (no wildcard, not an operator), as it was typed and where it is in the query, counted in UTF-16 code units as
/// the interface counts them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlainWord {
    pub(crate) word: String,
    pub(crate) from: usize,
    pub(crate) to: usize,
}

/// The plain words of a query, and whether the whole query is only terms joined by OR (so that a word can be added at its end with OR and
/// mean what it says).
pub(crate) fn plain_words(q: &str) -> Result<(Vec<PlainWord>, bool)> {
    let toks = lex_at(q)?;
    let units: Vec<usize> = std::iter::once(0).chain(q.chars().scan(0, |n, c| {
        *n += c.len_utf16();
        Some(*n)
    })).collect();
    let mut words = Vec::new();
    for (t, from, to) in &toks {
        if let Tok::Word(w) = t {
            if !w.contains(['*', '?']) && w.chars().any(|c| c.is_alphanumeric()) {
                words.push(PlainWord { word: w.clone(), from: units[*from], to: units[*to] });
            }
        }
    }
    let only_or = !toks.is_empty()
        && toks.iter().enumerate().all(|(k, (t, _, _))| {
            if k % 2 == 0 { matches!(t, Tok::Word(_) | Tok::Phrase(_) | Tok::Regex(_)) } else { *t == Tok::Or }
        })
        && toks.len() % 2 == 1;
    Ok((words, only_or))
}

/// A word with `*` (any letters) and `?` (one letter) becomes a pattern that must match whole words.
fn word_pattern(word: &str) -> String {
    let mut p = String::from(r"(?i)\b");
    for c in word.chars() {
        match c {
            '*' => p.push_str(r"\w*"),
            '?' => p.push_str(r"\w"),
            c => p.push_str(&regex::escape(&c.to_string())),
        }
    }
    p.push_str(r"\b");
    p
}

fn phrase_pattern(phrase: &str) -> String {
    let words: Vec<String> = phrase.split_whitespace().map(|w| word_pattern(w).replace(r"(?i)\b", "").trim_end_matches(r"\b").to_string()).collect();
    format!(r"(?i)\b{}\b", words.join(r"\s+"))
}

fn compile(pattern: &str) -> Result<Regex> {
    RegexBuilder::new(pattern)
        .size_limit(2_000_000)
        .build()
        .map_err(|e| Error::Invalid(format!("that search could not be understood: {}", e.to_string().lines().last().unwrap_or("bad pattern").trim())))
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    regexes: Vec<Regex>,
    uses_near: bool,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn or(&mut self) -> Result<Node> {
        let mut parts = vec![self.and()?];
        while self.peek() == Some(&Tok::Or) {
            self.pos += 1;
            parts.push(self.and()?);
        }
        Ok(if parts.len() == 1 { parts.pop().expect("one part") } else { Node::Or(parts) })
    }

    fn and(&mut self) -> Result<Node> {
        let mut parts = vec![self.unary()?];
        loop {
            match self.peek() {
                Some(Tok::And) => self.pos += 1,
                Some(Tok::Word(_)) | Some(Tok::Phrase(_)) | Some(Tok::Regex(_)) | Some(Tok::LParen) | Some(Tok::Not) => {}
                _ => break,
            }
            parts.push(self.unary()?);
        }
        Ok(if parts.len() == 1 { parts.pop().expect("one part") } else { Node::And(parts) })
    }

    fn unary(&mut self) -> Result<Node> {
        if self.peek() == Some(&Tok::Not) {
            self.pos += 1;
            return Ok(Node::Not(Box::new(self.unary()?)));
        }
        self.near()
    }

    fn near(&mut self) -> Result<Node> {
        let mut left = self.primary()?;
        while let Some(Tok::Near(n)) = self.peek().cloned() {
            self.pos += 1;
            self.uses_near = true;
            let right = self.primary()?;
            left = Node::Near(Box::new(left), Box::new(right), n);
        }
        Ok(left)
    }

    fn primary(&mut self) -> Result<Node> {
        let tok = self.toks.get(self.pos).cloned();
        self.pos += 1;
        match tok {
            Some(Tok::LParen) => {
                let inner = self.or()?;
                if self.peek() != Some(&Tok::RParen) {
                    return Err(Error::Invalid("a parenthesis is not closed".to_string()));
                }
                self.pos += 1;
                Ok(inner)
            }
            Some(Tok::Word(w)) => self.term(&word_pattern(&w)),
            Some(Tok::Phrase(p)) => {
                if p.split_whitespace().next().is_none() {
                    return Err(Error::Invalid("a quoted phrase is empty".to_string()));
                }
                self.term(&phrase_pattern(&p))
            }
            Some(Tok::Regex(r)) => {
                if r.is_empty() {
                    return Err(Error::Invalid("a regular expression is empty".to_string()));
                }
                self.term(&format!("(?i){r}"))
            }
            Some(other) => Err(Error::Invalid(format!("a search term was expected here, but found {}", describe(&other)))),
            None => Err(Error::Invalid("the search ends where a term was expected".to_string())),
        }
    }

    fn term(&mut self, pattern: &str) -> Result<Node> {
        if self.regexes.len() >= MAX_TERMS {
            return Err(Error::Invalid(format!("a search can have at most {MAX_TERMS} terms")));
        }
        self.regexes.push(compile(pattern)?);
        Ok(Node::Term(self.regexes.len() - 1))
    }
}

fn describe(t: &Tok) -> &'static str {
    match t {
        Tok::LParen => "(",
        Tok::RParen => ")",
        Tok::And => "AND",
        Tok::Or => "OR",
        Tok::Not => "NOT",
        Tok::Near(_) => "NEAR",
        _ => "a term",
    }
}

/// True when text typed where plain words are looked for is written in the search language: a wildcard `*`, a phrase in quotation marks,
/// or an operator in capitals. Anything else is plain words there.
pub(crate) fn is_search_language(q: &str) -> bool {
    q.contains('*') || q.matches('"').count() >= 2 || q.split_whitespace().any(|w| matches!(w, "AND" | "OR" | "NOT" | "NEAR") || w.starts_with("NEAR/"))
}

impl Query {
    pub fn parse(q: &str) -> Result<Query> {
        let toks = lex(q)?;
        if toks.is_empty() {
            return Err(Error::Invalid("type something to search for".to_string()));
        }
        let mut p = Parser { toks, pos: 0, regexes: Vec::new(), uses_near: false };
        let root = p.or()?;
        if p.pos < p.toks.len() {
            return Err(Error::Invalid(format!("the search has {} where it should end", describe(&p.toks[p.pos]))));
        }
        Ok(Query { root, terms: p.regexes, uses_near: p.uses_near })
    }

    /// Finds every term once in a whole text. Deciding which units satisfy the query then only
    /// looks up those matches, so a text with thousands of units is scanned once, not thousands of times.
    pub fn scan(&self, text: &str) -> Scan {
        Scan {
            matches: self.terms.iter().map(|re| re.find_iter(text).map(|m| (m.start(), m.end())).collect()).collect(),
            words: if self.uses_near { word_starts(text) } else { Vec::new() },
        }
    }

    /// Decides whether the part of the scanned text from byte `from` to byte `to` satisfies the query.
    /// Returns the byte spans (in the whole text) of what matched, or `None`.
    pub fn eval_in(&self, scan: &Scan, from: usize, to: usize) -> Option<Vec<(usize, usize)>> {
        let (ok, mut spans) = eval(&self.root, scan, from, to);
        if !ok {
            return None;
        }
        spans.sort_unstable();
        spans.dedup();
        Some(spans)
    }

    /// Runs the query over one piece of text. Returns the byte spans of what matched, or `None` if the
    /// text does not satisfy the query.
    pub fn find_in(&self, text: &str) -> Option<Vec<(usize, usize)>> {
        let scan = self.scan(text);
        self.eval_in(&scan, 0, text.len())
    }

    /// What to point out in a piece of text that a search led to: what matched in it, or, when the whole search is only satisfied by
    /// more text than this piece, every word of the search that is in it (but not those after NOT).
    pub(crate) fn marks_in(&self, text: &str) -> Vec<(usize, usize)> {
        fn wanted(node: &Node, out: &mut Vec<usize>) {
            match node {
                Node::Term(i) => out.push(*i),
                Node::And(parts) | Node::Or(parts) => parts.iter().for_each(|p| wanted(p, out)),
                Node::Not(_) => {}
                Node::Near(a, b, _) => {
                    wanted(a, out);
                    wanted(b, out);
                }
            }
        }
        let scan = self.scan(text);
        if let Some(spans) = self.eval_in(&scan, 0, text.len()).filter(|s| !s.is_empty()) {
            return spans;
        }
        let mut terms = Vec::new();
        wanted(&self.root, &mut terms);
        let mut spans: Vec<(usize, usize)> = terms.into_iter().flat_map(|i| scan.matches[i].iter().copied()).collect();
        spans.sort_unstable();
        spans.dedup();
        spans
    }
}

/// Where every term of a query matched in a whole text.
pub struct Scan {
    matches: Vec<Vec<(usize, usize)>>,
    words: Vec<usize>,
}

/// Byte offsets where each word of the text starts, for measuring distance in words.
fn word_starts(text: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut in_word = false;
    for (i, c) in text.char_indices() {
        let w = c.is_alphanumeric();
        if w && !in_word {
            starts.push(i);
        }
        in_word = w;
    }
    starts
}

fn word_index(words: &[usize], byte: usize) -> usize {
    words.partition_point(|s| *s <= byte)
}

type Spans = Vec<(usize, usize)>;

fn eval(node: &Node, scan: &Scan, from: usize, to: usize) -> (bool, Spans) {
    match node {
        Node::Term(i) => {
            // Matches are in text order and never overlap, so the ones inside the range are a slice.
            let m = &scan.matches[*i];
            let lo = m.partition_point(|(s, _)| *s < from);
            let hi = m.partition_point(|(_, e)| *e <= to);
            let spans: Spans = if lo < hi { m[lo..hi].to_vec() } else { Vec::new() };
            (!spans.is_empty(), spans)
        }
        Node::And(parts) => {
            let mut all = Vec::new();
            for p in parts {
                let (ok, s) = eval(p, scan, from, to);
                if !ok {
                    return (false, Vec::new());
                }
                all.extend(s);
            }
            (true, all)
        }
        Node::Or(parts) => {
            let mut all = Vec::new();
            let mut any = false;
            for p in parts {
                let (ok, s) = eval(p, scan, from, to);
                any |= ok;
                all.extend(s);
            }
            (any, all)
        }
        Node::Not(inner) => (!eval(inner, scan, from, to).0, Vec::new()),
        Node::Near(a, b, n) => {
            let (ok_a, sa) = eval(a, scan, from, to);
            let (ok_b, sb) = eval(b, scan, from, to);
            if !ok_a || !ok_b {
                return (false, Vec::new());
            }
            let mut spans = Vec::new();
            for x in &sa {
                for y in &sb {
                    let (ix, iy) = (word_index(&scan.words, x.0), word_index(&scan.words, y.0));
                    if ix.abs_diff(iy) <= *n && x != y {
                        spans.push(*x);
                        spans.push(*y);
                    }
                }
            }
            (!spans.is_empty(), spans)
        }
    }
}

/// A variable and the value it must have: a variable of cases, of whole documents, or of the single posts, answers, or turns (units).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct VariableIs {
    /// `case`, `source`, or `unit`.
    pub applies_to: String,
    pub name: String,
    pub value: String,
}

/// A variable a search can be limited by, with its values.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceVariable {
    pub applies_to: String,
    pub name: String,
    /// Its values, and how many cases, documents, or units have each.
    pub values: Vec<(String, i64)>,
}

/// A variable with more different values than this is not offered to limit a search by: it is a number or a name of each place.
const MAX_PLACE_VALUES: usize = 200;

/// The places where a variable has the wanted value.
pub(crate) struct Places {
    applies_to: String,
    ids: std::collections::HashSet<i64>,
    cases: Option<crate::explore::CaseMap>,
    /// For a variable of units: where those units are, by document, for a place that is not itself a unit.
    spans: std::collections::HashMap<i64, Vec<(i64, i64)>>,
}

impl Places {
    pub(crate) fn holds(&self, source_id: i64, unit_id: Option<i64>, start: i64) -> bool {
        match (&self.cases, self.applies_to.as_str()) {
            (Some(cases), _) => cases.cases_at(source_id, unit_id, start).iter().any(|c| self.ids.contains(c)),
            (None, "source") => self.ids.contains(&source_id),
            _ => match unit_id {
                Some(u) => self.ids.contains(&u),
                None => self.spans.get(&source_id).is_some_and(|spans| {
                    let i = spans.partition_point(|s| s.0 <= start);
                    i > 0 && start < spans[i - 1].1
                }),
            },
        }
    }
}

/// How to narrow a search.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchFilter {
    /// Only these sources.
    #[serde(default)]
    pub source_ids: Option<Vec<i64>>,
    /// Only sources that belong to this case.
    #[serde(default)]
    pub case_id: Option<i64>,
    /// Only scopes that already carry this code.
    #[serde(default)]
    pub with_code: Option<i64>,
    /// Only scopes that do not carry this code yet.
    #[serde(default)]
    pub without_code: Option<i64>,
    /// Only places where a variable has this value.
    #[serde(default)]
    pub variable: Option<VariableIs>,
    /// Stop collecting after this many hits (the total is still counted).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One scope (a unit or a paragraph) that satisfied the query.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchHit {
    pub source_id: i64,
    pub source_name: String,
    pub unit_id: Option<i64>,
    pub scope_start: i64,
    pub scope_end: i64,
    /// What matched inside the scope, as character offsets into the source.
    pub spans: Vec<(i64, i64)>,
    /// The scope's text, shortened around the first match.
    pub snippet: String,
    /// Which unit of the document it is, counting from 1 as the grid does; `null` when the document has no units.
    pub row: Option<i64>,
    pub speaker: Option<String>,
    /// The cases the unit itself belongs to (the person who wrote an answer, the thread a post is in); not those of the whole document.
    pub case_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    /// How many scopes satisfied the query, counting those past the limit.
    pub total: usize,
    pub truncated: bool,
}

/// Paragraph ranges (byte offsets), trimmed, for sources that have no units.
fn paragraph_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut last_end = 0;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        if line.trim().is_empty() {
            if let Some(s) = start.take() {
                out.push((s, last_end));
            }
        } else {
            if start.is_none() {
                start = Some(line_start);
            }
            last_end = line_start + line.trim_end().len();
        }
    }
    if let Some(s) = start {
        out.push((s, last_end));
    }
    out
}

fn snippet(text: &str, first_match: Option<(usize, usize)>) -> String {
    const WIDTH: usize = 160;
    let total = text.chars().count();
    if total <= WIDTH {
        return text.to_string();
    }
    let at = first_match.map(|(s, _)| text[..s].chars().count()).unwrap_or(0);
    let from = at.saturating_sub(WIDTH / 3);
    let piece: String = text.chars().skip(from).take(WIDTH).collect();
    format!("{}{}{}", if from > 0 { "…" } else { "" }, piece, if from + WIDTH < total { "…" } else { "" })
}

impl Project {
    /// Searches the text of the project's sources. See the module documentation for the query language.
    pub fn search(&self, query: &str, filter: &SearchFilter) -> Result<SearchResults> {
        let q = Query::parse(query)?;
        let limit = filter.limit.unwrap_or(1000);
        let places = self.places(filter)?;

        let mut out = SearchResults { hits: Vec::new(), total: 0, truncated: false };
        for (id, name) in self.scoped_sources(filter)? {
            let text: String = self.conn.query_row("SELECT text FROM source WHERE id = ?1", [id], |r| r.get(0))?;
            let scopes = self.scopes_of(id, &text)?;
            let coded = if filter.with_code.is_some() || filter.without_code.is_some() { self.codings_by_code(id)? } else { Default::default() };

            let scan = q.scan(&text);
            let mut counter = CharCounter::new(&text);
            for (unit_id, b0, b1) in scopes {
                let scope_text = &text[b0..b1];
                let Some(spans) = q.eval_in(&scan, b0, b1) else { continue };
                let (s0, s1) = (counter.at(b0), counter.at(b1));
                if places.as_ref().is_some_and(|p| !p.holds(id, unit_id, s0)) {
                    continue;
                }
                if let Some(c) = filter.with_code {
                    if !overlaps(&coded, c, s0, s1) {
                        continue;
                    }
                }
                if let Some(c) = filter.without_code {
                    if overlaps(&coded, c, s0, s1) {
                        continue;
                    }
                }
                out.total += 1;
                if out.hits.len() >= limit {
                    out.truncated = true;
                    continue;
                }
                let abs: Vec<(i64, i64)> = spans.iter().map(|(a, b)| (counter.at(*a), counter.at(*b))).collect();
                out.hits.push(SearchHit {
                    source_id: id,
                    source_name: name.clone(),
                    unit_id,
                    scope_start: s0,
                    scope_end: s1,
                    spans: abs,
                    snippet: snippet(scope_text, spans.first().map(|(a, b)| (a - b0, b - b0))),
                    row: None,
                    speaker: None,
                    case_names: Vec::new(),
                });
            }
        }
        self.name_units(&mut out.hits)?;
        Ok(out)
    }

    /// Where the variable a filter names has the wanted value; nothing when the filter names none.
    pub(crate) fn places(&self, filter: &SearchFilter) -> Result<Option<Places>> {
        let Some(v) = &filter.variable else { return Ok(None) };
        if !matches!(v.applies_to.as_str(), "case" | "source" | "unit") {
            return Err(Error::Invalid(format!("a variable belongs to a case, a source, or a unit, not to a {}", v.applies_to)));
        }
        let known: i64 = self.conn.query_row("SELECT COUNT(*) FROM attribute WHERE applies_to = ?1 AND name = ?2", params![v.applies_to, v.name], |r| r.get(0))?;
        if known == 0 {
            return Err(Error::Invalid(format!("there is no variable named {}", v.name)));
        }
        let mut stmt = self.conn.prepare(
            "SELECT av.target_id FROM attribute_value av JOIN attribute a ON a.id = av.attribute_id WHERE a.applies_to = ?1 AND a.name = ?2 AND trim(av.value) = trim(?3)",
        )?;
        let ids: std::collections::HashSet<i64> = stmt.query_map(params![v.applies_to, v.name, v.value], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        let mut spans: std::collections::HashMap<i64, Vec<(i64, i64)>> = Default::default();
        if v.applies_to == "unit" {
            let mut stmt = self.conn.prepare("SELECT id, source_id, start_offset, end_offset FROM unit ORDER BY source_id, start_offset")?;
            for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))? {
                let (id, source, start, end) = row?;
                if ids.contains(&id) {
                    spans.entry(source).or_default().push((start, end));
                }
            }
        }
        let cases = if v.applies_to == "case" { Some(self.case_map()?) } else { None };
        Ok(Some(Places { applies_to: v.applies_to.clone(), ids, cases, spans }))
    }

    /// The variables a search or an autocoding run can be limited by: those of cases, documents, and units that do not have more
    /// different values than anyone could choose from.
    pub fn place_variables(&self) -> Result<Vec<PlaceVariable>> {
        let mut stmt = self.conn.prepare(
            "SELECT a.applies_to, a.name, trim(av.value), COUNT(*) FROM attribute_value av JOIN attribute a ON a.id = av.attribute_id
             WHERE a.applies_to IN ('case', 'source', 'unit') AND a.name <> 'external_id' AND av.value IS NOT NULL AND trim(av.value) <> ''
             GROUP BY a.id, trim(av.value) ORDER BY a.applies_to, a.name, trim(av.value)",
        )?;
        let mut out: Vec<PlaceVariable> = Vec::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))? {
            let (applies_to, name, value, n) = row?;
            match out.last_mut() {
                Some(last) if last.applies_to == applies_to && last.name == name => last.values.push((value, n)),
                _ => out.push(PlaceVariable { applies_to, name, values: vec![(value, n)] }),
            }
        }
        out.retain(|v| v.values.len() <= MAX_PLACE_VALUES);
        Ok(out)
    }

    /// Says which unit each hit is, who speaks in it, and whose it is, so that the hits of one large document can be told apart.
    fn name_units(&self, hits: &mut [SearchHit]) -> Result<()> {
        let mut cases = self.conn.prepare(
            "SELECT c.name FROM case_member m JOIN research_case c ON c.id = m.case_id WHERE m.unit_id = ?1 ORDER BY c.name",
        )?;
        let mut units = self.conn.prepare("SELECT id, speaker FROM unit WHERE source_id = ?1 ORDER BY start_offset, id")?;
        let mut at: Option<i64> = None;
        let mut rows: std::collections::HashMap<i64, (i64, Option<String>)> = Default::default();
        for h in hits {
            let Some(unit) = h.unit_id else { continue };
            if at != Some(h.source_id) {
                rows = units
                    .query_map([h.source_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)))?
                    .enumerate()
                    .map(|(i, r)| r.map(|(id, speaker)| (id, (i as i64 + 1, speaker))))
                    .collect::<std::result::Result<_, _>>()?;
                at = Some(h.source_id);
            }
            if let Some((row, speaker)) = rows.get(&unit) {
                h.row = Some(*row);
                h.speaker = speaker.clone();
            }
            h.case_names = cases.query_map([unit], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        }
        Ok(())
    }

    /// The sources a search or an autocoding run looks in: every source in the order the document list shows them,
    /// narrowed to the chosen ones and to the members of a case. Only the id and name are read: selecting the text
    /// here would copy every source into the sorter.
    pub(crate) fn scoped_sources(&self, filter: &SearchFilter) -> Result<Vec<(i64, String)>> {
        let mut stmt = self.conn.prepare("SELECT id, name FROM source ORDER BY folder, id")?;
        let sources: Vec<(i64, String)> = {
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let in_case: Option<std::collections::HashSet<i64>> = match filter.case_id {
            Some(case) => {
                let mut c = self.conn.prepare(
                    "SELECT source_id FROM case_member WHERE case_id = ?1 AND source_id IS NOT NULL
                     UNION SELECT u.source_id FROM case_member m JOIN unit u ON u.id = m.unit_id WHERE m.case_id = ?1",
                )?;
                let ids: std::collections::HashSet<i64> = c.query_map([case], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
                Some(ids)
            }
            None => None,
        };
        Ok(sources
            .into_iter()
            .filter(|(id, _)| !(filter.source_ids.as_ref().is_some_and(|ids| !ids.contains(id)) || in_case.as_ref().is_some_and(|set| !set.contains(id))))
            .collect())
    }

    /// The pieces of a source a query is decided within: its units, or its paragraphs. Byte ranges.
    pub(crate) fn scopes_of(&self, source_id: i64, text: &str) -> Result<Vec<(Option<i64>, usize, usize)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, start_offset, end_offset FROM unit WHERE source_id = ?1 AND excluded = 0 ORDER BY start_offset")?;
        let units: Vec<(i64, i64, i64)> =
            stmt.query_map(params![source_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        if units.is_empty() {
            return Ok(paragraph_ranges(text).into_iter().map(|(a, b)| (None, a, b)).collect());
        }
        let mut cursor = CharCounter::new(text);
        let mut out = Vec::with_capacity(units.len());
        for (id, s, e) in units {
            let (b0, b1) = (cursor.byte_of(s), cursor.byte_of(e));
            if b1 > b0 {
                out.push((Some(id), b0, b1));
            }
        }
        Ok(out)
    }

    fn codings_by_code(&self, source_id: i64) -> Result<std::collections::HashMap<i64, Vec<(i64, i64)>>> {
        let mut map: std::collections::HashMap<i64, Vec<(i64, i64)>> = std::collections::HashMap::new();
        let mut stmt = self.conn.prepare("SELECT code_id, start_offset, end_offset FROM coding WHERE source_id = ?1 AND layer = 'coder'")?;
        for row in stmt.query_map([source_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))? {
            let (c, s, e) = row?;
            map.entry(c).or_default().push((s, e));
        }
        Ok(map)
    }
}

fn overlaps(coded: &std::collections::HashMap<i64, Vec<(i64, i64)>>, code: i64, s: i64, e: i64) -> bool {
    coded.get(&code).is_some_and(|spans| spans.iter().any(|(a, b)| *a < e && *b > s))
}

/// Converts between byte positions and character positions in either direction, by remembering the
/// last position and walking from there, so asking in nearly increasing order is cheap.
pub(crate) struct CharCounter<'a> {
    text: &'a str,
    byte: usize,
    chars: i64,
}

impl<'a> CharCounter<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { text, byte: 0, chars: 0 }
    }

    /// The character position of a byte position.
    pub(crate) fn at(&mut self, byte: usize) -> i64 {
        if byte >= self.byte {
            self.chars += self.text[self.byte..byte].chars().count() as i64;
        } else {
            self.chars -= self.text[byte..self.byte].chars().count() as i64;
        }
        self.byte = byte;
        self.chars
    }

    /// The byte position of a character position (clamped to the end of the text).
    pub(crate) fn byte_of(&mut self, target: i64) -> usize {
        if target >= self.chars {
            let mut need = target - self.chars;
            for (i, c) in self.text[self.byte..].char_indices() {
                if need == 0 {
                    self.byte += i;
                    self.chars = target;
                    return self.byte;
                }
                need -= 1;
                let _ = c;
            }
            self.chars += (target - self.chars) - need;
            self.byte = self.text.len();
        } else {
            let mut need = self.chars - target;
            let mut byte = self.byte;
            for (i, _) in self.text[..self.byte].char_indices().rev() {
                byte = i;
                need -= 1;
                if need == 0 {
                    break;
                }
            }
            self.byte = byte;
            self.chars = target;
        }
        self.byte
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(q: &str, text: &str) -> Option<Vec<String>> {
        Query::parse(q).unwrap().find_in(text).map(|spans| spans.iter().map(|(a, b)| text[*a..*b].to_string()).collect())
    }

    fn matches(q: &str, text: &str) -> bool {
        found(q, text).is_some()
    }

    #[test]
    fn words_ignore_case_and_need_whole_words() {
        assert_eq!(found("cost", "The COST was high; cost again."), Some(vec!["COST".into(), "cost".into()]));
        assert!(!matches("cost", "costly and accost"), "only whole words");
        assert!(matches("café", "A Café, please"));
    }

    #[test]
    fn phrases_match_across_any_spacing() {
        assert!(matches("\"first day\"", "on the first   day of school"));
        assert!(matches("\"first day\"", "on the first\nday"));
        assert!(!matches("\"first day\"", "the first and then the day"));
    }

    #[test]
    fn wildcards_stand_for_letters() {
        assert_eq!(found("welcom*", "welcome, welcomed, unwelcome"), Some(vec!["welcome".into(), "welcomed".into()]));
        assert!(matches("wom?n", "the women"));
        assert!(!matches("wom?n", "the womn"));
        assert!(matches("*ing", "walking home"));
    }

    #[test]
    fn regular_expressions_are_passed_through() {
        assert_eq!(found(r"/\b\d{3}-\d{4}\b/", "call 555-0199 now"), Some(vec!["555-0199".into()]));
        assert!(matches("/a\\/b/", "path a/b here"));
        assert!(Query::parse("/(/").is_err());
        assert!(Query::parse("/never closed").is_err());
    }

    #[test]
    fn boolean_operators_decide_inside_the_text_given() {
        let t = "The cost was high but access was easy.";
        assert!(matches("cost AND access", t));
        assert!(matches("cost access", t), "side by side means AND");
        assert!(!matches("cost AND parking", t));
        assert!(matches("cost OR parking", t));
        assert!(matches("cost NOT parking", t));
        assert!(!matches("cost NOT access", t));
        assert!(matches("NOT parking", t));
        assert!(matches("(cost OR parking) AND access", t));
        assert!(!matches("(parking OR lot) AND access", t));
    }

    #[test]
    fn not_leaves_no_spans_but_the_rest_still_show() {
        assert_eq!(found("cost NOT parking", "The cost was high."), Some(vec!["cost".into()]));
    }

    #[test]
    fn near_measures_distance_in_words() {
        let t = "The cost of getting access to care was high.";
        assert!(matches("cost NEAR/4 access", t));
        assert!(!matches("cost NEAR/2 access", t));
        assert!(matches("access NEAR/4 cost", t), "order does not matter");
        assert!(matches("cost NEAR access", t), "NEAR alone means within 10");
        assert!(!matches("cost NEAR/3 parking", t));
        assert_eq!(found("cost NEAR/4 access", t), Some(vec!["cost".into(), "access".into()]), "spans come back in text order");
    }

    #[test]
    fn mistakes_in_a_query_are_explained() {
        for (q, fragment) in [
            ("", "type something"),
            ("\"open phrase", "not closed"),
            ("(cost", "parenthesis"),
            ("cost)", "where it should end"),
            ("AND cost", "found AND"),
            ("cost AND", "ends where a term"),
            ("cost NEAR/x access", "number"),
            ("\"  \"", "empty"),
        ] {
            let err = Query::parse(q).unwrap_err().to_string();
            assert!(err.contains(fragment), "query {q:?} gave {err:?}, expected it to mention {fragment:?}");
        }
        let many = (0..45).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ");
        assert!(Query::parse(&many).unwrap_err().to_string().contains("at most"));
    }

    #[test]
    fn paragraphs_are_found_and_trimmed() {
        let t = "\n  one two\nstill one\n\n\nthree  \n";
        let ranges = paragraph_ranges(t);
        let got: Vec<&str> = ranges.iter().map(|(a, b)| &t[*a..*b]).collect();
        assert_eq!(got, ["  one two\nstill one", "three"]);
    }

    #[test]
    fn the_snippet_stays_near_the_match() {
        let long = format!("{} needle {}", "a".repeat(400), "b".repeat(400));
        let at = long.find("needle");
        let s = snippet(&long, at.map(|a| (a, a + 6)));
        assert!(s.contains("needle") && s.starts_with('…') && s.ends_with('…'), "{s}");
        assert!(s.chars().count() <= 162);
        assert_eq!(snippet("short", None), "short");
    }

    #[test]
    fn byte_positions_can_be_found_from_character_positions() {
        let t = "a\u{1F600}b\u{4f60}c";
        let mut c = CharCounter::new(t);
        assert_eq!(c.byte_of(0), 0);
        assert_eq!(c.byte_of(2), 5);
        assert_eq!(c.byte_of(4), 9);
        assert_eq!(c.byte_of(1), 1, "backwards");
        assert_eq!(c.byte_of(5), t.len());
        assert_eq!(c.byte_of(99), t.len(), "past the end clamps");
        assert_eq!(c.byte_of(3), 6, "backwards after clamping");
    }

    #[test]
    fn character_counting_moves_both_ways() {
        let t = "a\u{1F600}b\u{4f60}c";
        let mut c = CharCounter::new(t);
        let end = t.len();
        assert_eq!(c.at(end), 5);
        assert_eq!(c.at(1), 1);
        assert_eq!(c.at(5), 2, "a, the emoji, then b starts at byte 5");
        assert_eq!(c.at(0), 0);
    }
}
