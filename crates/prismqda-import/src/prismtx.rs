//! The transcript package of Prism Transcribe (`.prismtx`, version 1.0), specified in `docs/PRISMTX.md` of the Prism Transcribe
//! repository (decision 226).
//!
//! A package is a zip with `manifest.json` and, for each recording, a folder holding `transcript.json` (the editor's model),
//! `document.json` (the label, the date, the recording it belongs to, and the speakers as cases), and `transcript.vtt` (the same turns
//! as captions, which this reader does not need). Each recording becomes a transcript document whose text is its turns joined by
//! blank lines; each turn is a speaker-turn unit that knows when in the recording it is spoken; each speaker who speaks becomes a case
//! holding that speaker's turns, with the speaker's attributes; and the turns of an interviewer or moderator are left out of coding.
//!
//! The recording itself is not in the package. Where it was, its size and its fingerprint are kept in the document's import settings
//! (`settings.media`), and the caller links it once the documents are stored (see `prismqda_api`'s import).

use std::collections::BTreeMap;

use prismqda_engine::{AppliesTo, AttributeSpec, CaseMember, ImportBatch, ImportWarning, ImportedCase, ImportedSource, ImportedUnit, Level, SourceType, UnitKind};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::builder::TextBuilder;
use crate::docx::Package;
use crate::error::{ImportError, Result};
use crate::options::ImportOptions;

/// What the manifest's `format` always says.
pub const FORMAT: &str = "prism-transcribe-package";
/// The major version of the package this reader knows. Fields added within it are ignored.
pub const MAJOR_VERSION: u64 = 1;

const WHAT: &str = "Prism transcript package (.prismtx)";

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    format: String,
    #[serde(default)]
    version: Value,
    #[serde(default)]
    producer: Producer,
    #[serde(default)]
    created: String,
    #[serde(default)]
    deidentified: bool,
    #[serde(default)]
    documents: Vec<ManifestDoc>,
}

#[derive(Deserialize, Default)]
struct Producer {
    #[serde(default)]
    app: String,
    #[serde(default)]
    version: String,
}

#[derive(Deserialize)]
struct ManifestDoc {
    id: String,
    #[serde(default)]
    label: String,
    transcript: String,
    document: String,
}

#[derive(Deserialize)]
struct Transcript {
    #[serde(default)]
    speakers: Vec<Speaker>,
    #[serde(default)]
    turns: Vec<Turn>,
    #[serde(default)]
    review: String,
}

#[derive(Deserialize)]
struct Speaker {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    role: String,
}

impl Speaker {
    /// The name the person gave, else the label ("Speaker 1"), else the id: what Prism Transcribe shows.
    fn shown(&self) -> &str {
        match self.name.as_deref().map(str::trim) {
            Some(n) if !n.is_empty() => n,
            _ if !self.label.trim().is_empty() => self.label.trim(),
            _ => &self.id,
        }
    }
}

#[derive(Deserialize)]
struct Turn {
    speaker: String,
    #[serde(default)]
    start: f64,
    #[serde(default)]
    end: f64,
    #[serde(default)]
    words: Vec<Word>,
}

#[derive(Deserialize)]
struct Word {
    text: String,
}

#[derive(Deserialize, Default)]
struct Document {
    #[serde(default)]
    label: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    media: Option<Value>,
    #[serde(default)]
    cases: Vec<CaseIn>,
    #[serde(default)]
    turns_ms: Vec<(String, i64, i64)>,
}

#[derive(Deserialize)]
struct CaseIn {
    speaker: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    interviewer: bool,
    #[serde(default)]
    attributes: Vec<AttributeIn>,
}

#[derive(Deserialize)]
struct AttributeIn {
    name: String,
    #[serde(default)]
    level: String,
    #[serde(default)]
    value: Value,
}

/// Reads a package into one transcript document per recording, with its speakers as cases. All its parts together may unpack to no more
/// than a Word document may (256 MB): a word takes about 120 bytes in `transcript.json`, so that is room for some two hundred hours.
pub fn parse_package(bytes: &[u8], opts: &ImportOptions) -> Result<ImportBatch> {
    parse_with_limit(bytes, opts, crate::docx::MAX_UNPACKED_BYTES)
}

fn parse_with_limit(bytes: &[u8], opts: &ImportOptions, limit: u64) -> Result<ImportBatch> {
    let mut pkg = Package::open(bytes, WHAT, limit)?;
    let manifest: Manifest = read_json(&mut pkg, "manifest.json", "the package has no manifest.json, so it is not a Prism transcript package")?;
    if manifest.format != FORMAT {
        return Err(ImportError::format(format!(
            "this is not a Prism transcript package: its manifest names the format '{}' instead of '{FORMAT}'",
            manifest.format
        )));
    }
    let version = match &manifest.version {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let major = version.split('.').next().and_then(|m| m.trim().parse::<u64>().ok());
    match major {
        Some(MAJOR_VERSION) => {}
        Some(_) => {
            return Err(ImportError::unsupported(format!(
                "this package is version {version} of the Prism transcript package, and this PrismQDA reads version {MAJOR_VERSION}; \
                 update PrismQDA, or export the transcripts from Prism Transcribe as a REFI-QDA project (.qdpx) and bring that in"
            )))
        }
        None => return Err(ImportError::format("the package's manifest does not say which version of the format it is, so it cannot be read safely")),
    }
    if manifest.documents.is_empty() {
        return Err(ImportError::format("the package holds no transcripts"));
    }
    let mut seen_ids: Vec<&str> = Vec::new();
    for d in &manifest.documents {
        if seen_ids.contains(&d.id.as_str()) {
            return Err(ImportError::format(format!("the package lists the recording '{}' twice", d.id)));
        }
        seen_ids.push(&d.id);
    }

    let mut batch = ImportBatch::default();
    let mut case_specs: Vec<AttributeSpec> = Vec::new();
    let only_one = manifest.documents.len() == 1;
    for (index, entry) in manifest.documents.iter().enumerate() {
        let shown_id = if entry.label.trim().is_empty() { entry.id.clone() } else { format!("{} ({})", entry.label.trim(), entry.id) };
        let transcript: Transcript = read_json(&mut pkg, &entry.transcript, &format!("the package names '{}' for the transcript of {shown_id}, but it is not there", entry.transcript))?;
        let document: Document = read_json(&mut pkg, &entry.document, &format!("the package names '{}' for the details of {shown_id}, but it is not there", entry.document))?;
        let source = read_document(entry, &transcript, &document, &manifest, opts, only_one)
            .map_err(|e| ImportError::format(format!("the transcript of {shown_id} cannot be read: {e}")))?;
        let cases = cases_of(&transcript, &document, &source, index, &mut case_specs);
        batch.sources.push(source.source);
        batch.cases.extend(cases);
    }
    batch.case_attributes = case_specs;
    Ok(batch)
}

/// A source and, for each of its units, the speaker id of the turn it was made from.
struct Read {
    source: ImportedSource,
    speakers: Vec<String>,
}

fn read_document(entry: &ManifestDoc, t: &Transcript, d: &Document, m: &Manifest, opts: &ImportOptions, only_one: bool) -> std::result::Result<Read, String> {
    let speaker = |id: &str| t.speakers.iter().find(|s| s.id == id);
    let interviewer = |id: &str| match d.cases.iter().find(|c| c.speaker == id) {
        Some(c) => c.interviewer,
        None => speaker(id).is_some_and(|s| matches!(s.role.as_str(), "interviewer" | "moderator")),
    };
    // The times in milliseconds that the package gives beside the turns, when it gives one for each turn of the same speaker.
    let times_ms = (d.turns_ms.len() == t.turns.len() && d.turns_ms.iter().zip(&t.turns).all(|(ms, turn)| ms.0 == turn.speaker)).then_some(&d.turns_ms);

    let mut b = TextBuilder::new();
    let mut units: Vec<ImportedUnit> = Vec::new();
    let mut speakers: Vec<String> = Vec::new();
    let mut bad_times = 0usize;
    for (k, turn) in t.turns.iter().enumerate() {
        let words = turn.words.iter().map(|w| w.text.trim()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        if words.is_empty() {
            continue;
        }
        b.paragraph_break();
        let (start, end) = b.push(&words);
        let name = speaker(&turn.speaker).map(Speaker::shown).unwrap_or(&turn.speaker).to_string();
        let mut unit = ImportedUnit::new(start, end, UnitKind::SpeakerTurn);
        unit.speaker = Some(name.clone());
        unit.excluded = interviewer(&turn.speaker);
        unit.attrs.push(("speaker".to_string(), name));
        let (from, to) = match times_ms {
            Some(ms) => (ms[k].1, ms[k].2),
            None => (seconds_to_ms(turn.start), seconds_to_ms(turn.end)),
        };
        if from >= 0 && to >= from {
            unit.time_ms = Some((from, to));
            unit.attrs.push(("timestamp".to_string(), clock(from)));
        } else {
            bad_times += 1;
        }
        units.push(unit);
        speakers.push(turn.speaker.clone());
    }
    if units.is_empty() {
        return Err("it has no words".to_string());
    }
    // `finish` trims only trailing white space, and every turn ends in a word, so the units stay inside the text.
    let mut parsed = b.finish(SourceType::Transcript, UnitKind::SpeakerTurn);
    if bad_times > 0 {
        parsed.warnings.push(ImportWarning::new(
            "turn_times",
            format!("{bad_times} of the turns have a time that ends before it starts or is before the start of the recording, so they do not follow the recording."),
        ));
    }
    if m.deidentified {
        parsed.warnings.push(ImportWarning::new(
            "deidentified_package",
            "Prism Transcribe marked this package de-identified: every transcript in it passed its check against the project's list of names when it was exported. The words are as the package has them; read them before you share the project.",
        ));
    } else {
        parsed.warnings.push(ImportWarning::new(
            "not_deidentified_package",
            "Prism Transcribe did not mark this package de-identified, so the transcripts may hold names and other details that identify people.",
        ));
    }

    let label = [d.label.trim(), entry.label.trim(), entry.id.trim()].into_iter().find(|s| !s.is_empty()).unwrap_or("Transcript").to_string();
    let name = match &opts.name {
        Some(n) if only_one && !n.trim().is_empty() => n.trim().to_string(),
        _ => label.clone(),
    };
    let settings = json!({
        "format": "prismtx",
        "package": {
            "version": m.version,
            "producer": { "app": m.producer.app, "version": m.producer.version },
            "created": m.created,
            "deidentified": m.deidentified,
        },
        "document_id": entry.id,
        "label": label,
        "date": d.date,
        "language": d.language,
        "review": t.review,
        "media": d.media.as_ref().map(media_settings),
    });
    let mut unit_attributes = vec![AttributeSpec::new("speaker", AppliesTo::Unit, Level::Nominal)];
    if units.iter().any(|u| u.time_ms.is_some()) {
        unit_attributes.push(AttributeSpec::new("timestamp", AppliesTo::Unit, Level::Text));
    }
    Ok(Read {
        source: ImportedSource {
            name,
            source_type: SourceType::Transcript,
            folder: opts.folder.clone(),
            text: parsed.text,
            runs: Vec::new(),
            units,
            default_unit_kind: UnitKind::SpeakerTurn,
            unit_attributes,
            original_file_hash: opts.file_hash.clone(),
            settings,
            warnings: parsed.warnings,
        },
        speakers,
    })
}

/// What the package says about the recording, kept as the document's settings so the recording can be found and linked: only the fields
/// this reader knows, each of the type it should be.
fn media_settings(media: &Value) -> Value {
    let text = |k: &str| media.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let number = |k: &str| media.get(k).and_then(Value::as_u64);
    json!({
        "kind": text("kind").filter(|k| k == "audio" || k == "video"),
        "file_name": text("file_name"),
        "path": text("path"),
        "size_bytes": number("size_bytes"),
        "duration_ms": number("duration_ms"),
        "sha256": text("sha256"),
        "fingerprint": text("fingerprint").filter(|f| f.len() == 64 && f.bytes().all(|b| b.is_ascii_hexdigit())).map(|f| f.to_lowercase()),
    })
}

/// One case per speaker who speaks in the document, holding that speaker's turns, with the speaker's attributes.
fn cases_of(t: &Transcript, d: &Document, read: &Read, source: usize, specs: &mut Vec<AttributeSpec>) -> Vec<ImportedCase> {
    let label = read.source.settings["label"].as_str().unwrap_or_default().to_string();
    let mut order: Vec<&str> = Vec::new();
    for id in &read.speakers {
        if !order.contains(&id.as_str()) {
            order.push(id);
        }
    }
    order
        .into_iter()
        .map(|id| {
            let given = d.cases.iter().find(|c| c.speaker == id);
            let shown = match given.map(|c| c.name.trim()).filter(|n| !n.is_empty()) {
                Some(n) => n.to_string(),
                None => t.speakers.iter().find(|s| s.id == id).map(Speaker::shown).unwrap_or(id).to_string(),
            };
            let mut attrs: BTreeMap<String, String> = BTreeMap::new();
            for a in given.map(|c| c.attributes.as_slice()).unwrap_or_default() {
                let name = a.name.trim();
                let value = match &a.value {
                    Value::String(s) => s.trim().to_string(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                if name.is_empty() || value.is_empty() {
                    continue;
                }
                if !specs.iter().any(|s| s.name == name) {
                    let level = a.level.parse::<Level>().unwrap_or(Level::Nominal);
                    specs.push(AttributeSpec::new(name, AppliesTo::Case, level));
                }
                attrs.insert(name.to_string(), value);
            }
            let members = read.speakers.iter().enumerate().filter(|(_, s)| s.as_str() == id).map(|(u, _)| CaseMember { source, unit: Some(u) }).collect();
            ImportedCase { name: case_name(&shown, &label), attrs: attrs.into_iter().collect(), members }
        })
        .collect()
}

/// A case is named for its speaker, and for the recording too when the recording's label says something the speaker's name does not
/// ("Ana (INT-07)", never "P07 (P07)"), as the REFI-QDA project that Prism Transcribe writes names it.
fn case_name(speaker: &str, recording: &str) -> String {
    if recording.trim().is_empty() || speaker.trim().eq_ignore_ascii_case(recording.trim()) {
        speaker.to_string()
    } else {
        format!("{speaker} ({recording})")
    }
}

fn seconds_to_ms(s: f64) -> i64 {
    if s.is_finite() {
        (s * 1000.0).round() as i64
    } else {
        -1
    }
}

/// `hh:mm:ss.mmm`, as a caption file writes a time.
fn clock(ms: i64) -> String {
    format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes)
}

fn read_json<T: for<'de> Deserialize<'de>>(pkg: &mut Package, part: &str, missing: &str) -> Result<T> {
    let bytes = pkg.read(part)?.ok_or_else(|| ImportError::format(missing))?;
    serde_json::from_slice(strip_bom(&bytes)).map_err(|e| ImportError::format(format!("the part '{part}' of the package is damaged: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip(parts: &[(&str, String)]) -> Vec<u8> {
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in parts {
            zw.start_file(*name, o).unwrap();
            zw.write_all(data.as_bytes()).unwrap();
        }
        zw.finish().unwrap().into_inner()
    }

    fn manifest(version: &str, deidentified: bool, ids: &[&str]) -> String {
        let docs: Vec<Value> = ids
            .iter()
            .map(|id| json!({ "id": id, "label": format!("INT-{id}"), "transcript": format!("{id}/transcript.json"), "document": format!("{id}/document.json"), "captions": format!("{id}/transcript.vtt") }))
            .collect();
        json!({ "format": FORMAT, "version": version, "producer": { "app": "Prism Transcribe", "version": "1.1.0" }, "created": "2026-11-17T19:30:00.123Z", "deidentified": deidentified, "documents": docs, "later": "ignored" }).to_string()
    }

    /// What Prism Transcribe writes for one interview: an interviewer and a participant, three turns, the last with a decomposed Ã©.
    fn transcript() -> String {
        let w = |t: &str| json!({ "text": t, "start": 0.0, "end": 0.1, "confidence": 0.9, "speaker": "S1" });
        json!({
            "schema_version": 1, "media": "F001",
            "speakers": [
                { "id": "S1", "label": "Speaker 1", "name": "Interviewer", "role": "interviewer" },
                { "id": "S2", "label": "Speaker 2", "name": "P07", "role": "participant", "attributes": { "site": "North" } },
            ],
            "turns": [
                { "speaker": "S1", "start": 1.0, "end": 1.9, "words": [w("Hello"), w("there.")] },
                { "speaker": "S2", "start": 2.5, "end": 3.4, "words": [w("Hi"), w("cafe\u{301}."), w("[laughter]")] },
                { "speaker": "S2", "start": 4.0, "end": 4.25, "words": [w("Yes.")] },
                { "speaker": "S1", "start": 5.0, "end": 5.0, "words": [] },
            ],
            "notation": [], "snapshots": [], "review": "final",
            "provenance": { "engine": "whisper", "pack": "en", "created": "", "seconds": 1.0 },
        })
        .to_string()
    }

    fn document(path: Option<&str>) -> String {
        let mut media = json!({ "kind": "audio", "file_name": "int 07.wav", "size_bytes": 3145728, "duration_ms": 61500, "sha256": "ab", "fingerprint": "A".repeat(64) });
        if let Some(p) = path {
            media["path"] = json!(p);
        }
        json!({
            "label": "INT-07", "source_type": "transcript", "date": "2026-03-04", "language": "en", "media": media,
            "cases": [
                { "speaker": "S1", "name": "Interviewer", "role": "interviewer", "interviewer": true,
                  "attributes": [ { "name": "role", "level": "nominal", "value": "interviewer" } ] },
                { "speaker": "S2", "name": "P07", "role": "participant", "interviewer": false,
                  "attributes": [ { "name": "role", "level": "nominal", "value": "participant" }, { "name": "site", "level": "nominal", "value": "North" } ] },
            ],
            "turns_ms": [ ["S1", 1000, 1900], ["S2", 2500, 3400], ["S2", 4000, 4250], ["S1", 5000, 5000] ],
        })
        .to_string()
    }

    fn package(version: &str, deidentified: bool) -> Vec<u8> {
        zip(&[
            ("manifest.json", manifest(version, deidentified, &["F001"])),
            ("F001/transcript.json", transcript()),
            ("F001/document.json", document(Some("C:\\Research\\int 07.wav"))),
            ("F001/transcript.vtt", "WEBVTT\n".to_string()),
        ])
    }

    fn words(s: &ImportedSource, u: &ImportedUnit) -> String {
        s.text.chars().skip(u.start as usize).take((u.end - u.start) as usize).collect()
    }

    #[test]
    fn a_package_becomes_a_transcript_with_timed_turns_and_its_speakers_as_cases() {
        let batch = parse_package(&package("1.0", false), &ImportOptions::default()).unwrap();
        assert_eq!(batch.sources.len(), 1);
        let s = &batch.sources[0];
        assert_eq!((s.name.as_str(), s.source_type, s.default_unit_kind), ("INT-07", SourceType::Transcript, UnitKind::SpeakerTurn));
        assert_eq!(s.text, "Hello there.\n\nHi caf\u{e9}. [laughter]\n\nYes.", "turns joined by blank lines, in NFC; a turn with no words is left out");
        type Spoken = (String, bool, Option<(i64, i64)>);
        let got: Vec<Spoken> = s.units.iter().map(|u| (words(s, u), u.excluded, u.time_ms)).collect();
        assert_eq!(
            got,
            [
                ("Hello there.".to_string(), true, Some((1000, 1900))),
                ("Hi caf\u{e9}. [laughter]".to_string(), false, Some((2500, 3400))),
                ("Yes.".to_string(), false, Some((4000, 4250))),
            ]
        );
        assert_eq!(s.units[1].speaker.as_deref(), Some("P07"));
        assert!(s.units[1].attrs.contains(&("timestamp".to_string(), "00:00:02.500".to_string())));
        assert_eq!(s.settings["format"], "prismtx");
        assert_eq!(s.settings["media"]["path"], "C:\\Research\\int 07.wav");
        assert_eq!(s.settings["media"]["fingerprint"], "a".repeat(64), "kept in lower case, as PrismQDA writes a fingerprint");
        assert_eq!(s.settings["date"], "2026-03-04");
        assert!(s.warnings.iter().any(|w| w.kind == "not_deidentified_package"));

        let names: Vec<&str> = batch.cases.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Interviewer (INT-07)", "P07 (INT-07)"]);
        assert_eq!(batch.cases[1].members, [CaseMember { source: 0, unit: Some(1) }, CaseMember { source: 0, unit: Some(2) }]);
        assert!(batch.cases[1].attrs.contains(&("site".to_string(), "North".to_string())));
        let spec_names: Vec<&str> = batch.case_attributes.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(spec_names, ["role", "site"]);
        assert!(batch.case_attributes.iter().all(|a| a.applies_to == AppliesTo::Case && a.level == Level::Nominal));
    }

    #[test]
    fn a_deidentified_package_says_so_and_a_chosen_name_is_used_for_its_one_document() {
        let opts = ImportOptions { name: Some("Interview 7".to_string()), folder: "Interviews".to_string(), file_hash: Some("h".to_string()), ..Default::default() };
        let batch = parse_package(&package("1.4", true), &opts).unwrap();
        let s = &batch.sources[0];
        assert_eq!((s.name.as_str(), s.folder.as_str(), s.original_file_hash.as_deref()), ("Interview 7", "Interviews", Some("h")));
        assert!(s.warnings.iter().any(|w| w.kind == "deidentified_package"), "a newer minor version is read");
        assert_eq!(s.settings["package"]["deidentified"], true);
    }

    #[test]
    fn several_recordings_are_several_documents_each_with_its_own_cases() {
        let bytes = zip(&[
            ("manifest.json", manifest("1.0", false, &["F001", "F002"])),
            ("F001/transcript.json", transcript()),
            ("F001/document.json", document(None)),
            ("F002/transcript.json", transcript()),
            ("F002/document.json", document(None).replace("INT-07", "INT-08")),
        ]);
        let opts = ImportOptions { name: Some("ignored for two".to_string()), ..Default::default() };
        let batch = parse_package(&bytes, &opts).unwrap();
        assert_eq!(batch.sources.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["INT-07", "INT-08"]);
        assert_eq!(batch.cases.len(), 4);
        assert_eq!(batch.cases[3].name, "P07 (INT-08)");
        assert!(batch.cases[3].members.iter().all(|m| m.source == 1));
        assert_eq!(batch.case_attributes.len(), 2, "an attribute is defined once for the whole package");
        assert!(batch.sources[0].settings["media"].get("path").is_some_and(Value::is_null));
    }

    #[test]
    fn times_come_from_the_seconds_when_the_package_gives_no_milliseconds() {
        let doc: Value = serde_json::from_str(&document(None)).unwrap();
        let mut doc = doc;
        doc["turns_ms"] = json!([]);
        let bytes = zip(&[("manifest.json", manifest("1.0", false, &["F001"])), ("F001/transcript.json", transcript()), ("F001/document.json", doc.to_string())]);
        let batch = parse_package(&bytes, &ImportOptions::default()).unwrap();
        assert_eq!(batch.sources[0].units[2].time_ms, Some((4000, 4250)));
    }

    #[test]
    fn what_cannot_be_read_is_refused_with_the_reason() {
        let refuse = |bytes: Vec<u8>| parse_package(&bytes, &ImportOptions::default()).unwrap_err().to_string();
        assert!(refuse(b"not a zip".to_vec()).contains("could not be opened"));
        assert!(refuse(zip(&[("other.json", "{}".to_string())])).contains("no manifest.json"));
        let wrong = json!({ "format": "something-else", "version": "1.0", "documents": [] }).to_string();
        assert!(refuse(zip(&[("manifest.json", wrong)])).contains("something-else"));
        let newer = refuse(zip(&[("manifest.json", manifest("2.0", false, &["F001"]))]));
        assert!(newer.contains("version 2.0") && newer.contains(".qdpx"), "{newer}");
        let unversioned = json!({ "format": FORMAT, "documents": [] }).to_string();
        assert!(refuse(zip(&[("manifest.json", unversioned)])).contains("which version"));
        assert!(refuse(zip(&[("manifest.json", manifest("1.0", false, &[]))])).contains("no transcripts"));
        assert!(refuse(zip(&[("manifest.json", manifest("1.0", false, &["F001", "F001"]))])).contains("twice"));
        let missing = refuse(zip(&[("manifest.json", manifest("1.0", false, &["F001"])), ("F001/document.json", document(None))]));
        assert!(missing.contains("F001/transcript.json") && missing.contains("INT-F001 (F001)"), "{missing}");
        let empty = json!({ "schema_version": 1, "speakers": [], "turns": [] }).to_string();
        let no_words = refuse(zip(&[("manifest.json", manifest("1.0", false, &["F001"])), ("F001/transcript.json", empty), ("F001/document.json", document(None))]));
        assert!(no_words.contains("no words"), "{no_words}");
        let damaged = refuse(zip(&[("manifest.json", manifest("1.0", false, &["F001"])), ("F001/transcript.json", "{".to_string()), ("F001/document.json", document(None))]));
        assert!(damaged.contains("damaged"), "{damaged}");
    }

    #[test]
    fn a_package_that_unpacks_too_large_is_refused() {
        let err = parse_with_limit(&package("1.0", false), &ImportOptions::default(), 200).unwrap_err().to_string();
        assert!(err.contains("would unpack"), "{err}");
    }

    #[test]
    fn a_speaker_with_no_case_and_a_turn_with_no_speaker_entry_still_come_in() {
        let t = json!({ "schema_version": 1, "speakers": [ { "id": "S1", "label": "Speaker 1", "role": "moderator" } ],
            "turns": [ { "speaker": "S1", "start": 0.0, "end": 1.0, "words": [ { "text": "Welcome." } ] },
                       { "speaker": "S9", "start": 1.0, "end": 2.0, "words": [ { "text": "Thanks." } ] } ] })
        .to_string();
        let d = json!({ "label": "FG-1" }).to_string();
        let batch = parse_package(&zip(&[("manifest.json", manifest("1.0", false, &["F001"])), ("F001/transcript.json", t), ("F001/document.json", d)]), &ImportOptions::default()).unwrap();
        let s = &batch.sources[0];
        assert_eq!(s.units.iter().map(|u| (u.speaker.clone().unwrap(), u.excluded)).collect::<Vec<_>>(), [("Speaker 1".to_string(), true), ("S9".to_string(), false)]);
        assert_eq!(batch.cases.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Speaker 1 (FG-1)", "S9 (FG-1)"]);
        assert!(batch.case_attributes.is_empty());
    }


    #[test]
    fn clock_times() {
        assert_eq!(clock(0), "00:00:00.000");
        assert_eq!(clock(3_723_456), "01:02:03.456");
    }
}
