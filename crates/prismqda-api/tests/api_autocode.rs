//! Auto Code through the command layer: previews, the three ways of finding passages (words, speakers, headings),
//! the review queue (paging, deciding by batch, adjusting), and taking a decision back with one undo.

use prismqda_api::{Api, ApiError};
use serde_json::{json, Value};
use tempfile::TempDir;

fn ok(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args).unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn err(api: &mut Api, cmd: &str, args: Value) -> ApiError {
    api.call(cmd, args).expect_err(&format!("{cmd} should have failed"))
}

fn create(dir: &TempDir, mode: Option<&str>) -> Api {
    let mut a = Api::new("Ada").without_backup_on_open();
    let mut args = json!({ "path": dir.path().join("p.pqda"), "name": "S" });
    if let Some(m) = mode {
        args["coding_mode"] = json!(m);
    }
    ok(&mut a, "project.create", args);
    a
}

fn import(api: &mut Api, dir: &TempDir, file: &str, text: &str, extra: Value) -> i64 {
    let path = dir.path().join(file);
    std::fs::write(&path, text).unwrap();
    let mut args = json!({ "path": path });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        args[k] = v;
    }
    ok(api, "import.run", args)["outcome"]["source_ids"][0].as_i64().unwrap()
}

const DOC: &str = "The cost was high. We stayed anyway.\n\nAccess was easy. No problem at all.\n\nThe cost of access is a worry. It keeps coming up.";

fn doc_project(dir: &TempDir) -> (Api, i64, i64) {
    let mut a = create(dir, None);
    let source = import(&mut a, dir, "t.txt", DOC, json!({}));
    let code = ok(&mut a, "code.add", json!({ "name": "Cost" }))["id"].as_i64().unwrap();
    (a, source, code)
}

#[test]
fn a_preview_counts_and_shows_examples_and_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let (mut a, _, code) = doc_project(&dir);
    let p = ok(&mut a, "autocode.preview", json!({ "query": "cost", "code_id": code, "target": "sentence" }));
    assert_eq!((p["method"].as_str(), p["suggestions"].as_i64(), p["found"].as_i64(), p["documents"].as_i64()), (Some("words"), Some(2), Some(2), Some(1)));
    assert_eq!(p["label"], "Words: cost");
    let first = &p["examples"][0];
    assert_eq!(first["text"], "The cost was high.");
    assert_eq!(first["code_name"], "Cost");
    assert_eq!(first["before"], "");
    assert!(first["after"].as_str().unwrap().starts_with(" We stayed anyway."));
    assert_eq!(p["codes"], json!([{ "code_id": code, "name": "Cost", "new": false, "suggestions": 2 }]));
    assert_eq!(ok(&mut a, "proposal.batches", json!({})), json!([]), "a preview leaves nothing in the queue");
    assert_eq!(ok(&mut a, "proposal.list", json!({})), json!([]));
}

#[test]
fn the_number_of_words_around_a_match_widens_it_inside_its_paragraph() {
    let dir = TempDir::new().unwrap();
    let (mut a, _, code) = doc_project(&dir);
    let p = ok(&mut a, "autocode.preview", json!({ "query": "access", "code_id": code, "target": "words", "around": 2 }));
    // "access" is in two paragraphs; two words each side, never past the start or end of its paragraph.
    let texts: Vec<&str> = p["examples"].as_array().unwrap().iter().map(|e| e["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["Access was easy", "cost of access is a"], "{p}");
    assert_eq!(err(&mut a, "autocode.preview", json!({ "query": "access", "code_id": code, "target": "words", "around": 0 })).code, "bad_args");
    assert_eq!(err(&mut a, "autocode.preview", json!({ "query": "access", "code_id": code, "target": "words", "around": 99 })).code, "bad_args");
}

#[test]
fn running_the_same_search_again_finds_nothing_new() {
    let dir = TempDir::new().unwrap();
    let (mut a, source, code) = doc_project(&dir);
    let args = json!({ "query": "cost", "code_id": code, "target": "sentence" });
    let made = ok(&mut a, "autocode.propose", args.clone());
    assert_eq!((made["created"].as_i64(), made["already_waiting"].as_i64(), made["already_coded"].as_i64()), (Some(2), Some(0), Some(0)));

    // The same suggestions already wait.
    let again = ok(&mut a, "autocode.preview", args.clone());
    assert_eq!((again["suggestions"].as_i64(), again["already_waiting"].as_i64()), (Some(0), Some(2)));
    assert!(err(&mut a, "autocode.propose", args.clone()).message.contains("already waiting"));

    // After they are accepted, they are already coded.
    ok(&mut a, "proposal.decide", json!({ "batch": made["batch"], "accept": true }));
    assert_eq!(ok(&mut a, "coding.list", json!({ "source_id": source })).as_array().unwrap().len(), 2);
    let after = ok(&mut a, "autocode.preview", args.clone());
    assert_eq!((after["suggestions"].as_i64(), after["already_coded"].as_i64()), (Some(0), Some(2)));
    assert!(err(&mut a, "autocode.propose", args).message.contains("already coded"));
    // A search that finds nothing is its own message.
    assert!(err(&mut a, "autocode.propose", json!({ "query": "zebra", "code_id": code })).message.contains("found nothing"));
}

#[test]
fn a_new_code_is_made_when_the_run_is_sent_and_a_code_that_is_gone_is_refused() {
    let dir = TempDir::new().unwrap();
    let (mut a, _, code) = doc_project(&dir);
    let p = ok(&mut a, "autocode.preview", json!({ "query": "access", "new_code": "Access" }));
    assert_eq!(p["codes"], json!([{ "code_id": null, "name": "Access", "new": true, "suggestions": 2 }]));
    assert_eq!(ok(&mut a, "code.list", json!({})).as_array().unwrap().len(), 1, "previewing makes no code");

    let made = ok(&mut a, "autocode.propose", json!({ "query": "access", "new_code": "Access" }));
    let created = made["codes_created"].as_array().unwrap();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0]["name"], "Access");
    let codes = ok(&mut a, "code.list", json!({}));
    let access = codes.as_array().unwrap().iter().find(|c| c["name"] == "Access").unwrap();
    assert!(access["color"].as_str().unwrap().starts_with('#') && access["color"] != "#808080", "the new code gets one of the interface's colors");

    // Naming a code that already exists uses it, in any case.
    let again = ok(&mut a, "autocode.preview", json!({ "query": "cost", "new_code": "cost" }));
    assert_eq!(again["codes"][0]["code_id"], code);
    assert_eq!(again["codes"][0]["new"], false);

    ok(&mut a, "code.retire", json!({ "id": code }));
    assert_eq!(err(&mut a, "autocode.preview", json!({ "query": "cost", "code_id": code })).code, "invalid");
    assert_eq!(err(&mut a, "autocode.preview", json!({ "query": "cost" })).code, "bad_args", "a code is needed");
    assert_eq!(err(&mut a, "autocode.preview", json!({ "method": "tea", "code_id": code })).code, "bad_args");
}

// ---- speakers ----

const TRANSCRIPT: &str = "Interviewer: How do you get to work?\nPriya: I take the train most days.\nINTERVIEWER: And the cost?\npriya: It costs a lot.\nSam: I walk.\n";

fn transcript_project(dir: &TempDir) -> (Api, i64) {
    let mut a = create(dir, None);
    let source = import(&mut a, dir, "talk.txt", TRANSCRIPT, json!({ "source_type": "transcript", "interviewers": ["Interviewer"] }));
    (a, source)
}

#[test]
fn speakers_are_listed_once_each_and_their_turns_become_suggestions() {
    let dir = TempDir::new().unwrap();
    let (mut a, source) = transcript_project(&dir);
    let listed = ok(&mut a, "autocode.speakers", json!({}));
    let rows: Vec<(String, i64, i64)> = listed.as_array().unwrap().iter().map(|g| (g["key"].as_str().unwrap().to_string(), g["turns"].as_i64().unwrap(), g["left_out"].as_i64().unwrap())).collect();
    assert_eq!(rows, [("interviewer".into(), 0, 2), ("priya".into(), 2, 0), ("sam".into(), 1, 0)]);
    assert_eq!(listed[1]["variants"], json!(["Priya", "priya"]));

    let preview = ok(&mut a, "autocode.preview", json!({ "method": "speakers", "speakers": [{ "key": "priya", "new_code": "Priya" }, { "key": "sam", "new_code": "Sam" }] }));
    assert_eq!((preview["suggestions"].as_i64(), preview["documents"].as_i64(), preview["left_out"].as_i64()), (Some(3), Some(1), Some(0)));
    assert_eq!(preview["label"], "Speakers: Priya, Sam");
    assert_eq!(preview["examples"][0]["text"], "I take the train most days.");

    let made = ok(&mut a, "autocode.propose", json!({ "method": "speakers", "speakers": [{ "key": "Priya:", "new_code": "Priya" }] }));
    assert_eq!(made["created"], 2);
    assert_eq!(made["codes_created"].as_array().unwrap().len(), 1);
    let queue = ok(&mut a, "proposal.list", json!({ "batch": made["batch"] }));
    assert_eq!(queue[0]["text"], "I take the train most days.");
    assert!(queue[0]["unit_id"].is_i64(), "a turn is tied to its unit");
    assert!(queue[0]["rationale"].as_str().unwrap().starts_with("autocoded from speaker: "));
    let batches = ok(&mut a, "proposal.batches", json!({}));
    assert_eq!((batches[0]["method"].as_str(), batches[0]["pending"].as_i64()), (Some("speakers"), Some(2)));

    // Priya's code exists now, so a second run names it instead of failing, and finds nothing new while the first waits.
    let second = ok(&mut a, "autocode.preview", json!({ "method": "speakers", "speakers": [{ "key": "priya", "new_code": "priya" }] }));
    assert_eq!((second["suggestions"].as_i64(), second["already_waiting"].as_i64()), (Some(0), Some(2)));

    // The interviewer is left out of coding, so choosing the interviewer finds no turns and says why.
    let none = ok(&mut a, "autocode.preview", json!({ "method": "speakers", "speakers": [{ "key": "interviewer", "new_code": "Question" }] }));
    assert_eq!((none["suggestions"].as_i64(), none["left_out"].as_i64()), (Some(0), Some(2)));

    ok(&mut a, "proposal.decide", json!({ "batch": made["batch"], "accept": true }));
    let codings = ok(&mut a, "coding.list", json!({ "source_id": source }));
    assert_eq!(codings.as_array().unwrap().len(), 2);
    assert_eq!(err(&mut a, "autocode.propose", json!({ "method": "speakers", "speakers": [] })).code, "bad_args");
}

// ---- headings ----

const REPORT: &str = "# Background\n\nPeople ride the bus.\n\n# Findings\n\nThe cost is high.\n\n## Access\n\nStops are far apart.\n\n# Next steps\n\nAsk again.\n";

#[test]
fn sections_under_headings_become_suggestions() {
    let dir = TempDir::new().unwrap();
    let mut a = create(&dir, None);
    let source = import(&mut a, &dir, "report.md", REPORT, json!({}));
    let levels = ok(&mut a, "autocode.headings", json!({}));
    assert_eq!(levels["levels"].as_array().unwrap().iter().map(|l| (l["level"].as_i64().unwrap(), l["count"].as_i64().unwrap())).collect::<Vec<_>>(), [(1, 3), (2, 1)]);

    let p = ok(&mut a, "autocode.preview", json!({ "method": "headings", "levels": [1], "heading_query": "findings", "new_code": "Findings section" }));
    assert_eq!((p["suggestions"].as_i64(), p["label"].as_str()), (Some(1), Some("Headings: level 1 containing findings")));
    let text = p["examples"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("Findings") && text.ends_with("Stops are far apart."), "the section runs through the level-2 heading inside it: {text:?}");

    let made = ok(&mut a, "autocode.propose", json!({ "method": "headings", "levels": [1], "include_heading": false, "new_code": "Body text" }));
    assert_eq!(made["created"], 3);
    let queue = ok(&mut a, "proposal.list", json!({ "batch": made["batch"] }));
    assert_eq!(queue[0]["text"], "People ride the bus.");
    assert!(queue[0]["rationale"].as_str().unwrap().contains("heading: Background"));
    let _ = source;

    assert_eq!(err(&mut a, "autocode.preview", json!({ "method": "headings", "levels": [], "new_code": "X" })).code, "bad_args");
    assert_eq!(err(&mut a, "autocode.preview", json!({ "method": "headings", "levels": [9], "new_code": "X" })).code, "bad_args");
    let none = ok(&mut a, "autocode.preview", json!({ "method": "headings", "levels": [3], "new_code": "X" }));
    assert_eq!(none["suggestions"], 0);
}

#[test]
fn a_project_that_codes_whole_units_only_takes_matches_and_units() {
    let dir = TempDir::new().unwrap();
    let mut a = create(&dir, Some("unit"));
    import(&mut a, &dir, "t.txt", DOC, json!({}));
    let code = ok(&mut a, "code.add", json!({ "name": "Cost" }))["id"].as_i64().unwrap();
    assert_eq!(err(&mut a, "autocode.preview", json!({ "query": "cost", "code_id": code, "target": "paragraph" })).code, "invalid");
    assert_eq!(err(&mut a, "autocode.preview", json!({ "query": "cost", "code_id": code, "target": "words", "around": 3 })).code, "invalid");
    assert_eq!(err(&mut a, "autocode.preview", json!({ "method": "headings", "levels": [1], "code_id": code })).code, "invalid");
    let unit = ok(&mut a, "autocode.preview", json!({ "query": "cost", "code_id": code, "target": "unit" }));
    assert!(unit["suggestions"].as_i64().unwrap() >= 1);
}

// ---- the queue ----

#[test]
fn the_queue_pages_decides_by_batch_adjusts_and_takes_a_decision_back_with_one_undo() {
    let dir = TempDir::new().unwrap();
    let (mut a, source, code) = doc_project(&dir);
    let made = ok(&mut a, "autocode.propose", json!({ "query": "cost OR access", "code_id": code, "target": "sentence" }));
    let batch = made["batch"].clone();
    let total = made["created"].as_i64().unwrap();
    assert!(total >= 3);

    let first_page = ok(&mut a, "proposal.list", json!({ "batch": batch, "limit": 2 }));
    let second_page = ok(&mut a, "proposal.list", json!({ "batch": batch, "limit": 2, "offset": 2 }));
    assert_eq!(first_page.as_array().unwrap().len(), 2);
    assert_ne!(first_page[0]["id"], second_page[0]["id"]);
    assert_eq!(first_page[0]["source_name"], "t");
    assert!(first_page[0]["text"].as_str().unwrap().ends_with('.'));

    // Correct one: move its end back one word and give it another code.
    let other = ok(&mut a, "code.add", json!({ "name": "Other" }))["id"].as_i64().unwrap();
    let id = first_page[0]["id"].as_i64().unwrap();
    let (start, end) = (first_page[0]["start"].as_i64().unwrap(), first_page[0]["end"].as_i64().unwrap());
    let adjusted = ok(&mut a, "proposal.adjust", json!({ "id": id, "start": start, "end": end - 1, "code_id": other }));
    assert_eq!((adjusted["code_id"].as_i64(), adjusted["text"].as_str()), (Some(other), Some("The cost was high")));
    assert_eq!(err(&mut a, "proposal.adjust", json!({ "id": id, "start": 5, "end": 5, "code_id": other })).code, "invalid");

    // Accept the whole batch in one step: every coding is there, with the adjusted one in its corrected form.
    let decided = ok(&mut a, "proposal.decide", json!({ "batch": batch, "accept": true }));
    assert_eq!((decided["accepted"].as_i64(), decided["failed"].as_array().map(Vec::len)), (Some(total), Some(0)));
    let codings = ok(&mut a, "coding.list", json!({ "source_id": source }));
    assert_eq!(codings.as_array().unwrap().len() as i64, total);
    assert!(codings.as_array().unwrap().iter().any(|c| c["code_id"] == other && c["end"].as_i64() == Some(end - 1)));
    let batches = ok(&mut a, "proposal.batches", json!({}));
    assert_eq!((batches[0]["pending"].as_i64(), batches[0]["accepted"].as_i64()), (Some(0), Some(total)));

    // One undo takes the whole decision back, and says how many.
    assert_eq!(ok(&mut a, "undo.next", json!({}))["next"], format!("Took back {total} accepted suggestions"));
    let undone = ok(&mut a, "undo", json!({}));
    assert_eq!(undone["what"], format!("Took back {total} accepted suggestions"));
    assert!(ok(&mut a, "coding.list", json!({ "source_id": source })).as_array().unwrap().is_empty());
    assert_eq!(ok(&mut a, "proposal.batches", json!({}))[0]["pending"].as_i64(), Some(total));

    // Rejecting by batch and undoing it works the same way.
    ok(&mut a, "proposal.decide", json!({ "batch": batch, "accept": false }));
    assert_eq!(ok(&mut a, "proposal.list", json!({ "status": "pending" })).as_array().unwrap().len(), 0);
    ok(&mut a, "undo", json!({}));
    assert_eq!(ok(&mut a, "proposal.list", json!({ "status": "pending" })).as_array().unwrap().len() as i64, total);
    assert_eq!(err(&mut a, "proposal.decide", json!({ "accept": true, "ids": [999999] })).code, "not_found");
}

#[test]
fn text_edits_reject_waiting_suggestions_and_the_queue_shows_that() {
    let dir = TempDir::new().unwrap();
    let (mut a, source, code) = doc_project(&dir);
    ok(&mut a, "autocode.propose", json!({ "query": "cost", "code_id": code, "target": "sentence" }));
    ok(&mut a, "source.edit", json!({ "id": source, "text": format!("Changed. {DOC}") }));
    let rejected = ok(&mut a, "proposal.list", json!({ "status": "rejected" }));
    assert_eq!(rejected.as_array().unwrap().len(), 2);
    assert_eq!(rejected[0]["decided_by"], "text edit");
}

#[test]
fn what_was_rejected_is_left_out_of_the_next_run_unless_it_is_asked_for() {
    let dir = TempDir::new().unwrap();
    let (mut a, _, code) = doc_project(&dir);
    let run = json!({ "query": "cost", "code_id": code, "target": "sentence" });
    ok(&mut a, "autocode.propose", run.clone());
    let first = ok(&mut a, "proposal.list", json!({}))[0]["id"].clone();
    ok(&mut a, "proposal.decide", json!({ "ids": [first], "accept": false }));
    let p = ok(&mut a, "autocode.preview", run.clone());
    assert_eq!((p["suggestions"].as_i64(), p["already_rejected"].as_i64(), p["already_waiting"].as_i64()), (Some(0), Some(1), Some(1)));
    let mut again = run;
    again["suggest_rejected"] = json!(true);
    let p = ok(&mut a, "autocode.preview", again);
    assert_eq!((p["suggestions"].as_i64(), p["already_rejected"].as_i64()), (Some(1), Some(0)));
}

#[test]
fn a_long_passage_is_shown_around_what_matched_with_the_match_marked() {
    let dir = TempDir::new().unwrap();
    let mut a = create(&dir, None);
    let text = format!("{}the cost of it. {}", "A long story. ".repeat(90), "And more. ".repeat(90));
    import(&mut a, &dir, "long.txt", &text, json!({}));
    let code = ok(&mut a, "code.add", json!({ "name": "Cost" }))["id"].as_i64().unwrap();
    ok(&mut a, "autocode.propose", json!({ "query": "cost", "code_id": code, "target": "paragraph" }));
    let row = ok(&mut a, "proposal.list", json!({}))[0].clone();
    let shown: Vec<char> = row["text"].as_str().unwrap().chars().collect();
    let (from, to) = (row["marks"][0][0].as_u64().unwrap() as usize, row["marks"][0][1].as_u64().unwrap() as usize);
    assert_eq!(shown[from..to].iter().collect::<String>(), "cost");
    assert!(row["skipped"].as_u64().unwrap() > 0 && row["truncated"] == json!(true));
    // A suggestion that is only the matched words needs no mark inside it.
    ok(&mut a, "autocode.propose", json!({ "query": "story", "code_id": code, "target": "hit" }));
    let rows = ok(&mut a, "proposal.list", json!({}));
    assert_eq!((rows[1]["text"].as_str(), rows[1]["marks"].clone()), (Some("story"), json!([])));
}

#[test]
fn a_run_can_look_only_where_a_variable_has_a_value_and_says_whose_words_it_found() {
    let dir = TempDir::new().unwrap();
    let (mut a, source, code) = doc_project(&dir);
    let other = import(&mut a, &dir, "other.txt", "Another cost.", json!({}));
    for (case, doc, role) in [("Ana", source, "Lead"), ("Bo", other, "Member")] {
        let id = ok(&mut a, "case.add", json!({ "name": case }))["id"].as_i64().unwrap();
        ok(&mut a, "case.assign", json!({ "case_id": id, "source_id": doc }));
        if case == "Ana" {
            ok(&mut a, "variable.define", json!({ "name": "Role", "level": "nominal" }));
        }
        ok(&mut a, "variable.set_values", json!({ "variable": "Role", "changes": [{ "case_id": id, "value": role }] }));
    }
    let listed = ok(&mut a, "autocode.variables", json!({}));
    assert_eq!(listed, json!([{ "applies_to": "case", "name": "Role", "values": [["Lead", 1], ["Member", 1]] }]));
    let mut run = json!({ "query": "cost", "code_id": code, "target": "sentence", "variable": { "applies_to": "case", "name": "Role", "value": "Member" } });
    assert_eq!(ok(&mut a, "autocode.preview", run.clone())["found"], 1);
    ok(&mut a, "autocode.propose", run.clone());
    assert_eq!(ok(&mut a, "proposal.list", json!({}))[0]["case_names"], json!(["Bo"]));
    run["variable"]["name"] = json!("Nothing");
    assert_eq!(err(&mut a, "autocode.preview", run).code, "invalid");
}

#[test]
fn a_rejection_from_before_the_text_changed_no_longer_hides_a_suggestion() {
    let dir = TempDir::new().unwrap();
    let (mut a, source, code) = doc_project(&dir);
    let run = json!({ "query": "stayed", "code_id": code, "target": "hit" });
    ok(&mut a, "autocode.propose", run.clone());
    let first = ok(&mut a, "proposal.list", json!({}))[0]["id"].clone();
    ok(&mut a, "proposal.decide", json!({ "ids": [first], "accept": false }));
    assert_eq!(ok(&mut a, "autocode.preview", run.clone())["already_rejected"].as_i64(), Some(1));
    std::thread::sleep(std::time::Duration::from_millis(20));
    ok(&mut a, "source.edit", json!({ "id": source, "text": DOC.replace("It keeps coming up", "It comes up again") }));
    let p = ok(&mut a, "autocode.preview", run);
    assert_eq!((p["suggestions"].as_i64(), p["already_rejected"].as_i64()), (Some(1), Some(0)));
}

const LIKE: &str = "The bus fare is more than we can afford.\n\nThe ticket price went up and the fare is expensive.\n\nWe walk to the river on Sundays.\n\nI cannot afford the monthly fare, the price is too high.\n\nThe choir sings in the old church.\n\nMoney is short, so an expensive ticket means we stay home.";

#[test]
fn find_more_like_this_lists_passages_in_order_and_sends_only_the_ticked_ones() {
    let dir = TempDir::new().unwrap();
    let mut a = create(&dir, None);
    let source = import(&mut a, &dir, "like.txt", LIKE, json!({}));
    let code = ok(&mut a, "code.add", json!({ "name": "Cost" }))["id"].as_i64().unwrap();
    for words in ["The bus fare is more than we can afford.", "The ticket price went up and the fare is expensive."] {
        let start = LIKE.find(words).unwrap() as i64;
        ok(&mut a, "coding.apply", json!({ "source_id": source, "start": start, "end": start + words.len() as i64, "code_id": code }));
    }
    let list = ok(&mut a, "autocode.similar", json!({ "method": "similar", "code_id": code }));
    assert_eq!((list["examples"].as_i64(), list["thin"].as_bool(), list["looked_at"].as_i64()), (Some(2), Some(true), Some(4)), "{list}");
    assert_eq!(list["label"], "Like Cost");
    let texts: Vec<&str> = list["passages"].as_array().unwrap().iter().map(|p| p["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["I cannot afford the monthly fare, the price is too high.", "Money is short, so an expensive ticket means we stay home."], "passages with no shared word are not listed");
    assert_eq!(list["passages"][0]["rank"], 1);
    assert!(list["passages"][0]["words"].as_array().unwrap().iter().any(|w| w == "fare"), "{list}");
    assert!(list.get("score").is_none() && list["passages"][0].get("score").is_none(), "no score is given, only the order");
    assert_eq!(ok(&mut a, "proposal.batches", json!({})), json!([]), "a list leaves nothing in the queue");

    // Sending needs the ticked passages, and sends only those.
    assert_eq!(err(&mut a, "autocode.propose", json!({ "method": "similar", "code_id": code })).code, "bad_args");
    let first = list["passages"][0]["unit_id"].as_i64().unwrap();
    let sent = ok(&mut a, "autocode.propose", json!({ "method": "similar", "code_id": code, "unit_ids": [first] }));
    assert_eq!(sent["created"], 1);
    let waiting = ok(&mut a, "proposal.list", json!({ "status": "pending" }));
    assert!(waiting[0]["rationale"].as_str().unwrap().starts_with("found like Cost: "), "{waiting}");
    assert_eq!(ok(&mut a, "proposal.batches", json!({}))[0]["method"], "similar");

    // What waits in the queue is left out of the next list, and once rejected it counts against the words it has.
    let again = ok(&mut a, "autocode.similar", json!({ "method": "similar", "code_id": code }));
    assert_eq!((again["already_waiting"].as_i64(), again["passages"].as_array().unwrap().len()), (Some(1), 1), "{again}");
    let id = waiting[0]["id"].as_i64().unwrap();
    ok(&mut a, "proposal.decide", json!({ "ids": [id], "accept": false }));
    let after = ok(&mut a, "autocode.similar", json!({ "method": "similar", "code_id": code }));
    assert_eq!((after["against"].as_i64(), after["already_rejected"].as_i64()), (Some(1), Some(1)), "{after}");

    // A code with nothing coded, and a limit by a variable, are refused with a reason.
    let empty = ok(&mut a, "code.add", json!({ "name": "Weather" }))["id"].as_i64().unwrap();
    assert!(err(&mut a, "autocode.similar", json!({ "method": "similar", "code_id": empty })).message.contains("no passage is coded Weather"));
    assert_eq!(err(&mut a, "autocode.similar", json!({ "method": "similar", "code_id": code, "variable": { "applies_to": "source", "name": "x", "value": "y" } })).code, "invalid");
    assert_eq!(err(&mut a, "autocode.similar", json!({ "method": "similar", "code_id": code, "limit": 0 })).code, "bad_args");
}
