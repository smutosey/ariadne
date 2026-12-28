//! Advisory signals only. The scanner neither changes labels nor excludes examples.
//! Exact comparisons use all normalized text. Near matches are a bounded lexical
//! approximation: synonyms, negation and repeated boilerplate need human review.
use crate::dataset::Dataset;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, serde::Serialize)]
pub struct Finding {
    pub reason: String,
    pub peer: Option<String>,
    pub score: Option<f64>,
}

// Bound memory and work on common words. The training set is chronological.
// Exact groups are not subject to these limits.
const WORDS: usize = 64;
const POSTINGS: usize = 24;
const ANCHORS: usize = 3;

#[derive(Default)]
struct Posting {
    frequency: usize,
    examples: Vec<usize>,
}

pub fn scan(ds: &Dataset) -> BTreeMap<String, Finding> {
    scan_at(ds, 0.8)
}
pub fn scan_at(ds: &Dataset, lexical: f64) -> BTreeMap<String, Finding> {
    let rows: Vec<_> = ds
        .issues
        .iter()
        .filter(|i| matches!(i.split.as_str(), "train" | "validation"))
        .collect();
    let mut groups = HashMap::<String, Vec<usize>>::new();
    let mut vocabulary = HashMap::<String, usize>::new();
    let mut postings = Vec::<Posting>::new();
    let mut vectors = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let text = row.text().to_lowercase();
        let mut normalized = String::new();
        let mut terms = vec![];
        for word in text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            normalized.push_str(word);
            normalized.push(' ');
            if terms.len() < WORDS {
                let id = *vocabulary.entry(word.into()).or_insert_with(|| {
                    postings.push(Posting::default());
                    postings.len() - 1
                });
                terms.push(id);
            }
        }
        if !normalized.is_empty() {
            groups.entry(normalized).or_default().push(i);
        }
        terms.sort_unstable();
        terms.dedup();
        if row.split == "train" {
            for &id in &terms {
                let posting = &mut postings[id];
                posting.frequency += 1;
                if posting.examples.len() < POSTINGS {
                    posting.examples.push(i);
                }
            }
        }
        vectors.push(terms);
    }
    let mut out = BTreeMap::new();
    for group in groups.values().filter(|g| g.len() > 1) {
        // Two representatives suffice to find an opposing label for every
        // member without enumerating every pair in a large duplicate group.
        let Some(&first) = group.iter().find(|&&i| rows[i].split == "train") else {
            continue;
        };
        let other = group
            .iter()
            .copied()
            .find(|&i| rows[i].route != rows[first].route);
        for &i in group {
            let peer = if rows[i].route != rows[first].route {
                first
            } else if let Some(j) = other {
                j
            } else if i != first {
                first
            } else {
                group.iter().copied().find(|&j| j != i).unwrap()
            };
            out.insert(
                rows[i].id.clone(),
                Finding {
                    reason: if other.is_some() {
                        "conflict"
                    } else {
                        "duplicate"
                    }
                    .into(),
                    peer: Some(rows[peer].id.clone()),
                    score: Some(1.0),
                },
            );
        }
    }

    for (i, terms) in vectors.iter().enumerate() {
        if terms.len() < 2 || rows[i].route.is_none() {
            out.entry(rows[i].id.clone()).or_insert_with(|| Finding {
                reason: "ambiguous".into(),
                peer: None,
                score: None,
            });
        }
        if terms.len() < 3 || rows[i].route.is_none() {
            continue;
        }
        // Probe the rarest available training words. Validation can flag
        // leakage against train but never serves as a retrieval corpus.
        let mut anchors: Vec<_> = terms
            .iter()
            .copied()
            .filter(|&id| postings[id].frequency > usize::from(rows[i].split == "train"))
            .collect();
        anchors.sort_unstable_by_key(|&id| (postings[id].frequency, id));
        let mut candidates: Vec<_> = anchors
            .iter()
            .take(ANCHORS)
            .flat_map(|&id| postings[id].examples.iter().copied())
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        for j in candidates {
            if rows[j].route.is_none() || rows[i].route == rows[j].route {
                continue;
            }
            let other = &vectors[j];
            let common = terms
                .iter()
                .filter(|term| other.binary_search(term).is_ok())
                .count();
            if common < 3 {
                continue;
            }
            let score = common as f64 / ((terms.len() * other.len()) as f64).sqrt();
            if score < lexical {
                continue;
            }
            for (row, peer) in [(i, j), (j, i)] {
                let key = &rows[row].id;
                if out
                    .get(key)
                    .is_none_or(|f| f.score.unwrap_or_default() < score)
                {
                    out.insert(
                        key.clone(),
                        Finding {
                            reason: "similar".into(),
                            peer: Some(rows[peer].id.clone()),
                            score: Some(score),
                        },
                    );
                }
            }
        }
    }
    out
}

pub const E5_MAX: usize = 60_000;
const EXACT: usize = 2_000;

pub fn semantic(ds: &Dataset) -> Result<BTreeMap<String, Finding>, String> {
    semantic_at(ds, 0.80, 0.94)
}

pub fn semantic_at(
    ds: &Dataset,
    lexical: f64,
    semantic: f64,
) -> Result<BTreeMap<String, Finding>, String> {
    if !(0.0..=1.0).contains(&semantic) || !(0.0..=1.0).contains(&lexical) {
        return Err("Invalid review threshold".into());
    }
    let rows: Vec<_> = ds
        .issues
        .iter()
        .filter(|i| matches!(i.split.as_str(), "train" | "validation"))
        .collect();
    if rows.len() > E5_MAX {
        return Err(format!("E5 review is limited to {E5_MAX} issues"));
    }
    let mut found = scan_at(ds, lexical);
    let texts: Vec<_> = rows.iter().map(|r| r.text()).collect();
    let vectors = crate::encoder::review_vectors(&texts)?;
    let train: Vec<_> = rows.iter().map(|r| r.split == "train").collect();
    visit_pairs(
        &vectors,
        &train,
        |i, j| rows[i].route != rows[j].route,
        |i, j, score| {
            if f64::from(score) < semantic {
                return;
            }
            let row = rows[i];
            let other = rows[j];
            for (id, peer) in [(&row.id, &other.id), (&other.id, &row.id)] {
                if found.get(id).is_none_or(|f| {
                    f.reason == "ambiguous"
                        || (f.reason == "semantic" && f.score < Some(score as f64))
                }) {
                    found.insert(
                        id.clone(),
                        Finding {
                            reason: "semantic".into(),
                            peer: Some(peer.clone()),
                            score: Some(score as f64),
                        },
                    );
                }
            }
        },
    );
    Ok(found)
}

// Use centered signs only to shortlist candidates. Final evidence is always
// the cosine of the original unit vectors. A restricted shortlist can miss
// a pair even above the threshold, especially in dense, repetitive clusters.
const BANDS: usize = 32;
const BITS: usize = 12;
const WIDTH: usize = 1 << BITS;
const WINDOW: usize = 24;
const RERANK: usize = 24;
type Sketch = [u64; 6];

fn sketch(v: &[f32], center: &[f32]) -> Sketch {
    let mut out = [0; 6];
    for (i, (x, y)) in v.iter().zip(center).enumerate() {
        if x >= y {
            out[i / 64] |= 1 << (i % 64)
        }
    }
    out
}

fn buckets(key: &Sketch) -> impl Iterator<Item = usize> + '_ {
    (0..BANDS).map(|band| {
        let bit = band * BITS;
        let shift = bit % 64;
        let word = bit / 64;
        let mut block = key[word] >> shift;
        if shift + BITS > 64 {
            block |= key[word + 1] << (64 - shift)
        }
        band * WIDTH + (block as usize & (WIDTH - 1))
    })
}

fn visit_pairs(
    vectors: &[Vec<f32>],
    train: &[bool],
    different: impl Fn(usize, usize) -> bool,
    mut visit: impl FnMut(usize, usize, f32),
) {
    let cosine = |i: usize, j: usize| crate::encoder::dot(&vectors[i], &vectors[j]).min(1.0);
    if vectors.len() <= EXACT {
        for i in 0..vectors.len() {
            for j in 0..i {
                if (train[i] || train[j]) && different(i, j) {
                    visit(i, j, cosine(i, j))
                }
            }
        }
        return;
    }

    let mut center = [0f32; 384];
    let mut count = 0;
    for (v, &include) in vectors.iter().zip(train) {
        if include {
            count += 1;
            for (sum, x) in center.iter_mut().zip(v) {
                *sum += x
            }
        }
    }
    if count == 0 {
        return;
    }
    for x in &mut center {
        *x /= count as f32
    }
    let keys: Vec<_> = vectors.iter().map(|v| sketch(v, &center)).collect();
    let mut lists = vec![Vec::<usize>::new(); BANDS * WIDTH];
    let mut seen = vec![usize::MAX; keys.len()];
    let mut candidates = Vec::new();
    // Insert training rows only. Each validation query sees the completed
    // training index, and can never evict a training candidate.
    for include in [true, false] {
        for (i, key) in keys
            .iter()
            .enumerate()
            .filter(|(i, _)| train[*i] == include)
        {
            candidates.clear();
            for bucket in buckets(key) {
                let list = &mut lists[bucket];
                for &j in list.iter().rev().take(WINDOW) {
                    if seen[j] == i {
                        continue;
                    }
                    seen[j] = i;
                    if !different(i, j) {
                        continue;
                    }
                    let hamming: u32 = key
                        .iter()
                        .zip(&keys[j])
                        .map(|(x, y)| (x ^ y).count_ones())
                        .sum();
                    candidates.push((hamming, j));
                }
                if include {
                    list.push(i)
                }
            }
            if candidates.len() > RERANK {
                candidates.select_nth_unstable(RERANK);
                candidates.truncate(RERANK);
            }
            candidates.sort_unstable();
            for &(_, j) in &candidates {
                visit(i, j, cosine(i, j))
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataset::Issue;

    fn sample(items: &[(&str, &str, &str)]) -> Dataset {
        Dataset {
            project: "DEMO".into(),
            limit: 5,
            thresholds: Default::default(),
            relevance: Default::default(),
            routes: Default::default(),
            issues: items
                .iter()
                .enumerate()
                .map(|(i, &(summary, label, split))| Issue {
                    id: i.to_string(),
                    summary: summary.into(),
                    description: String::new(),
                    language: "unknown".into(),
                    created_at: chrono::DateTime::UNIX_EPOCH,
                    split: split.into(),
                    route: Some(label.into()),
                })
                .collect(),
        }
    }

    #[test]
    fn exact_groups_use_both_fields_and_exclude_holdout_only_groups() {
        let mut ds = sample(&[
            ("Печать отчёта", "A", "train"),
            ("ПЕЧАТЬ,  отчёта!", "B", "validation"),
            ("печать отчёта", "A", "train"),
            ("печать отчёта", "A", "train"),
            ("server reply", "B", "validation"),
            ("server reply", "A", "validation"),
            ("server reply", "A", "test"),
        ]);
        ds.issues[3].description = "уже работает".into();
        let hits = scan(&ds);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits["0"].peer.as_deref(), Some("1"));
        assert_eq!(hits["1"].peer.as_deref(), Some("0"));
        assert_eq!(hits["2"].reason, "conflict");
        ds.issues[1].route = Some("A".into());
        assert_eq!(scan(&ds)["1"].reason, "duplicate");
    }

    #[test]
    fn near_conflicts_require_shared_words_and_distinct_routes() {
        let ds = sample(&[
            ("Account blocked after password reset", "A", "train"),
            ("Password reset blocked account", "B", "train"),
            (
                "internal admin account blocked after password reset",
                "A",
                "validation",
            ),
            ("help", "B", "train"),
            ("Password reset", "C", "train"),
        ]);
        let hits = scan(&ds);
        assert_eq!(hits["0"].reason, "similar");
        assert_eq!(hits["1"].peer.as_deref(), Some("0"));
        assert!(hits["1"].score.unwrap() > 0.89);
        assert_eq!(hits["3"].reason, "ambiguous");
        assert!(!hits.contains_key("4"));
        assert!(!hits.contains_key("2"));
    }

    #[test]
    fn configured_threshold_and_validation_isolation() {
        let ds = sample(&[("a b c d", "A", "train"), ("a b c d e", "B", "train")]);
        assert!(scan_at(&ds, 0.90).is_empty());
        assert_eq!(scan_at(&ds, 0.89).len(), 2);
        for n in [3, EXACT + 1] {
            let vectors = vec![vec![1.; 384]; n];
            let mut train = vec![false; n];
            train[n - 1] = true;
            let mut seen = 0;
            visit_pairs(
                &vectors,
                &train,
                |_, _| true,
                |i, j, _| {
                    assert_ne!(train[i], train[j]);
                    seen += 1
                },
            );
            assert_eq!(seen, n - 1);
        }
    }

    #[test]
    #[ignore = "Synthetic vector shortlist recall against sampled exact searches"]
    fn semantic_index_50k() {
        use rand::{Rng, SeedableRng, rngs::StdRng};
        let mut rng = StdRng::seed_from_u64(512);
        let mut vectors: Vec<Vec<f32>> = Vec::new();
        let mut training = vec![true; 50_000];
        for (i, train) in training.iter_mut().enumerate() {
            *train = i < 40_000;
            let mut v = vec![0.; 384];
            for (j, x) in v.iter_mut().enumerate() {
                let noise = rng.gen_range(-1f32..1.);
                *x = if *train {
                    noise
                } else {
                    vectors[i - 40_000][j] + noise * 0.31 * (3f32 / 384.).sqrt()
                };
            }
            let norm = crate::encoder::dot(&v, &v).sqrt();
            for x in &mut v {
                *x /= norm
            }
            vectors.push(v)
        }
        let distinct = |i: usize, j: usize| i % 23 != j % 23;
        let mut best = vec![(0f32, usize::MAX); vectors.len()];
        let mut pairs = 0usize;
        let started = std::time::Instant::now();
        visit_pairs(&vectors, &training, distinct, |i, j, score| {
            pairs += 1;
            if score > best[i].0 {
                best[i] = (score, j)
            }
            if score > best[j].0 {
                best[j] = (score, i)
            }
        });
        let elapsed = started.elapsed();
        let mut hits = 0;
        let mut probes = 0;
        for i in (40_000..50_000).step_by(397) {
            let mut exact = (0f32, usize::MAX);
            for j in 0..40_000 {
                if distinct(i, j) {
                    let score = crate::encoder::dot(&vectors[i], &vectors[j]);
                    if score > exact.0 {
                        exact = (score, j)
                    }
                }
            }
            probes += 1;
            hits += usize::from(best[i].1 == exact.1);
        }
        eprintln!(
            "50k synthetic vectors, {pairs} exact reranks in {elapsed:?}, sampled recall@1 {hits}/{probes}"
        );
        assert!(pairs <= vectors.len() * RERANK);
        assert!(hits * 10 >= probes * 9);
    }
}
