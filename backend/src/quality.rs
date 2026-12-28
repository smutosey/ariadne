//! Advisory evaluation of the final suggestions after the model's review threshold.
//! Nothing in this module enables routing or changes model selection.
use super::ratio;
use serde_json::{Value, json};
use std::collections::BTreeMap;

// Counts come from the frozen training set, even during later paired tests.
pub(crate) fn add_support<'a>(quality: &mut Value, labels: impl Iterator<Item = &'a str>) {
    let mut support = BTreeMap::new();
    for label in labels {
        *support.entry(label).or_insert(0usize) += 1;
    }
    for class in quality["classes"].as_array_mut().into_iter().flatten() {
        class["training"] = json!(
            support
                .get(class["id"].as_str().unwrap_or(""))
                .copied()
                .unwrap_or(0)
        );
    }
}

const MIN_PREDICTIONS: usize = 40;
const MIN_LOWER_BOUND: f64 = 0.90;

#[derive(Default)]
struct Class {
    support: usize,
    predicted: usize,
    correct: usize,
}

impl Class {
    // Lower endpoint of the two-sided 95% Wilson score interval for precision.
    // https://www.itl.nist.gov/div898/handbook/prc/section2/prc241.htm
    fn lower(&self) -> Option<f64> {
        let p = ratio(self.correct, self.predicted)?;
        let n = self.predicted as f64;
        let z = 1.959_963_984_540_054;
        let correction = z * z / n;
        let radius = z * ((p * (1.0 - p) + correction / 4.0) / n).sqrt();
        Some(((p + correction / 2.0 - radius) / (1.0 + correction)).max(0.0))
    }

    fn report(&self, id: &str, split: &str) -> Value {
        let lower = self.lower();
        let status = if split != "test" {
            "validation_only"
        } else if self.predicted < MIN_PREDICTIONS {
            "insufficient"
        } else if lower.is_some_and(|p| p >= MIN_LOWER_BOUND) {
            "candidate"
        } else {
            "below_target"
        };
        json!({
            "id":id, "support":self.support, "predicted":self.predicted, "correct":self.correct,
            "precision":ratio(self.correct,self.predicted), "recall":ratio(self.correct,self.support),
            "wilson_lower":lower, "status":status
        })
    }
}

#[derive(Default)]
pub(crate) struct Evaluation {
    classes: BTreeMap<String, Class>,
    judged: usize,
    hits: usize,
    returned: usize,
    matched: usize,
    reciprocal_rank: f64,
    recall: f64,
}

impl Evaluation {
    pub(crate) fn new<'a>(ids: impl Iterator<Item = &'a String>) -> Self {
        Self {
            classes: ids.map(|id| (id.clone(), Class::default())).collect(),
            ..Default::default()
        }
    }

    pub(crate) fn observe_class(&mut self, actual: Option<&str>, predicted: Option<&str>) {
        if let Some(id) = actual {
            self.classes.entry(id.into()).or_default().support += 1;
        }
        if let Some(id) = predicted {
            let class = self.classes.entry(id.into()).or_default();
            class.predicted += 1;
            class.correct += usize::from(Some(id) == actual);
        }
    }

    pub(super) fn observe<'a>(
        &mut self,
        actual: Option<&str>,
        predicted: Option<&str>,
        relevant: Option<&[String]>,
        results: impl Iterator<Item = &'a str>,
    ) {
        self.observe_class(actual, predicted);
        // A missing judgement is not evidence that a result is irrelevant.
        let Some(ids) = relevant.filter(|ids| !ids.is_empty()) else {
            return;
        };
        self.judged += 1;
        let mut matched = 0;
        for (index, id) in results.enumerate() {
            self.returned += 1;
            if ids.iter().any(|reference| reference == id) {
                if matched == 0 {
                    self.hits += 1;
                    self.reciprocal_rank += 1.0 / (index + 1) as f64;
                }
                matched += 1;
            }
        }
        self.matched += matched;
        self.recall += matched as f64 / ids.len() as f64;
    }

    pub(crate) fn class_report(&self, split: &str) -> Value {
        let classes: Vec<_> = self
            .classes
            .iter()
            .map(|(id, class)| class.report(id, split))
            .collect();
        json!({"split":split, "classes":classes, "recommendations":null,
            "min_predictions":MIN_PREDICTIONS,"min_lower_bound":MIN_LOWER_BOUND})
    }

    pub(super) fn report(&self, split: &str, limit: usize) -> Value {
        let mut report = self.class_report(split);
        let mean = |sum: f64| (self.judged > 0).then(|| sum / self.judged as f64);
        report["recommendations"] = json!({
            "limit":limit, "judged":self.judged, "returned":self.returned, "matched":self.matched,
            "hit_rate":ratio(self.hits,self.judged), "mrr":mean(self.reciprocal_rank),
            "recall":mean(self.recall)
        });
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abstentions_and_expected_review_affect_different_denominators() {
        let mut quality = Evaluation::new(["A".into(), "B".into(), "C".into()].iter());
        quality.observe_class(Some("A"), Some("A"));
        quality.observe_class(Some("A"), None);
        quality.observe_class(None, Some("A"));
        quality.observe_class(Some("B"), Some("A"));
        let report = quality.class_report("test");
        let rows = &report["classes"];
        assert_eq!(rows[0]["precision"], 1.0 / 3.0);
        assert_eq!(rows[0]["recall"], 0.5);
        assert!(rows[1]["precision"].is_null());
        assert_eq!(rows[1]["recall"], 0.0);
        assert!(rows[2]["recall"].is_null());
        assert!(rows[2]["wilson_lower"].is_null());
        assert!(report["recommendations"].is_null());
    }

    #[test]
    fn volume_and_precision_are_required_on_test_only() {
        let mut quality = Evaluation::default();
        for _ in 0..39 {
            quality.observe_class(Some("A"), Some("A"));
        }
        let first = |split: &str, q: &Evaluation| q.class_report(split)["classes"][0].clone();
        assert_eq!(first("test", &quality)["status"], "insufficient");
        quality.observe_class(Some("A"), Some("A"));
        for split in ["validation", "challenge"] {
            assert_eq!(first(split, &quality)["status"], "validation_only");
        }
        let class = first("test", &quality);
        assert_eq!(class["status"], "candidate");
        assert!((class["wilson_lower"].as_f64().unwrap() - 0.9123784).abs() < 0.000001);
        quality.observe_class(None, Some("A"));
        assert_eq!(first("test", &quality)["status"], "below_target");
    }

    #[test]
    fn judged_queries_include_empty_lists_but_exclude_unlabeled_examples() {
        let mut quality = Evaluation::default();
        quality.observe(None, None, None, ["C"].into_iter());
        assert!(quality.report("test", 3)["recommendations"]["mrr"].is_null());
        quality.observe(
            None,
            None,
            Some(&["A".into(), "B".into()]),
            ["C", "A"].into_iter(),
        );
        quality.observe(None, None, Some(&["A".into()]), std::iter::empty());
        assert_eq!(
            quality.report("test", 3)["recommendations"],
            json!({
                "limit":3,"judged":2,"returned":2,"matched":1,"hit_rate":0.5,"mrr":0.25,"recall":0.25
            })
        );
    }
}
