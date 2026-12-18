//! A summary of one code's passages by packet, with every quotation checked word for word (decision 213).

use prismqda_engine::{NewCode, NewCoder, NewCoding, NewDeidRules, NewProject, NewSource, OpenOptions, Project, SourceType, SummarySpec};
use tempfile::TempDir;

const DOC: &str = "The fare went up again and I cannot pay it every week.\n\nMy sister drives me when the bus is late.\n\nA monthly pass would save   me a lot of money.";
const OTHER: &str = "The bus stop has no shelter, so we stand in the rain.";

struct World {
    p: Project,
    src: i64,
    other: i64,
    ada: i64,
    ben: i64,
    cost: i64,
}

fn world(dir: &TempDir) -> World {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    let src = p.add_source(&NewSource::new("Riders", SourceType::Document, DOC)).unwrap();
    let other = p.add_source(&NewSource::new("Stops", SourceType::Document, OTHER)).unwrap();
    let ada = p.add_coder(&NewCoder::human("Ada")).unwrap();
    let ben = p.add_coder(&NewCoder::human("Ben")).unwrap();
    let mut cost = NewCode::new("Cost");
    cost.definition = "Talk about money.".into();
    let cost = p.add_code(&cost).unwrap();
    World { p, src, other, ada, ben, cost }
}

fn code(w: &mut World, src: i64, text: &str, words: &str, coder: i64) -> i64 {
    let s = text.find(words).unwrap() as i64;
    w.p.apply_coding(&NewCoding::new(src, s, s + words.chars().count() as i64, w.cost, coder)).unwrap()
}

fn spec(w: &World) -> SummarySpec {
    serde_json::from_str(&format!(r#"{{"code_id": {}}}"#, w.cost)).unwrap()
}

fn coded(w: &mut World) {
    let (src, ada, ben) = (w.src, w.ada, w.ben);
    code(w, src, DOC, "The fare went up again and I cannot pay it every week.", ada);
    // The same words coded by a second coder are sent once.
    code(w, src, DOC, "The fare went up again and I cannot pay it every week.", ben);
    code(w, src, DOC, "A monthly pass would save   me a lot of money.", ben);
}

#[test]
fn a_summary_packet_holds_the_code_and_its_passages_once_each() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    coded(&mut w);
    let packet = w.p.build_summary_packet(&spec(&w)).unwrap();
    assert_eq!((packet.code_name.as_str(), packet.passages, packet.more_after), ("Cost", 2, 0));
    assert!(packet.prompt.contains("CODE\nCost: Talk about money.\n"), "{}", packet.prompt);
    assert!(packet.prompt.contains("[P1] The fare went up again and I cannot pay it every week.\n"), "{}", packet.prompt);
    assert!(packet.prompt.contains("[P2] A monthly pass would save me a lot of money.\n"), "{}", packet.prompt);
    assert!(!packet.prompt.contains("sister"), "a passage not coded with the code is not sent");
    assert!(!packet.prompt.contains("Riders"), "document names are not sent");

    // One coder's codings only.
    let mut mine = spec(&w);
    mine.coder_id = Some(w.ada);
    assert_eq!(w.p.build_summary_packet(&mine).unwrap().passages, 1);
    // The next packet goes on where the first stopped.
    let mut first = spec(&w);
    first.limit = Some(1);
    let one = w.p.build_summary_packet(&first).unwrap();
    assert_eq!((one.passages, one.more_after, one.next_skip), (1, 1, 1));
    first.skip = 1;
    assert!(w.p.build_summary_packet(&first).unwrap().prompt.contains("[P1] A monthly pass"));
}

#[test]
fn a_code_with_nothing_to_send_or_marked_do_not_share_has_no_packet() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let err = w.p.build_summary_packet(&spec(&w)).unwrap_err().to_string();
    assert!(err.contains("no passage of Cost"), "{err}");
    let (other, ada) = (w.other, w.ada);
    code(&mut w, other, OTHER, "we stand in the rain", ada);
    w.p.set_source_do_not_share(other, true).unwrap();
    let err = w.p.build_summary_packet(&spec(&w)).unwrap_err().to_string();
    assert!(err.contains("no passage of Cost"), "{err}");
    let missing: SummarySpec = serde_json::from_str(r#"{"code_id": 999}"#).unwrap();
    assert!(w.p.build_summary_packet(&missing).is_err());
}

const ANSWER: &str = r#"Here is the summary:
[
  {"point": "Riders find the fare too dear to pay each week.", "quotes": [{"passage": "P1", "quote": "I cannot pay it every week"}, {"passage": "P1", "quote": "fare went down"}]},
  {"point": "A pass is seen as the way to spend less.", "quotes": [{"passage": "[P2]", "quote": "“A monthly pass would save me a lot”"}]},
  {"point": "Riders are angry with the council.", "quotes": [{"passage": "P1", "quote": "angry with the council"}]},
  {"point": "Short quotes show nothing.", "quotes": [{"passage": "P2", "quote": "money"}, {"passage": "P7", "quote": "a lot of money"}]},
  {"note": "not a point"}
]"#;

#[test]
fn only_points_with_a_quotation_found_word_for_word_are_kept() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    coded(&mut w);
    let packet = w.p.build_summary_packet(&spec(&w)).unwrap().run_id;
    let out = w.p.answer_summary_packet(packet, "Model A", ANSWER, false).unwrap();
    assert_eq!((out.read, out.points, out.quotes, out.answers), (5, 2, 2, 1));
    let why: Vec<String> = out.rejected.iter().map(|r| format!("{} {}", r.number, r.why)).collect();
    assert_eq!(why.len(), 7, "{why:?}");
    assert!(why[0].starts_with("1 these words are not in passage P1"), "{why:?}");
    assert!(why.iter().any(|y| y.starts_with("3 point 3 has no quote")), "{why:?}");
    assert!(why.iter().any(|y| y.contains("fewer than 3 words")), "{why:?}");
    assert!(why.iter().any(|y| y.contains("no passage P7")), "{why:?}");
    assert!(why.iter().any(|y| y.starts_with("5 it is not an object")), "{why:?}");

    let s = w.p.code_summary(packet).unwrap();
    assert_eq!((s.code_name.as_str(), s.passages, s.coder_name.clone(), s.room), ("Cost", 2, None, 4));
    let a = &s.answers[0];
    assert_eq!((a.label.as_str(), a.points.len(), a.refused.len()), ("Model A", 2, 7));
    let q = &a.points[0].quotes[0];
    assert_eq!((q.text.as_str(), q.source_name.as_str(), q.exact), ("I cannot pay it every week", "Riders", true));
    let at = DOC.find("I cannot").unwrap() as i64;
    assert_eq!((q.start, q.end), (at, at + 26));
    // Typographic quotes round the words and spacing that differs from the document do not stop a quotation being found.
    let q = &a.points[1].quotes[0];
    assert_eq!(q.text, "A monthly pass would save me a lot");
    let at = DOC.find("A monthly").unwrap() as i64;
    assert_eq!((q.start, q.end, q.exact), (at, at + 36, true));
    // A summary changes nothing in the project.
    assert_eq!(w.p.list_proposals(None, None, 100).unwrap().len(), 0);
    assert!(w.p.ai_disclosure().unwrap().contains("summarize the passages of a code: 1 answer (from Model A) gave 2 points"));
}

#[test]
fn a_summary_packet_takes_further_answers_and_only_its_own_kind() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    coded(&mut w);
    let packet = w.p.build_summary_packet(&spec(&w)).unwrap().run_id;
    assert!(w.p.answer_packet(packet, "Bot", "[]").unwrap_err().to_string().contains("Summarize a code"));
    w.p.answer_summary_packet(packet, "Bot", ANSWER, false).unwrap();
    assert!(w.p.answer_summary_packet(packet, "Bot", ANSWER, false).is_err(), "a second answer must be asked for as another");
    let again = w.p.answer_summary_packet(packet, "Bot", ANSWER, true).unwrap();
    assert_eq!((again.answers, again.same_as.as_deref()), (2, Some("Bot")));
    let s = w.p.code_summary(again.run_id).unwrap();
    assert_eq!(s.answers.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Bot (1)", "Bot (2)"]);
    let coding = w.p.build_packet(&serde_json::from_str("{}").unwrap(), w.ada).unwrap().run_id;
    assert!(w.p.code_summary(coding).is_err());
}

#[test]
fn a_quotation_of_a_replaced_name_opens_at_its_whole_passage() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let (src, ada) = (w.src, w.ada);
    code(&mut w, src, DOC, "My sister drives me when the bus is late.", ada);
    w.p.add_deid_rules(&serde_json::from_str::<NewDeidRules>(r#"{"terms": ["sister"], "replacement": "Relative 1"}"#).unwrap()).unwrap();
    w.p.set_deid_exports(true).unwrap();
    let packet = w.p.build_summary_packet(&spec(&w)).unwrap();
    assert!(!packet.prompt.contains("sister"), "{}", packet.prompt);
    let answer = r#"[{"point": "Family fill the gap.", "quotes": [{"passage": "P1", "quote": "My Relative 1 drives me"}, {"passage": "P1", "quote": "when the bus is late"}]}]"#;
    assert_eq!(w.p.answer_summary_packet(packet.run_id, "Bot", answer, false).unwrap().quotes, 2);
    let s = w.p.code_summary(packet.run_id).unwrap();
    let quotes = &s.answers[0].points[0].quotes;
    let at = DOC.find("My sister").unwrap() as i64;
    // The replaced name is not in the document, so the quotation opens at the whole passage and is shown as it was sent.
    assert_eq!((quotes[0].text.as_str(), quotes[0].exact, quotes[0].start, quotes[0].end), ("My Relative 1 drives me", false, at, at + 41));
    assert_eq!((quotes[1].text.as_str(), quotes[1].exact), ("when the bus is late", true));
}
