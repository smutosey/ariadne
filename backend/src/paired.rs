//! Evaluate two immutable artifact histories on the same later resolved issues.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
pub(super) struct Provenance {
    through: chrono::DateTime<chrono::Utc>,
    ids: BTreeSet<String>,
    texts: BTreeSet<String>,
}

pub(crate) fn fingerprint(row: &Issue) -> String {
    let normalized = row
        .text()
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    format!("{:x}", Sha256::digest(normalized))
}

impl Bundle {
    pub(crate) fn record_inputs(&mut self, ds: &Dataset) {
        let rows = ds
            .issues
            .iter()
            .filter(|r| matches!(r.split.as_str(), "train" | "validation"));
        self.provenance = rows.clone().map(|r| r.created_at).max().map(|through| {
            Arc::new(Provenance {
                through,
                ids: rows.clone().map(|r| r.id.clone()).collect(),
                texts: rows.map(fingerprint).collect(),
            })
        });
    }

    fn frozen(&self, name: &str) -> Result<&Model, String> {
        self.models
            .iter()
            .find(|m| m.name == name && matches!(m.encoder, Encoder::Tfidf { .. }))
            .ok_or_else(|| "Select two TF-IDF models".into())
    }
}

pub(crate) fn metrics(row: &Value) -> Value {
    let mut result = json!({});
    for k in [
        "name",
        "n",
        "correct",
        "accuracy",
        "macro_f1",
        "coverage",
        "precision_accepted",
        "judged",
        "recall_at_3",
        "filtered_hit_rate",
        "adapter_sha256",
        "prompt_sha256",
        "qwen_per_route",
        "qwen_neighbors",
        "hybrid_threshold",
        "qwen_calls",
        "mean_prompt_tokens",
        "max_prompt_tokens",
        "mean_ms",
        "p95_ms",
    ] {
        result[k] = row[k].clone();
    }
    if result["n"].is_null() {
        result["n"] = row["routable"].clone();
    }
    result["recommendations"] = row["quality"]["recommendations"].clone();
    result
}

pub(crate) fn compare(
    mut ds: Dataset,
    active: &Bundle,
    active_name: &str,
    candidate: &Bundle,
    name: &str,
) -> Result<Value, String> {
    let baseline = active.frozen(active_name)?;
    let challenger = candidate.frozen(name)?;
    let (Some(a), Some(b)) = (&active.provenance, &candidate.provenance) else {
        return Err(
            "Both models need training records. Retrain and activate a baseline first.".into(),
        );
    };
    let through = a.through.max(b.through);
    let mut seen = BTreeSet::new();
    let mut duplicates = 0;
    ds.issues.retain_mut(|row| {
        if row.created_at <= through {
            return false;
        }
        let hash = fingerprint(row);
        if a.ids.contains(&row.id)
            || b.ids.contains(&row.id)
            || a.texts.contains(&hash)
            || b.texts.contains(&hash)
            || !seen.insert(hash)
        {
            duplicates += 1;
            return false;
        }
        row.split = "test".into();
        true
    });
    if ds.issues.is_empty() {
        return Err("No new distinct resolved issues after both training runs".into());
    }
    let mut skipped = 0;
    let ids: BTreeSet<_> = ds.issues.iter().map(|i| i.id.as_str()).collect();
    let history = |m: &Model| {
        m.history
            .iter()
            .map(|e| e.id.clone())
            .collect::<BTreeSet<_>>()
    };
    let left = history(baseline);
    let right = history(challenger);
    ds.relevance.retain(|id, refs| {
        if !ids.contains(id.as_str()) {
            return false;
        }
        let ok = refs.iter().all(|r| left.contains(r) && right.contains(r));
        skipped += usize::from(!ok);
        ok
    });
    let texts: Vec<_> = ds.issues.iter().map(Issue::text).collect();
    let score = |model: &Model| -> Result<Value, String> {
        let vectors = model.encoder.encode(&texts, &mut None)?;
        let row = model.evaluate(&ds, &vectors, "test", &Value::Null);
        let mut result = metrics(&row);
        result["quality"] = row["quality"].clone();
        Ok(result)
    };
    let mut digest = Sha256::new();
    for row in &ds.issues {
        digest.update(json!([row.id, row.created_at, row.text(), row.route]).to_string());
    }
    digest.update(json!(ds.relevance).to_string());
    Ok(
        json!({"split":"test","through":through,"duplicates":duplicates,"skipped":skipped,
        "dataset_id":format!("{:x}",digest.finalize()),"models":[score(baseline)?,score(challenger)?]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_counts_use_routable_and_do_not_export_prompts() {
        let summary = metrics(&json!({"routable":3,"total":4,"examples":["hidden"]}));
        assert_eq!(summary["n"], 3);
        assert!(summary.get("examples").is_none());
    }

    #[test]
    fn frequency_is_per_document_and_features_are_namespaced() {
        let enc = Encoder::fit_terms(&["cat cat x".into(), "cat y".into()], false, true, 2);
        let Encoder::Tfidf { terms, .. } = &enc else {
            panic!()
        };
        assert!(terms.contains_key("w:cat") && terms.contains_key("g:cat"));
        assert!(!terms.contains_key("w:x"));
        let saved = serde_json::to_string(&enc).unwrap();
        let other: Encoder = serde_json::from_str(&saved).unwrap();
        let x = ["cat x".to_owned()];
        assert_eq!(
            enc.encode(&x, &mut None).unwrap(),
            other.encode(&x, &mut None).unwrap()
        );
    }
}
