//! Project-scoped aggregate evidence. No issue text, authors or example payloads.
use super::*;
use crate::ml::paired;
use sha2::{Digest, Sha256};

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/projects/{key}/experiments/pool", post(pool))
        .route("/api/projects/{key}/experiments/sft", post(sft))
        .route(
            "/api/projects/{key}/experiments",
            get(history).post(compare),
        )
}

// Only the two synthetic projects accepted by the local Python trainer.
// Return the training file directly without storing its contents in history.
async fn sft(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Revision>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::System).await?;
    if !a.fixture || !matches!(key.as_str(), "STD" | "LAB") {
        return Err("Unsupported training project".into());
    }
    let _permit = a
        .training
        .try_acquire()
        .map_err(|_| "training in progress")?;
    let r = a.db.get(&key).await?;
    if input.revision != r.revision {
        return Err("conflict".into());
    }
    let ds = relevance::dataset(&a, &key, &r.profile).await?;
    if ds.issues.len() > 500 {
        return Err("SFT preview is limited to 500 synthetic issues".into());
    }
    let data = tokio::task::spawn_blocking(move || catalog_llm::export_sft(&ds))
        .await
        .map_err(|_| "SFT unavailable")??;
    let n =
        a.db.client
            .execute(
                "INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'model','sft.export',$3,jsonb_build_object('revision',revision)
        FROM ariadne.projects WHERE project_key=$1 AND revision=$2 FOR UPDATE",
                &[&key, &r.revision, &id.user],
            )
            .await
            .map_err(|_| "database unavailable")?;
    if n == 0 {
        return Err("conflict".into());
    }
    Ok(Json(data))
}

pub(super) fn validation(
    r: &Record,
    file: &str,
    target: &str,
    report: &Value,
    decision: Option<&Value>,
) -> Value {
    let first = &report["models"][0];
    let models: Vec<_> = report["models"]
        .as_array()
        .into_iter()
        .flatten()
        .map(paired::metrics)
        .collect();
    json!({"split":"validation","artifact":file,"target":target,"train":report["train"],"tuning":report["tuning"],
        "dataset_id":first["dataset_id"],"data_quality":first["data_quality"],"labels_revision":first["labels_revision"],"evaluation":decision,
        "profile_id":format!("{:x}",Sha256::digest(r.profile.to_string())),"models":models,
        "method":"chronological-80-20-v1"})
}

async fn history(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    identity(&a, &h, &key, Scope::View).await?;
    let rows =
        a.db.client
            .query(
                "SELECT revision,recorded_at,report FROM ariadne.experiments
        WHERE project_key=$1 ORDER BY id DESC LIMIT 50",
                &[&key],
            )
            .await
            .map_err(|_| "database unavailable")?;
    let runs: Vec<_> = rows
        .iter()
        .map(|r| {
            json!({"revision":r.get::<_,i64>(0),
        "at":r.get::<_,chrono::DateTime<chrono::Utc>>(1),"report":r.get::<_,Value>(2)})
        })
        .collect();
    Ok(Json(json!({"runs":runs})))
}

async fn compare(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Selection>,
) -> Api {
    identity(&a, &h, &key, Scope::Train).await?;
    let _permit = a
        .training
        .try_acquire()
        .map_err(|_| "training in progress")?;
    let r = a.db.get(&key).await?;
    if r.revision != input.revision {
        return Err("conflict".into());
    }
    let active_name = r.active.clone().ok_or("Activate a model first")?;
    let baseline = load(&r, r.artifact.as_ref())?.ok_or("Activate a model first")?;
    let pending = load(&r, r.candidate.as_ref())?.ok_or("Train a candidate first")?;
    let p = &r.profile;
    let history = a
        .source(p)
        .await?
        .history(
            &key,
            p["issue_type"].as_str().ok_or("Missing type")?,
            &project::fields(p),
        )
        .await?;
    let mut ds = project::dataset(p, history)?;
    // Reconstruct the current relevance snapshot, but keep the resolved labels for testing.
    let mut annotated = ds.clone();
    feedback::labels(&a.db, &key, p, &mut annotated).await?;
    labels::apply(&a, p, &mut annotated).await?;
    let snapshot = relevance::snapshot(&annotated);
    let labels = relevance::attach(&a, &mut annotated, &snapshot).await?;
    ds.relevance = annotated.relevance;
    let mut report = tokio::task::spawn_blocking(move || {
        paired::compare(ds, &baseline, &active_name, &pending, &input.model)
    })
    .await
    .map_err(|_| "Comparison unavailable")??;
    report["active"] = json!(r.artifact);
    report["artifact"] = json!(r.candidate);
    report["labels_revision"] = json!(labels);
    report["method"] = json!("later-distinct-v1");
    let inserted=a.db.client.execute("INSERT INTO ariadne.experiments(project_key,revision,report)
        SELECT project_key,revision,$3 FROM ariadne.projects WHERE project_key=$1 AND revision=$2 FOR UPDATE",
        &[&key,&r.revision,&report]).await.map_err(|_|"database unavailable")?;
    if inserted != 1 {
        return Err("conflict".into());
    }
    Ok(Json(report))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pool {
    revision: i64,
    source: String,
    source_revision: i64,
    mapping: std::collections::BTreeMap<String, String>,
    model: String,
    tuning: crate::ml::Tuning,
}

// A pooled run is deliberately non-deployable. No foreign examples, index or
// artifact are saved. The admin receives aggregate metrics only.
async fn pool(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Pool>,
) -> Api {
    identity(&a, &h, &key, Scope::System).await?;
    if key == input.source || input.mapping.is_empty() {
        return Err("Select another project and map at least one route".into());
    }
    identity(&a, &h, &input.source, Scope::System).await?;
    input.tuning.validate()?;
    let _permit = a
        .training
        .try_acquire()
        .map_err(|_| "training in progress")?;
    let target = a.db.get(&key).await?;
    let source = a.db.get(&input.source).await?;
    if input.revision != target.revision || input.source_revision != source.revision {
        return Err("conflict".into());
    }
    if target.profile["features"] != source.profile["features"] {
        return Err("Both projects must use the same ordered features".into());
    }
    let mut ds = relevance::dataset(&a, &key, &target.profile).await?;
    let snapshot = relevance::snapshot(&ds);
    relevance::attach(&a, &mut ds, &snapshot).await?;
    let extra = relevance::dataset(&a, &input.source, &source.profile).await?;
    for (from, to) in &input.mapping {
        if !extra.routes.contains_key(from) || !ds.routes.contains_key(to) {
            return Err("Unknown route mapping".into());
        }
    }
    let source_key = input.source.clone();
    let output = tokio::task::spawn_blocking(move || score_pool(ds, extra, &input, snapshot))
        .await
        .map_err(|_| "Comparison unavailable")??;
    if a.db.get(&key).await?.revision != target.revision
        || a.db.get(&source_key).await?.revision != source.revision
    {
        return Err("conflict".into());
    }
    Ok(Json(output))
}

fn score_pool(
    mut ds: crate::dataset::Dataset,
    extra: crate::dataset::Dataset,
    input: &Pool,
    snapshot: String,
) -> Result<Value, String> {
    let cutoff = ds
        .issues
        .iter()
        .filter(|i| i.split == "validation")
        .map(|i| i.created_at)
        .min()
        .ok_or("Missing validation")?;
    let mut seen: std::collections::BTreeSet<_> =
        ds.issues.iter().map(paired::fingerprint).collect();
    let mut added = Vec::new();
    let mut duplicates = 0;
    for mut issue in extra.issues {
        if issue.split != "train" || issue.created_at >= cutoff {
            continue;
        }
        let Some(to) = issue
            .route
            .as_ref()
            .and_then(|route| input.mapping.get(route))
        else {
            continue;
        };
        if !seen.insert(paired::fingerprint(&issue)) {
            duplicates += 1;
            continue;
        }
        issue.route = Some(to.clone());
        added.push(issue);
    }
    let count = added.len();
    if count == 0 {
        return Err("No distinct earlier mapped training examples".into());
    }
    let score = |data: &crate::dataset::Dataset| -> Result<Value, String> {
        let bundle = Bundle::train_with(data, false, false, input.tuning)?;
        let row = bundle.report["models"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["name"] == input.model)
            .ok_or("Unknown model")?;
        Ok(paired::metrics(row))
    };
    let baseline = score(&ds)?;
    ds.issues.extend(added);
    ds.issues.sort_by_key(|i| i.created_at);
    let pooled = score(&ds)?;
    Ok(
        json!({"dataset_id":snapshot,"added":count,"duplicates":duplicates,"baseline":baseline,"pooled":pooled}),
    )
}
