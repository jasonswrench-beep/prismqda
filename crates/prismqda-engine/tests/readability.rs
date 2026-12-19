//! Readability figures (decision 221): counts of words, sentences and syllables for each document, and the two Flesch figures from them.

use prismqda_engine::{ImportBatch, ImportedSource, ImportedUnit, NewProject, NewSource, OpenOptions, Project, ReadabilitySpec, SourceType, UnitKind};
use serde_json::Value;
use tempfile::TempDir;

fn project(dir: &TempDir) -> Project {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    Project::create(dir.path().join("r.pqda"), &NewProject::new("R"), &o).unwrap()
}

fn spec(json: &str) -> ReadabilitySpec {
    serde_json::from_str(json).unwrap()
}

#[test]
fn each_document_has_its_figures_and_all_are_counted_together() {
    let dir = TempDir::new().unwrap();
    let mut p = project(&dir);
    p.add_source(&NewSource::new("Plain", SourceType::Document, "The bus was late. I got wet.\nThe cat sat on the mat")).unwrap();
    let hard = p.add_source(&NewSource::new("Hard", SourceType::Document, "Municipal transportation infrastructure necessitates considerable investment.")).unwrap();
    p.add_source(&NewSource::new("Blank", SourceType::Document, "  \n 42 ")).unwrap();

    let r = p.readability(&spec("{}")).unwrap();
    assert_eq!(r.documents.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Plain", "Hard"]);
    assert_eq!((r.empty, r.pictures), (1, 0), "a document with no words has no figures");
    let a = &r.documents[0].figures;
    assert_eq!((a.words, a.sentences, a.syllables, a.long_words), (13, 3, 13, 0), "a line with no end mark ends a sentence");
    assert!(a.few_words);
    let b = &r.documents[1].figures;
    assert_eq!((b.words, b.sentences), (6, 1));
    assert!(b.long_words >= 5 && b.grade_level > a.grade_level && b.reading_ease < a.reading_ease, "{b:?}");
    // Together: the counts added, and the figures drawn from them, not an average of the documents' figures.
    assert_eq!((r.all.words, r.all.sentences, r.all.syllables), (19, 4, a.syllables + b.syllables));
    assert_eq!(r.all.words_per_sentence, 4.8);

    let one = p.readability(&ReadabilitySpec { source_ids: Some(vec![hard]), ..spec("{}") }).unwrap();
    assert_eq!(one.documents.len(), 1);
    assert_eq!(one.all, one.documents[0].figures);
}

#[test]
fn an_interviewers_turns_are_left_out_unless_asked_for() {
    let dir = TempDir::new().unwrap();
    let mut p = project(&dir);
    let text = "Interviewer: Could you describe the transportation alternatives available?\nRider: The bus is late. I walk.";
    let q = text.find('\n').unwrap() as i64;
    let mut asked = ImportedUnit::new(0, q, UnitKind::SpeakerTurn);
    asked.excluded = true;
    let batch = ImportBatch {
        sources: vec![ImportedSource {
            name: "Talk".into(),
            source_type: SourceType::Transcript,
            folder: String::new(),
            text: text.into(),
            runs: vec![],
            units: vec![asked, ImportedUnit::new(q + 1, text.chars().count() as i64, UnitKind::SpeakerTurn)],
            default_unit_kind: UnitKind::SpeakerTurn,
            unit_attributes: vec![],
            original_file_hash: None,
            settings: Value::Null,
            warnings: vec![],
        }],
        ..Default::default()
    };
    p.apply_import(&batch).unwrap();
    let r = p.readability(&spec("{}")).unwrap();
    assert_eq!((r.all.words, r.all.sentences), (7, 2), "only the rider's turn is read: {:?}", r.all);
    let every = p.readability(&spec(r#"{"codable_only": false}"#)).unwrap();
    assert_eq!((every.all.words, every.all.sentences), (15, 3));
}
