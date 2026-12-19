//! A summary of one code's passages by packet, with every quotation checked word for word (decision 213).

use prismqda_engine::{CellChange, VariableSpec, NewCode, NewCoder, NewCoding, NewDeidRules, NewProject, NewSource, OpenOptions, Project, SourceType, SummarySpec};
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

/// Two riders, each a case with a document, and a case variable that puts them in two groups.
fn two_groups(dir: &TempDir) -> (Project, i64, i64) {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("g.pqda"), &NewProject::new("G"), &o).unwrap();
    let young = p.add_source(&NewSource::new("Young", SourceType::Document, "The fare is too high for students.\n\nI take the bus to school every day.")).unwrap();
    let old = p.add_source(&NewSource::new("Old", SourceType::Document, "The fare is fine with my pass.\n\nThe bus stop has no bench to sit on.")).unwrap();
    let ann = p.add_case("Ann", "").unwrap().id;
    let bob = p.add_case("Bob", "").unwrap().id;
    p.assign_source_to_case(ann, young).unwrap();
    p.assign_source_to_case(bob, old).unwrap();
    p.define_variable(&VariableSpec { name: "Age".into(), level: "nominal".into(), value_labels: Default::default(), missing_codes: Vec::new() }, None).unwrap();
    p.set_values("Age", &[CellChange { case_id: ann, value: Some("Under 30".into()) }, CellChange { case_id: bob, value: Some("Over 60".into()) }]).unwrap();
    (p, young, old)
}

#[test]
fn a_search_is_summarized_by_the_paragraphs_it_finds() {
    let dir = TempDir::new().unwrap();
    let (mut p, _, _) = two_groups(&dir);
    let packet = p.build_summary_packet(&serde_json::from_str(r#"{"search": "fare"}"#).unwrap()).unwrap();
    assert_eq!((packet.code_id, packet.search.as_deref(), packet.passages), (None, Some("fare"), 2));
    assert!(packet.prompt.contains("passages their search of the documents found"), "{}", packet.prompt);
    assert!(packet.prompt.contains("SEARCH\nfare\n"));
    assert!(packet.prompt.contains("[P1] The fare is too high for students.\n") && packet.prompt.contains("[P2] The fare is fine with my pass.\n"), "{}", packet.prompt);
    assert!(!packet.prompt.contains("bench"), "a paragraph without a hit is not sent");
    let answer = r#"[{"point": "Opinions of the fare differ.", "quotes": [{"passage": "P1", "quote": "too high for students"}, {"passage": "P2", "quote": "fine with my pass"}]}]"#;
    assert_eq!(p.answer_summary_packet(packet.run_id, "Bot", answer, false).unwrap().points, 1);
    let s = p.code_summary(packet.run_id).unwrap();
    assert_eq!((s.code_name.as_str(), s.search.as_deref(), s.passages), ("", Some("fare"), 2));
    // A code and a search together, or neither, is refused.
    assert!(p.build_summary_packet(&serde_json::from_str(r#"{"search": "  "}"#).unwrap()).unwrap_err().to_string().contains("a code, or a search"));
    assert!(p.build_summary_packet(&serde_json::from_str(r#"{"search": "nothing-here"}"#).unwrap()).unwrap_err().to_string().contains("no passage of the search nothing-here"));
}

#[test]
fn a_comparison_sends_each_group_apart_and_keeps_points_borne_out_in_each_group_they_name() {
    let dir = TempDir::new().unwrap();
    let (mut p, _, _) = two_groups(&dir);
    let spec: SummarySpec = serde_json::from_str(r#"{"search": "fare OR bus", "compare_by": {"applies_to": "case", "name": "Age"}}"#).unwrap();
    let packet = p.build_summary_packet(&spec).unwrap();
    assert_eq!(packet.groups.iter().map(|g| (g.label.as_str(), g.value.as_str(), g.passages)).collect::<Vec<_>>(), [("A", "Over 60", 2), ("B", "Under 30", 2)]);
    let t = &packet.prompt;
    assert!(t.contains("GROUPS\nA: Age is Over 60\nB: Age is Under 30\n"), "{t}");
    assert!(t.contains("PASSAGES OF GROUP A (Age is Over 60)\n[P1] The fare is fine with my pass.\n[P2] The bus stop has no bench to sit on.\n"), "{t}");
    assert!(t.contains("PASSAGES OF GROUP B (Age is Under 30)\n[P3] The fare is too high for students.\n"), "{t}");
    assert!(t.contains(r#""groups": ["A", "B"]"#), "the form of the answer asks for the groups");

    let answer = r#"[
      {"point": "The young find the fare too high and the old do not.", "groups": ["A", "Group B"], "quotes": [{"passage": "P1", "quote": "fine with my pass"}, {"passage": "P3", "quote": "too high for students"}]},
      {"point": "Older riders want somewhere to sit.", "groups": ["A"], "quotes": [{"passage": "P2", "quote": "no bench to sit on"}, {"passage": "P4", "quote": "the bus to school"}]},
      {"point": "Both use the bus daily.", "groups": ["A", "B"], "quotes": [{"passage": "P4", "quote": "the bus to school every day"}]},
      {"point": "A third group.", "groups": ["C"], "quotes": [{"passage": "P1", "quote": "fine with my pass"}]},
      {"point": "Students ride to school.", "quotes": [{"passage": "P4", "quote": "the bus to school"}]}
    ]"#;
    let out = p.answer_summary_packet(packet.run_id, "Bot", answer, false).unwrap();
    assert_eq!((out.read, out.points), (5, 3));
    let why: Vec<String> = out.rejected.iter().map(|r| format!("{} {}", r.number, r.why)).collect();
    assert!(why.iter().any(|y| y.starts_with("2 passage P4 is in group B, which the point does not name")), "{why:?}");
    assert!(why.iter().any(|y| y.starts_with("3 point 3 is about group A but has no quote found in that group's passages")), "{why:?}");
    assert!(why.iter().any(|y| y.starts_with("4 point 4 names a group C that is not in the packet")), "{why:?}");

    let s = p.code_summary(packet.run_id).unwrap();
    assert_eq!(s.compare_by.as_ref().map(|c| c.name.as_str()), Some("Age"));
    let points = &s.answers[0].points;
    assert_eq!(points.iter().map(|p| p.groups.join("+")).collect::<Vec<_>>(), ["A+B", "A", "B"], "a point with no groups is about the groups of its quotes");
    assert_eq!(points[0].quotes.iter().map(|q| q.group.as_deref().unwrap_or("")).collect::<Vec<_>>(), ["A", "B"]);
}

#[test]
fn a_comparison_needs_two_groups_with_passages_and_a_variable_with_few_values() {
    let dir = TempDir::new().unwrap();
    let (mut p, _, _) = two_groups(&dir);
    let by = |search: &str, name: &str| serde_json::from_str::<SummarySpec>(&format!(r#"{{"search": "{search}", "compare_by": {{"applies_to": "case", "name": "{name}"}}}}"#)).unwrap();
    assert!(p.build_summary_packet(&by("students", "Age")).unwrap_err().to_string().contains("fall in 1 of the groups Age makes"));
    assert!(p.build_summary_packet(&by("fare", "Height")).unwrap_err().to_string().contains("no variable named Height"));
    // A document in no case is left out of a comparison and counted.
    p.add_source(&NewSource::new("Nobody", SourceType::Document, "The fare is a mystery.")).unwrap();
    let packet = p.build_summary_packet(&by("fare", "Age")).unwrap();
    assert_eq!((packet.passages, packet.left_out.no_group), (2, 1));
}

#[test]
fn the_methods_statement_says_when_a_summary_was_of_a_search_and_compared_groups() {
    let dir = TempDir::new().unwrap();
    let (mut p, _, _) = two_groups(&dir);
    let spec: SummarySpec = serde_json::from_str(r#"{"search": "fare", "compare_by": {"applies_to": "case", "name": "Age"}}"#).unwrap();
    let packet = p.build_summary_packet(&spec).unwrap();
    let answer = r#"[{"point": "They differ.", "groups": ["A", "B"], "quotes": [{"passage": "P1", "quote": "fine with my pass"}, {"passage": "P2", "quote": "too high for students"}]}]"#;
    p.answer_summary_packet(packet.run_id, "Bot", answer, false).unwrap();
    let said = p.ai_disclosure().unwrap();
    assert!(said.contains("1 of these packets held the paragraphs a search found rather than the passages of a code."), "{said}");
    assert!(said.contains("1 compared groups that a variable's values made"), "{said}");
}
