//! Transcript packages from Prism Transcribe (`.prismtx`, decision 226) through the command layer: what importing one shows first, the
//! documents, turns and cases it makes, how the recording each names is linked or left to link, and a second import refused.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use prismqda_api::Api;
use serde_json::{json, Value};
use tempfile::TempDir;

fn ok(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args).unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn project(dir: &TempDir) -> Api {
    let mut a = Api::new("Ada").without_backup_on_open();
    ok(&mut a, "project.create", json!({ "path": dir.path().join("p.pqda"), "name": "S" }));
    a
}

/// A package as Prism Transcribe writes one: an interviewer and a participant, three turns.
fn write_package(path: &Path, deidentified: bool, media: Value) {
    let w = |t: &str| json!({ "text": t, "start": 0.0, "end": 0.1, "confidence": 1.0, "speaker": "S1" });
    let manifest = json!({ "format": "prism-transcribe-package", "version": "1.0", "producer": { "app": "Prism Transcribe", "version": "1.1.0" },
        "created": "2026-12-19T10:00:00.000Z", "deidentified": deidentified,
        "documents": [ { "id": "F001", "label": "INT-07", "transcript": "F001/transcript.json", "document": "F001/document.json", "captions": "F001/transcript.vtt" } ] });
    let transcript = json!({ "schema_version": 1, "media": "F001",
        "speakers": [ { "id": "S1", "label": "Speaker 1", "name": "Interviewer", "role": "interviewer" },
                      { "id": "S2", "label": "Speaker 2", "name": "P07", "role": "participant", "attributes": { "site": "North" } } ],
        "turns": [ { "speaker": "S1", "start": 1.0, "end": 1.9, "words": [w("How"), w("was"), w("it?")] },
                   { "speaker": "S2", "start": 2.5, "end": 3.4, "words": [w("The"), w("bus"), w("fare"), w("was"), w("hard.")] },
                   { "speaker": "S1", "start": 4.0, "end": 4.5, "words": [w("Thanks.")] } ],
        "notation": [], "snapshots": [], "review": "final", "provenance": { "engine": "", "pack": "", "created": "" } });
    let document = json!({ "label": "INT-07", "source_type": "transcript", "date": "2026-03-04", "language": "en", "media": media,
        "cases": [ { "speaker": "S1", "name": "Interviewer", "role": "interviewer", "interviewer": true,
                     "attributes": [ { "name": "role", "level": "nominal", "value": "interviewer" } ] },
                   { "speaker": "S2", "name": "P07", "role": "participant", "interviewer": false,
                     "attributes": [ { "name": "role", "level": "nominal", "value": "participant" }, { "name": "site", "level": "nominal", "value": "North" } ] } ],
        "turns_ms": [ ["S1", 1000, 1900], ["S2", 2500, 3400], ["S1", 4000, 4500] ] });
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in [("manifest.json", manifest), ("F001/transcript.json", transcript), ("F001/document.json", document)] {
        zw.start_file(name, o).unwrap();
        zw.write_all(data.to_string().as_bytes()).unwrap();
    }
    zw.start_file("F001/transcript.vtt", o).unwrap();
    zw.write_all(b"WEBVTT\n").unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, zw.finish().unwrap().into_inner()).unwrap();
}

fn recording(path: &Path, len: usize) -> (String, u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, (0..len).map(|i| (i % 241) as u8).collect::<Vec<u8>>()).unwrap();
    prismqda_engine::recording_fingerprint(path.to_str().unwrap()).unwrap()
}

#[test]
fn a_package_comes_in_as_a_timed_transcript_with_its_speakers_as_cases_and_its_recording_found() {
    let dir = TempDir::new().unwrap();
    let mut a = project(&dir);
    // The recording moved since the package was made: the package names a place where it is not, and it is in a folder beside the package.
    let rec = dir.path().join("Study").join("audio").join("interview seven.wav");
    let (fingerprint, size) = recording(&rec, 6000);
    let gone: PathBuf = dir.path().join("Old place").join("int 07.wav");
    let package = dir.path().join("Study").join("int-07.prismtx");
    write_package(&package, false, json!({ "kind": "audio", "file_name": "int 07.wav", "path": gone, "size_bytes": size, "duration_ms": 61500, "sha256": "x", "fingerprint": fingerprint }));

    let shown = ok(&mut a, "import.inspect", json!({ "path": package }));
    assert_eq!(shown["kind"], "batch");
    let s = &shown["summary"]["sources"][0];
    assert_eq!((s["format"].as_str(), s["deidentified"].as_bool(), s["recording"].as_str(), s["units"].as_u64()), (Some("prismtx"), Some(false), Some("int 07.wav"), Some(3)));
    assert_eq!(shown["summary"]["cases"], 2);
    assert_eq!(ok(&mut a, "source.list", json!({})).as_array().unwrap().len(), 0, "looking imported nothing");

    let done = ok(&mut a, "import.run", json!({ "path": package }));
    let source = done["outcome"]["source_ids"][0].as_i64().unwrap();
    let said = &done["recordings"][0];
    assert_eq!((said["link"].as_str(), said["name"].as_str(), said["file_name"].as_str()), (Some("found"), Some("INT-07"), Some("int 07.wav")));
    assert_eq!(PathBuf::from(said["path"].as_str().unwrap()), rec);
    assert_eq!(ok(&mut a, "media.get", json!({ "source_id": source }))["file_name"], "interview seven.wav");

    let units = ok(&mut a, "unit.list", json!({ "source_id": source }));
    let units = units.as_array().unwrap();
    let got: Vec<(i64, i64, bool)> = units.iter().map(|u| (u["time_start_ms"].as_i64().unwrap(), u["time_end_ms"].as_i64().unwrap(), u["excluded"].as_bool().unwrap())).collect();
    assert_eq!(got, [(1000, 1900, true), (2500, 3400, false), (4000, 4500, true)], "timed turns, the interviewer's left out of coding");

    let cases = ok(&mut a, "case.list", json!({}));
    let names: Vec<(&str, i64)> = cases.as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap(), c["units"].as_i64().unwrap())).collect();
    assert!(names.contains(&("P07 (INT-07)", 1)) && names.contains(&("Interviewer (INT-07)", 2)), "{names:?}");

    // The same package again is the same file: refused unless the person means it.
    let again = a.call("import.run", json!({ "path": package })).unwrap_err();
    assert_eq!(again.code, "duplicate");
}

#[test]
fn a_deidentified_package_says_so_and_its_recording_is_left_to_link() {
    let dir = TempDir::new().unwrap();
    let mut a = project(&dir);
    let package = dir.path().join("out").join("study.prismtx");
    // A recording that was not linked where the package was made: no place and no fingerprint, only its id and ending.
    write_package(&package, true, json!({ "kind": "audio", "file_name": "F001.wav", "size_bytes": 6000, "duration_ms": 61500, "sha256": "x" }));

    let shown = ok(&mut a, "import.inspect", json!({ "path": package }));
    assert_eq!(shown["summary"]["sources"][0]["deidentified"], true);
    let warnings = shown["summary"]["sources"][0]["warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|w| w["kind"] == "deidentified_package"));

    let done = ok(&mut a, "import.run", json!({ "path": package, "name": "Interview 7" }));
    assert_eq!((done["recordings"][0]["link"].as_str(), done["recordings"][0]["path"].clone()), (Some("missing"), Value::Null));
    let source = done["outcome"]["source_ids"][0].as_i64().unwrap();
    assert_eq!(ok(&mut a, "media.get", json!({ "source_id": source })), Value::Null);
    assert_eq!(ok(&mut a, "source.list", json!({}))[0]["name"], "Interview 7");
}

#[test]
fn a_package_of_a_newer_version_is_refused_with_what_to_do() {
    let dir = TempDir::new().unwrap();
    let mut a = project(&dir);
    let package = dir.path().join("new.prismtx");
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zw.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
    zw.write_all(json!({ "format": "prism-transcribe-package", "version": "2.0", "documents": [] }).to_string().as_bytes()).unwrap();
    fs::write(&package, zw.finish().unwrap().into_inner()).unwrap();
    let e = a.call("import.inspect", json!({ "path": package })).unwrap_err();
    assert!(e.message.contains("version 2.0") && e.message.contains(".qdpx"), "{}", e.message);
}
