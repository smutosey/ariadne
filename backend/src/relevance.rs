//! Explicit positive validation-to-training links. Never infer relevance from class equality.
use super::*;
use crate::dataset::{Dataset, validate_relevance};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const DB: &str = "database unavailable";
type Pairs = BTreeMap<String, Vec<String>>;

pub(super) fn router() -> Router<Shared> {
    Router::new().route("/api/projects/{key}/relevance", get(list).put(save_pairs))
}

pub(super) async fn history(
    a: &App,
    key: &str,
    p: &Value,
) -> Result<Vec<crate::jira::Issue>, Error> {
    Ok(a.source(p)
        .await?
        .history(
            key,
            p["issue_type"].as_str().ok_or("Missing type")?,
            &project::fields(p),
        )
        .await?)
}

pub(super) async fn dataset(a: &App, key: &str, p: &Value) -> Result<Dataset, Error> {
    let mut ds = project::dataset(p, history(a, key, p).await?)?;
    feedback::labels(&a.db, key, p, &mut ds).await?;
    labels::apply(a, p, &mut ds).await?;
    Ok(ds)
}

// A moving chronological split, changed text or accepted correction invalidates the set.
pub(super) fn snapshot(ds: &Dataset) -> String {
    let mut hash = Sha256::new();
    for i in &ds.issues {
        hash.update(
            json!([
                i.id,
                i.created_at,
                i.split,
                i.route,
                i.summary,
                i.description
            ])
            .to_string(),
        );
    }
    format!("{:x}", hash.finalize())
}
async fn stored(a: &App, key: &str, snapshot: &str) -> Result<(i64, bool, Pairs), Error> {
    let row =
        a.db.client
            .query_opt(
                "SELECT revision,snapshot,pairs FROM ariadne.relevance WHERE project_key=$1",
                &[&key],
            )
            .await
            .map_err(|_| DB)?;
    let Some(row) = row else {
        return Ok((0, false, Pairs::new()));
    };
    let revision = row.get(0);
    if row.get::<_, &str>(1) != snapshot {
        return Ok((revision, true, Pairs::new()));
    }
    let pairs = serde_json::from_value(row.get(2)).map_err(|_| "Invalid relevance labels")?;
    Ok((revision, false, pairs))
}
pub(super) async fn attach(a: &App, ds: &mut Dataset, snapshot: &str) -> Result<i64, Error> {
    let (revision, stale, pairs) = stored(a, &ds.project, snapshot).await?;
    validate_relevance(&ds.issues, &pairs)?;
    ds.relevance = pairs;
    Ok(if stale { 0 } else { revision })
}

async fn session(a: &App, h: &HeaderMap, key: &str) -> Result<Identity, Error> {
    if h.contains_key(header::AUTHORIZATION) {
        return Err("denied".into());
    }
    identity(a, h, key, Scope::Train).await
}
async fn list(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    session(&a, &h, &key).await?;
    let ds = dataset(&a, &key, &a.db.get(&key).await?.profile).await?;
    let snapshot = snapshot(&ds);
    let (revision, stale, pairs) = stored(&a, &key, &snapshot).await?;
    let issues:Vec<_>=ds.issues.iter().map(|i|json!({"key":i.id,"summary":i.summary,"split":i.split,"route":i.route,"created":i.created_at.timestamp_millis()})).collect();
    Ok(Json(
        json!({"revision":revision,"snapshot":snapshot,"stale":stale,"pairs":pairs,"issues":issues}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Labels {
    revision: i64,
    snapshot: String,
    pairs: Pairs,
}

async fn save_pairs(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Labels>,
) -> Api {
    let user = session(&a, &h, &key).await?;
    let r = a.db.get(&key).await?;
    let ds = dataset(&a, &key, &r.profile).await?;
    if input.snapshot != snapshot(&ds) {
        return Err("conflict".into());
    }
    validate_relevance(&ds.issues, &input.pairs).map_err(
        |_| "Expected unique earlier training examples of the same route for each validation issue",
    )?;
    let count = input.pairs.values().map(Vec::len).sum::<usize>() as i64;
    let updated=a.db.client.execute("WITH saved AS (
 INSERT INTO ariadne.relevance AS labels(project_key,revision,snapshot,pairs)
 SELECT project_key,1,$2,$3 FROM ariadne.projects WHERE project_key=$1 AND revision=$4
 AND ($5::bigint=0 OR EXISTS (SELECT 1 FROM ariadne.relevance WHERE project_key=$1))
 ON CONFLICT(project_key) DO UPDATE SET revision=labels.revision+1,snapshot=excluded.snapshot,pairs=excluded.pairs
 WHERE labels.revision=$5 RETURNING revision)
 INSERT INTO ariadne.events(project_key,category,action,actor,details)
 SELECT $1,'model','relevance.save',$6,jsonb_build_object('revision',revision,'pairs',$7::bigint) FROM saved",
 &[&key,&input.snapshot,&json!(input.pairs),&r.revision,&input.revision,&user.user,&count]).await.map_err(|_|DB)?;
    if updated == 0 {
        return Err("conflict".into());
    }
    Ok(Json(json!({"revision":input.revision+1})))
}
