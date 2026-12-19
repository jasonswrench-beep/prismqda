//! A dictionary of one's own (decisions 223 and 224): categories of words, phrases and patterns kept in the project, read and written as
//! CSV, filled from SKOS, counted by document and case, and kept as variables of cases.

use prismqda_engine::{CategorySpec, DictCountSpec, NewProject, NewSource, OpenOptions, Project, SourceType};
use tempfile::TempDir;

fn project(dir: &TempDir) -> (Project, i64, i64) {
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    let a = p.add_source(&NewSource::new("Ann", SourceType::Document, "The bus fare went up.\nThe cost of living is hard, and prices rise.\nI have free time on Sunday.")).unwrap();
    let b = p.add_source(&NewSource::new("Ben", SourceType::Document, "Free tickets would help.\nThe price is the problem.")).unwrap();
    let ca = p.add_case("Ann", "").unwrap().id;
    let cb = p.add_case("Ben", "").unwrap().id;
    p.assign_source_to_case(ca, a).unwrap();
    p.assign_source_to_case(cb, b).unwrap();
    (p, ca, cb)
}

fn money() -> CategorySpec {
    CategorySpec {
        id: None,
        name: "Money".into(),
        description: "What things cost".into(),
        entries: ["fare", "cost of living", "pric*", "free", "  FARE "].map(String::from).to_vec(),
        rule_out: vec!["free time".into()],
    }
}

fn all() -> DictCountSpec {
    serde_json::from_str("{}").unwrap()
}

#[test]
fn a_category_is_kept_counted_and_made_into_a_variable_of_cases() {
    let dir = TempDir::new().unwrap();
    let (mut p, ca, cb) = project(&dir);
    let c = p.save_category(&money()).unwrap();
    let words: Vec<(&str, &str)> = c.entries.iter().map(|e| (e.entry.as_str(), e.kind.as_str())).collect();
    assert_eq!(words, [("cost of living", "phrase"), ("fare", "word"), ("free", "word"), ("pric*", "pattern")], "the same word twice is kept once");
    assert_eq!(c.rule_out.len(), 1);
    // Names are unique whatever the capitals, and a category needs something to match.
    assert!(p.save_category(&CategorySpec { name: "money".into(), ..money() }).is_err());
    assert!(p.save_category(&CategorySpec { entries: vec![], ..money() }).is_err());

    let n = p.dictionary_counts(&all()).unwrap();
    let m = &n.categories[0];
    // fare, cost of living, prices (Ann); free, price (Ben). "free time" is ruled out.
    assert_eq!((m.matches, m.passages, m.documents, m.cases, m.ruled_out), (5, 4, 2, 2, 1), "{m:?}");
    assert_eq!(n.documents.iter().map(|d| (d.name.as_str(), d.matches[0])).collect::<Vec<_>>(), [("Ann", 3), ("Ben", 2)]);
    assert_eq!(n.cases.iter().map(|d| (d.id, d.matches[0])).collect::<Vec<_>>(), [(ca, 3), (cb, 2)]);
    assert_eq!(p.category_search(c.id).unwrap(), "(\"cost of living\" OR fare OR free OR pric*) NOT (\"free time\")");

    let v = p.dictionary_variables(&all(), false).unwrap();
    assert_eq!(v.variables, ["Dictionary: Money"]);
    let data = p.case_data().unwrap();
    let col = data.variables.iter().position(|d| d.name == "Dictionary: Money").unwrap();
    let values: Vec<Option<String>> = data.values.iter().map(|row| row[col].clone()).collect();
    assert_eq!(values, [Some("3".to_string()), Some("2".to_string())]);
    // Made again, the same variable is brought up to date, not made twice.
    p.dictionary_variables(&all(), true).unwrap();
    let data = p.case_data().unwrap();
    assert_eq!(data.variables.iter().filter(|d| d.name.starts_with("Dictionary: ")).count(), 1);

    // Edited, then removed.
    let edited = p.save_category(&CategorySpec { id: Some(c.id), name: "Cost".into(), entries: vec!["fare".into()], ..money() }).unwrap();
    assert_eq!((edited.name.as_str(), edited.entries.len()), ("Cost", 1));
    p.delete_category(c.id).unwrap();
    assert!(p.dictionary().unwrap().categories.is_empty());
    assert!(p.dictionary_counts(&all()).is_err());
}

#[test]
fn a_dictionary_goes_out_as_csv_and_comes_back_and_skos_makes_categories() {
    let dir = TempDir::new().unwrap();
    let (mut p, _, _) = project(&dir);
    p.save_category(&money()).unwrap();
    let csv = p.dictionary_csv().unwrap();
    assert!(csv.starts_with("category,description,entry,rules_out\r\n"));
    assert!(csv.contains("Money,What things cost,free time,yes\r\n"), "{csv}");

    let dir2 = TempDir::new().unwrap();
    let (mut q, _, _) = project(&dir2);
    let look = q.import_dictionary_csv(&csv, false).unwrap();
    assert!(!look.applied && q.dictionary().unwrap().categories.is_empty(), "a look adds nothing");
    assert_eq!((look.categories[0].entries, look.categories[0].rule_out, look.categories[0].new), (4, 1, true));
    q.import_dictionary_csv(&csv, true).unwrap();
    let texts = |d: prismqda_engine::Dictionary| -> Vec<(String, String, Vec<String>, Vec<String>)> {
        d.categories.into_iter().map(|c| (c.name, c.description, c.entries.into_iter().map(|e| e.entry).collect(), c.rule_out.into_iter().map(|e| e.entry).collect())).collect()
    };
    assert_eq!(texts(q.dictionary().unwrap()), texts(p.dictionary().unwrap()));
    // Read again, nothing is new; a file with no header is read as category, entry.
    let again = q.import_dictionary_csv(&csv, true).unwrap();
    assert_eq!((again.categories[0].entries, again.categories[0].known), (0, 5));
    let plain = q.import_dictionary_csv("Money,bus\nTravel;train\n,orphan\n", true).unwrap();
    assert_eq!(plain.categories.len(), 2);
    assert_eq!(plain.problems.len(), 1, "{:?}", plain.problems);

    let ttl = r#"@prefix skos: <http://www.w3.org/2004/02/skos/core#> .
@prefix ex: <http://example.org/v#> .
ex:transport a skos:Concept ; skos:prefLabel "Transport"@en , "Verkehr"@de ; skos:definition "Getting about"@en .
ex:bus a skos:Concept ; skos:prefLabel "bus"@en ; skos:altLabel "coach"@en , "Bus"@de ; skos:broader ex:transport .
ex:rail skos:prefLabel "train"@en ; skos:hiddenLabel "trian"@en ; skos:broader ex:transport .
"#;
    let dir3 = TempDir::new().unwrap();
    let (mut r, _, _) = project(&dir3);
    let each = r.import_skos(ttl, "en", false, false).unwrap();
    assert_eq!(each.categories.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Transport", "bus", "train"]);
    r.import_skos(ttl, "en", true, true).unwrap();
    let d = r.dictionary().unwrap();
    assert_eq!(d.categories.len(), 1);
    assert_eq!(d.categories[0].description, "Getting about");
    assert_eq!(d.categories[0].entries.iter().map(|e| e.entry.as_str()).collect::<Vec<_>>(), ["bus", "coach", "train", "Transport", "trian"]);
    assert!(r.import_skos("not a vocabulary", "en", false, false).is_err());
}

#[test]
fn the_list_of_words_to_leave_out_is_kept_with_the_project() {
    let dir = TempDir::new().unwrap();
    let (mut p, _, _) = project(&dir);
    assert_eq!(p.set_leave_out(&["um".into(), " you  know ".into(), "UM".into(), String::new()]).unwrap(), ["um", "you know"]);
    let path = dir.path().join("p.pqda");
    drop(p);
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let p = Project::open(&path, &o).unwrap();
    assert_eq!(p.dictionary().unwrap().leave_out, ["um", "you know"]);
}
