//! A check of the codebook by packet (decision 214).

use prismqda_engine::{CodeEdit, CodebookCheckSpec, NewCode, NewCoder, NewCoding, NewDeidRules, NewProject, NewSource, OpenOptions, Project, SourceType};
use tempfile::TempDir;

const DOC: &str = "The fare went up again and I cannot pay it every week.\n\nMy sister drives me when the bus is late.";

struct World {
    p: Project,
    src: i64,
    ada: i64,
    barriers: i64,
    cost: i64,
    price: i64,
    family: i64,
}

fn new_code(p: &mut Project, name: &str, parent: Option<i64>, definition: &str, not_when: &str) -> i64 {
    let mut c = NewCode::new(name);
    c.parent_id = parent;
    c.definition = definition.into();
    c.exclusion_criteria = not_when.into();
    p.add_code(&c).unwrap()
}

fn world(dir: &TempDir) -> World {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    let src = p.add_source(&NewSource::new("Riders", SourceType::Document, DOC)).unwrap();
    let ada = p.add_coder(&NewCoder::human("Ada")).unwrap();
    let barriers = new_code(&mut p, "Barriers", None, "What keeps people from riding.", "Not for what helps them ride.");
    let cost = new_code(&mut p, "Cost", Some(barriers), "Talk about money.", "");
    let price = new_code(&mut p, "Price", Some(barriers), "What things cost.", "Not for wages.");
    let family = new_code(&mut p, "Family", None, "", "");
    World { p, src, ada, barriers, cost, price, family }
}

fn code(w: &mut World, code: i64, words: &str) {
    let s = DOC.find(words).unwrap() as i64;
    w.p.apply_coding(&NewCoding::new(w.src, s, s + words.chars().count() as i64, code, w.ada)).unwrap();
}

fn whole() -> CodebookCheckSpec {
    CodebookCheckSpec::default()
}

#[test]
fn a_codebook_packet_holds_the_codes_in_tree_order_and_no_passage_unless_asked() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let (cost, family) = (w.cost, w.family);
    code(&mut w, cost, "I cannot pay it every week");
    code(&mut w, family, "My sister drives me when the bus is late.");
    let packet = w.p.build_codebook_packet(&whole()).unwrap();
    assert_eq!((packet.codes, packet.examples), (4, 0));
    let text = &packet.prompt;
    assert!(text.contains("[C1] Barriers\n  Definition: What keeps people from riding.\n  Do not use it when: Not for what helps them ride.\n"), "{text}");
    assert!(text.contains("[C2] Cost (under Barriers)\n  Definition: Talk about money.\n  (no limits written)\n"), "{text}");
    assert!(text.contains("[C3] Price (under Barriers)"), "{text}");
    assert!(text.contains("[C4] Family\n  (no definition)\n"), "{text}");
    // What is written is sent even when the definition is not.
    w.p.update_code(w.family, &CodeEdit { exclusion_criteria: Some("Not friends.".into()), ..Default::default() }).unwrap();
    let again = w.p.build_codebook_packet(&whole()).unwrap().prompt;
    assert!(again.contains("[C4] Family\n  (no definition)\n  Do not use it when: Not friends.\n"), "{again}");
    assert!(!text.contains("cannot pay") && !text.contains("Riders"), "no word of a document is sent without the tick");
    // What rules find without a model is listed with the packet.
    let gaps: Vec<(String, String)> = packet.gaps.iter().map(|g| (g.code_name.clone(), g.problem.clone())).collect();
    assert_eq!(gaps, vec![("Cost".to_string(), "no_limits".to_string()), ("Family".to_string(), "no_definition".to_string())]);

    // With the tick, coded passages go with their codes.
    let with: CodebookCheckSpec = serde_json::from_str(r#"{"examples": true}"#).unwrap();
    let packet = w.p.build_codebook_packet(&with).unwrap();
    assert_eq!(packet.examples, 2);
    assert!(packet.prompt.contains("[C2] Cost (under Barriers)\n  Definition: Talk about money.\n  (no limits written)\n  Coded example: \"I cannot pay it every week\"\n"), "{}", packet.prompt);

    // One branch only.
    let branch: CodebookCheckSpec = serde_json::from_str(&format!(r#"{{"parent_id": {}}}"#, w.barriers)).unwrap();
    let packet = w.p.build_codebook_packet(&branch).unwrap();
    assert_eq!(packet.codes, 3);
    assert!(!packet.prompt.contains("Family"));
}

#[test]
fn codes_marked_do_not_share_stay_out_and_names_are_replaced() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    w.p.update_code(w.price, &CodeEdit { do_not_share: Some(true), ..Default::default() }).unwrap();
    w.p.update_code(w.barriers, &CodeEdit { ai_suggestible: Some(false), ..Default::default() }).unwrap();
    w.p.update_code(w.family, &CodeEdit { definition: Some("Help from a sister or brother.".into()), ..Default::default() }).unwrap();
    w.p.add_deid_rules(&serde_json::from_str::<NewDeidRules>(r#"{"terms": ["sister"], "replacement": "Relative 1"}"#).unwrap()).unwrap();
    w.p.set_deid_exports(true).unwrap();
    let packet = w.p.build_codebook_packet(&whole()).unwrap();
    assert_eq!(packet.codes, 2);
    assert_eq!(packet.left_out, vec!["Barriers".to_string(), "Price".to_string()]);
    assert!(!packet.prompt.contains("Price") && !packet.prompt.contains("Barriers"), "a parent kept out is not named either: {}", packet.prompt);
    assert!(packet.prompt.contains("Help from a Relative 1 or brother."), "{}", packet.prompt);
    // Too few codes to compare.
    w.p.update_code(w.cost, &CodeEdit { do_not_share: Some(true), ..Default::default() }).unwrap();
    assert!(w.p.build_codebook_packet(&whole()).unwrap_err().to_string().contains("at least two codes"));
}

const ANSWER: &str = r#"Findings:
[
  {"codes": ["C2", "C3"], "problem": "overlap", "why": "Talk about money and what things cost are the same passages.", "suggestion": "Merge them, or keep Price for fares only."},
  {"codes": ["[C1]"], "problem": "Unclear", "why": "Riding what?", "suggestion": ""},
  {"codes": ["Price"], "problem": "thin", "why": "Three words.", "suggestion": "What a ride or a pass costs the rider."},
  {"codes": ["C4"], "problem": "thin", "why": "It has no definition."},
  {"codes": ["C2"], "problem": "no limits", "why": "It does not say when not to use it."},
  {"codes": ["C2"], "problem": "overlap", "why": "Alone."},
  {"codes": ["C1", "C9"], "problem": "overlap", "why": "C9 is not there."},
  {"codes": ["C1", "C2"], "problem": "thin", "why": "Two codes."},
  {"codes": ["C3"], "problem": "vague", "why": "Not a problem word."},
  {"codes": ["C3", "C2"], "problem": "overlap", "why": "The same again."},
  {"codes": ["C4"], "problem": "unclear", "why": ""}
]"#;

#[test]
fn only_findings_on_codes_of_the_packet_with_a_known_problem_are_kept() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_codebook_packet(&whole()).unwrap().run_id;
    let out = w.p.answer_codebook_packet(packet, "Model A", ANSWER, false).unwrap();
    assert_eq!((out.read, out.findings), (11, 3));
    let why: Vec<String> = out.rejected.iter().map(|r| format!("{} {}", r.number, r.why)).collect();
    assert_eq!(why.len(), 8, "{why:?}");
    assert!(why[0].starts_with("4 Family has no definition; that was already found"), "{why:?}");
    assert!(why[1].starts_with("5 Cost says nothing about when not to use it"), "{why:?}");
    assert!(why[2].starts_with("6 an overlap names two codes"), "{why:?}");
    assert!(why[3].starts_with("7 there is no code \"C9\""), "{why:?}");
    assert!(why[4].starts_with("8 a finding of thin names one code"), "{why:?}");
    assert!(why[5].starts_with("9 \"vague\" is not one of the problems"), "{why:?}");
    assert!(why[6].starts_with("10 the same finding was made twice"), "{why:?}");
    assert!(why[7].starts_with("11 a finding does not say why"), "{why:?}");

    let check = w.p.codebook_check(packet).unwrap();
    assert_eq!((check.codes, check.room, check.branch.clone()), (4, 4, None));
    let a = &check.answers[0];
    assert_eq!((a.label.as_str(), a.findings.len(), a.refused.len()), ("Model A", 3, 8));
    let f = &a.findings[0];
    assert_eq!((f.problem.as_str(), f.codes.len(), f.codes[0].name.as_str(), f.codes[1].name.as_str()), ("overlap", 2, "Cost", "Price"));
    // A code may be named by its name as the packet sent it.
    assert_eq!((a.findings[2].problem.as_str(), a.findings[2].codes[0].name.as_str()), ("thin", "Price"));
    assert_eq!(a.findings[2].suggestion, "What a ride or a pass costs the rider.");

    // A finding changes nothing: the suggestion is not put in, and the definition is as it was.
    assert_eq!(w.p.get_code(w.price).unwrap().definition, "What things cost.");
    // The person sets a finding aside, and can open it again.
    let key = a.findings[1].key.clone();
    let check = w.p.set_aside_finding(packet, &key, true).unwrap();
    assert!(check.answers[0].findings[1].set_aside);
    assert!(!w.p.set_aside_finding(packet, &key, false).unwrap().answers[0].findings[1].set_aside);
    assert!(w.p.set_aside_finding(packet, "99.1", true).is_err());

    // When the person rewrites the definition, the finding shows the new one and that it changed.
    w.p.update_code(w.price, &CodeEdit { definition: Some("What a ride or a pass costs the rider.".into()), ..Default::default() }).unwrap();
    let check = w.p.codebook_check(packet).unwrap();
    let price = &check.answers[0].findings[2].codes[0];
    assert_eq!((price.definition.as_str(), price.changed), ("What a ride or a pass costs the rider.", true));
    assert!(w.p.ai_disclosure().unwrap().contains("check the codebook itself: 1 answer (from Model A) made 3 findings"), "{}", w.p.ai_disclosure().unwrap());
}

#[test]
fn a_codebook_packet_takes_further_answers_and_only_its_own_kind() {
    let dir = TempDir::new().unwrap();
    let mut w = world(&dir);
    let packet = w.p.build_codebook_packet(&whole()).unwrap().run_id;
    assert!(w.p.answer_packet(packet, "Bot", "[]").unwrap_err().to_string().contains("Check the codebook"));
    assert!(w.p.answer_summary_packet(packet, "Bot", "[]", false).is_err());
    w.p.answer_codebook_packet(packet, "Bot", ANSWER, false).unwrap();
    assert!(w.p.answer_codebook_packet(packet, "Bot", "[]", false).unwrap_err().to_string().contains("already has an answer"));
    let again = w.p.answer_codebook_packet(packet, "Bot", ANSWER, true).unwrap();
    assert_eq!((again.answers, again.same_as.as_deref()), (2, Some("Bot")));
    let check = w.p.codebook_check(again.run_id).unwrap();
    let labels: Vec<&str> = check.answers.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(labels, vec!["Bot (1)", "Bot (2)"]);
    // Each answer's findings are set aside on their own.
    let key = check.answers[1].findings[0].key.clone();
    let check = w.p.set_aside_finding(packet, &key, true).unwrap();
    assert!(!check.answers[0].findings[0].set_aside && check.answers[1].findings[0].set_aside);
    // The gaps rules find follow the codebook as it is now.
    assert_eq!(check.gaps.len(), 2);
    w.p.update_code(w.family, &CodeEdit { definition: Some("Help from family.".into()), exclusion_criteria: Some("Not friends.".into()), ..Default::default() }).unwrap();
    assert_eq!(w.p.codebook_check(packet).unwrap().gaps.len(), 1);
    assert_eq!(w.p.codebook_gaps(None).unwrap().len(), 1);
}
