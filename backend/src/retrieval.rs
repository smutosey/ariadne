//! Separate search snapshots. Classification always uses the immutable training set.
use super::*;
use sha2::{Digest, Sha256};

#[cfg(test)]
#[path = "load_smoke.rs"]
mod load_smoke;

impl Bundle {
    fn retriever(&mut self, active: &str) -> Result<&mut Model, String> {
        let name = if active == crate::hybrid::NAME {
            crate::hybrid::WORD
        } else if matches!(
            active,
            crate::catalog_llm::NAME | crate::catalog_llm::lora::LORA
        ) {
            if self.models.iter().any(|m| m.name == "E5 small") {
                "E5 small"
            } else {
                "Char TF-IDF"
            }
        } else {
            active
        };
        self.models
            .iter_mut()
            .find(|m| m.name == name)
            .ok_or("Unknown retriever".into())
    }

    pub(crate) fn initial_index(&mut self, active: &str) -> Result<Value, String> {
        Ok(json!(self.retriever(active)?.history.as_ref()))
    }

    pub(crate) fn reconcile(
        &mut self,
        active: &str,
        previous: Value,
        rows: Vec<Issue>,
    ) -> Result<(Value, usize, usize), String> {
        let entries: Vec<Entry> =
            serde_json::from_value(previous).map_err(|_| "Invalid search snapshot")?;
        let mut old: BTreeMap<_, _> = entries.into_iter().map(|e| (e.id.clone(), e)).collect();
        let mut retained = vec![];
        let mut changed = vec![];
        let mut texts = vec![];
        for row in rows {
            let text = format!("{}\n{}", row.summary, row.description);
            let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
            let class = row.route.ok_or("Missing class")?;
            if let Some(e) = old.remove(&row.id)
                && e.digest == digest
                && e.class == class
                && e.summary == row.summary
            {
                retained.push(e);
            } else {
                changed.push(Entry {
                    id: row.id,
                    summary: row.summary,
                    class,
                    digest,
                    vector: vec![],
                });
                texts.push(text);
            }
        }
        let count = changed.len();
        if count > 0 {
            let mut worker = None;
            let vectors = self
                .retriever(active)?
                .encoder
                .encode(&texts, &mut worker)?;
            if vectors.len() != count {
                return Err("Incomplete search vectors".into());
            }
            for (mut entry, v) in changed.into_iter().zip(vectors) {
                entry.vector = v;
                retained.push(entry);
            }
        }
        retained.sort_by(|a, b| a.id.cmp(&b.id));
        Ok((json!(retained), count, old.len()))
    }

    pub(crate) fn retrieve(
        &mut self,
        active: &str,
        index: Value,
        text: String,
        exclude: &str,
        decision: &Value,
    ) -> Result<Value, String> {
        let entries = serde_json::from_value(index).map_err(|_| "Invalid search snapshot")?;
        self.retrieve_visible(active, Arc::new(entries), text, exclude, decision, None)
    }

    pub(crate) fn retrieve_visible(
        &mut self,
        active: &str,
        entries: Arc<Vec<Entry>>,
        text: String,
        exclude: &str,
        decision: &Value,
        allowed: Option<&std::collections::BTreeSet<String>>,
    ) -> Result<Value, String> {
        let class = decision["route"].as_str();
        if class.is_none() && !crate::project::cross_class(decision) {
            return Ok(json!([]));
        }
        let mut worker = self.worker.take();
        let model = self.retriever(active)?;
        model.history = entries;
        let v = model.encoder.encode(&[text], &mut worker)?;
        let mut hits = model.rank(&v[0], exclude);
        if let Some(allowed) = allowed {
            hits.retain(|h| allowed.contains(&h.entry.id));
        }
        let out: Vec<_> = model
            .similar(&hits, class)
            .iter()
            .map(|h| json!({"id":h.entry.id,"summary":h.entry.summary,"score":h.score}))
            .collect();
        Ok(json!(out))
    }
}
#[test]
fn refresh_diff_and_scope() {
    let ds = crate::dataset::load(std::path::Path::new("../examples/northstar")).unwrap();
    let mut model = Bundle::train(&ds, false, false).unwrap();
    let mut rows = ds
        .issues
        .iter()
        .filter(|r| r.split == "train")
        .take(3)
        .cloned()
        .collect::<Vec<_>>();
    let name = "Char TF-IDF";
    let (a, n, d) = model.reconcile(name, json!([]), rows.clone()).unwrap();
    assert_eq!((n, d), (3, 0));
    let (b, n, d) = model.reconcile(name, a.clone(), rows.clone()).unwrap();
    assert_eq!((n, d), (0, 0));
    assert_eq!(a, b);
    rows.pop();
    rows[0].description.push_str(" revised");
    let (c, n, d) = model.reconcile(name, b, rows.clone()).unwrap();
    assert_eq!((n, d), (1, 1));
    let row = &rows[0];
    let q = format!("{}\n{}", row.summary, row.description);
    let route = &json!({"route":row.route});
    let hits = model
        .retrieve(name, c.clone(), q.clone(), "", route)
        .unwrap();
    assert_eq!(hits[0]["id"], row.id);
    let review = json!({"route":null,"reason":"model_review","cross_class":true});
    let hits = model
        .retrieve(name, c.clone(), q.clone(), "", &review)
        .unwrap();
    assert_eq!(hits[0]["id"], row.id);
    for reason in ["rule_conflict", "confidence_not_met", "unknown_context"] {
        let blocked = json!({"route":null, "reason":reason, "cross_class":true});
        assert_eq!(
            model
                .retrieve(name, c.clone(), q.clone(), "", &blocked)
                .unwrap(),
            json!([])
        );
    }
    let hits = model.retrieve(name, c, q, &row.id, route).unwrap();
    assert!(hits.as_array().unwrap().iter().all(|h| h["id"] != row.id));
}
