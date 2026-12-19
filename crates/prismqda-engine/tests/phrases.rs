//! Phrases (decision 222): runs of two to five words that come up in several passages.

use prismqda_engine::{NewProject, NewSource, OpenOptions, PhraseSpec, Phrases, Project, SourceType};
use tempfile::TempDir;

const TALK: &str = "The cost of living is too high.\nThe cost of living went up again.\nI worry about the cost of living.\nBus fares and the cost of living.\nThe bus fares are high.\nBus fares hurt.\nThe cost of my rent.";

fn project(dir: &TempDir) -> Project {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    p.add_source(&NewSource::new("Talk", SourceType::Document, TALK)).unwrap();
    p
}

fn spec(json: &str) -> PhraseSpec {
    serde_json::from_str(json).unwrap()
}

fn listed(r: &Phrases) -> Vec<(&str, usize)> {
    r.phrases.iter().map(|p| (p.phrase.as_str(), p.passages)).collect()
}

#[test]
fn a_phrase_is_listed_once_and_not_the_shorter_runs_that_only_appear_inside_it() {
    let dir = TempDir::new().unwrap();
    let p = project(&dir);
    let r = p.phrases(&spec("{}")).unwrap();
    assert_eq!(listed(&r), [("cost of living", 4), ("bus fares", 3)], "{r:?}");
    assert_eq!(r.phrases[0].count, 4);
    assert_eq!((r.passages, r.documents), (7, 1));

    // With the common words kept, "the cost of living" is a phrase of its own, and "the cost of" is used without "living" once more.
    let all = p.phrases(&spec(r#"{"trim_common": false}"#)).unwrap();
    let names: Vec<&str> = all.phrases.iter().map(|p| p.phrase.as_str()).collect();
    assert!(names.contains(&"the cost of living") && names.contains(&"the cost of"), "{names:?}");
    assert!(!names.contains(&"cost of living"), "it is used exactly as often as the longer one: {names:?}");
    assert!(all.inside_longer >= 1);

    // A phrase of the person's own, or a word, is left out; so is a run used in too few passages.
    assert_eq!(listed(&p.phrases(&spec(r#"{"leave_out": ["cost of living"]}"#)).unwrap()), [("bus fares", 3)]);
    assert_eq!(listed(&p.phrases(&spec(r#"{"leave_out": ["fares"]}"#)).unwrap()), [("cost of living", 4)]);
    assert_eq!(listed(&p.phrases(&spec(r#"{"min_passages": 4}"#)).unwrap()), [("cost of living", 4)]);
    assert!(p.phrases(&spec(r#"{"min_words": 1}"#)).is_err());
    assert!(p.phrases(&spec(r#"{"min_words": 3, "max_words": 2}"#)).is_err());
    // Only three-word phrases.
    assert_eq!(listed(&p.phrases(&spec(r#"{"min_words": 3}"#)).unwrap()), [("cost of living", 4)]);
}
