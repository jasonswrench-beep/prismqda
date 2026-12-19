//! The commands of the dictionary of one's own (decisions 223 and 224): its categories, the saved list of words to leave out, CSV
//! export and import, SKOS import, the counts, and the counts kept as variables of cases.

use prismqda_engine::{CategorySpec, DictCountSpec};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{export_target, parse, to_json, write_file, Api, ApiError, ApiResult};

/// The largest file of categories that is read, so a file of the wrong kind cannot fill the memory.
const MAX_IMPORT_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Deserialize)]
struct IdArgs {
    id: i64,
}

#[derive(Deserialize)]
struct ListArgs {
    #[serde(default)]
    list: Vec<String>,
}

#[derive(Deserialize)]
struct SaveArgs {
    path: String,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize)]
struct ImportArgs {
    path: String,
    /// `csv` (the default) or `skos`.
    #[serde(default)]
    format: Option<String>,
    /// SKOS: the language of the labels to take (`en` by default).
    #[serde(default)]
    language: Option<String>,
    /// SKOS: make a category of each top concept only, holding the labels of the concepts below it.
    #[serde(default)]
    group_by_top: bool,
    /// Add to the dictionary; without it, only say what would be added.
    #[serde(default)]
    apply: bool,
}

#[derive(Deserialize)]
struct VariablesArgs {
    #[serde(flatten)]
    spec: DictCountSpec,
    #[serde(default)]
    per_thousand: bool,
}

fn read_text(path: &str) -> Result<String, ApiError> {
    let path = std::path::Path::new(path.trim());
    let size = std::fs::metadata(path).map_err(|e| ApiError::new("io", format!("cannot read {}: {e}", path.display())))?.len();
    if size > MAX_IMPORT_BYTES {
        return Err(ApiError::new("invalid", format!("{} is larger than 20 MB, which is more than a dictionary needs", path.display())));
    }
    let bytes = std::fs::read(path).map_err(|e| ApiError::new("io", format!("cannot read {}: {e}", path.display())))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl Api {
    /// The dictionary's commands; `None` for a command that is not one of them.
    pub(crate) fn call_dictionary(&mut self, cmd: &str, args: Value) -> Option<ApiResult> {
        Some(match cmd {
            "dictionary.get" => (|| to_json(&self.project()?.dictionary()?))(),
            "dictionary.save" => (|| {
                let a: CategorySpec = parse(cmd, args)?;
                to_json(&self.project()?.save_category(&a)?)
            })(),
            "dictionary.delete" => (|| {
                let a: IdArgs = parse(cmd, args)?;
                self.project()?.delete_category(a.id)?;
                to_json(&self.project()?.dictionary()?)
            })(),
            "dictionary.leave_out" => (|| {
                let a: ListArgs = parse(cmd, args)?;
                let list = self.project()?.set_leave_out(&a.list)?;
                Ok(json!({ "leave_out": list }))
            })(),
            "dictionary.search" => (|| {
                let a: IdArgs = parse(cmd, args)?;
                Ok(json!({ "query": self.project()?.category_search(a.id)? }))
            })(),
            "dictionary.export" => (|| {
                let a: SaveArgs = parse(cmd, args)?;
                let text = self.project()?.dictionary_csv()?;
                let target = export_target(&a.path, "csv", a.overwrite)?;
                // A byte-order mark, so a spreadsheet reads accented letters right.
                let mut bytes = "\u{feff}".as_bytes().to_vec();
                bytes.extend_from_slice(text.as_bytes());
                write_file(&target, &bytes)
            })(),
            "dictionary.import" => (|| {
                let a: ImportArgs = parse(cmd, args)?;
                let text = read_text(&a.path)?;
                let p = self.project()?;
                let report = match a.format.as_deref().unwrap_or("csv") {
                    "csv" => p.import_dictionary_csv(&text, a.apply)?,
                    "skos" => p.import_skos(&text, a.language.as_deref().unwrap_or("en"), a.group_by_top, a.apply)?,
                    other => return Err(ApiError::new("invalid", format!("a dictionary is read from csv or skos, not {other}"))),
                };
                to_json(&report)
            })(),
            "dictionary.counts" => (|| {
                let a: DictCountSpec = parse(cmd, args)?;
                to_json(&self.project()?.dictionary_counts(&a)?)
            })(),
            "dictionary.variables" => (|| {
                let a: VariablesArgs = parse(cmd, args)?;
                to_json(&self.project()?.dictionary_variables(&a.spec, a.per_thousand)?)
            })(),
            _ => return None,
        })
    }
}
