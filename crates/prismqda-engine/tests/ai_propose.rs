//! Codes proposed by several models from the same passages (decision 219): a packet of passages goes to more than one model, each answer's
//! codes are checked by their quotations and laid side by side, and the person makes the ones they want, one at a time, with no codings.

use prismqda_engine::{NewCode, NewCoder, NewCoding, NewProject, NewSource, OpenOptions, Project, ProposeChoice, ProposeSpec, SourceType};
use tempfile::TempDir;

const DOC: &str = "\
The fare went up again and I cannot pay it.\n\n\
A monthly pass costs more than my phone.\n\n\
The bus was late three times this week.\n\n\
I waited forty minutes in the cold for the bus.\n\n\
It is so crowded that I stand the whole way.\n\n\
The driver was kind to my mother.";

struct World {
    p: Project,
    me: i64,
    src: i64,
    lateness: i64,
}

fn world(dir: &TempDir) -> World {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    let src = p.add_source(&NewSource::new("Riders", SourceType::Document, DOC)).unwrap();
    let me = p.add_coder(&NewCoder::human("Ada")).unwrap();
    let lateness = p.add_code(&NewCode::new("Lateness")).unwrap();
    World { p, me, src, lateness }
}

fn spec(json: &str) -> ProposeSpec {
    serde_json::from_str(json).unwrap()
}

#[test]
fn a_packet_holds_the_uncoded_passages_and_the_names_of_the_codes_there_are() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_propose_packet(&spec("{}"), w.me).unwrap();
    assert_eq!(packet.passages, 6);
    assert_eq!(packet.told_codes, 1);
    assert!(packet.prompt.contains("CODES THE CODEBOOK HAS ALREADY\nDo not propose these again; propose codes for what they leave out.\n- Lateness\n"), "{}", packet.prompt);
    assert!(packet.prompt.contains("[P1] \"The fare went up again and I cannot pay it.\""));
    assert!(!packet.prompt.contains("Riders"), "the name of a document is not sent");

    // A passage the person coded is left out, and a packet without the codebook's names says nothing of it.
    let words = "The bus was late three times this week.";
    let s = DOC[..DOC.find(words).unwrap()].chars().count() as i64;
    w.p.apply_coding(&NewCoding::new(w.src, s, s + words.chars().count() as i64, w.lateness, w.me)).unwrap();
    let packet = w.p.build_propose_packet(&spec(r#"{"tell_codes": false}"#), w.me).unwrap();
    assert_eq!((packet.passages, packet.left_out.already_coded, packet.told_codes), (5, 1, 0));
    assert!(!packet.prompt.contains("CODES THE CODEBOOK HAS ALREADY"));

    // Too few passages give a model too little.
    let err = w.p.build_propose_packet(&spec(r#"{"limit": 3}"#), w.me).unwrap_err().to_string();
    assert!(err.contains("needs at least 5"), "{err}");
}

#[test]
fn each_answer_keeps_the_codes_its_quotations_bear_out_and_names_alike_are_shown_together() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_propose_packet(&spec("{}"), w.me).unwrap();
    let first = r#"Here you are:
    [{"name": "Cost of fares", "definition": "What riding costs.", "quotes": [{"passage": "P1", "quote": "I cannot pay it"}, {"passage": "P2", "quote": "costs more than my phone"}]},
     {"name": "Crowding", "definition": "No room.", "quotes": [{"passage": "P5", "quote": "standing room only"}]},
     {"name": "Lateness", "definition": "Late buses.", "quotes": [{"passage": "P3", "quote": "late three times this week"}]},
     {"name": "Kind staff", "quotes": [{"passage": "P6", "quote": "kind"}]}]"#;
    let o = w.p.answer_propose_packet(packet.run_id, "Model A", first, false).unwrap();
    assert_eq!((o.read, o.codes, o.quotes), (4, 2, 3));
    assert!(o.rejected.iter().any(|r| r.code == "Crowding" && r.why.contains("not in passage P5 word for word")), "{:?}", o.rejected);
    assert!(o.rejected.iter().any(|r| r.code == "Kind staff" && r.why.contains("fewer than 3 words")), "{:?}", o.rejected);

    let second = r#"[{"name": "costs of fare", "definition": "Money.", "quotes": [{"passage": "P1", "quote": "The fare went up again"}]},
                     {"name": "Waiting in the cold", "definition": "Waits outside.", "quotes": [{"passage": "P4", "quote": "forty minutes in the cold"}]}]"#;
    assert!(w.p.answer_propose_packet(packet.run_id, "Model B", second, false).unwrap_err().to_string().contains("already has an answer"));
    let o = w.p.answer_propose_packet(packet.run_id, "Model B", second, true).unwrap();
    assert_eq!((o.codes, o.answers), (2, 2));

    let view = w.p.proposed_codes(o.run_id).unwrap();
    assert_eq!(view.answers.len(), 2);
    let a = &view.answers[0];
    let cost = &a.codes[0];
    assert_eq!(cost.name, "Cost of fares");
    assert_eq!(cost.alike, vec![view.answers[1].codes[0].key.clone()], "the names read alike");
    let q = &cost.quotes[0];
    assert_eq!(q.text, "I cannot pay it");
    assert!(q.exact);
    assert_eq!(&DOC.chars().skip(q.start as usize).take((q.end - q.start) as usize).collect::<String>(), "I cannot pay it");
    let late = &a.codes[1];
    assert_eq!(late.existing, Some(w.lateness), "a code the codebook has already is shown as such");
    assert!(view.answers[1].codes[1].alike.is_empty());
}

#[test]
fn a_chosen_code_is_made_with_no_codings_once_and_undo_takes_it_back() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_propose_packet(&spec("{}"), w.me).unwrap();
    let answer = r#"[{"name": "Cost of fares", "definition": "What riding costs.", "quotes": [{"passage": "P1", "quote": "I cannot pay it"}]}]"#;
    let o = w.p.answer_propose_packet(packet.run_id, "Model A", answer, false).unwrap();
    let key = w.p.proposed_codes(o.run_id).unwrap().answers[0].codes[0].key.clone();
    let choice = |name: &str| ProposeChoice { run_id: o.run_id, key: key.clone(), name: name.into(), definition: "Money spent on riding.".into(), parent_id: None, color: Some("#336699".into()) };

    // A name the codebook has at that place is refused.
    assert!(w.p.make_proposed_code(&choice("lateness")).unwrap_err().to_string().contains("already a code named"));
    let id = w.p.make_proposed_code(&choice("Fares")).unwrap();
    let code = w.p.list_codes().unwrap().into_iter().find(|c| c.id == id).unwrap();
    assert_eq!((code.name.as_str(), code.definition.as_str(), code.color.as_str()), ("Fares", "Money spent on riding.", "#336699"));
    assert_eq!(w.p.proposed_codes(o.run_id).unwrap().answers[0].codes[0].made, Some(id));
    assert!(w.p.make_proposed_code(&choice("Fares again")).unwrap_err().to_string().contains("already made"));
    assert!(w.p.ai_disclosure().unwrap().contains("1 answer (from Model A) proposed 1 codes"), "{}", w.p.ai_disclosure().unwrap());
    assert!(w.p.ai_disclosure().unwrap().contains("1 of the proposed codes were made."));

    w.p.undo().unwrap().unwrap();
    assert!(w.p.list_codes().unwrap().iter().all(|c| c.id != id || c.status != "active"));
    assert_eq!(w.p.proposed_codes(o.run_id).unwrap().answers[0].codes[0].made, None, "after Undo it can be made again");

    // Its answer is not taken as an answer to an ordinary packet.
    let err = w.p.answer_packet(packet.run_id, "Model C", answer).unwrap_err().to_string();
    assert!(err.contains("Propose codes tab"), "{err}");
}
