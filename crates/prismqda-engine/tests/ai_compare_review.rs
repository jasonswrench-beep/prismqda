//! Several models' answers to one packet side by side (decision 209), and a second look at codings already made (decision 210).

use prismqda_engine::{CodeEdit, NewCode, NewCoder, NewCoding, NewDeidRules, NewProject, NewSource, OpenOptions, PacketSpec, Project, ReviewSpec, SourceType};
use tempfile::TempDir;

const DOC: &str = "Fares are too high for me.\n\nThe stop is far from my house.\n\nI love the new buses.";

struct World {
    p: Project,
    src: i64,
    ada: i64,
    cost: i64,
    access: i64,
}

fn world(dir: &TempDir) -> World {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    let src = p.add_source(&NewSource::new("Riders", SourceType::Document, DOC)).unwrap();
    let ada = p.add_coder(&NewCoder::human("Ada")).unwrap();
    let mut cost = NewCode::new("Cost");
    cost.definition = "Talk about money.".into();
    let cost = p.add_code(&cost).unwrap();
    let access = p.add_code(&NewCode::new("Access")).unwrap();
    World { p, src, ada, cost, access }
}

fn spec() -> PacketSpec {
    serde_json::from_str("{}").unwrap()
}

fn code(code: i64, words: &str, w: &mut World) -> i64 {
    let s = DOC.find(words).unwrap() as i64;
    w.p.apply_coding(&NewCoding::new(w.src, s, s + words.len() as i64, code, w.ada)).unwrap()
}

const ONE: &str = r#"[{"passage": "P1", "code": "Cost", "quote": "too high", "reason": "price"}, {"passage": "P2", "code": "Access", "quote": "far from my house", "reason": "distance"}]"#;
const TWO: &str = r#"[{"passage": "P1", "code": "Cost", "quote": "Fares are too high", "reason": "fares"}, {"passage": "P3", "code": "Access", "quote": "", "reason": "buses"}]"#;
const THREE: &str = r#"[{"passage": "P1", "code": "Cost", "quote": "too high", "reason": "dear"}, {"passage": "P9", "code": "Cost", "quote": "x"}]"#;

fn compared(w: &mut World) -> i64 {
    let packet = w.p.build_packet(&spec(), w.ada).unwrap().run_id;
    let first = w.p.answer_packet(packet, "Alpha", ONE).unwrap();
    assert_eq!((first.run_id, first.packet_id, first.answers), (packet, packet, 1));
    let second = w.p.answer_packet_again(packet, "Beta", TWO).unwrap();
    assert!(second.run_id != packet);
    assert_eq!((second.packet_id, second.answers, second.suggested), (packet, 2, 2));
    // Named by a further answer, the packet is still the one that is answered. The same words as Alpha's already wait in the queue.
    let third = w.p.answer_packet_again(second.run_id, "Alpha", THREE).unwrap();
    assert_eq!((third.packet_id, third.answers, third.suggested, third.already_waiting, third.rejected.len()), (packet, 3, 0, 1, 1));
    packet
}

#[test]
fn answers_to_one_packet_are_compared_by_code_and_passage_not_by_the_words_quoted() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = compared(&mut w);
    let c = w.p.ai_comparison(packet).unwrap();
    assert_eq!((c.packet_id, c.passages, c.codes, c.room), (packet, 3, 2, 2));
    assert_eq!(c.answers.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Alpha (1)", "Beta", "Alpha (2)"]);
    assert_eq!(c.answers.iter().map(|a| (a.suggested, a.checker_rejected)).collect::<Vec<_>>(), [(2, 0), (2, 0), (1, 1)]);
    let rows: Vec<(&str, &str, usize, &str)> = c.rows.iter().map(|r| (r.passage.as_str(), r.code_name.as_str(), r.voices.len(), r.status.as_str())).collect();
    assert_eq!(rows, [("P1", "Cost", 3, "pending"), ("P2", "Access", 1, "pending"), ("P3", "Access", 1, "pending")]);
    assert_eq!(c.rows[0].text, "Fares are too high for me.");
    assert_eq!(c.rows[0].source_name, "Riders");
    assert_eq!(c.pairs.iter().map(|p| (p.both, p.only_a, p.only_b)).collect::<Vec<_>>(), [(1, 1, 1), (1, 1, 0), (1, 1, 0)]);
    // Any of the packet's runs opens the same comparison.
    assert_eq!(w.p.ai_comparison(c.answers[1].run_id).unwrap(), c);
}

#[test]
fn accepting_one_wording_sets_the_others_aside_and_one_undo_takes_it_back() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = compared(&mut w);
    let beta = w.p.ai_comparison(packet).unwrap().answers[1].run_id;

    let out = w.p.decide_compared(packet, "P1", w.cost, Some(beta)).unwrap();
    assert_eq!((out.accepted, out.rejected, out.failed.len()), (1, 1, 0));
    let codings = w.p.list_codings(w.src).unwrap();
    assert_eq!(codings.len(), 1);
    assert_eq!(w.p.text_of_span(w.src, codings[0].start, codings[0].end).unwrap(), "Fares are too high");
    assert_eq!((codings[0].origin.as_str(), codings[0].ai_run_id), ("ai_suggestion_accepted", Some(beta)));

    w.p.decide_compared(packet, "P3", w.access, None).unwrap();
    let c = w.p.ai_comparison(packet).unwrap();
    assert_eq!(c.rows.iter().map(|r| r.status.as_str()).collect::<Vec<_>>(), ["accepted", "pending", "rejected"]);
    assert_eq!(c.answers.iter().map(|a| (a.kept, a.turned_down, a.missed)).collect::<Vec<_>>(), [(1, 0, 0), (1, 1, 0), (1, 0, 0)]);
    assert!(w.p.decide_compared(packet, "P1", w.cost, Some(beta)).unwrap_err().to_string().contains("already been decided"));
    assert!(w.p.decide_compared(packet, "P2", w.cost, None).is_err(), "nobody suggested that");
    assert!(w.p.decide_compared(packet, "P2", w.access, Some(beta)).is_err(), "Beta did not suggest it");

    w.p.undo().unwrap();
    assert_eq!(w.p.next_undo().unwrap().unwrap(), "Took back one decision on 2 suggestions");
    assert_eq!(w.p.undo().unwrap().unwrap().what, "Took back one decision on 2 suggestions");
    assert!(w.p.list_codings(w.src).unwrap().is_empty());
    assert!(w.p.ai_comparison(packet).unwrap().rows.iter().all(|r| r.status == "pending"));
}

#[test]
fn a_wording_that_cannot_be_accepted_leaves_the_whole_row_waiting() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = compared(&mut w);
    let alpha = packet;
    code(w.cost, "Fares are too high", &mut w);
    let out = w.p.decide_compared(packet, "P1", w.cost, Some(alpha)).unwrap();
    assert_eq!((out.accepted, out.rejected, out.failed.len()), (0, 0, 1));
    assert_eq!(w.p.ai_comparison(packet).unwrap().rows[0].status, "pending");
}

#[test]
fn a_packet_takes_five_answers_and_says_when_two_are_the_same_text() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_packet(&spec(), w.ada).unwrap().run_id;
    assert_eq!(w.p.answer_packet_again(packet, "A", ONE).unwrap().same_as, None, "the first answer is the packet's own");
    assert_eq!(w.p.ai_runs().unwrap().len(), 1);
    assert!(w.p.answer_packet(packet, "B", TWO).unwrap_err().to_string().contains("already has an answer"));
    // A refused paste leaves no run behind.
    assert!(w.p.answer_packet_again(packet, "B", "sorry").is_err());
    assert!(w.p.answer_packet_again(packet, " ", TWO).is_err());
    assert_eq!(w.p.ai_runs().unwrap().len(), 1);
    assert_eq!(w.p.answer_packet_again(packet, "B", &format!("  {ONE}\n")).unwrap().same_as.as_deref(), Some("A"));
    for m in ["C", "D", "E"] {
        w.p.answer_packet_again(packet, m, "[]").unwrap();
    }
    assert!(w.p.answer_packet_again(packet, "F", "[]").unwrap_err().to_string().contains("5 answers"));
    assert_eq!(w.p.ai_comparison(packet).unwrap().room, 0);
}

#[test]
fn an_answer_kept_by_an_earlier_version_is_compared_too() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = compared(&mut w);
    let now = w.p.ai_comparison(packet).unwrap();
    drop(w.p);
    // Version 1.1 kept the counts of an answer and not its suggestions.
    let db = rusqlite::Connection::open(dir.path().join("p.pqda")).unwrap();
    db.execute("UPDATE ai_run SET parsed_result_json = json_remove(parsed_result_json, '$.suggestions') WHERE id = ?1", [packet]).unwrap();
    drop(db);
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let p = Project::open(dir.path().join("p.pqda"), &o).unwrap();
    assert_eq!(p.ai_comparison(packet).unwrap(), now);
}

#[test]
fn the_statement_counts_a_packet_once_however_many_models_answered() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = compared(&mut w);
    code(w.access, "I love", &mut w);
    let review = w.p.build_review_packet(&ReviewSpec::default(), w.ada).unwrap().run_id;
    w.p.answer_review_packet(review, "Gamma", r#"[{"item": "C1", "judgment": "mismatch"}]"#, false).unwrap();
    let text = w.p.ai_disclosure().unwrap();
    assert!(text.contains("2 packets were built") && text.contains("1 was answered (by Alpha, Beta)"), "{text}");
    assert!(text.contains("1 of the packets was taken to more than one model, 3 answers in all"), "{text}");
    assert!(text.contains("second look") && text.contains("1 answer (from Gamma) judged 1 codings"), "{text}");
    assert!(!text.contains('—'));
    let runs = w.p.ai_runs().unwrap();
    assert_eq!(runs.iter().filter(|r| r.answer_of == Some(packet)).count(), 2);
}

#[test]
fn listed_names_are_replaced_in_code_names_too_and_the_answer_still_finds_the_code() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let person = w.p.add_code(&NewCode::new("About Maria")).unwrap();
    let s = DOC.find("I love").unwrap() as i64;
    w.p.add_deid_rules(&serde_json::from_str::<NewDeidRules>(r#"{"terms": ["Maria"], "replacement": "Person 1"}"#).unwrap()).unwrap();
    w.p.set_deid_exports(true).unwrap();
    let packet = w.p.build_packet(&spec(), w.ada).unwrap();
    assert!(!packet.prompt.contains("Maria"), "{}", packet.prompt);
    let shown = packet.prompt.lines().find_map(|l| l.strip_prefix("- About ")).unwrap().to_string();
    let answer = format!(r#"[{{"passage": "P3", "code": "About {shown}", "quote": "I love"}}]"#);
    assert_eq!(w.p.answer_packet(packet.run_id, "Bot", &answer).unwrap().suggested, 1);

    w.p.apply_coding(&NewCoding::new(w.src, s, s + 6, person, w.ada)).unwrap();
    let review = w.p.build_review_packet(&ReviewSpec::default(), w.ada).unwrap();
    assert!(!review.prompt.contains("Maria"), "{}", review.prompt);
}

#[test]
fn a_review_packet_holds_the_codings_and_only_the_codes_they_use() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    assert!(w.p.build_review_packet(&ReviewSpec::default(), w.ada).unwrap_err().to_string().contains("no coding to send"));
    code(w.cost, "too high", &mut w);
    code(w.cost, "I love the new buses.", &mut w);
    let packet = w.p.build_review_packet(&ReviewSpec::default(), w.ada).unwrap();
    assert!(packet.prompt.contains("- Cost: Talk about money.") && !packet.prompt.contains("- Access"));
    assert!(packet.prompt.contains("[C1] Code: Cost\n  Coded words: too high\n  The passage they are in: Fares are too high for me.\n[C2] Code: Cost\n  Coded words: I love the new buses.\n\nANSWER"), "{}", packet.prompt);
    assert!(!packet.prompt.contains("far from my house"), "a passage with no coding stays out");
    let first = w.p.build_review_packet(&ReviewSpec { limit: Some(1), ..Default::default() }, w.ada).unwrap();
    assert_eq!((first.codings, first.more_after, first.next_skip), (1, 1, 1));

    // What may not be sent stays here, by code and by document, and so does everything while AI is off or the project is locked.
    w.p.update_code(w.cost, &CodeEdit { ai_suggestible: Some(false), ..Default::default() }).unwrap();
    assert!(w.p.build_review_packet(&ReviewSpec::default(), w.ada).is_err());
    w.p.undo().unwrap();
    w.p.set_source_do_not_share(w.src, true).unwrap();
    assert!(w.p.build_review_packet(&ReviewSpec::default(), w.ada).is_err());
    w.p.set_source_do_not_share(w.src, false).unwrap();
    w.p.set_ai_mode("off").unwrap();
    assert!(w.p.build_review_packet(&ReviewSpec::default(), w.ada).unwrap_err().to_string().contains("AI is off"));
    w.p.set_ai_mode("packet").unwrap();
    w.p.set_offline_lock(true).unwrap();
    assert!(w.p.build_review_packet(&ReviewSpec::default(), w.ada).is_err());
}

#[test]
fn judgments_are_checked_shown_beside_the_codings_and_change_nothing() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let a = code(w.cost, "too high", &mut w);
    let b = code(w.cost, "I love the new buses.", &mut w);
    let c = code(w.access, "The stop is far", &mut w);
    let before = w.p.list_codings(w.src).unwrap();
    let packet = w.p.build_review_packet(&ReviewSpec::default(), w.ada).unwrap().run_id;
    let answer = r#"Here: [{"item": "C1", "judgment": "Match", "reason": "price"}, {"item": "[c3]", "judgment": "mismatch", "reason": "not money"},
        {"item": "C9", "judgment": "match"}, {"item": "C2", "judgment": "maybe"}, {"item": "C1", "judgment": "mismatch"}, "x"]"#;
    let out = w.p.answer_review_packet(packet, "Alpha", answer, false).unwrap();
    assert_eq!((out.read, out.matches, out.mismatches, out.questionable, out.rejected.len(), out.not_judged), (6, 1, 1, 0, 4, 1));
    let out = w.p.answer_review_packet(packet, "Beta", r#"[{"item": "C2", "judgment": "questionable", "reason": "thin"}]"#, true).unwrap();
    assert_eq!((out.answers, out.questionable), (2, 1));
    assert_eq!(w.p.list_codings(w.src).unwrap(), before, "a judgment changes no coding");
    assert!(w.p.list_proposals(None, None, 10).unwrap().is_empty());

    let r = w.p.coding_review(packet).unwrap();
    assert_eq!((r.coder_name.as_str(), r.room, r.answers.len()), ("Ada", 3, 2));
    let told: Vec<(&str, i64, &str, Vec<&str>)> = r.items.iter().map(|i| (i.item.as_str(), i.coding_id, i.state.as_str(), i.voices.iter().map(|v| v.judgment.as_str()).collect())).collect();
    assert_eq!(told, [("C1", a, "open", vec!["match"]), ("C2", c, "open", vec!["questionable"]), ("C3", b, "open", vec!["mismatch"])]);

    // What the person then does is ordinary coding, and the review follows it, through Undo as well.
    assert_eq!(w.p.keep_reviewed(packet, "C2", true).unwrap().items[1].state, "kept");
    assert_eq!(w.p.keep_reviewed(packet, "C2", false).unwrap().items[1].state, "open");
    w.p.change_coding_code(b, w.access).unwrap();
    let r = w.p.coding_review(packet).unwrap();
    assert_eq!((r.items[2].state.as_str(), r.items[2].now_code.as_deref()), ("changed", Some("Access")));
    w.p.remove_coding(a).unwrap();
    let r = w.p.coding_review(packet).unwrap();
    assert_eq!((r.items[0].state.as_str(), r.items[0].text.as_str()), ("removed", "too high"));
    w.p.undo().unwrap();
    assert_eq!(w.p.coding_review(packet).unwrap().items[0].state, "open");
}

#[test]
fn each_kind_of_packet_takes_only_its_own_kind_of_answer() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let suggest = w.p.build_packet(&spec(), w.ada).unwrap().run_id;
    code(w.cost, "too high", &mut w);
    let review = w.p.build_review_packet(&ReviewSpec::default(), w.ada).unwrap().run_id;
    assert!(w.p.answer_packet(review, "Bot", "[]").unwrap_err().to_string().contains("Check my coding"));
    assert!(w.p.answer_review_packet(suggest, "Bot", "[]", false).is_err());
    assert!(w.p.ai_comparison(review).is_err());
    assert!(w.p.coding_review(suggest).is_err());
    assert!(w.p.ai_comparison(999).is_err());
}
