//! Find more like this (decision 212): passages put in order by how close their words are to the passages already coded with a code.

use prismqda_engine::{Error, ImportBatch, ImportedSource, ImportedUnit, NewCode, NewCoder, NewCoding, NewProject, NewProposal, OpenOptions, Project, ProposalOrigin, SimilarSpec, SourceType, UnitKind};
use tempfile::TempDir;

const COST: [&str; 10] = [
    "The bus fare went up again and the ticket price is more than we can afford.",
    "I pay too much money for the monthly pass; the fare is expensive for a student.",
    "We cannot afford the train fare, so the price decides how often we travel.",
    "Parking costs a fortune and the price keeps rising every year, which is expensive.",
    "Money is tight, and the fare for three children adds up to an expensive trip.",
    "A cheaper fare would help; the price of a single ticket is hard to afford.",
    "The monthly pass is expensive and I pay for it out of a small wage, so money matters.",
    "Taxi prices are so expensive that I only take one when there is no other choice and I can afford it.",
    "Fares rose twice this year and the ticket price is beyond what my family can pay.",
    "Students struggle with the fare; the money for a ticket comes out of their food budget.",
];

const SAFETY: [&str; 10] = [
    "At night the station feels unsafe and the platform is poorly lit.",
    "I worry about walking home from the stop in the dark because the street is empty.",
    "There were fights on the late train, so I feel unsafe after ten.",
    "The underpass is dark and I never feel safe there alone at night.",
    "Cameras and staff on the platform would make me feel safer in the evening.",
    "Women told us the night bus feels dangerous when it is almost empty.",
    "The crossing near the school is dangerous because drivers ignore the lights.",
    "I was threatened on the tram once and now I avoid it late at night.",
    "Better lighting at the stop would make the walk home in the dark feel safe.",
    "Parents keep children off the bus because the route passes a dangerous corner.",
];

const OTHER: [&str; 6] = [
    "The garden by the river is lovely in spring.",
    "My grandmother taught me to bake bread on Sundays.",
    "We watched the football match with neighbours.",
    "The library opened a new reading room upstairs.",
    "Our dog likes the long grass in the park.",
    "The choir sings in the old church every month.",
];

fn options() -> OpenOptions {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    o
}

struct Setup {
    p: Project,
    _dir: TempDir,
    source: i64,
    /// Where each paragraph starts and ends, in the order COST, SAFETY, OTHER.
    places: Vec<(i64, i64)>,
    cost: i64,
    coder: i64,
}

fn setup() -> Setup {
    let dir = TempDir::new().unwrap();
    let mut p = Project::create(dir.path().join("s.pqda"), &NewProject::new("Similar"), &options()).unwrap();
    let mut text = String::new();
    let mut units = Vec::new();
    let mut places = Vec::new();
    for para in COST.iter().chain(SAFETY.iter()).chain(OTHER.iter()) {
        let start = text.chars().count() as i64;
        text.push_str(para);
        let end = text.chars().count() as i64;
        units.push(ImportedUnit::new(start, end, UnitKind::Paragraph));
        places.push((start, end));
        text.push_str("\n\n");
    }
    let batch = ImportBatch {
        sources: vec![ImportedSource {
            name: "Interviews".into(),
            source_type: SourceType::Document,
            folder: String::new(),
            text,
            runs: vec![],
            units,
            default_unit_kind: UnitKind::Paragraph,
            unit_attributes: vec![],
            original_file_hash: None,
            settings: serde_json::Value::Null,
            warnings: vec![],
        }],
        ..Default::default()
    };
    let source = p.apply_import(&batch).unwrap().source_ids[0];
    let cost = p.add_code(&NewCode::new("Cost")).unwrap();
    let coder = p.add_coder(&NewCoder::human("Ada")).unwrap();
    Setup { p, _dir: dir, source, places, cost, coder }
}

impl Setup {
    fn code(&mut self, i: usize, code: i64) -> i64 {
        let (s, e) = self.places[i];
        self.p.apply_coding(&NewCoding::new(self.source, s, e, code, self.coder)).unwrap()
    }

    /// Which paragraph (0 to 25) each listed passage is.
    fn order(&self, spec: &SimilarSpec) -> Vec<usize> {
        let r = self.p.similar_passages(spec).unwrap();
        r.passages.iter().map(|x| self.places.iter().position(|(s, _)| *s == x.start).unwrap()).collect()
    }
}

#[test]
fn passages_with_the_words_of_the_coded_ones_come_first_and_the_coded_ones_are_left_out() {
    let mut s = setup();
    for i in 0..5 {
        s.code(i, s.cost);
    }
    let report = s.p.similar_passages(&SimilarSpec::new(s.cost)).unwrap();
    assert_eq!((report.examples, report.against, report.thin), (5, 0, false));
    assert_eq!(report.looked_at, 21, "the five coded paragraphs are not looked at");
    let order = s.order(&SimilarSpec::new(s.cost));
    assert!(order.iter().all(|i| *i >= 5), "a coded passage is never listed: {order:?}");
    let mut first: Vec<usize> = order.iter().take(5).copied().collect();
    first.sort_unstable();
    assert_eq!(first, [5, 6, 7, 8, 9], "the other five about cost come first: {order:?}");
    // Words, not meaning: "the long grass in the park" shares "park" with "Parking costs a fortune", so it is listed, but after the rest.
    let dog = order.iter().position(|i| *i == 24).expect("the park passage shares a word");
    assert!(order[..dog].iter().all(|i| *i < 20), "{order:?}");
    assert!(report.passages[dog].words == ["park"], "{:?}", report.passages[dog].words);
    assert!(!order.contains(&21) && !order.contains(&22), "a passage that shares no word with the coded ones is not listed: {order:?}");
    // The words that brought a passage up are its own words, shown as written.
    let top = &report.passages[0];
    assert!(!top.words.is_empty() && top.words.len() <= 6);
    for w in &top.words {
        assert!(top.text.to_lowercase().contains(w.as_str()), "{w} is a word of the passage {}", top.text);
    }
    assert!(report.notes[0].contains("not the same meaning"), "the page says what it cannot do");
    // The same project gives the same list.
    assert_eq!(s.order(&SimilarSpec::new(s.cost)), order);
}

#[test]
fn a_passage_coded_by_another_coder_counts_unless_one_coder_is_asked_for() {
    let mut s = setup();
    for i in 0..5 {
        s.code(i, s.cost);
    }
    let bo = s.p.add_coder(&NewCoder::human("Bo")).unwrap();
    let (st, en) = s.places[5];
    s.p.apply_coding(&NewCoding::new(s.source, st, en, s.cost, bo)).unwrap();
    assert!(!s.order(&SimilarSpec::new(s.cost)).contains(&5), "coded by anyone is coded");
    assert_eq!(s.p.similar_passages(&SimilarSpec::new(s.cost)).unwrap().examples, 6);
    let ada_only = SimilarSpec { coder_id: Some(s.coder), ..SimilarSpec::new(s.cost) };
    assert!(s.order(&ada_only).contains(&5), "Bo's coding is not Ada's");
    assert_eq!(s.p.similar_passages(&ada_only).unwrap().examples, 5);
}

#[test]
fn passages_rejected_for_the_code_count_against_their_words() {
    let mut s = setup();
    for i in 0..5 {
        s.code(i, s.cost);
    }
    // "Parking costs a fortune ... price ... expensive" is turned down for Cost in the review queue.
    let before = s.order(&SimilarSpec::new(s.cost));
    let (st, en) = s.places[3];
    let rejected_place = s.places[3];
    // Paragraph 3 is coded, so take its coding away and reject it as a suggestion instead.
    let coding = s.p.list_codings(s.source).unwrap().into_iter().find(|c| c.start == rejected_place.0).unwrap();
    s.p.remove_coding(coding.id).unwrap();
    let batch = s
        .p
        .create_proposals_by(ProposalOrigin::Autocode, "Like: Cost", "similar", &[NewProposal { source_id: s.source, start: st, end: en, code_id: s.cost, coder_id: s.coder, unit_id: None, rationale: String::new() }])
        .unwrap();
    let id = s.p.list_proposals(None, Some(&batch.batch), 10).unwrap()[0].id;
    s.p.decide_proposals(&[id], false).unwrap();
    let report = s.p.similar_passages(&SimilarSpec::new(s.cost)).unwrap();
    assert_eq!((report.examples, report.against), (4, 1));
    assert!(report.thin, "four coded passages are a thin profile");
    assert!(report.notes.iter().any(|n| n.contains("rejected")));
    let after = s.order(&SimilarSpec::new(s.cost));
    let place = |list: &[usize], i: usize| list.iter().position(|x| *x == i);
    // "Taxi prices are so expensive" shared "price" and "expensive" with the rejected passage, so it falls.
    assert!(place(&after, 7) > place(&before, 7), "before {before:?}, after {after:?}");
}

#[test]
fn starting_from_one_coded_passage_uses_that_passage_only() {
    let mut s = setup();
    let first = s.code(0, s.cost);
    for i in 1..5 {
        s.code(i, s.cost);
    }
    let one = SimilarSpec { coding_ids: vec![first], ..SimilarSpec::new(s.cost) };
    let report = s.p.similar_passages(&one).unwrap();
    assert_eq!(report.examples, 1);
    assert!(report.thin && report.notes.iter().any(|n| n.contains("Only 1 coded passage made")));
    assert!(s.order(&one).iter().all(|i| *i >= 5), "the other coded passages are still left out");
    // A coding of another code is refused.
    let safety = s.p.add_code(&NewCode::new("Safety")).unwrap();
    let other = s.code(10, safety);
    let wrong = SimilarSpec { coding_ids: vec![other], ..SimilarSpec::new(s.cost) };
    assert!(matches!(s.p.similar_passages(&wrong), Err(Error::Invalid(m)) if m.contains("not a coding of Cost")));
}

#[test]
fn only_the_passages_asked_for_are_listed_and_the_limit_holds() {
    let mut s = setup();
    for i in 0..5 {
        s.code(i, s.cost);
    }
    let units = s.p.list_units(s.source).unwrap();
    let unit_of = |i: usize| units.iter().find(|u| u.start == s.places[i].0).unwrap().id;
    let ticked = SimilarSpec { unit_ids: Some(vec![unit_of(8), unit_of(20)]), ..SimilarSpec::new(s.cost) };
    assert_eq!(s.order(&ticked), [8], "a ticked passage with no shared word is not listed");
    let two = SimilarSpec { limit: 2, ..SimilarSpec::new(s.cost) };
    assert_eq!(s.order(&two).len(), 2);
    for limit in [0, 201] {
        assert!(s.p.similar_passages(&SimilarSpec { limit, ..SimilarSpec::new(s.cost) }).is_err());
    }
}

#[test]
fn a_code_with_no_passages_or_that_is_not_active_finds_nothing() {
    let mut s = setup();
    assert!(matches!(s.p.similar_passages(&SimilarSpec::new(s.cost)), Err(Error::Invalid(m)) if m.contains("no passage is coded Cost")));
    assert!(matches!(s.p.similar_passages(&SimilarSpec::new(9_999)), Err(Error::NotFound { .. })));
    s.code(0, s.cost);
    s.p.retire_code(s.cost).unwrap();
    assert!(matches!(s.p.similar_passages(&SimilarSpec::new(s.cost)), Err(Error::Invalid(m)) if m.contains("retired")));
}
