//! Related words in search (decision 215): words the documents use in the same places as a word searched for, and its other forms.

use prismqda_engine::{Error, ImportBatch, ImportedSource, ImportedUnit, NewProject, OpenOptions, Project, RelatedSpec, SourceType, UnitKind};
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

fn setup() -> (Project, TempDir) {
    let dir = TempDir::new().unwrap();
    let mut p = Project::create(dir.path().join("r.pqda"), &NewProject::new("Related"), &options()).unwrap();
    let mut text = String::new();
    let mut units = Vec::new();
    for para in COST.iter().chain(SAFETY.iter()).chain(OTHER.iter()) {
        let start = text.chars().count() as i64;
        text.push_str(para);
        units.push(ImportedUnit::new(start, text.chars().count() as i64, UnitKind::Paragraph));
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
    p.apply_import(&batch).unwrap();
    (p, dir)
}

const MONEY: [&str; 8] = ["afford", "pay", "expensive", "price", "ticket", "money", "pass", "cheaper"];
const DANGER: [&str; 8] = ["unsafe", "safe", "dark", "night", "dangerous", "platform", "empty", "lit"];

#[test]
fn words_used_in_the_same_places_are_offered_with_the_company_they_share() {
    let (p, _d) = setup();
    let r = p.related_words(&RelatedSpec::new("fare")).unwrap();
    assert_eq!(r.passages, 26);
    assert!(r.only_or);
    assert_eq!(r.terms.len(), 1);
    let t = &r.terms[0];
    assert_eq!((t.term.as_str(), t.from, t.to, t.passages), ("fare", 0, 4, 6));

    // The other form the search does not find: "Fares rose twice".
    assert_eq!(t.forms.len(), 1);
    assert_eq!((t.forms[0].word.as_str(), t.forms[0].passages, t.forms[0].without_term), ("fares", 1, 1));

    // Words about money come first; none about safety, and never the word itself or a form of it.
    assert!(!t.related.is_empty() && t.related.len() <= 10);
    for w in t.related.iter().take(5) {
        assert!(MONEY.contains(&w.word.as_str()), "{} is not a word about money", w.word);
    }
    for w in &t.related {
        assert!(!DANGER.contains(&w.word.as_str()), "{} is about safety", w.word);
        assert!(!w.word.starts_with("fare"));
        assert!(!w.near.is_empty() && w.near.len() <= 4, "{} names no shared words", w.word);
        assert!(w.without_term <= w.passages);
    }
    let price = t.related.iter().find(|w| w.word == "price").expect("price is offered");
    assert_eq!((price.passages, price.without_term), (5, 2));
    // The list is rough on this little text, and says so.
    assert!(t.note.as_deref().unwrap().contains("rough"));
    assert!(r.notes[0].contains("Nothing is added to the search until you tick it"));

    // The limit holds, and the same question gives the same answer.
    let two = p.related_words(&RelatedSpec { limit: 2, ..RelatedSpec::new("fare") }).unwrap();
    assert_eq!(two.terms[0].related, t.related[..2].to_vec());
}

#[test]
fn each_plain_word_of_a_search_gets_its_own_list_and_words_already_searched_are_not_offered() {
    let (p, _d) = setup();
    let r = p.related_words(&RelatedSpec::new("price OR fare")).unwrap();
    assert!(r.only_or);
    assert_eq!(r.terms.iter().map(|t| (t.term.as_str(), t.from, t.to)).collect::<Vec<_>>(), vec![("price", 0, 5), ("fare", 9, 13)]);
    for t in &r.terms {
        assert!(t.related.iter().all(|w| !w.word.starts_with("price") && !w.word.starts_with("fare")));
    }
    assert_eq!(r.terms[0].forms.iter().map(|f| f.word.as_str()).collect::<Vec<_>>(), vec!["prices"]);

    // Only a list of terms joined by OR can take a word at its end.
    for (q, only_or) in [("fare AND price", false), ("fare price", false), ("(fare OR price)", false), ("NOT fare", false), ("\"bus fare\" OR price", true), ("fare NEAR/3 price", false)] {
        assert_eq!(p.related_words(&RelatedSpec::new(q)).unwrap().only_or, only_or, "{q}");
    }
    // A phrase, a pattern and a regular expression are left as they are; only plain words get lists.
    let r = p.related_words(&RelatedSpec::new("\"bus fare\" OR pric* OR /tick.t/ OR money")).unwrap();
    assert_eq!(r.terms.iter().map(|t| t.term.as_str()).collect::<Vec<_>>(), vec!["money"]);

    // Where a word is counts in UTF-16 code units, as the interface counts: the emoji is two.
    let r = p.related_words(&RelatedSpec::new("\u{1F600} OR café OR fare")).unwrap();
    let fare = r.terms.iter().find(|t| t.term == "fare").unwrap();
    assert_eq!((fare.from, fare.to), (14, 18));
    let cafe = r.terms.iter().find(|t| t.term == "café").unwrap();
    assert_eq!((cafe.from, cafe.to), (6, 10));
    assert!(cafe.note.as_deref().unwrap().contains("not in the documents"));
}

#[test]
fn a_word_that_cannot_be_described_says_why_and_bad_questions_are_refused() {
    let (p, _d) = setup();
    let r = p.related_words(&RelatedSpec::new("the OR unsafe OR zebra")).unwrap();
    let notes: Vec<&str> = r.terms.iter().map(|t| t.note.as_deref().unwrap_or("")).collect();
    assert!(notes[0].contains("short or common word"), "{}", notes[0]);
    assert!(notes[1].contains("too few to say"), "{}", notes[1]);
    assert!(notes[2].contains("not in the documents"), "{}", notes[2]);
    assert!(r.terms.iter().all(|t| t.related.is_empty()));

    // Only the first five words are looked at, and the page is told.
    let r = p.related_words(&RelatedSpec::new("fare OR price OR money OR ticket OR afford OR pay")).unwrap();
    assert_eq!(r.terms.len(), 5);
    assert!(r.notes.iter().any(|n| n.contains("first 5 words")));

    for (spec, says) in [
        (RelatedSpec::new("\"bus fare\""), "no plain word"),
        (RelatedSpec::new("fare*"), "no plain word"),
        (RelatedSpec::new("(fare"), "parenthesis"),
        (RelatedSpec::new(""), "type something"),
        (RelatedSpec { limit: 0, ..RelatedSpec::new("fare") }, "from 1 to 30"),
        (RelatedSpec { limit: 31, ..RelatedSpec::new("fare") }, "from 1 to 30"),
    ] {
        match p.related_words(&spec) {
            Err(Error::Invalid(m)) => assert!(m.contains(says), "{m}"),
            other => panic!("{:?} was not refused: {other:?}", spec.query),
        }
    }
}

#[test]
fn only_the_documents_chosen_are_looked_at() {
    let (p, _d) = setup();
    let r = p.related_words(&RelatedSpec { source_ids: Some(vec![]), ..RelatedSpec::new("fare") }).unwrap();
    assert_eq!(r.passages, 0);
    assert!(r.terms[0].note.as_deref().unwrap().contains("not in the documents"));
}

/// Prints what is offered for a few words of a real project, and how long it takes:
/// set PRISMQDA_EVAL_PROJECT=C:\path\to\project.pqda and PRISMQDA_RELATED=words separated by commas, then
/// cargo test --release -p prismqda-engine --test related -- --ignored --nocapture
#[test]
#[ignore = "needs PRISMQDA_EVAL_PROJECT"]
fn on_a_real_project() {
    let Ok(path) = std::env::var("PRISMQDA_EVAL_PROJECT") else {
        eprintln!("PRISMQDA_EVAL_PROJECT is not set");
        return;
    };
    let dir = TempDir::new().unwrap();
    let copy = dir.path().join("copy.pqda");
    std::fs::copy(&path, &copy).unwrap();
    let p = Project::open(&copy, &options()).unwrap();
    let words = std::env::var("PRISMQDA_RELATED").unwrap_or_else(|_| "cost".to_string());
    for w in words.split(',') {
        let at = std::time::Instant::now();
        let r = p.related_words(&RelatedSpec::new(w.trim())).unwrap();
        println!("{} ({} passages looked at, {:?})", w.trim(), r.passages, at.elapsed());
        for t in &r.terms {
            println!("  {} in {} passages; forms: {}", t.term, t.passages, t.forms.iter().map(|f| format!("{} ({}/{})", f.word, f.without_term, f.passages)).collect::<Vec<_>>().join(", "));
            for x in &t.related {
                println!("    {:<18} {:>4} passages, {:>4} without; near {}", x.word, x.passages, x.without_term, x.near.join(", "));
            }
            if let Some(n) = &t.note {
                println!("  note: {n}");
            }
        }
    }
}
