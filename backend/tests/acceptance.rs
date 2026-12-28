//! Public API acceptance tests. No network, runtime model downloads or holdout evaluation.
use ariadne::{artifact, dataset, jira, ml::Bundle, project, replay};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

fn examples(dir: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../examples")
        .join(dir)
}

fn profile(key: &str) -> Value {
    let profiles =
        replay::workspace_profiles(include_str!("../../examples/contracts/profiles.yaml")).unwrap();
    let raw = profiles.into_iter().find(|p| p["project"] == key).unwrap();
    project::validated(key, raw).unwrap()
}

fn ticket(project: &str, number: i64, fields: Value) -> jira::Issue {
    jira::Issue {
        key: format!("{project}-{number}"),
        issue_type: "Incident".into(),
        created: chrono::DateTime::from_timestamp(number, 0).unwrap(),
        fields,
    }
}

fn history() -> Vec<jira::Issue> {
    // Deliberately reversed. Two equally good matches test the ID tie-break and backfill.
    (1..=5)
        .rev()
        .map(|n| {
            let network = n % 2 == 1;
            ticket(
                "STD",
                n,
                json!({
                    "summary": if network {"vpn reconnect"} else {"invoice address"},
                    "description": "help",
                    "components": [if network {"net"} else {"accounts"}],
                    "labels": ["private_label"],
                    "customfield_101": "private_value"
                }),
            )
        })
        .collect()
}

#[test]
fn northstar_holdout_cannot_affect_training_or_model_selection() {
    let mut ds = dataset::load(&examples("northstar")).unwrap();
    let model = Bundle::train(&ds, false, false).unwrap();
    assert_eq!(model.report["train"], 52);
    assert_eq!(model.report["classes"], 40);
    for metric in model.report["models"].as_array().unwrap() {
        assert_eq!(metric["n"], 52);
        assert_eq!(metric["judged"], 52);
    }
    assert!(model.report.get("test").is_none());
    assert!(model.report.get("challenge").is_none());

    ds.issues
        .retain(|i| matches!(i.split.as_str(), "train" | "validation"));
    ds.relevance
        .retain(|id, _| ds.issues.iter().any(|i| &i.id == id));
    let subset = Bundle::train(&ds, false, false).unwrap();
    assert_eq!(
        serde_json::to_vec(&model).unwrap(),
        serde_json::to_vec(&subset).unwrap()
    );
}

#[test]
fn jira_history_is_chronological_and_labels_are_not_features() {
    let p = profile("STD");
    let mut rows = history();
    rows.push(ticket(
        "STD",
        6,
        json!({"summary":"unknown", "components":["unmapped"]}),
    ));
    let mut other = rows[0].clone();
    other.issue_type = "Task".into();
    other.key = "STD-7".into();
    rows.push(other);
    let ds = project::dataset(&p, rows).unwrap();
    assert_eq!(ds.issues.len(), 5);
    for (i, row) in ds.issues.iter().enumerate() {
        assert_eq!(row.id, format!("STD-{}", i + 1));
        assert_eq!(row.split, if i < 4 { "train" } else { "validation" });
        if i % 2 == 0 {
            assert_eq!(row.route.as_deref(), Some("network"));
            assert_eq!(row.text(), "vpn reconnect\nhelp");
        } else {
            assert_eq!(row.route.as_deref(), Some("billing"));
            assert_eq!(row.text(), "invoice address\nhelp");
        }
    }
    let mut leaked = p;
    leaked["features"] = json!(["summary", "components"]);
    assert!(project::validated("STD", leaked).is_err());
}

#[test]
fn round_trip_preserves_prediction_and_detects_modified_payload() {
    let ds = project::dataset(&profile("STD"), history()).unwrap();
    let mut model = Bundle::train(&ds, false, false).unwrap();
    let expected = model.predict("vpn reconnect", "help", None).unwrap();
    assert_eq!(expected["route"]["id"], "network");
    assert_eq!(expected["write_enabled"], false);
    let path = std::env::temp_dir().join(format!("ariadne-{}.json", ariadne::access::random_id()));
    artifact::save(&model, &path).unwrap();
    assert!(artifact::save(&model, &path).is_err());
    let mut restored = artifact::load(&path).unwrap();
    assert_eq!(
        restored.predict("vpn reconnect", "help", None).unwrap(),
        expected
    );
    assert!(restored.predict("  ", "help", None).is_err());
    assert!(restored.predict("vpn", "", Some("missing")).is_err());

    let mut snapshot: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // The modified payload is still valid JSON, so only integrity checking can reject it.
    snapshot["payload"] = json!(format!("{} ", snapshot["payload"].as_str().unwrap()));
    fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    let rejected = artifact::load(&path).is_err();
    fs::remove_file(path).unwrap();
    assert!(rejected);
}

#[test]
fn exclude_current_issue_before_limiting_similar_results() {
    let mut ds = project::dataset(&profile("STD"), history()).unwrap();
    ds.limit = 1;
    let mut model = Bundle::train(&ds, false, false).unwrap();
    let initial = model
        .predict("vpn reconnect", "help", Some("Word TF-IDF"))
        .unwrap();
    assert_eq!(initial["similar"][0]["id"], "STD-1");
    let next = model
        .predict_excluding("vpn reconnect", "help", Some("Word TF-IDF"), "STD-1")
        .unwrap();
    assert_eq!(next["similar"].as_array().unwrap().len(), 1);
    assert_eq!(next["similar"][0]["id"], "STD-3");
    let unknown = model.predict("zzzzzz", "", Some("Word TF-IDF")).unwrap();
    assert_eq!(unknown["decision"], "review");
    assert_eq!(unknown["similar"], json!([]));
}

#[test]
fn replay_keeps_projects_separate_and_conflicts_require_review() {
    let run: Value =
        serde_json::from_str(&replay::replay(&examples("contracts")).unwrap()).unwrap();
    assert_eq!(run["write_enabled"], false);
    let case = |id: &str| {
        run["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()
    };
    assert_eq!(case("standard")["decision"]["route"], "network");
    assert_eq!(case("dependent")["decision"]["route"], "remote");
    assert_eq!(case("conflict")["decision"]["reason"], "rule_conflict");

    let std = profile("STD");
    let mut model =
        Bundle::train(&project::dataset(&std, history()).unwrap(), false, false).unwrap();
    let conflict = ticket(
        "STD",
        101,
        json!({"summary":"vpn reconnect","description":"help","labels":["vpn","payment"]}),
    );
    let decision = project::decide(&std, &conflict, Some((&mut model, "Word TF-IDF"))).unwrap();
    assert_eq!(decision["decision"], "review");
    assert_eq!(decision["reason"], "rule_conflict");
    assert_eq!(decision["similar"], json!([]));
    let lab = ticket(
        "LAB",
        101,
        json!({"summary":"vpn reconnect","labels":["vpn"]}),
    );
    assert!(project::decide(&profile("LAB"), &lab, Some((&mut model, "Word TF-IDF"))).is_err());
}

#[test]
fn foreign_project_is_rejected_even_when_its_fields_match() {
    let std = profile("STD");
    let mut model =
        Bundle::train(&project::dataset(&std, history()).unwrap(), false, false).unwrap();
    for (text, labels) in [("vpn reconnect", json!(["vpn"])), ("zzzzzz", json!([]))] {
        let foreign = ticket(
            "LAB",
            8,
            json!({
                "summary":text, "description":"", "labels":labels, "components":["net"]
            }),
        );
        let result = project::decide(&std, &foreign, Some((&mut model, "Word TF-IDF"))).unwrap();
        assert_eq!(result["decision"], "review");
        assert_eq!(result["reason"], "unknown_context");
        assert!(result["route"].is_null());
        assert_eq!(result["similar"], json!([]));
        let mut mixed = history();
        mixed.push(foreign);
        assert!(project::dataset(&std, mixed).is_err());
    }
}

#[test]
fn dependent_route_requires_both_jira_option_ids() {
    let lab = profile("LAB");
    let rows = [
        "tunnel", "identity", "tunnel", "identity", "tunnel", "invoice",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, option)| {
        ticket(
            "LAB",
            i as i64 + 1,
            json!({
                "summary":"Connection issue", "description":"",
                "customfield_101":"access","customfield_102":option
            }),
        )
    })
    .collect();
    let ds = project::dataset(&lab, rows).unwrap();
    // The pair access/invoice is invalid although both option IDs exist.
    assert_eq!(ds.issues.len(), 5);
    assert_eq!(ds.issues[0].route.as_deref(), Some("remote"));
    assert_eq!(ds.issues[1].route.as_deref(), Some("signin"));
    assert_eq!(ds.issues[0].text(), ds.issues[1].text());
}
