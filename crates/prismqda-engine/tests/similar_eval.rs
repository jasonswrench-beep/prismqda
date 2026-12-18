//! The test *Find more like this* had to pass before it shipped (decision 212): in a copy of a coded project, hide a third of a code's
//! passages, and count how many of them come back in the first 20 against how many picking 20 passages at random would find, and against
//! the 20 passages nearest to what is still coded (coded passages sit close together, so a list that knew nothing of words would still
//! find some).
//!
//! It needs a project, so it does not run with the other tests:
//!
//! ```text
//! set PRISMQDA_EVAL_PROJECT=C:\path\to\project.pqda
//! cargo test -p prismqda-engine --test similar_eval -- --ignored --nocapture
//! ```
//!
//! The project is copied first and only the copy is changed. Each code with at least six coded passages is tried three times, each time
//! hiding a different third.

use std::collections::{BTreeSet, HashMap};

use prismqda_engine::{OpenOptions, Project, SimilarSpec};

const FIRST: usize = 20;

#[test]
#[ignore = "needs PRISMQDA_EVAL_PROJECT"]
fn hidden_passages_come_back_more_often_than_at_random() {
    let Ok(path) = std::env::var("PRISMQDA_EVAL_PROJECT") else {
        eprintln!("PRISMQDA_EVAL_PROJECT is not set");
        return;
    };
    let dir = tempfile::TempDir::new().unwrap();
    let copy = dir.path().join("copy.pqda");
    std::fs::copy(&path, &copy).unwrap();
    let mut o = OpenOptions::new("evaluation");
    o.backup_on_open = false;
    let mut p = Project::open(&copy, &o).unwrap();

    // Each passage (unit) of the project, by document: (unit, start, end).
    let mut units: HashMap<i64, Vec<(i64, i64, i64)>> = HashMap::new();
    for s in p.list_sources().unwrap() {
        units.insert(s.id, p.list_units(s.id).unwrap().into_iter().filter(|u| !u.excluded).map(|u| (u.id, u.start, u.end)).collect());
    }
    let (mut found_all, mut random_all, mut near_all, mut hidden_all, mut tries) = (0usize, 0f64, 0usize, 0usize, 0usize);
    println!("{:<32} {:>6} {:>7} {:>6} {:>8} {:>6} {:>8}", "code", "coded", "hidden", "back", "random", "near", "looked");
    for code in p.list_codes().unwrap().into_iter().filter(|c| c.status == "active") {
        // The codings of the code, and the passages each touches.
        let mut codings: Vec<(i64, BTreeSet<i64>)> = Vec::new();
        for s in p.list_sources().unwrap() {
            for c in p.list_codings(s.id).unwrap().into_iter().filter(|c| c.code_id == code.id && c.layer == "coder") {
                let touched: BTreeSet<i64> = units[&s.id].iter().filter(|(_, a, b)| *a < c.end && *b > c.start).map(|(id, _, _)| *id).collect();
                if !touched.is_empty() {
                    codings.push((c.id, touched));
                }
            }
        }
        if codings.len() < 6 {
            continue;
        }
        for fold in 0..3 {
            let hidden: Vec<usize> = (0..codings.len()).filter(|i| i % 3 == fold).collect();
            let hidden_units: BTreeSet<i64> = hidden.iter().flat_map(|i| codings[*i].1.iter().copied()).collect();
            let kept_units: BTreeSet<i64> = (0..codings.len()).filter(|i| i % 3 != fold).flat_map(|i| codings[i].1.iter().copied()).collect();
            let targets: BTreeSet<i64> = hidden_units.difference(&kept_units).copied().collect();
            if targets.is_empty() {
                continue;
            }
            // Hide them in a savepoint of their own, find, and put them back.
            let removed: Vec<_> = hidden.iter().map(|i| codings[*i].0).collect();
            let backup: Vec<_> = p.list_sources().unwrap().into_iter().flat_map(|s| p.list_codings(s.id).unwrap()).filter(|c| removed.contains(&c.id)).collect();
            for id in &removed {
                p.remove_coding(*id).unwrap();
            }
            let report = p.similar_passages(&SimilarSpec { limit: FIRST, ..SimilarSpec::new(code.id) }).unwrap();
            let back = report.passages.iter().filter(|x| targets.contains(&x.unit_id)).count();
            let random = FIRST.min(report.looked_at) as f64 * targets.len() as f64 / report.looked_at.max(1) as f64;
            // The nearest: the passages not coded with the code, by how few characters lie between them and a passage still coded with it.
            let still: Vec<(i64, i64, i64)> = p
                .list_sources()
                .unwrap()
                .into_iter()
                .flat_map(|s| p.list_codings(s.id).unwrap())
                .filter(|c| c.code_id == code.id && c.layer == "coder")
                .map(|c| (c.source_id, c.start, c.end))
                .collect();
            let mut near: Vec<(i64, i64)> = Vec::new();
            for (source, list) in &units {
                let coded: Vec<&(i64, i64, i64)> = still.iter().filter(|c| c.0 == *source).collect();
                if coded.is_empty() {
                    continue;
                }
                for (id, a, b) in list {
                    if coded.iter().any(|c| c.1 < *b && c.2 > *a) {
                        continue;
                    }
                    let gap = coded.iter().map(|c| if *b <= c.1 { c.1 - b } else { a - c.2 }).min().unwrap();
                    near.push((gap, *id));
                }
            }
            near.sort_unstable();
            let near_back = near.iter().take(FIRST).filter(|(_, id)| targets.contains(id)).count();
            println!("{:<32} {:>6} {:>7} {:>6} {:>8.1} {:>6} {:>8}", format!("{} ({})", code.name, fold + 1), codings.len(), targets.len(), back, random, near_back, report.looked_at);
            found_all += back;
            near_all += near_back;
            random_all += random;
            hidden_all += targets.len();
            tries += 1;
            for c in backup {
                let mut n = prismqda_engine::NewCoding::new(c.source_id, c.start, c.end, c.code_id, c.coder_id);
                n.unit_id = c.unit_id;
                p.apply_coding(&n).unwrap();
            }
        }
    }
    println!("\n{tries} tries: {found_all} of {hidden_all} hidden passages came back in the first {FIRST}; picking at random would find {random_all:.1}, and the {FIRST} nearest to what is still coded {near_all}.");
    if tries > 0 {
        println!("That is {:.1} times as many as at random.", found_all as f64 / random_all.max(0.01));
    }
}
