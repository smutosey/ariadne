//! Explicit promotion criteria for verified, local model bundles.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    revision: i64,
    activation: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    model: String,
    min_samples: u32,
    min_train_per_route: Option<u32>,
    min_accuracy: f64,
    min_macro_f1: f64,
}

fn policy(value: &Value) -> Option<Policy> {
    let p: Policy = serde_json::from_value(value.clone()).ok()?;
    (matches!(p.model.as_str(), "Word TF-IDF" | "Char TF-IDF")
        && p.min_samples > 0
        && p.min_train_per_route != Some(0)
        && [p.min_accuracy, p.min_macro_f1]
            .iter()
            .all(|v| *v > 0. && *v <= 1.))
    .then_some(p)
}

pub(super) async fn save(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Edit>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::System).await?;
    let value = (!input.activation.is_null()).then_some(&input.activation);
    if let Some(v) = value {
        policy(v).ok_or("Invalid activation policy")?;
        let r = a.db.get(&key).await?;
        if r.revision != input.revision {
            return Err("conflict".into());
        }
        if r.artifact.is_none() {
            return Err("Activate a model first".into());
        }
    }
    a.db.policy(&key, input.revision, value, &id.user).await?;
    view(&a, &key).await
}

pub(super) fn evaluate(value: &Value, report: &Value, allowed: bool) -> Value {
    let Some(p) = policy(value) else {
        return json!({"result":"invalid"});
    };
    let mut rows = report["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["name"] == p.model);
    let Some(row) = rows.next() else {
        return json!({"result":"invalid"});
    };
    let valid = |k: &str| row[k].as_f64().filter(|x| (0.0..=1.0).contains(x));
    let (Some(n), Some(accuracy), Some(f1), None) = (
        row["n"].as_u64(),
        valid("accuracy"),
        valid("macro_f1"),
        rows.next(),
    ) else {
        return json!({"result":"invalid"});
    };
    let smallest = row["quality"]["classes"].as_array().and_then(|classes| {
        if classes.is_empty() || Some(classes.len() as u64) != report["classes"].as_u64() {
            return None;
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut minimum = u64::MAX;
        for c in classes {
            if !ids.insert(c["id"].as_str()?) {
                return None;
            }
            minimum = minimum.min(c["training"].as_u64()?);
        }
        Some(minimum)
    });
    let result = if !allowed {
        "manual"
    } else if p.min_train_per_route.is_some() && smallest.is_none() {
        "invalid"
    } else if p
        .min_train_per_route
        .zip(smallest)
        .is_some_and(|(threshold, n)| n < u64::from(threshold))
    {
        "training_support"
    } else if n < u64::from(p.min_samples) {
        "samples"
    } else if accuracy < p.min_accuracy {
        "accuracy"
    } else if f1 < p.min_macro_f1 {
        "macro_f1"
    } else {
        "passed"
    };
    let mut decision = json!({"result":result,"n":n,"accuracy":accuracy,"macro_f1":f1});
    if p.min_train_per_route.is_some() {
        decision["smallest_train"] = json!(smallest)
    }
    decision
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn support_requires_every_training_route_and_is_optional() {
        let mut p = json!({"model":"Char TF-IDF","min_samples":1,"min_accuracy":0.5,"min_macro_f1":0.5,"min_train_per_route":2});
        let mut r = json!({"classes":2,"models":[{"name":"Char TF-IDF","accuracy":1,"macro_f1":1,"n":8,"quality":{"classes":[{"id":"a","training":2},{"id":"b","support":8}]}}]});
        assert_eq!(evaluate(&p, &r, true)["result"], "invalid");
        r["models"][0]["quality"]["classes"][1]["training"] = json!(0);
        assert_eq!(evaluate(&p, &r, true)["result"], "training_support");
        r["models"][0]["quality"]["classes"][1]["training"] = json!(2);
        assert_eq!(evaluate(&p, &r, true)["result"], "passed");
        p["min_train_per_route"] = json!(0);
        assert!(policy(&p).is_none());
    }
    #[test]
    fn thresholds_are_inclusive_and_missing_metrics_block_activation() {
        let mut p =
            json!({"model":"Char TF-IDF","min_samples":10,"min_accuracy":0.8,"min_macro_f1":0.7});
        let mut r = json!({"models":[{"name":"Char TF-IDF","accuracy":0.8,"macro_f1":0.7,"n":10}]});
        assert_eq!(evaluate(&p, &r, true)["result"], "passed");
        assert_eq!(evaluate(&p, &r, false)["result"], "manual");
        for (k, v, reason) in [
            ("min_accuracy", json!(0.81), "accuracy"),
            ("min_macro_f1", json!(0.71), "macro_f1"),
            ("min_samples", json!(11), "samples"),
        ] {
            let mut stricter = p.clone();
            stricter[k] = v;
            assert_eq!(evaluate(&stricter, &r, true)["result"], reason);
        }
        r["models"][0]["accuracy"] = Value::Null;
        assert_eq!(evaluate(&p, &r, true)["result"], "invalid");
        p["min_samples"] = json!(0);
        assert!(policy(&p).is_none());
    }
}
