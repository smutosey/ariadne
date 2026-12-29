//! Small, deterministic CPU experiment. No network or Jira writes.
use crate::dataset::{Dataset, Issue};
use crate::encoder::{Encoder, Worker, dot};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

#[path = "paired.rs"]
pub(crate) mod paired;
#[path = "quality.rs"]
pub(crate) mod quality;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tuning {
    pub min_df: usize,
    pub quantile: f64,
    pub hybrid: bool,
}
impl Default for Tuning {
    fn default() -> Self {
        Self {
            min_df: 1,
            quantile: 0.5,
            hybrid: false,
        }
    }
}
impl Tuning {
    pub fn validate(self) -> Result<(), String> {
        if !(1..=1000).contains(&self.min_df) || !(0.0..=1.0).contains(&self.quantile) {
            return Err("Invalid training parameters".into());
        }
        Ok(())
    }
}

pub(crate) const MAX_INPUT_BYTES: usize = 16_384;
const MIN_PAIRS: usize = 4;
const MIN_QUERIES: usize = 2;

pub(crate) const NORMAL: f32 = 0.5;
pub(crate) const RAISED: f32 = 0.75;

#[derive(Serialize, Deserialize)]
pub(crate) struct Entry {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    digest: String,
    id: String,
    summary: String,
    class: String,
    vector: Vec<f32>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Model {
    name: String,
    encoder: Encoder,
    history: Arc<Vec<Entry>>,
    classifier: Option<crate::logistic::Classifier>,
    #[serde(default)]
    prototypes: BTreeMap<String, Vec<f32>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    origin: Vec<f32>,
    calibrated: bool,
    thresholds: crate::thresholds::Policy,
    accept: f32,
    normal: f32,
    raised: f32,
    limit: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Bundle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provenance: Option<Arc<paired::Provenance>>,
    pub report: Value,
    #[serde(default)]
    pub(crate) external: Option<crate::catalog_llm::Catalog>,
    catalog: BTreeMap<String, Value>,
    models: Vec<Model>,
    #[serde(skip)]
    worker: Option<Worker>,
}
#[derive(Clone, Copy)]
struct Hit<'a> {
    entry: &'a Entry,
    score: f32,
}

fn quantile(mut scores: Vec<f32>, fraction: f32, fallback: f32) -> f32 {
    if scores.is_empty() {
        return fallback;
    }
    scores.sort_by(f32::total_cmp);
    scores[((scores.len() - 1) as f32 * fraction) as usize]
}

fn unit(mut v: Vec<f32>) -> Result<Vec<f32>, String> {
    let norm = dot(&v, &v).sqrt();
    if norm <= 0. || !norm.is_finite() {
        return Err("Invalid route vector".into());
    }
    for x in &mut v {
        *x /= norm
    }
    Ok(v)
}

// Only this classification head uses a centered space. Keep retrieval untouched.
fn center(v: &[f32], origin: &[f32]) -> Result<Vec<f32>, String> {
    unit(v.iter().zip(origin).map(|(x, o)| x - o).collect())
}

fn origin(history: &[Entry]) -> Vec<f32> {
    let mut mean = vec![0.; history[0].vector.len()];
    for row in history {
        for (sum, x) in mean.iter_mut().zip(&row.vector) {
            *sum += x
        }
    }
    for value in &mut mean {
        *value /= history.len() as f32
    }
    mean
}

// Only training vectors and the pre-existing class catalog enter this head.
fn prototypes(
    ds: &Dataset,
    history: &[Entry],
    origin: &[f32],
    worker: &mut Option<Worker>,
) -> Result<BTreeMap<String, Vec<f32>>, String> {
    let names: Vec<_> = ds
        .routes
        .values()
        .map(|r| format!("{} {} {}", r.team, r.level1, r.level2))
        .collect();
    let mut result = BTreeMap::new();
    for (id, description) in ds.routes.keys().zip(Encoder::E5.encode(&names, worker)?) {
        let mut sum = vec![0.; description.len()];
        let mut count = 0;
        for e in history.iter().filter(|e| e.class == *id) {
            count += 1;
            for (s, x) in sum.iter_mut().zip(&e.vector) {
                *s += x;
            }
        }
        let mixed = unit(sum)?
            .into_iter()
            .zip(description)
            .map(|(x, y)| {
                if origin.is_empty() {
                    0.5 * (x + y)
                } else {
                    count as f32 * x + y
                }
            })
            .collect();
        let prototype = unit(mixed)?;
        result.insert(
            id.clone(),
            if origin.is_empty() {
                prototype
            } else {
                center(&prototype, origin)?
            },
        );
    }
    Ok(result)
}

impl Model {
    fn rank<'a>(&'a self, vector: &[f32], exclude: &str) -> Vec<Hit<'a>> {
        let mut hits: Vec<_> = self
            .history
            .iter()
            .filter(|e| e.id != exclude)
            .map(|entry| Hit {
                entry,
                score: dot(&entry.vector, vector).clamp(0., 1.),
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(a.entry.id.cmp(&b.entry.id))
        });
        hits
    }

    fn candidate(&self, v: &[f32], hits: &[Hit<'_>]) -> (String, f32) {
        if !self.prototypes.is_empty() {
            let centered;
            let v = if self.origin.is_empty() {
                v
            } else {
                let Ok(query) = center(v, &self.origin) else {
                    return (String::new(), 0.);
                };
                centered = query;
                &centered
            };
            let mut first = ("", f32::NEG_INFINITY);
            let mut second = f32::NEG_INFINITY;
            for (id, vector) in &self.prototypes {
                let score = dot(v, vector);
                if score > first.1 {
                    second = first.1;
                    first = (id.as_str(), score)
                } else {
                    second = second.max(score)
                }
            }
            return (first.0.into(), first.1 - second);
        }
        if let Some(clf) = &self.classifier {
            return clf.predict(v);
        }
        let top = hits[0];
        let tie = hits
            .iter()
            .skip(1)
            .any(|h| h.score == top.score && h.entry.class != top.entry.class);
        (top.entry.class.clone(), if tie { 0. } else { top.score })
    }

    fn result<'a>(
        &self,
        hits: &[Hit<'a>],
        candidate: &str,
        confidence: f32,
    ) -> (bool, Vec<Hit<'a>>) {
        let class = (confidence > 0. && confidence >= self.accept).then_some(candidate);
        (class.is_some(), self.similar(hits, class))
    }

    fn similar<'a>(&self, hits: &[Hit<'a>], class: Option<&str>) -> Vec<Hit<'a>> {
        hits.iter()
            .copied()
            .filter(|hit| {
                let Ok((normal, raised)) =
                    self.thresholds
                        .resolve(&hit.entry.class, self.normal, self.raised)
                else {
                    return false;
                };
                hit.score > 0.
                    && match class {
                        Some(id) => hit.entry.class == id && hit.score >= normal,
                        None => hit.score >= raised,
                    }
            })
            .take(self.limit)
            .collect()
    }

    fn calibrate(&mut self, ds: &Dataset, vectors: &[Vec<f32>], accept_quantile: f32) -> Value {
        let mut memo = BTreeMap::new();
        let mut queries = 0;
        let mut best = vec![];
        let mut pairs = vec![];
        for (row, v) in ds
            .issues
            .iter()
            .zip(vectors)
            .filter(|(i, _)| i.split == "validation")
        {
            if !ds.relevance.contains_key(&row.id) {
                best.push(self.unjudged(row, v, &mut memo).1);
                continue;
            }
            let hits = self.rank(v, &row.id);
            best.push(self.candidate(v, &hits).1);
            if let Some(ids) = ds.relevance.get(&row.id) {
                let before = pairs.len();
                pairs.extend(
                    hits.iter()
                        .filter(|h| ids.contains(&h.entry.id))
                        .map(|h| h.score),
                );
                queries += usize::from(before < pairs.len());
            }
        }
        self.accept = quantile(best, accept_quantile, 1.);
        let count = pairs.len();
        self.calibrated = count >= MIN_PAIRS && queries >= MIN_QUERIES;
        if self.calibrated {
            self.normal = quantile(pairs.clone(), 0.25, NORMAL);
            self.raised = quantile(pairs, 0.5, RAISED);
        } else {
            self.normal = NORMAL;
            self.raised = RAISED;
        }
        json!({"pairs":count,"queries":queries,"min_pairs":MIN_PAIRS,"min_queries":MIN_QUERIES})
    }

    // Holdout IDs never occur in training. Exact duplicate queries have the
    // same features. Count each observation but avoid re-ranking the corpus.
    fn unjudged<'a>(
        &self,
        row: &'a Issue,
        v: &[f32],
        memo: &mut BTreeMap<(&'a str, &'a str), (String, f32)>,
    ) -> (String, f32) {
        memo.entry((&row.summary, &row.description))
            .or_insert_with(|| self.candidate(v, &self.rank(v, &row.id)))
            .clone()
    }

    fn evaluate(
        &self,
        ds: &Dataset,
        vectors: &[Vec<f32>],
        split: &str,
        calibration: &Value,
    ) -> Value {
        let mut memo = BTreeMap::new();
        let mut quality = quality::Evaluation::new(ds.routes.keys());
        let mut counts = BTreeMap::<String, [usize; 3]>::new();
        let mut confusion = BTreeMap::<String, BTreeMap<String, usize>>::new();
        let mut langs = BTreeMap::<&str, [usize; 2]>::new();
        let (mut n, mut correct, mut accepted, mut wrong, mut missed, mut unnecessary) =
            (0, 0, 0, 0, 0, 0);
        let (mut judged, mut found, mut filtered) = (0, 0, 0);
        for (row, v) in ds
            .issues
            .iter()
            .zip(vectors)
            .filter(|(i, _)| i.split == split)
        {
            let (ranked, (candidate, confidence)) = if ds.relevance.contains_key(&row.id) {
                let ranked = self.rank(v, &row.id);
                let choice = self.candidate(v, &ranked);
                (ranked, choice)
            } else {
                (Vec::new(), self.unjudged(row, v, &mut memo))
            };
            let (suggest, similar) = self.result(&ranked, &candidate, confidence);
            let class = suggest.then_some(candidate.as_str());
            quality.observe(
                row.route.as_deref(),
                class,
                ds.relevance.get(&row.id).map(Vec::as_slice),
                similar.iter().map(|h| h.entry.id.as_str()),
            );
            if let Some(ids) = ds.relevance.get(&row.id) {
                judged += 1;
                found += usize::from(ranked.iter().take(3).any(|h| ids.contains(&h.entry.id)));
                filtered += usize::from(similar.iter().any(|h| ids.contains(&h.entry.id)));
            }
            if class.is_some() {
                accepted += 1
            }
            match (row.route.as_deref(), class) {
                (None, Some(_)) => missed += 1,
                (Some(_), None) => unnecessary += 1,
                (Some(actual), Some(id)) if actual != id => wrong += 1,
                _ => (),
            }
            if let Some(actual) = row.route.as_deref() {
                n += 1;

                if confidence > 0. {
                    *confusion
                        .entry(actual.into())
                        .or_default()
                        .entry(candidate.clone())
                        .or_default() += 1;
                }
                let ok = usize::from(candidate == actual && confidence > 0.);
                correct += ok;
                let language = langs.entry(&row.language).or_default();
                language[0] += ok;
                language[1] += 1;
                counts.entry(actual.into()).or_default()[0] += 1;
                counts.entry(actual.into()).or_default()[2] += ok;
                if confidence > 0. {
                    counts.entry(candidate).or_default()[1] += 1;
                }
            }
        }
        let f1 = counts
            .values()
            .map(|[truth, pred, tp]| 2. * *tp as f64 / (*truth + *pred) as f64)
            .sum::<f64>();
        let classes=counts.iter().map(|(id,&[support,predicted,correct])|json!({
            "id":id,"support":support,"precision":ratio(correct,predicted),"recall":ratio(correct,support),
            "f1":ratio(2*correct,support+predicted),
            "no_score":support-confusion.get(id).map(|row| row.values().sum::<usize>()).unwrap_or_default()
        })).collect::<Vec<_>>();
        let source = if self.calibrated {
            "validation"
        } else {
            "fallback"
        };
        let cutoffs = ds.routes.keys().map(|id| {
            let (normal, raised) = self.thresholds.effective(id,self.normal,self.raised,source).expect("validated policy");
            json!({"id":id,"normal":normal.value,"raised":raised.value,"normal_source":normal.source,"raised_source":raised.source})
        }).collect::<Vec<_>>();
        let mut report = quality.report(split, self.limit);
        quality::add_support(&mut report, self.history.iter().map(|e| e.class.as_str()));
        json!({"quality":report,"calibration":calibration,"cutoffs":cutoffs,
            "name":self.name,"n":n,"correct":correct,"per_class":classes,"confusion":confusion,
            "accuracy":ratio(correct,n),"macro_f1":f1/(counts.len().max(1) as f64),
            "judged":judged,"recall_at_3":ratio(found,judged),"filtered_hit_rate":ratio(filtered,judged),
            "accepted":accepted,"wrong_routes":wrong,"missed_review":missed,"unnecessary_review":unnecessary,
            "precision_accepted":ratio(accepted-wrong-missed,accepted),
            "coverage":ratio(accepted,ds.issues.iter().filter(|i|i.split==split).count()),
            "threshold_source":source,"language_correct_total":langs,"accept":self.accept,"normal":self.normal,"raised":self.raised})
    }
}
fn ratio(a: usize, b: usize) -> Option<f64> {
    (b != 0).then(|| a as f64 / b as f64)
}

impl Bundle {
    // Share immutable histories, never share mutable encoder sessions between requests.
    pub(crate) fn for_request(&self) -> Self {
        Self {
            provenance: self.provenance.clone(),
            models: self.models.clone(),
            report: self.report.clone(),
            catalog: self.catalog.clone(),
            external: self.external.clone(),
            worker: None,
        }
    }

    pub fn experiment(ds: &Dataset, settings: Value) -> Result<Value, String> {
        let tuning: Tuning =
            serde_json::from_value(settings).map_err(|_| "Invalid training parameters")?;
        let report = Self::train_with(ds, false, true, tuning)?.report;
        let mut output = json!({"project":ds.project,"train":report["train"],"tuning":tuning,"selected":report["selected"]});
        for (split, source) in [
            ("validation", "models"),
            ("test", "test"),
            ("challenge", "challenge"),
            ("blind", "blind"),
        ] {
            if let Some(rows) = report[source].as_array() {
                output[split] = json!(rows.iter().map(paired::metrics).collect::<Vec<_>>());
            }
        }
        Ok(output)
    }

    pub fn train(ds: &Dataset, e5: bool, evaluate_holdout: bool) -> Result<Self, String> {
        Self::train_with(ds, e5, evaluate_holdout, Tuning::default())
    }

    pub(crate) fn train_with(
        ds: &Dataset,
        e5: bool,
        evaluate_holdout: bool,
        tuning: Tuning,
    ) -> Result<Self, String> {
        tuning.validate()?;
        let texts: Vec<_> = ds
            .issues
            .iter()
            .take_while(|i| evaluate_holdout || matches!(i.split.as_str(), "train" | "validation"))
            .map(Issue::text)
            .collect();
        let train: Vec<_> = ds
            .issues
            .iter()
            .filter(|i| i.split == "train")
            .map(Issue::text)
            .collect();
        if train.is_empty() || !ds.issues.iter().any(|i| i.split == "validation") {
            return Err("Missing training or validation examples".into());
        }
        let mut encoders = vec![
            (
                "Word TF-IDF",
                Encoder::fit_terms(&train, false, false, tuning.min_df),
            ),
            (
                "Char TF-IDF",
                Encoder::fit_terms(&train, true, false, tuning.min_df),
            ),
        ];
        if tuning.hybrid {
            encoders.push((
                "Hybrid TF-IDF",
                Encoder::fit_terms(&train, false, true, tuning.min_df),
            ));
        }
        if encoders
            .iter()
            .any(|(_, encoder)| matches!(encoder, Encoder::Tfidf{terms,..} if terms.is_empty()))
        {
            return Err("Empty vocabulary. Reduce minimum document frequency.".into());
        }
        if e5 {
            encoders.push(("E5 small", Encoder::E5));
            encoders.push(("E5 + Linfa", Encoder::E5));
            if ds.routes.len() >= 2
                && ds.routes.iter().all(|(id, r)| {
                    !r.team.is_empty()
                        && ds
                            .issues
                            .iter()
                            .any(|i| i.split == "train" && i.route.as_ref() == Some(id))
                })
            {
                encoders.push(("E5 + catalog", Encoder::E5));
                encoders.push(("E5 + centered catalog", Encoder::E5));
            }
        }
        let mut worker = None;
        let mut models = vec![];
        let mut metrics = vec![];
        let mut evaluations: Vec<(Vec<Vec<f32>>, Value)> = vec![];
        let mut best = -1.;
        let mut selected = "";
        for (name, encoder) in encoders {
            let logistic = name == "E5 + Linfa";
            let centered = name == "E5 + centered catalog";
            let vectors = if logistic || name == "E5 + catalog" || centered {
                evaluations.last().unwrap().0.clone()
            } else {
                encoder.encode(&texts, &mut worker)?
            };
            let history: Vec<Entry> = ds
                .issues
                .iter()
                .zip(&vectors)
                .filter(|(i, _)| i.split == "train")
                .map(|(i, v)| Entry {
                    digest: String::new(),
                    id: i.id.clone(),
                    summary: i.summary.clone(),
                    class: i.route.clone().unwrap(),
                    vector: v.clone(),
                })
                .collect();
            let classifier = if logistic {
                let x: Vec<_> = history.iter().map(|e| e.vector.clone()).collect();
                let y: Vec<_> = history.iter().map(|e| e.class.clone()).collect();
                Some(crate::logistic::fit(&x, &y)?)
            } else {
                None
            };
            let origin = if centered { origin(&history) } else { vec![] };
            let prototypes = if name == "E5 + catalog" || centered {
                prototypes(ds, &history, &origin, &mut worker)?
            } else {
                BTreeMap::new()
            };
            let mut model = Model {
                prototypes,
                origin,
                classifier,
                calibrated: false,
                thresholds: ds.thresholds.clone(),
                name: name.into(),
                encoder,
                history: Arc::new(history),
                accept: 1.,
                normal: NORMAL,
                raised: RAISED,
                limit: ds.limit,
            };
            let calibration = model.calibrate(
                ds,
                &vectors,
                if matches!(model.encoder, Encoder::Tfidf { .. }) {
                    tuning.quantile as f32
                } else {
                    0.5
                },
            );
            model
                .thresholds
                .validate(ds.routes.keys().cloned(), model.normal, model.raised)?;
            let validation = model.evaluate(ds, &vectors, "validation", &calibration);
            let score = validation["macro_f1"].as_f64().unwrap();
            if score > best {
                best = score;
                selected = name
            }
            metrics.push(validation);
            evaluations.push((vectors, calibration));
            models.push(model);
        }
        let catalog=ds.routes.iter().map(|(id,r)|(id.clone(),json!({"id":id,"team":r.team,"level1":r.level1,"level2":r.level2,"system":r.system}))).collect();
        let examples: Vec<_> = ds
            .issues
            .iter()
            .filter(|i| i.split == "validation")
            .take(6)
            .map(|i| json!({"summary":i.summary,"description":i.description,"expected":i.route}))
            .collect();
        let mut report = json!({"project":ds.project,"train":train.len(),"classes":ds.routes.len(),
            "selected":selected,"models":metrics,"examples":examples});
        if evaluate_holdout {
            for split in ["test", "challenge", "blind"] {
                if split == "blind" && !ds.issues.iter().any(|row| row.split == split) {
                    continue;
                }
                let results: Vec<_> = models
                    .iter()
                    .zip(&evaluations)
                    .map(|(m, (v, calibration))| m.evaluate(ds, v, split, calibration))
                    .collect();
                report[split] = json!(results);
            }
        }
        Ok(Self {
            provenance: None,
            external: None,
            models,
            catalog,
            report,
            worker,
        })
    }

    pub fn predict(
        &mut self,
        summary: &str,
        description: &str,
        model: Option<&str>,
    ) -> Result<Value, String> {
        self.predict_excluding(summary, description, model, "")
    }

    pub fn predict_excluding(
        &mut self,
        summary: &str,
        description: &str,
        model: Option<&str>,
        exclude: &str,
    ) -> Result<Value, String> {
        self.score(summary, description, model, exclude, None)
    }

    pub fn predict_catalog(
        &mut self,
        summary: &str,
        description: &str,
        route: Option<String>,
    ) -> Result<Value, String> {
        self.predict_catalog_excluding(summary, description, route, "")
    }

    pub(crate) fn predict_catalog_excluding(
        &mut self,
        summary: &str,
        description: &str,
        route: Option<String>,
        exclude: &str,
    ) -> Result<Value, String> {
        let retriever = if self.models.iter().any(|m| m.name == "E5 small") {
            "E5 small"
        } else {
            "Char TF-IDF"
        };
        self.score(summary, description, Some(retriever), exclude, Some(route))
    }

    pub(crate) fn score(
        &mut self,
        summary: &str,
        description: &str,
        model: Option<&str>,
        exclude: &str,
        external: Option<Option<String>>,
    ) -> Result<Value, String> {
        if summary.trim().is_empty() || summary.len() + description.len() > MAX_INPUT_BYTES {
            return Err("Provide a summary and at most 16384 bytes of text".into());
        }
        let name = model
            .or_else(|| self.report["selected"].as_str())
            .ok_or("Missing model")?;
        let m = self
            .models
            .iter()
            .find(|m| m.name == name)
            .ok_or("Unknown model")?;
        let vectors = m
            .encoder
            .encode(&[format!("{summary}\n{description}")], &mut self.worker)?;
        let hits = m.rank(&vectors[0], exclude);
        if hits.is_empty() {
            return Err("No eligible history".into());
        }
        let local_llm = external.is_some();
        let (candidate, confidence) = match external {
            Some(Some(id)) if self.catalog.contains_key(&id) => (id, 1.),
            Some(_) => (String::new(), 0.),
            None => m.candidate(&vectors[0], &hits),
        };
        let (suggest, neighbors) = m.result(&hits, &candidate, confidence);
        let route = self.catalog.get(&candidate).filter(|_| suggest);
        let score = hits
            .iter()
            .find(|h| !suggest || h.entry.class == candidate)
            .map_or(0., |h| h.score);
        let similar: Vec<_> = neighbors
            .iter()
            .map(|h| json!({"id":h.entry.id,"summary":h.entry.summary,"score":h.score}))
            .collect();
        let decision = if route.is_some() { "suggest" } else { "review" };
        let name = if local_llm {
            crate::catalog_llm::NAME
        } else {
            name
        };
        let reason = if local_llm {
            if route.is_some() {
                "Local catalog selection. Similarity refers to the closest historical issue in this route."
            } else {
                "The local catalog model deferred this ticket for manual review."
            }
        } else if route.is_some() {
            "The proposed route passed the validation threshold."
        } else {
            "No unambiguous match above the validation threshold."
        };
        Ok(json!({"decision":decision,"reason":reason,"score":score,
            "confidence":(!local_llm).then_some(confidence),
            "route":route,"similar":similar,"model":name,"write_enabled":false}))
    }
}

#[path = "retrieval.rs"]
mod retrieval;

#[cfg(test)]
mod calibration_tests {
    use super::*;
    use crate::thresholds::Override;

    fn northstar() -> Dataset {
        crate::dataset::load(std::path::Path::new("../examples/northstar")).unwrap()
    }

    #[test]
    fn blind_cases_do_not_change_validation_or_selection() {
        let mut ds = northstar();
        let initial = Bundle::train(&ds, false, true).unwrap();
        assert!(initial.report.get("blind").is_none());
        crate::dataset::attach_blind(&mut ds, std::path::Path::new("../examples/blind")).unwrap();
        let extended = Bundle::train(&ds, false, true).unwrap();
        assert_eq!(initial.report["models"], extended.report["models"]);
        assert_eq!(initial.report["selected"], extended.report["selected"]);
        assert_eq!(
            extended.report["blind"][0]["n"],
            ds.issues
                .iter()
                .filter(|row| row.split == "blind" && row.route.is_some())
                .count()
        );
    }

    #[test]
    fn only_distinct_validation_to_train_pairs_count() {
        let mut ds = northstar();
        let train: Vec<_> = ds
            .issues
            .iter()
            .filter(|x| x.split == "train")
            .take(4)
            .map(|x| x.id.clone())
            .collect();
        let queries: Vec<_> = ds
            .issues
            .iter()
            .filter(|x| x.split == "validation")
            .take(2)
            .map(|x| x.id.clone())
            .collect();
        // Keep all holdout annotations. They must never calibrate the model.
        ds.relevance
            .retain(|id, _| ds.issues.iter().any(|x| x.id == *id && x.split == "test"));
        assert!(!ds.relevance.is_empty());
        for (first, second, pairs, queries_used) in
            [(0, 0, 0, 0), (2, 1, 3, 2), (4, 0, 4, 1), (2, 2, 4, 2)]
        {
            ds.relevance
                .insert(queries[0].clone(), train[..first].to_vec());
            ds.relevance
                .insert(queries[1].clone(), train[..second].to_vec());
            let bundle = Bundle::train(&ds, false, true).unwrap();
            for model in bundle.report["models"].as_array().unwrap() {
                assert_eq!(
                    model["calibration"],
                    json!({"queries":queries_used,"pairs":pairs,"min_queries":2,"min_pairs":4})
                );
                if pairs >= 4 && queries_used >= 2 {
                    assert_eq!(model["threshold_source"], "validation");
                } else {
                    assert_eq!(model["threshold_source"], "fallback");
                    assert_eq!(model["normal"], NORMAL);
                    assert_eq!(model["raised"], RAISED);
                }
            }
        }
    }

    #[test]
    fn calibrated_overrides_survive_artifact_reload_and_clear_on_retraining() {
        let mut ds = northstar();
        let class = ds.routes.keys().next().unwrap().clone();
        ds.thresholds.auto_raise = true;
        ds.thresholds.normal = Some(0.7);
        ds.thresholds.per_class.insert(
            class.clone(),
            Override {
                normal: Some(0.9),
                raised: Some(0.98),
            },
        );
        let path = std::env::temp_dir().join(format!(
            "ariadne-calibration-{}.json",
            rand::random::<u64>()
        ));
        let trained = Bundle::train(&ds, false, false).unwrap();
        crate::artifact::save(&trained, &path).unwrap();
        let restored = crate::artifact::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        for (idx, model) in restored.models.iter().enumerate() {
            let metrics = &restored.report["models"][idx];
            assert_eq!(metrics["threshold_source"], "validation");
            assert_eq!(metrics["normal"], model.normal);
            assert_eq!(metrics["raised"], model.raised);
            let custom = &metrics["cutoffs"][0];
            assert_eq!(custom["id"], class);
            assert_eq!(custom["normal_source"], "class");
            assert_eq!(custom["raised_source"], "class");
            assert_eq!(metrics["cutoffs"][1]["normal_source"], "project");
            assert_eq!(
                model
                    .thresholds
                    .resolve(&class, model.normal, model.raised)
                    .unwrap(),
                (0.9, 0.98)
            );
        }
        ds.relevance.clear();
        let retrained = Bundle::train(&ds, false, false).unwrap();
        assert_eq!(
            retrained.report["models"][0]["cutoffs"][0],
            restored.report["models"][0]["cutoffs"][0]
        );
        ds.thresholds = Default::default();
        let cleared = Bundle::train(&ds, false, false).unwrap();
        assert_eq!(
            cleared.report["models"][0]["cutoffs"][0],
            json!({"id":class,"normal":NORMAL,"raised":RAISED,"normal_source":"fallback","raised_source":"fallback"})
        );
    }
}
