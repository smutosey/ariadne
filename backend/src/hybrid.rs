//! Frozen Word gate with an optional, local catalog second opinion.
use crate::{catalog_llm, dataset::Dataset, jira, ml::Bundle, project};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const NAME: &str = "Word TF-IDF + Qwen3";
pub(crate) const WORD: &str = "Word TF-IDF";

pub(crate) fn valid(threshold: f64) -> bool {
    threshold > 0. && threshold <= 1.
}

pub(crate) fn settings(bundle: &Bundle) -> Result<&Value, String> {
    bundle.report["models"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["name"] == NAME && row["hybrid_threshold"].as_f64().is_some_and(valid))
        .ok_or_else(|| "Missing hybrid settings".into())
}

// A calibrated abstention cannot be undone by lowering the user threshold.
fn accept(score: &Value, threshold: f64) -> bool {
    score.as_f64().is_some_and(|s| s >= threshold && s <= 1.)
}

pub(crate) fn validation(
    bundle: &mut Bundle,
    ds: &Dataset,
    threshold: f64,
) -> Result<Vec<Option<String>>, String> {
    let mut memo = BTreeMap::new();
    let mut routes = Vec::new();
    for row in ds.issues.iter().filter(|i| i.split == "validation") {
        // Validation IDs are disjoint from training. Keep every observation in the metrics.
        if row.summary.len() + row.description.len() > crate::ml::MAX_INPUT_BYTES {
            routes.push(None);
            continue;
        }
        let entry = memo.entry((&row.summary, &row.description));
        let id = match entry {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let word = bundle.predict_excluding(
                    &row.summary,
                    &row.description,
                    Some(WORD),
                    &row.id,
                )?;
                e.insert(
                    word["route"]["id"]
                        .as_str()
                        .filter(|_| accept(&word["confidence"], threshold))
                        .map(str::to_owned),
                )
            }
        };
        routes.push(id.clone());
    }
    Ok(routes)
}

fn first(mut result: Value, threshold: f64) -> Option<Value> {
    match result["reason"].as_str() {
        Some("model_match") if accept(&result["confidence"], threshold) => {
            result["classifier_stage"] = json!("word");
            Some(result)
        }
        Some("model_match" | "model_review") => None,
        // A conflict or confidence requirement on an explicit rule is final.
        _ => Some(result),
    }
}

fn review(stage: &str) -> Value {
    json!({"decision":"review","route":null,"reason":"model_review","confidence":null,
        "outputs":{},"similar":[],"classifier_stage":stage})
}

pub(crate) async fn predict(
    bundle: &Bundle,
    profile: &Value,
    issue: &jira::Issue,
) -> Result<Value, String> {
    let threshold = settings(bundle)?["hybrid_threshold"]
        .as_f64()
        .ok_or("Missing hybrid threshold")?;
    let (summary, description) = project::text(profile, issue);
    let size = summary.len() + description.len();
    if size > crate::ml::MAX_INPUT_BYTES {
        let d = project::decide(profile, issue, None)?;
        return Ok(if d["reason"] == "no_match" {
            review("qwen_input_too_long")
        } else {
            d
        });
    }
    let mut local = bundle.for_request();
    let p = profile.clone();
    let ticket = issue.clone();
    let result =
        tokio::task::spawn_blocking(move || project::decide(&p, &ticket, Some((&mut local, WORD))))
            .await
            .map_err(|_| "Prediction unavailable")??;
    if let Some(result) = first(result, threshold) {
        return Ok(result);
    }
    if size > catalog_llm::MAX_INPUT_BYTES {
        return Ok(review("qwen_input_too_long"));
    }
    let Some(catalog) = bundle.external.as_ref().filter(|_| catalog_llm::enabled()) else {
        return Ok(review("qwen_unavailable"));
    };
    let route = match catalog.classify(&summary, &description).await {
        Ok(Some(id)) => id,
        Ok(None) => return Ok(review("qwen")),
        Err(e) if e == catalog_llm::CONTEXT_ERROR => return Ok(review("qwen_input_too_long")),
        Err(_) => return Ok(review("qwen_unavailable")),
    };
    let mut local = bundle.for_request();
    let p = profile.clone();
    let ticket = issue.clone();
    let mut result = tokio::task::spawn_blocking(move || {
        project::decide_with_route(&p, &ticket, Some((&mut local, NAME)), Some(Some(route)))
    })
    .await
    .map_err(|_| "Prediction unavailable")??;
    result["classifier_stage"] = json!("qwen");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_llm::Catalog;

    fn fixture() -> (Value, Vec<jira::Issue>, Dataset, Bundle) {
        let p = project::validated(
            "OPS",
            json!({
                "project":"OPS","issue_type":"Incident","features":["summary"],
                "class_fields":["area"],"rules":[],"write_enabled":false,
                "routes":{"auth":{"area":"login"},"net":{"area":"vpn"}}
            }),
        )
        .unwrap();
        let tickets: Vec<_> = (0..10)
            .map(|i| {
                let area = if i % 2 == 0 { "login" } else { "vpn" };
                jira::Issue {
                    key: format!("OPS-{}", i + 1),
                    issue_type: "Incident".into(),
                    created: "2025-01-03T00:00:00Z".parse().unwrap(),
                    fields: json!({"summary":area,"area":area}),
                }
            })
            .collect();
        let ds = project::dataset(&p, tickets.clone()).unwrap();
        let mut b = Bundle::train(&ds, false, false).unwrap();
        b.report["models"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":NAME,"hybrid_threshold":0.8}));
        (p, tickets, ds, b)
    }

    #[test]
    fn only_a_calibrated_match_at_or_above_the_gate_is_final() {
        for value in [0., -0.1, 1.01, f64::NAN] {
            assert!(!valid(value))
        }
        assert!(valid(1.));
        let result = json!({"reason":"model_match","confidence":0.8});
        assert_eq!(
            first(result.clone(), 0.8).unwrap()["classifier_stage"],
            "word"
        );
        assert!(first(result, 0.81).is_none());
        assert!(first(json!({"reason":"model_review","confidence":1.0}), 0.1).is_none());
        for reason in [
            "rule_match",
            "confidence_not_met",
            "unknown_context",
            "rule_conflict",
        ] {
            let d = json!({"reason":reason});
            assert_eq!(first(d.clone(), 0.5), Some(d));
        }
    }

    #[tokio::test]
    async fn validation_and_online_word_paths_agree_and_never_require_a_server() {
        let (p, tickets, ds, mut b) = fixture();
        let routes = validation(&mut b, &ds, 0.8).unwrap();
        assert_eq!(routes.len(), 2);
        let catalog = Catalog::from_dataset(&ds, false).unwrap();
        assert!(routes.iter().all(Option::is_some));
        let row = catalog
            .evaluate(&ds, "validation", None, false, Some(&routes))
            .await
            .unwrap();
        assert_eq!(row["correct"], 2);
        assert!(row["p95_ms"].is_null());
        for (i, route) in ds
            .issues
            .iter()
            .filter(|i| i.split == "validation")
            .zip(routes)
        {
            let t = tickets.iter().find(|t| t.key == i.id).unwrap();
            let d = predict(&b, &p, t).await.unwrap();
            assert_eq!(d["classifier_stage"], "word");
            assert_eq!(d["route"], json!(route));
        }
        assert_eq!(
            b.initial_index(NAME).unwrap(),
            b.initial_index(WORD).unwrap()
        );
    }

    #[tokio::test]
    async fn long_fallbacks_are_reviewed_without_calls_or_truncation() {
        let (p, mut tickets, mut ds, mut b) = fixture();
        for row in ds.issues.iter_mut().filter(|i| i.split == "validation") {
            row.summary = "Ж".repeat(2050);
        }
        let routes = validation(&mut b, &ds, 0.8).unwrap();
        assert_eq!(routes, vec![None, None]);
        let catalog = Catalog::from_dataset(&ds, false).unwrap();
        let metrics = catalog
            .evaluate(&ds, "validation", None, false, Some(&routes))
            .await
            .unwrap();
        assert_eq!(metrics["qwen_calls"], 0);
        assert_eq!(metrics["unnecessary_review"], 2);
        for n in [2050, 8200] {
            let ticket = &mut tickets[0];
            ticket.fields["summary"] = json!("Ж".repeat(n));
            let d = predict(&b, &p, ticket).await.unwrap();
            assert_eq!(d["classifier_stage"], "qwen_input_too_long");
            assert!(d["route"].is_null());
        }
    }

    #[tokio::test]
    async fn unavailable_catalog_cannot_restore_a_weak_match() {
        let (p, mut tickets, _, mut b) = fixture();
        let t = &mut tickets[0];
        t.fields["summary"] = json!("unfamiliar");
        let d = predict(&b, &p, t).await.unwrap();
        assert_eq!(d["classifier_stage"], "qwen_unavailable");
        assert_eq!(d["decision"], "review");
        assert!(d["route"].is_null() && d["confidence"].is_null());
        assert_eq!(d["outputs"], json!({}));
        assert_eq!(review("qwen")["classifier_stage"], "qwen");
        let result =
            project::decide_with_route(&p, t, Some((&mut b, NAME)), Some(Some("auth".into())))
                .unwrap();
        assert_eq!(result["route"], "auth");
        assert!(result["confidence"].is_null());
    }
}
