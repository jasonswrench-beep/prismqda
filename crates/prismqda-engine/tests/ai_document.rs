//! Whole-document coding (decision 220): a packet holds one document's passages in order, coded or not, so that the model reads each
//! with what comes before and after it; a long document goes in parts, each a packet of its own, and its answer is checked like any.

use prismqda_engine::{NewCode, NewCoder, NewCoding, NewProject, NewSource, OpenOptions, PacketSpec, Project, SourceType};
use tempfile::TempDir;

fn project(dir: &TempDir) -> Project {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap()
}

fn spec(json: &str) -> PacketSpec {
    serde_json::from_str(json).unwrap()
}

/// Thirty paragraphs of about 400 characters, then one of about 2,000.
fn long_text() -> String {
    let mut paras: Vec<String> = (1..=30).map(|i| format!("Paragraph {i} says the fares went up again. {}", "The bus was late and full. ".repeat(14))).collect();
    paras.push(format!("The last answer is long. {}", "I waited at the stop in the rain for an hour. ".repeat(44)));
    paras.join("\n\n")
}

#[test]
fn a_short_document_goes_whole_and_in_order_with_its_coded_passages() {
    let dir = TempDir::new().unwrap();
    let mut p = project(&dir);
    let doc = "Fares are too high for me.\n\nThe stop is far from my house.\n\nI love the new buses.";
    let src = p.add_source(&NewSource::new("Riders", SourceType::Document, doc)).unwrap();
    p.add_source(&NewSource::new("Other", SourceType::Document, "Words from another document.")).unwrap();
    let ada = p.add_coder(&NewCoder::human("Ada")).unwrap();
    let cost = p.add_code(&NewCode::new("Cost")).unwrap();
    p.add_code(&NewCode::new("Access")).unwrap();
    p.apply_coding(&NewCoding::new(src, 0, 5, cost, ada)).unwrap();

    let packet = p.build_packet(&spec(&format!(r#"{{"document_id": {src}}}"#)), ada).unwrap();
    assert_eq!(packet.passages, 3, "the coded passage is sent too: the model reads the whole document");
    assert_eq!(packet.left_out.already_coded, 0);
    let d = packet.document.clone().unwrap();
    assert_eq!((d.source_id, d.name.as_str(), d.part, d.parts), (src, "Riders", 1, 1));
    assert_eq!(packet.more_after, 0);
    let text = &packet.prompt;
    assert!(text.contains("the whole of one document, in order"), "{text}");
    assert!(text.contains("Read all of it first"), "{text}");
    assert!(text.contains("DOCUMENT\n[P1] Fares are too high for me.\n[P2] The stop is far from my house.\n[P3] I love the new buses.\n"), "{text}");
    assert!(!text.contains("another document") && !text.contains("Riders"), "only the document's words go, not its name: {text}");

    // The answer is checked as for any packet; a suggestion the coder already has is not sent to the queue again.
    let answer = r#"[{"passage": "P1", "code": "Cost", "quote": "Fares", "reason": "money"},
                     {"passage": "P2", "code": "Access", "quote": "The stop is far", "reason": "distance"},
                     {"passage": "P3", "code": "Access", "quote": "the old buses", "reason": "made up"}]"#;
    let out = p.answer_packet(packet.run_id, "Model A", answer).unwrap();
    assert_eq!((out.read, out.suggested, out.already_coded, out.rejected.len()), (3, 1, 1, 1));

    let said = p.ai_disclosure().unwrap();
    assert!(said.contains("1 of the packets held a whole document in order"), "{said}");
}

#[test]
fn a_long_document_goes_in_parts_and_a_long_passage_is_kept() {
    let dir = TempDir::new().unwrap();
    let mut p = project(&dir);
    let src = p.add_source(&NewSource::new("Long talk", SourceType::Document, long_text())).unwrap();
    let ada = p.add_coder(&NewCoder::human("Ada")).unwrap();
    p.add_code(&NewCode::new("Cost")).unwrap();

    // The whole of it fits in the usual part.
    let whole = p.build_packet(&spec(&format!(r#"{{"document_id": {src}}}"#)), ada).unwrap();
    assert_eq!((whole.passages, whole.left_out.too_long), (31, 0), "a passage over 1,500 characters is not left out of a whole document");

    // In parts of 5,000 characters, each part follows on from the one before.
    let mut skip = 0;
    let mut seen = 0;
    let mut parts = Vec::new();
    loop {
        let part = p.build_packet(&spec(&format!(r#"{{"document_id": {src}, "part_characters": 5000, "skip": {skip}}}"#)), ada).unwrap();
        let d = part.document.clone().unwrap();
        parts.push((d.part, d.parts));
        assert!(part.characters < 5000 + 2500, "a part holds about as much as asked: {}", part.characters);
        assert!(part.prompt.contains(&format!("part {} of {} of one document", d.part, d.parts)), "{}", part.prompt);
        assert!(part.prompt.contains("code only the passages here"));
        seen += part.passages;
        if part.more_after == 0 {
            break;
        }
        skip = part.next_skip;
    }
    assert_eq!(seen, 31, "every passage is in one part");
    let n = parts.len();
    assert!(n >= 3, "{parts:?}");
    assert_eq!(parts, (1..=n).map(|k| (k, n)).collect::<Vec<_>>());

    // A part has to start where one ended.
    let error = p.build_packet(&spec(&format!(r#"{{"document_id": {src}, "part_characters": 5000, "skip": 1}}"#)), ada).unwrap_err().to_string();
    assert!(error.contains("where the part before it ended"), "{error}");
    // Each part is a packet of its own in the methods statement.
    assert!(p.ai_disclosure().unwrap().contains(&format!("{} of the packets held a whole document", n + 1)));
}

#[test]
fn a_document_that_may_not_be_sent_has_no_packet() {
    let dir = TempDir::new().unwrap();
    let mut p = project(&dir);
    let src = p.add_source(&NewSource::new("Kept back", SourceType::Document, "Private words.")).unwrap();
    let ada = p.add_coder(&NewCoder::human("Ada")).unwrap();
    p.add_code(&NewCode::new("Cost")).unwrap();
    p.set_source_do_not_share(src, true).unwrap();
    let error = p.build_packet(&spec(&format!(r#"{{"document_id": {src}}}"#)), ada).unwrap_err().to_string();
    assert!(error.contains("Kept back is marked do not share"), "{error}");
    let error = p.build_packet(&spec(r#"{"document_id": 9999}"#), ada).unwrap_err().to_string();
    assert!(error.to_lowercase().contains("document"), "{error}");
}
