//! D4 CPU smoke. No network, database, external workers or real ticket data.
use super::*;
use std::time::Instant;

const N: usize = 50_000;
const NAME: &str = "Char TF-IDF";
const LABELS: [&str; 4] = ["mail", "disk", "auth", "sync"];

fn row(i: usize) -> Issue {
    let class = LABELS[i % 4];
    Issue {
        id: format!("D4-{i:06}"),
        created_at: chrono::DateTime::from_timestamp(1700000000 + i as i64, 0).unwrap(),
        summary: class.into(),
        description: LABELS[(i / 4) % 4].into(),
        language: "en".into(),
        split: "train".into(),
        route: Some(class.into()),
    }
}

fn rows() -> Vec<Issue> {
    (0..N).map(row).collect()
}

#[test]
#[ignore = "D4 local 50k smoke; run in release mode"]
fn d4_retrieval() {
    let history = rows();
    let start = Instant::now();
    let encoder = Encoder::fit(&history.iter().map(Issue::text).collect::<Vec<_>>(), true);
    let Encoder::Tfidf { terms, .. } = &encoder else {
        unreachable!()
    };
    println!(
        "fit_ms={:.2} dims={} value_bytes={}",
        start.elapsed().as_secs_f64() * 1000.,
        terms.len(),
        size_of::<Value>()
    );
    assert!(terms.len() <= 20);
    let mut bundle = Bundle {
        provenance: None,
        report: Value::Null,
        external: None,
        catalog: BTreeMap::new(),
        worker: None,
        models: vec![Model {
            name: NAME.into(),
            encoder,
            history: Default::default(),
            classifier: None,
            prototypes: BTreeMap::new(),
            origin: vec![],
            calibrated: false,
            thresholds: Default::default(),
            accept: 1.,
            normal: 0.5,
            raised: 0.8,
            limit: 3,
        }],
    };
    let start = Instant::now();
    let (index, n, d) = bundle.reconcile(NAME, json!([]), history).unwrap();
    assert_eq!((n, d), (N, 0));
    println!(
        "build_ms={:.2} json_bytes={}",
        start.elapsed().as_secs_f64() * 1000.,
        serde_json::to_vec(&index).unwrap().len()
    );
    let mut index = index;
    for edits in [0, 100, 200] {
        let mut history = rows();
        for r in history.iter_mut().take(edits) {
            r.description.push_str(" mail");
        }
        let start = Instant::now();
        let (updated, n, d) = bundle.reconcile(NAME, index, history).unwrap();
        assert_eq!((n, d), (if edits == 0 { 0 } else { 100 }, 0));
        index = updated;
        println!(
            "changed={n} reconcile_ms={:.2}",
            start.elapsed().as_secs_f64() * 1000.
        );
    }
    for total in [100_usize, 200] {
        let mut latency = vec![];
        let mut copies = vec![];
        let mut available = 0.;
        let mut waits = 0;
        let mut hits = 0;
        for i in 0..total {
            let query = row(N + i);
            let start = Instant::now();
            let snapshot = index.clone();
            copies.push(start.elapsed().as_secs_f64() * 1000.);
            let result = bundle
                .retrieve(
                    NAME,
                    snapshot,
                    query.text(),
                    &query.id,
                    &json!({"route":query.route}),
                )
                .unwrap();
            let service = start.elapsed().as_secs_f64() * 1000.;
            hits += result.as_array().unwrap().len();
            let arrival = i as f64 * 86_400_000. / total as f64;
            waits += usize::from(available > arrival);
            available = f64::max(available, arrival) + service;
            latency.push(available - arrival);
        }
        assert_eq!(hits, total * 3);
        latency.sort_by(f64::total_cmp);
        copies.sort_by(f64::total_cmp);
        println!(
            "requests={total} hits={hits} waits={waits} mean_ms={:.2} p50_ms={:.2} p95_ms={:.2} max_ms={:.2} copy_p50_ms={:.2}",
            latency.iter().sum::<f64>() / total as f64,
            latency[total / 2 - 1],
            latency[total * 95 / 100 - 1],
            latency[total - 1],
            copies[total / 2 - 1]
        );
    }
}
