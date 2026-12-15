//! The research question kept with the project: changed after the project is made, logged, and put back by Undo.

use prismqda_engine::{NewProject, OpenOptions, Project};
use tempfile::TempDir;

#[test]
fn the_research_question_can_be_changed_and_undone() {
    let dir = TempDir::new().unwrap();
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut new = NewProject::new("P");
    new.research_questions = "How do riders cope?".to_string();
    let mut p = Project::create(dir.path().join("p.pqda"), &new, &o).unwrap();

    p.set_research_questions("  How do riders cope with delays?  ").unwrap();
    assert_eq!(p.info().unwrap().research_questions, "How do riders cope with delays?", "the question is trimmed");
    assert_eq!(p.events(1).unwrap()[0].action, "project.research_questions");

    let before = p.events(100).unwrap().len();
    p.set_research_questions("How do riders cope with delays?").unwrap();
    assert_eq!(p.events(100).unwrap().len(), before, "the same question again changes nothing and logs nothing");

    let undone = p.undo().unwrap().expect("there is a change to undo");
    assert_eq!(undone.action, "project.research_questions");
    assert_eq!(p.info().unwrap().research_questions, "How do riders cope?");
}
