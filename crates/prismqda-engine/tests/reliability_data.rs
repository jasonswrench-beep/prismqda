//! The coding handed to Prism Reliability: the same units, coders and codes an agreement run uses, in the form that program reads.

use prismqda_engine::{AgreementRequest, CoderRole, NewCode, NewCoder, NewCoding, NewDeidRules, NewProject, NewSource, OpenOptions, Project, SourceType, UnitKind};
use rusqlite::Connection;
use serde_json::{json, Value};
use tempfile::TempDir;

struct Fx {
    p: Project,
    _dir: TempDir,
    coders: Vec<i64>,
    codes: Vec<i64>,
    units: Vec<(i64, i64, i64)>,
}

const LINES: [&str; 3] = ["Fees are high, says Sarah.", "The café is open late.", "Parking costs more."];

/// Two documents of three lines each, the first with identifiers of its own; Ada, Ben and a model; Cost, and Other under two parents.
fn fixture() -> Fx {
    let dir = TempDir::new().unwrap();
    let mut o = OpenOptions::new("tester");
    o.backup_on_open = false;
    let mut p = Project::create(dir.path().join("p.pqda"), &NewProject::new("P"), &o).unwrap();
    let mut units = vec![];
    for doc in ["One", "Two"] {
        let source = p.add_source(&NewSource::new(doc, SourceType::Document, LINES.join("\n"))).unwrap();
        let mut start = 0;
        for line in LINES {
            let end = start + line.chars().count() as i64;
            units.push((p.add_unit(source, UnitKind::Paragraph, start, end, None).unwrap(), source, start));
            start = end + 1;
        }
    }
    let c = Connection::open(p.path()).unwrap();
    c.execute("INSERT INTO attribute (name, applies_to, level) VALUES ('external_id', 'unit', 'nominal')", []).unwrap();
    let attr = c.last_insert_rowid();
    for (i, u) in units[..3].iter().enumerate() {
        c.execute("INSERT INTO attribute_value (attribute_id, target_id, value) VALUES (?1, ?2, ?3)", rusqlite::params![attr, u.0, format!("C{}", i + 1)]).unwrap();
    }
    let mut code = |name: &str, parent: Option<i64>| {
        let mut c = NewCode::new(name);
        c.parent_id = parent;
        p.add_code(&c).unwrap()
    };
    let (money, place) = (code("Money", None), code("Place", None));
    let codes = vec![code("Cost", None), code("Other", Some(money)), code("Other", Some(place))];
    let coders = vec![
        p.add_coder(&NewCoder::human("Ada")).unwrap(),
        p.add_coder(&NewCoder::human("Sarah")).unwrap(),
        p.add_coder(&NewCoder { name: "Helper".into(), role: CoderRole::Model, local_id: None, provider: None, model_name: Some("invented".into()), model_version: None }).unwrap(),
    ];
    Fx { p, _dir: dir, coders, codes, units }
}

impl Fx {
    fn code(&mut self, unit: usize, code: usize, coder: usize) {
        let (id, source, start) = self.units[unit];
        let mut c = NewCoding::new(source, start, start + LINES[unit % 3].chars().count() as i64, self.codes[code], self.coders[coder]);
        c.unit_id = Some(id);
        self.p.apply_coding(&c).unwrap();
    }

    fn data(&self, coders: &[usize], more: Value) -> Value {
        let mut v = json!({ "coder_ids": coders.iter().map(|c| self.coders[*c]).collect::<Vec<_>>() });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let req: AgreementRequest = serde_json::from_value(v).unwrap();
        self.p.agreement_data(&req).unwrap()
    }
}

#[test]
fn units_come_in_reading_order_with_their_names_words_and_one_code_each() {
    let mut f = fixture();
    // The second document is coded first, and one line only by Ada.
    for (unit, a, b) in [(4, 1, 2), (0, 0, 0), (1, 0, 1)] {
        f.code(unit, a, 0);
        f.code(unit, b, 1);
    }
    f.code(2, 0, 0);
    let d = f.data(&[0, 1], json!({}));
    assert_eq!((&d["format"], &d["sent_by"], &d["measurement"]), (&json!(1), &json!("PrismQDA"), &json!("nominal")));
    assert_eq!((&d["coders"], &d["models"]), (&json!(["Ada", "Sarah"]), &json!([])));
    assert_eq!(
        d["units"],
        json!([
            { "id": "One: C1", "text": LINES[0], "ratings": ["Cost", "Cost"] },
            { "id": "One: C2", "text": LINES[1], "ratings": ["Cost", "Money > Other"] },
            { "id": "Two: 2", "text": LINES[1], "ratings": ["Money > Other", "Place > Other"] },
        ])
    );
    // Units asked for by number are all there, with nothing where a coder gave none; one document needs no name.
    let d = f.data(&[0, 1], json!({ "unit_ids": [f.units[2].0, f.units[0].0] }));
    assert_eq!(d["units"], json!([{ "id": "C1", "text": LINES[0], "ratings": ["Cost", "Cost"] }, { "id": "C3", "text": LINES[2], "ratings": ["Cost", null] }]));
}

#[test]
fn units_with_several_codes_are_sent_as_lists_and_models_are_named() {
    let mut f = fixture();
    f.code(0, 1, 0);
    f.code(0, 0, 0);
    f.code(0, 0, 2);
    let units = json!([{ "id": "C1", "text": LINES[0], "ratings": [["Cost", "Other"], ["Cost"]] }]);
    let d = f.data(&[0, 2], json!({}));
    assert_eq!((&d["units"], &d["models"]), (&units, &json!(["Helper"])));
    assert_eq!(f.data(&[0, 2], json!({ "mode": "per_code" }))["units"], units);
    // Compared code by code, a single code is still a list.
    f.code(1, 0, 0);
    f.code(1, 0, 2);
    assert_eq!(f.data(&[0, 2], json!({ "mode": "per_code", "unit_ids": [f.units[1].0] }))["units"][0]["ratings"], json!([["Cost"], ["Cost"]]));
}

#[test]
fn names_to_replace_are_replaced_while_the_list_is_applied_to_exports() {
    let mut f = fixture();
    f.code(0, 0, 0);
    f.code(0, 1, 1);
    let rules: NewDeidRules = serde_json::from_value(json!({ "terms": ["Sarah"], "replacement": "P1" })).unwrap();
    f.p.add_deid_rules(&rules).unwrap();
    assert!(f.data(&[0, 1], json!({})).to_string().contains("Sarah"));
    f.p.set_deid_exports(true).unwrap();
    let d = f.data(&[0, 1], json!({}));
    assert!(!d.to_string().contains("Sarah"), "{d}");
    assert_eq!((&d["coders"], &d["units"][0]["text"]), (&json!(["Ada", "P1"]), &json!("Fees are high, says P1.")));
}

#[test]
fn a_comparison_that_makes_no_sense_is_refused_as_a_run_refuses_it() {
    let f = fixture();
    let ask = |ids: &[i64]| f.p.agreement_data(&serde_json::from_value(json!({ "coder_ids": ids })).unwrap()).unwrap_err().to_string();
    assert!(ask(&f.coders[..1]).contains("at least two coders"));
    assert!(ask(&f.coders[..2]).contains("nothing to compare"));
}
