//! Validation-only Northstar experiment. Run from the repository root.
use ariadne::dataset::{Issue, load};
use linfa::{DatasetBase, traits::Fit};
use linfa_logistic::MultiLogisticRegression;
use ndarray::{Array1, Array2, Axis, s};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

// Use the very same local encoder worker as the application without exposing it in the API.
#[path = "../src/encoder.rs"]
pub mod encoder;

const LIMITS: [u64; 5] = [10, 50, 100, 300, 1000];
const ALPHAS: [f64; 4] = [1., 0.1, 0.01, 0.001];

fn labels(rows: &[&Issue]) -> Vec<String> {
    rows.iter()
        .map(|r| r.route.clone().expect("expected a labelled row"))
        .collect()
}

fn fit(
    x: &Array2<f64>,
    y: &[String],
    valid: &Array2<f64>,
    alpha: f64,
    limit: u64,
) -> Result<(Vec<String>, f64), String> {
    let data = DatasetBase::new(x.view(), Array1::from_vec(y.to_vec()));
    let start = Instant::now();
    let model = MultiLogisticRegression::default()
        .max_iterations(limit)
        .alpha(alpha)
        .fit(&data)
        .map_err(|_| "Linfa fit failed")?;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.;
    let probs = model.predict_probabilities(valid);
    if !probs.iter().all(|v| (0.0..=1.0).contains(v)) {
        return Err("Invalid predicted probability".into());
    }
    let predictions = probs
        .rows()
        .into_iter()
        .map(|row| {
            model
                .classes()
                .iter()
                .zip(row)
                .max_by(|(a, x), (b, y)| x.total_cmp(y).then_with(|| b.cmp(a)))
                .unwrap()
                .0
                .clone()
        })
        .collect();
    Ok((predictions, elapsed_ms))
}

fn same(a: &[String], b: &[String]) -> usize {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .filter(|(left, right)| left == right)
        .count()
}

// Compute per-class false positives over the full validation set even for subgroup F1.
fn scores(truth: &[String], predicted: &[String], classes: &[&str], detailed: bool) -> Value {
    assert_eq!(truth.len(), predicted.len());
    let (mut n, mut correct, mut sum) = (0, 0, 0.);
    let mut details = BTreeMap::new();
    for &class in classes {
        let support = truth.iter().filter(|v| *v == class).count();
        let calls = predicted.iter().filter(|v| *v == class).count();
        let tp = truth
            .iter()
            .zip(predicted)
            .filter(|(a, b)| *a == class && a == b)
            .count();
        assert!(support > 0);
        let f1 = 2. * tp as f64 / (support + calls) as f64;
        n += support;
        correct += tp;
        sum += f1;
        if detailed {
            details.insert(
                class,
                json!({"correct":tp,"support":support,"predicted":calls,"f1":f1}),
            );
        }
    }
    let mut result = json!({"n":n,"correct":correct,"accuracy":correct as f64/n as f64,
        "macro_f1":sum/classes.len() as f64});
    if detailed {
        result["classes"] = json!(details);
    }
    result
}

fn main() -> Result<(), String> {
    let ds = load(Path::new("examples/northstar"))?;
    let rows = |split: &str| {
        ds.issues
            .iter()
            .filter(|r| r.split == split)
            .collect::<Vec<_>>()
    };
    let train = rows("train");
    let valid = rows("validation");
    let y = labels(&train);
    let truth = labels(&valid);
    let classes: Vec<_> = ds.routes.keys().map(String::as_str).collect();
    let mut counts = BTreeMap::new();
    for class in &y {
        *counts.entry(class.as_str()).or_insert(0) += 1;
    }
    let multiple: Vec<_> = counts
        .iter()
        .filter_map(|(&k, &n)| (n == 3).then_some(k))
        .collect();
    assert_eq!(
        (train.len(), valid.len(), classes.len(), multiple.len()),
        (52, 52, 40, 6)
    );
    let texts = train
        .iter()
        .chain(&valid)
        .map(|row| row.text())
        .collect::<Vec<_>>();
    let start = Instant::now();
    let vectors = encoder::Encoder::E5.encode(&texts, &mut None)?;
    let encode_ms = start.elapsed().as_secs_f64() * 1000.;
    let all = Array2::from_shape_fn((texts.len(), 384), |(i, j)| f64::from(vectors[i][j]));
    let x = all.slice(s![..train.len(), ..]).to_owned();
    let v = all.slice(s![train.len().., ..]).to_owned();
    let mut grid = vec![];
    let mut comparisons = vec![];
    for alpha in ALPHAS {
        let mut runs = vec![];
        let mut predictions = vec![];
        for limit in LIMITS {
            let (predicted, fit_ms) = fit(&x, &y, &v, alpha, limit)?;
            runs.push(json!({"max_iterations":limit,"fit_ms":fit_ms,
                "validation":scores(&truth,&predicted,&classes,false)}));
            predictions.push(predicted);
        }
        let agreements: Vec<Vec<_>> = predictions
            .iter()
            .map(|a| predictions.iter().map(|b| same(a, b)).collect())
            .collect();
        grid.push(json!({"alpha":alpha,"runs":runs,"matching_predictions":agreements}));
        // Hold both knobs fixed within each paired comparison, including the default.
        if alpha == 1. || alpha == 0.01 {
            let full = &predictions[LIMITS.iter().position(|&n| n == 100).unwrap()];
            let mut reduced = vec![];
            for keep in 0..3 {
                let mut seen = BTreeMap::new();
                let indices: Vec<_> = y
                    .iter()
                    .enumerate()
                    .filter_map(|(i, k)| {
                        let pos = seen.entry(k.as_str()).or_insert(0);
                        let use_row = *pos == keep || counts[k.as_str()] == 1;
                        *pos += 1;
                        use_row.then_some(i)
                    })
                    .collect();
                assert_eq!(indices.len(), classes.len());
                let subset = x.select(Axis(0), &indices);
                let ys = indices.iter().map(|&i| y[i].clone()).collect::<Vec<_>>();
                let (pred, fit_ms) = fit(&subset, &ys, &v, alpha, 100)?;
                reduced.push(
                    json!({"kept_position":keep+1,"train_n":indices.len(),"fit_ms":fit_ms,
                    "validation":scores(&truth,&pred,&classes,false),
                    "six_classes":scores(&truth,&pred,&multiple,true),
                    "matching_full":same(full,&pred)}),
                );
            }
            comparisons.push(json!({"alpha":alpha,"max_iterations":100,
                "full_six_classes":scores(&truth,full,&multiple,true),"reduced":reduced}));
        }
    }
    let report = json!({"data":"Northstar","encoder":"multilingual-e5-small",
        "train_n":train.len(),"validation_n":valid.len(),"classes":classes.len(),
        "encoder_ms":encode_ms,"iteration_order":LIMITS,"grid":grid,"ablation":comparisons});
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}
