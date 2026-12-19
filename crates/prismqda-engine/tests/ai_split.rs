//! Splitting a code that has grown too broad, by packet (decision 217): the passages of one code go to a model, which proposes narrower codes;
//! the person makes the ones they want, with the passages they tick, and one Undo takes the split back.

use prismqda_engine::{CodeEdit, NewCode, NewCoder, NewCoding, NewProject, NewSource, OpenOptions, Project, SourceType, SplitChoice, SplitSpec};
use tempfile::TempDir;

/// Eight passages: three about fares, three about lateness, one about crowding, and one coded twice (by two coders).
const DOC: &str = "\
The fare went up again and I cannot pay it.\n\n\
A monthly pass costs more than my phone.\n\n\
Tickets are too expensive for students.\n\n\
The bus was late three times this week.\n\n\
I waited forty minutes in the cold for the bus.\n\n\
The timetable is never right in the evening.\n\n\
It is so crowded that I stand the whole way.\n\n\
The driver was kind to my mother.";

const PASSAGES: [&str; 8] = [
    "The fare went up again and I cannot pay it.",
    "A monthly pass costs more than my phone.",
    "Tickets are too expensive for students.",
    "The bus was late three times this week.",
    "I waited forty minutes in the cold for the bus.",
    "The timetable is never right in the evening.",
    "It is so crowded that I stand the whole way.",
    "The driver was kind to my mother.",
];

struct World {
    p: Project,
    src: i64,
    ben: i64,
    problems: i64,
}

fn world(dir: &TempDir) -> World {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    let src = p.add_source(&NewSource::new("Riders", SourceType::Document, DOC)).unwrap();
    let ada = p.add_coder(&NewCoder::human("Ada")).unwrap();
    let ben = p.add_coder(&NewCoder::human("Ben")).unwrap();
    let mut code = NewCode::new("Problems");
    code.definition = "Anything riders say goes wrong.".into();
    code.color = Some("#aa3300".into());
    code.rated = true;
    let problems = p.add_code(&code).unwrap();
    let mut w = World { p, src, ben, problems };
    for words in PASSAGES {
        coding(&mut w, words, ada);
    }
    // The first passage is coded by a second coder as well; it is sent once and both codings move.
    coding(&mut w, PASSAGES[0], ben);
    w
}

fn coding(w: &mut World, words: &str, coder: i64) -> i64 {
    let s = DOC[..DOC.find(words).unwrap()].chars().count() as i64;
    w.p.apply_coding(&NewCoding::new(w.src, s, s + words.chars().count() as i64, w.problems, coder)).unwrap()
}

fn spec(w: &World) -> SplitSpec {
    serde_json::from_str(&format!(r#"{{"code_id": {}}}"#, w.problems)).unwrap()
}

fn choice(key: &str, name: &str, items: &[&str]) -> SplitChoice {
    SplitChoice { key: key.to_string(), name: name.to_string(), definition: format!("Talk of {}.", name.to_lowercase()), items: items.iter().map(|s| s.to_string()).collect() }
}

/// How many codings each code has in the document.
fn count(w: &World, code: i64) -> usize {
    w.p.list_codings(w.src).unwrap().iter().filter(|c| c.code_id == code).count()
}

const ANSWER: &str = r#"Here you are:
[{"name": "Cost", "definition": "What riders pay.", "passages": ["P1", "P2", "P3"]},
 {"name": "Delays", "definition": "Buses that come late or not at all.", "passages": ["P4", "P5", "P6", "P2"]},
 {"name": "Problems", "definition": "Same as before.", "passages": ["P7"]},
 {"name": "Nothing", "definition": "", "passages": ["P99"]},
 {"name": "Crowding", "definition": "Too many people on board.", "passages": [7, "P42"]}]"#;

#[test]
fn a_split_packet_holds_one_code_and_its_passages_once_each() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_split_packet(&spec(&w)).unwrap();
    assert_eq!((packet.code_name.as_str(), packet.passages, packet.more), ("Problems", 8, 0));
    assert!(packet.prompt.contains("CODE\nProblems\n  Definition: Anything riders say goes wrong.\n"), "{}", packet.prompt);
    assert!(packet.prompt.contains("[P1] \"The fare went up again and I cannot pay it.\"\n"), "{}", packet.prompt);
    assert!(packet.prompt.contains("[P8] \"The driver was kind to my mother.\"\n"));
    assert!(!packet.prompt.contains("[P9]"), "a passage coded by two coders is sent once");
    assert!(!packet.prompt.contains("Riders"), "document names are not sent");
    assert!(packet.prompt.contains("two to 5 narrower codes"));

    let mut ada = spec(&w);
    ada.coder_id = Some(w.ben);
    let err = w.p.build_split_packet(&ada).unwrap_err().to_string();
    assert!(err.contains("has 1 passages that may be sent, and a split needs at least 6"), "{err}");
    w.p.update_code(w.problems, &CodeEdit { ai_suggestible: Some(false), ..Default::default() }).unwrap();
    assert!(w.p.build_split_packet(&spec(&w)).unwrap_err().to_string().contains("not to be sent to an AI"));
}

#[test]
fn an_answer_keeps_narrower_codes_with_a_name_of_their_own_and_passages_of_the_packet() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_split_packet(&spec(&w)).unwrap();
    let out = w.p.answer_split_packet(packet.run_id, "Chatbot 4", ANSWER, false).unwrap();
    assert_eq!((out.read, out.groups), (5, 3));
    let why: Vec<String> = out.rejected.iter().map(|r| format!("{} {} {}", r.number, r.passage, r.why)).collect();
    assert!(why.iter().any(|w| w.starts_with("2 P2 P2 is already in Cost")), "a passage goes to one narrower code: {why:?}");
    assert!(why.iter().any(|w| w.starts_with("3 ") && w.contains("name of the code it would split")), "{why:?}");
    assert!(why.iter().any(|w| w.starts_with("4 P99 there is no passage")), "{why:?}");
    assert!(why.iter().any(|w| w.starts_with("4 ") && w.contains("names no passage")), "{why:?}");
    assert!(why.iter().any(|w| w.starts_with("5 P42 there is no passage")), "{why:?}");

    let check = w.p.split_check(packet.run_id).unwrap();
    let groups = &check.answers[0].groups;
    assert_eq!(groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Cost", "Delays", "Crowding"]);
    assert_eq!(groups[1].items, ["P4", "P5", "P6"], "the passage already taken is left out of the second");
    assert_eq!(groups[2].items, ["P7"], "a bare number names a passage too");
    assert_eq!(check.passages.len(), 8);
    assert!(check.passages.iter().all(|p| p.coded && p.moved_to.is_empty()), "nothing is moved by an answer");
    assert_eq!(check.answers[0].label, "Chatbot 4");
    assert_eq!(count(&w, w.problems), 9, "the codebook is not touched");
}

#[test]
fn the_chosen_narrower_codes_are_made_under_the_code_and_one_undo_takes_the_split_back() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_split_packet(&spec(&w)).unwrap();
    let out = w.p.answer_split_packet(packet.run_id, "Chatbot 4", ANSWER, false).unwrap();
    let key = |i: usize| format!("{}.{i}", out.run_id);

    // The person makes Cost (renamed Fares) with two of its three passages, and Delays; Crowding is left as a proposal.
    let done = w.p.apply_split(packet.run_id, &[choice(&key(1), "Fares", &["P1", "P2"]), choice(&key(2), "Delays", &["P4", "P5", "P6"])]).unwrap();
    assert_eq!((done.moved, done.not_found), (6, 0), "P1 has two codings, and both move");
    assert_eq!(done.made.iter().map(|m| (m.name.as_str(), m.moved)).collect::<Vec<_>>(), [("Fares", 3), ("Delays", 3)]);
    let codes = w.p.list_codes().unwrap();
    let fares = codes.iter().find(|c| c.name == "Fares").unwrap();
    assert_eq!((fares.parent_id, fares.definition.as_str(), fares.color.as_str(), fares.rated), (Some(w.problems), "Talk of fares.", "#aa3300", true), "made under the code, with its color and rating");
    assert_eq!((count(&w, w.problems), count(&w, fares.id)), (3, 3), "P3, P7 and P8 stay with Problems");

    let check = w.p.split_check(packet.run_id).unwrap();
    assert_eq!(check.answers[0].groups[0].made, Some(fares.id));
    assert_eq!(check.answers[0].groups[2].made, None);
    assert_eq!((check.passages[0].coded, check.passages[0].moved_to.clone()), (false, vec!["Fares".to_string()]));
    assert!(check.passages[2].coded && check.passages[2].moved_to.is_empty());

    // A proposal is made once; a passage moves to one code; a name must be free.
    assert!(w.p.apply_split(packet.run_id, &[choice(&key(1), "Fares again", &["P3"])]).unwrap_err().to_string().contains("already made"));
    assert!(w.p.apply_split(packet.run_id, &[choice(&key(3), "Fares", &["P7"])]).unwrap_err().to_string().contains("already a code named 'Fares' under Problems"));
    assert!(w.p.apply_split(packet.run_id, &[choice(&key(3), "Problems", &["P7"])]).unwrap_err().to_string().contains("name of the code it splits"));
    assert!(w.p.apply_split(packet.run_id, &[choice(&key(3), "Crowding", &[])]).unwrap_err().to_string().contains("tick at least one passage"));
    assert!(w.p.apply_split(packet.run_id, &[choice(&key(3), "Crowding", &["P9"])]).unwrap_err().to_string().contains("no passage P9"));
    assert!(w.p.apply_split(packet.run_id, &[choice("9.9", "Crowding", &["P7"])]).unwrap_err().to_string().contains("no proposed narrower code 9.9"));
    assert!(w.p.apply_split(packet.run_id, &[choice(&key(3), "Crowding", &["P1"])]).unwrap_err().to_string().contains("nothing was split"), "P1 no longer has Problems");
    assert_eq!(w.p.list_codes().unwrap().len(), 3, "a refused split makes nothing");

    assert_eq!(w.p.next_undo().unwrap().as_deref(), Some("Took back the split: removed 2 sub-codes and moved 6 codings back"));
    assert_eq!(w.p.undo().unwrap().unwrap().what, "Took back the split: removed 2 sub-codes and moved 6 codings back");
    assert_eq!(w.p.list_codes().unwrap().len(), 1, "the narrower codes are gone");
    assert_eq!(count(&w, w.problems), 9, "every coding is back with Problems");
    let check = w.p.split_check(packet.run_id).unwrap();
    assert!(check.answers[0].groups.iter().all(|g| g.made.is_none()), "and the proposals can be made again");
    assert!(check.passages.iter().all(|p| p.coded));
}
