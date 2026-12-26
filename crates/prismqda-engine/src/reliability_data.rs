//! The coding an agreement run compares, in the form Prism Reliability reads (its `Request`, format 1), so that program can
//! open it. The units, coders and codes are the ones [`Project::agreement_run`] would use for the same request.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{json, Value};

use crate::project::Project;
use crate::regions::Shape;
use crate::reliability::{cell_place, AgreementRequest, AREA_GRID};
use crate::Result;

/// The version of the form, which Prism Reliability checks.
const FORMAT: u32 = 1;

impl Project {
    /// What Prism Reliability is given to compare. Each coder's codes for a unit are one code when every coder gave every unit one, and
    /// a list otherwise or when each code is compared on its own. While the researcher's list of names to replace is applied to exports,
    /// it is applied here too.
    pub fn agreement_data(&self, req: &AgreementRequest) -> Result<Value> {
        let coders = self.compared_coders(req)?;
        let (codes, sample) = self.compared_units(req)?;
        let scrubber = self.export_scrubber()?;
        let scrub = |s: &str| scrubber.as_ref().map_or_else(|| s.to_string(), |x| x.scrub(s).into_owned());

        let used: BTreeSet<i64> = codes.iter().flat_map(|m| sample.iter().filter_map(move |u| m.get(u))).flatten().copied().collect();
        let all: HashMap<i64, (String, Option<i64>)> = self.list_codes()?.into_iter().map(|c| (c.id, (c.name, c.parent_id))).collect();
        // Two codes under different parents may share a name; those are told apart by their parents.
        let own = |id: &i64| scrub(&all[id].0);
        let mut times: HashMap<String, usize> = HashMap::new();
        used.iter().for_each(|id| *times.entry(own(id)).or_default() += 1);
        let code_names = distinct(used.iter().map(|id| match all[id].1.filter(|_| times[&own(id)] > 1) {
            Some(parent) => format!("{} > {}", own(&parent), own(id)),
            None => own(id),
        }));
        let code_names: HashMap<i64, String> = used.iter().copied().zip(code_names).collect();
        let coder_names = distinct(coders.iter().map(|c| scrub(&c.name)));
        let models: Vec<&String> = coders.iter().zip(&coder_names).filter(|(c, _)| c.role == "model").map(|(_, n)| n).collect();

        let one_each = req.mode == "single_label" && codes.iter().all(|m| sample.iter().filter_map(|u| m.get(u)).all(|set| set.len() == 1));
        let mut units: Vec<Value> = Vec::with_capacity(sample.len());
        for unit in self.told_units(&sample)? {
            let ratings: Vec<Value> = codes
                .iter()
                .map(|m| match m.get(&unit.id) {
                    None => Value::Null,
                    Some(set) if one_each => json!(set.iter().next().map(|c| &code_names[c])),
                    Some(set) => json!(set.iter().map(|c| &code_names[c]).collect::<BTreeSet<_>>()),
                })
                .collect();
            let mut u = json!({ "id": scrub(&unit.name), "ratings": ratings });
            if let Some(words) = &unit.words {
                u["text"] = json!(scrub(words));
            }
            units.push(u);
        }
        Ok(json!({ "format": FORMAT, "sent_by": "PrismQDA", "measurement": "nominal", "coders": coder_names, "models": models, "units": units }))
    }

    /// The units of a sample in reading order, document by document, each with a name a person can find it by.
    fn told_units(&self, sample: &[i64]) -> Result<Vec<Told>> {
        let wanted: HashSet<i64> = sample.iter().copied().collect();
        let mut cells: BTreeMap<i64, Vec<(i64, usize, i64)>> = BTreeMap::new();
        for id in wanted.iter().filter(|id| **id < 0) {
            let (source, page, cell) = cell_place(*id);
            cells.entry(source).or_default().push((page, cell, *id));
        }
        let recordings: HashSet<i64> = if cells.is_empty() { HashSet::new() } else { self.all_regions()?.into_iter().filter(|r| matches!(r.shape, Shape::Span { .. })).map(|r| r.source_id).collect() };

        let mut by_source: Vec<(String, Vec<Told>)> = Vec::new();
        for source in self.list_sources()? {
            let mut stmt = self.conn.prepare(
                "SELECT u.id, u.start_offset, u.end_offset,
                        (SELECT av.value FROM attribute_value av JOIN attribute a ON a.id = av.attribute_id AND a.applies_to = 'unit' AND a.name = 'external_id'
                         WHERE av.target_id = u.id)
                 FROM unit u WHERE u.source_id = ?1 ORDER BY u.start_offset, u.id",
            )?;
            let rows: Vec<(i64, i64, i64, Option<String>)> = stmt.query_map([source.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<std::result::Result<_, _>>()?;
            let mut told = Vec::new();
            if rows.iter().any(|r| wanted.contains(&r.0)) {
                // Byte position of every character, so a span of characters can be cut out in one step.
                let text = self.source_text(source.id)?;
                let mut at: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
                at.push(text.len());
                for (n, (id, start, end, given)) in rows.into_iter().enumerate().filter(|(_, r)| wanted.contains(&r.0)) {
                    let words = at.get(start as usize).zip(at.get(end as usize)).map(|(a, b)| text[*a..*b].to_string());
                    told.push(Told { id, name: given.filter(|g| !g.trim().is_empty()).unwrap_or_else(|| (n + 1).to_string()), words });
                }
            }
            let mut here = cells.remove(&source.id).unwrap_or_default();
            here.sort_unstable();
            for (page, cell, id) in here {
                let name = if recordings.contains(&source.id) {
                    format!("second {}", cell + 1)
                } else if source.pdf.is_some() {
                    format!("page {page}, row {}, column {}", cell / AREA_GRID + 1, cell % AREA_GRID + 1)
                } else {
                    format!("row {}, column {}", cell / AREA_GRID + 1, cell % AREA_GRID + 1)
                };
                told.push(Told { id, name, words: None });
            }
            if !told.is_empty() {
                by_source.push((source.name, told));
            }
        }
        let several = by_source.len() > 1;
        Ok(by_source.into_iter().flat_map(|(source, told)| told.into_iter().map(move |t| if several { Told { name: format!("{source}: {}", t.name), ..t } } else { t })).collect())
    }
}

/// A unit as it is told to a person.
struct Told {
    id: i64,
    name: String,
    /// None for a part of a picture or a recording.
    words: Option<String>,
}

/// The names with a number after each that would repeat an earlier one.
fn distinct(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let mut candidate = name.clone();
        let mut n = 2;
        while out.contains(&candidate) {
            candidate = format!("{name} ({n})");
            n += 1;
        }
        out.push(candidate);
    }
    out
}
