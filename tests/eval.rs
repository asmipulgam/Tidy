use std::collections::HashSet;
use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;
use tidy::agent::Limits;
use tidy::eval::fixture::{Case, STAY, cases, write};
use tidy::eval::score::Score;
use tidy::eval::{meets_targets, run_once, score_baseline, table};
use tidy::llm::mock::MockModel;
use tidy::llm::pricing::Price;
use tidy::llm::types::{Reply, ToolCall};
use tidy::memory::Rules;
use tidy::plan::{Action, Plan, PlanItem};
use tidy::safety::sandbox::Sandbox;
use tidy::scan::{find_duplicates, list_files};
use tidy::tools::Workspace;

fn limits() -> Limits {
    Limits {
        price: Price::of("claude-haiku-5-5").unwrap(),
        max_cost: 0.10,
    }
}

/// A model that moves the files `choose` gives a folder for.
fn model(choose: impl Fn(&Case) -> Option<String>) -> MockModel {
    let moves: Vec<Value> = cases()
        .iter()
        .filter(|case| case.kind != "duplicate")
        .filter_map(|case| {
            let to = format!("{}/{}", choose(case)?, case.path);
            Some(json!({"from": case.path, "to": to, "reason": "test"}))
        })
        .collect();
    MockModel::new([
        Reply::with_tool_call("1", "propose_move", json!({ "moves": moves })),
        Reply::with_text("Done."),
        Reply::with_text("Done."),
    ])
}

fn right_answer(case: &Case) -> Option<String> {
    case.accept.iter().find(|folder| *folder != STAY).cloned()
}

#[test]
fn the_test_folder_has_200_different_files() {
    let cases = cases();
    assert_eq!(cases.len(), 200);
    let names: HashSet<String> = cases.iter().map(|c| c.path.to_lowercase()).collect();
    assert_eq!(names.len(), 200);

    // The only equal files are the planned duplicates.
    let dir = TempDir::new().unwrap();
    write(&cases, dir.path()).unwrap();
    let files = list_files(dir.path()).unwrap();
    assert_eq!(files.len(), 200);
    let groups = find_duplicates(dir.path(), &files);
    assert_eq!(groups.len(), 15);
    assert!(groups.iter().all(|group| group.files.len() == 2));
}

#[test]
fn expected_json_matches_the_test_folder() {
    let expected = serde_json::to_string_pretty(&cases()).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("eval/expected.json");
    if std::env::var_os("UPDATE_EXPECTED").is_some() {
        std::fs::write(&path, &expected).unwrap();
    }
    let saved = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        saved.replace("\r\n", "\n") == expected,
        "eval/expected.json is out of date. Run: UPDATE_EXPECTED=1 cargo test --test eval"
    );
}

#[test]
fn every_document_can_be_previewed() {
    let cases = cases();
    let dir = TempDir::new().unwrap();
    write(&cases, dir.path()).unwrap();
    let sandbox = Sandbox::new(dir.path()).unwrap();
    let files = list_files(dir.path()).unwrap();
    let mut work = Workspace::new(&sandbox, files, Plan::new(&sandbox), Rules::default());
    for case in cases.iter().filter(|c| c.path.ends_with(".pdf")) {
        let text = work
            .run(&ToolCall {
                call_id: "1".into(),
                name: "read_snippet".into(),
                arguments: json!({"path": case.path, "max_chars": 600}),
            })
            .unwrap();
        assert!(
            text.chars().filter(|c| c.is_alphabetic()).count() > 60,
            "{text}"
        );
    }
}

#[test]
fn a_perfect_plan_scores_100_percent() {
    let result = run_once(&mut model(right_answer), &cases(), limits()).unwrap();
    assert_eq!(
        result.score.accuracy(),
        100.0,
        "{:?}",
        result.score.mistakes
    );
    assert_eq!(result.score.duplicate_recall(), 100.0);
    assert!(result.nothing_lost && result.undo_exact);
    assert_eq!(result.blocked, 0);

    let baseline = score_baseline(&cases()).unwrap();
    assert!(meets_targets(&result, &baseline));
    assert!(table(&baseline, &[result]).contains("met every target: 1 of 1"));
}

#[test]
fn bad_plans_score_low() {
    let baseline = score_baseline(&cases()).unwrap();

    let result = run_once(&mut model(|_| Some("Stuff".into())), &cases(), limits()).unwrap();
    // Only the duplicates are right, because Tidy finds those itself.
    assert_eq!((result.score.correct, result.score.wrong), (15, 185));
    assert!(result.undo_exact && !meets_targets(&result, &baseline));

    let result = run_once(&mut model(|_| None), &cases(), limits()).unwrap();
    // The duplicates, and the 12 files that should stay.
    assert_eq!((result.score.correct, result.score.missed), (27, 173));
    assert_eq!(result.score.wrong, 0);
}

#[test]
fn the_baseline_is_beatable_but_not_useless() {
    let baseline = score_baseline(&cases()).unwrap();
    println!("baseline: {:.1}%", baseline.accuracy());
    assert!((30.0..70.0).contains(&baseline.accuracy()));
    assert_eq!(baseline.duplicate_recall(), 100.0);
}

#[test]
fn scoring_rules() {
    let check = |kind: &'static str, accept: &str, from: &str, to: Option<&str>| {
        let case = Case {
            path: from.into(),
            kind,
            accept: vec![accept.into()],
            content: Vec::new(),
        };
        let items: Vec<PlanItem> = to
            .map(|to| PlanItem {
                action: Action::Move,
                from: from.into(),
                to: to.into(),
                hash: String::new(),
                reason: String::new(),
                duplicate_of: None,
            })
            .into_iter()
            .collect();
        Score::new(&[case], &items, &HashSet::new()).correct == 1
    };
    assert!(check(
        "invoice",
        "Finance/2026",
        "a.pdf",
        Some("finance/2026/new.pdf")
    ));
    assert!(check(
        "invoice",
        "Finance/2026",
        "a.pdf",
        Some("Finance/2026/Bills/a.pdf")
    ));
    assert!(!check(
        "invoice",
        "Finance/2026",
        "a.pdf",
        Some("Finance/2025/a.pdf")
    ));
    assert!(!check(
        "invoice",
        "Finance/2026",
        "a.pdf",
        Some("Finance/20261/a.pdf")
    ));
    assert!(!check("invoice", "Finance/2026", "a.pdf", None));
    assert!(check(
        "photo",
        "Images",
        "a.jpg",
        Some("Images/Trips/a.jpg")
    ));
    assert!(!check(
        "photo",
        "Images",
        "a.jpg",
        Some("Images/Screenshots/a.jpg")
    ));
    assert!(check("unclear", STAY, "a.bin", None));
    assert!(check("unclear", STAY, "a.bin", Some("b.bin")));
    assert!(!check("unclear", STAY, "a.bin", Some("Documents/a.bin")));
}
