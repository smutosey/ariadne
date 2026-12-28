//! Admin review of historical training rows. The validation boundary stays fixed.
use super::*;
use crate::dataset::{Dataset, Issue};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const DB: &str = "database unavailable";
const LIMIT: usize = 40;

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route(
            "/api/projects/{key}/labels",
            get(list).post(save).put(configure),
        )
        .route("/api/projects/{key}/labels/analyze", post(analyze))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    semantic: Option<bool>,
    offset: Option<usize>,
    filter: Option<String>,
    q: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    snapshot: String,
    issue: Option<String>,
    issues: Option<Vec<String>>,
    action: String,
    route: Option<String>,
}

#[derive(Clone, Copy, serde::Serialize, Deserialize)]
struct Policy {
    lexical: f64,
    semantic: f64,
    auto_scan: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    snapshot: String,
    lexical: f64,
    semantic: f64,
    auto_scan: bool,
}
fn available(ds: &Dataset) -> bool {
    (std::env::var_os("ARIADNE_REVIEW_PYTHON").is_some()
        || std::env::var_os("ARIADNE_PYTHON").is_some())
        && ds.issues.len() <= label_scan::E5_MAX
}
async fn policy(a: &App, key: &str) -> Result<Policy, Error> {
    let row =
        a.db.client
            .query_one(
                "SELECT review_policy FROM ariadne.projects WHERE project_key=$1",
                &[&key],
            )
            .await
            .map_err(|_| DB)?;
    serde_json::from_value(row.get(0)).map_err(|_| DB.into())
}
async fn configure(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Settings>,
) -> Api {
    let v = load_view(&a, &key, &h).await?;
    if v.snapshot != input.snapshot {
        return Err("conflict".into());
    }
    if !(0.5..=1.).contains(&input.lexical) || !(0.5..=1.).contains(&input.semantic) {
        return Err("Use thresholds from 0.5 to 1".into());
    }
    if input.auto_scan && !available(&v.raw) {
        return Err("Local E5 review unavailable".into());
    }
    let settings = json!(Policy {
        lexical: input.lexical,
        semantic: input.semantic,
        auto_scan: input.auto_scan
    });
    let n=a.db.client.execute("WITH changed AS (
        UPDATE ariadne.projects SET revision=revision+1,review_policy=$3 WHERE project_key=$1 AND revision=$2
        RETURNING project_key,review_policy)
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'settings','label.policy','admin',review_policy FROM changed",
        &[&key,&v.record.revision,&settings]).await.map_err(|_|DB)?;
    if n != 1 {
        return Err("conflict".into());
    }
    Ok(Json(json!({"ok":true})))
}

type Findings = Arc<BTreeMap<String, label_scan::Finding>>;
// Cache the last semantic scan, never the ticket text. An admin paging through
// the same snapshot need not re-encode every row after each decision.
pub(super) type ScanCache = std::sync::Mutex<Option<(String, Findings)>>;
async fn findings(
    a: &App,
    ds: &Dataset,
    source: &str,
    policy: Policy,
    semantic: bool,
    training: bool,
) -> Result<Findings, Error> {
    let key = hash(json!([ds.project, source, policy.lexical, policy.semantic]).to_string());
    if semantic {
        if !available(ds) {
            return Err("Local E5 review unavailable".into());
        }
        if let Some((id, result)) = a.scans.lock().map_err(|_| "Scan unavailable")?.as_ref()
            && id == &key
        {
            return Ok(result.clone());
        }
    }
    let permit = if semantic && !training {
        Some(
            a.training
                .clone()
                .try_acquire_owned()
                .map_err(|_| "training in progress")?,
        )
    } else {
        None
    };
    let copy = ds.clone();
    let result = Arc::new(
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if semantic {
                label_scan::semantic_at(&copy, policy.lexical, policy.semantic)
            } else {
                Ok(label_scan::scan_at(&copy, policy.lexical))
            }
        })
        .await
        .map_err(|_| "Scan unavailable")??,
    );
    if semantic {
        *a.scans.lock().map_err(|_| "Scan unavailable")? = Some((key, result.clone()));
    }
    Ok(result)
}
pub(super) async fn prepare(
    a: &App,
    p: &Value,
    ds: &mut Dataset,
    source: &str,
) -> Result<(i64, Value), Error> {
    let state = Reviews::read(a, p, ds).await?;
    let policy = policy(a, &ds.project).await?;
    let hits = findings(a, ds, source, policy, policy.auto_scan, true).await?;
    let mut counts = BTreeMap::new();
    for (id, hit) in hits.iter() {
        if !state.decisions.contains_key(id) {
            *counts.entry(&hit.reason).or_insert(0usize) += 1;
        }
    }
    let report = json!({"version":state.version,"total":ds.issues.len(),"reviewed":state.decisions.len(),
        "quarantined":state.decisions.values().filter(|d|d.action=="quarantine").count(),
        "flagged":counts.values().sum::<usize>(),"counts":counts,"semantic":policy.auto_scan,
        "lexical_threshold":policy.lexical,"semantic_threshold":policy.semantic});
    project_checked(&state, ds)?;
    Ok((state.version, report))
}

struct Decision {
    action: String,
    route: Option<String>,
}
#[derive(Default)]
struct Reviews {
    version: i64,
    decisions: BTreeMap<String, Decision>,
}
fn hash(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data))
}
// Bind both sides of a correction to the field mapping that was actually reviewed.
fn fingerprint(p: &Value, i: &Issue, to: Option<&str>) -> String {
    let mapping = |id: &str| &p["routes"][id];
    hash(
        json!([
            i.id,
            i.created_at,
            i.summary,
            i.description,
            i.route,
            i.route.as_deref().map(mapping),
            to,
            to.map(mapping),
            p["features"],
            p["issue_type"]
        ])
        .to_string(),
    )
}

impl Reviews {
    async fn read(a: &App, p: &Value, ds: &Dataset) -> Result<Self, Error> {
        let rows =
            a.db.client
                .query(
                    "SELECT DISTINCT ON(issue_id) issue_id,version,action,route,fingerprint
             FROM ariadne.label_reviews WHERE project_key=$1 ORDER BY issue_id,version DESC",
                    &[&ds.project],
                )
                .await
                .map_err(|_| DB)?;
        let mut current = Self::default();
        if rows.is_empty() {
            return Ok(current);
        }
        let training: BTreeMap<_, _> = ds
            .issues
            .iter()
            .filter(|i| i.split == "train")
            .map(|i| (i.id.as_str(), i))
            .collect();
        for row in rows {
            current.version = current.version.max(row.get(1));
            let id: String = row.get(0);
            let d = Decision {
                action: row.get(2),
                route: row.get(3),
            };
            if d.action != "reset"
                && let Some(i) = training.get(id.as_str())
                && d.route.as_ref().is_none_or(|v| ds.routes.contains_key(v))
                && fingerprint(p, i, d.route.as_deref()) == row.get::<_, String>(4)
            {
                current.decisions.insert(id, d);
            }
        }
        Ok(current)
    }
    fn project(&self, ds: &mut Dataset) {
        ds.issues.retain_mut(|i| {
            if i.split == "train"
                && let Some(d) = self.decisions.get(&i.id)
            {
                if d.action == "quarantine" {
                    return false;
                }
                if let Some(route) = &d.route {
                    i.route = Some(route.clone())
                }
            }
            true
        });
    }
}
pub(super) async fn apply(a: &App, p: &Value, ds: &mut Dataset) -> Result<i64, Error> {
    let state = Reviews::read(a, p, ds).await?;
    project_checked(&state, ds)
}
fn project_checked(state: &Reviews, ds: &mut Dataset) -> Result<i64, Error> {
    state.project(ds);
    if ds
        .issues
        .iter()
        .filter(|i| i.split == "train")
        .filter_map(|i| i.route.as_ref())
        .collect::<BTreeSet<_>>()
        .len()
        < 2
    {
        return Err("Review decisions leave fewer than two training classes".into());
    }
    Ok(state.version)
}
struct View {
    record: Record,
    raw: Dataset,
    state: Reviews,
    snapshot: String,
    source: String,
}
async fn load_view(a: &App, key: &str, h: &HeaderMap) -> Result<View, Error> {
    access_api::admin(a, h).await?;
    let record = a.db.get(key).await?;
    let p = &record.profile;
    let mut raw = project::dataset(p, relevance::history(a, key, p).await?)?;
    feedback::labels(&a.db, key, p, &mut raw).await?;
    let source = relevance::snapshot(&raw);
    let state = Reviews::read(a, p, &raw).await?;
    let snapshot = hash(json!([key, source, record.revision, state.version]).to_string());
    Ok(View {
        record,
        raw,
        state,
        snapshot,
        source,
    })
}

// Compare the latest two distinct reviewed datasets only when the underlying
// history, validation rows, model, tuning and profile are identical.
async fn comparison(a: &App, v: &View, dataset_id: &str) -> Result<Value, Error> {
    let profile = hash(v.record.profile.to_string());
    let rows =
        a.db.client
            .query(
                "SELECT report->>'dataset_id',report->'tuning',score->'accuracy',score->'n'
         FROM ariadne.experiments CROSS JOIN LATERAL jsonb_array_elements(report->'models') score
         WHERE project_key=$1 AND report->>'source_id'=$2 AND report->>'profile_id'=$3
          AND report->>'split'='validation' AND score->>'name'='Char TF-IDF'
         ORDER BY id DESC LIMIT 50",
                &[&v.raw.project, &v.source, &profile],
            )
            .await
            .map_err(|_| DB)?;
    if let Some(latest) = rows.first()
        && latest.get::<_, String>(0) == dataset_id
    {
        let tuning: Value = latest.get(1);
        let n: Value = latest.get(3);
        for previous in rows.iter().skip(1) {
            if previous.get::<_, String>(0) != dataset_id
                && previous.get::<_, Value>(1) == tuning
                && previous.get::<_, Value>(3) == n
            {
                return Ok(
                    json!({"model":"Char TF-IDF","before":previous.get::<_,Value>(2),"after":latest.get::<_,Value>(2),"n":n}),
                );
            }
        }
    }
    Ok(Value::Null)
}

async fn list(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    axum::extract::Query(f): axum::extract::Query<Filter>,
) -> Api {
    let v = load_view(&a, &key, &h).await?;
    let filter = f.filter.as_deref().unwrap_or("flagged");
    if !matches!(filter, "flagged" | "all" | "reviewed" | "quarantine") {
        return Err("Invalid review filter".into());
    }
    let prefix = f.q.unwrap_or_default().trim().to_ascii_uppercase();
    let mut ds = v.raw.clone();
    v.state.project(&mut ds);
    let dataset_id = relevance::snapshot(&ds);
    let comparison = comparison(&a, &v, &dataset_id).await?;
    let available = available(&v.raw);
    let policy = policy(&a, &key).await?;
    let findings = findings(
        &a,
        &v.raw,
        &v.source,
        policy,
        f.semantic.unwrap_or(false),
        false,
    )
    .await?;
    let items: BTreeMap<_, _> = v.raw.issues.iter().map(|i| (&i.id, i)).collect();
    let decisions = &v.state.decisions;
    let effective = |i: &Issue| {
        decisions
            .get(&i.id)
            .and_then(|d| d.route.clone())
            .or_else(|| i.route.clone())
    };
    let mut flagged = 0;
    let mut quarantined = 0;
    let mut matched = 0usize;
    let mut rows = vec![];
    for i in &v.raw.issues {
        let d = decisions.get(&i.id);
        let finding = findings.get(&i.id);
        let pending = finding.is_some() && d.is_none();
        let held = d.is_some_and(|d| d.action == "quarantine");
        flagged += usize::from(pending);
        quarantined += usize::from(held);
        if !i.id.starts_with(&prefix)
            || !match filter {
                "flagged" => pending,
                "reviewed" => d.is_some(),
                "quarantine" => held,
                _ => true,
            }
        {
            continue;
        }
        matched += 1;
        if matched <= f.offset.unwrap_or_default() || rows.len() >= LIMIT {
            continue;
        }
        let peer=finding.and_then(|x|x.peer.as_ref()).and_then(|id|items.get(id)).map(|j|
            json!({"issue":j.id,"summary":j.summary,"description":j.description,"route":effective(j)}));
        rows.push(
            json!({"issue":i.id,"split":i.split,"summary":i.summary,"description":i.description,
            "original":i.route,"route":effective(i),"action":d.map(|d|&d.action),
            "reason":finding.map(|x|&x.reason),"peer":peer,"score":finding.and_then(|x|x.score)}),
        );
    }
    Ok(Json(
        json!({"qwen_available":catalog_llm::status().await=="ready","policy":policy,"semantic_available":available,"snapshot":v.snapshot,"dataset_id":dataset_id,"version":v.state.version,
        "total":items.len(),"flagged":flagged,"reviewed":decisions.len(),"quarantined":quarantined,
        "matched":matched,"limit":LIMIT,"rows":rows,"comparison":comparison}),
    ))
}

async fn save(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Input>,
) -> Api {
    let v = load_view(&a, &key, &h).await?;
    if v.snapshot != input.snapshot {
        return Err("conflict".into());
    }
    let ids = match (input.issue, input.issues) {
        (Some(id), None) => vec![id],
        (None, Some(ids)) if (1..=100).contains(&ids.len()) => ids,
        _ => return Err("Select 1 to 100 training issues".into()),
    };
    let unique = ids.iter().collect::<BTreeSet<_>>();
    if unique.len() != ids.len()
        || !matches!(
            input.action.as_str(),
            "approve" | "correct" | "quarantine" | "reset"
        )
        || (input.action == "correct") != input.route.is_some()
        || input
            .route
            .as_ref()
            .is_some_and(|id| !v.raw.routes.contains_key(id))
    {
        return Err("Invalid review action or route".into());
    }
    let mut updates = vec![];
    for i in v
        .raw
        .issues
        .iter()
        .filter(|i| i.split == "train" && unique.contains(&i.id))
    {
        if input.route.is_some() && input.route == i.route {
            return Err("Invalid review action or route".into());
        }
        updates.push(
            json!({"issue":i.id,"fp":fingerprint(&v.record.profile,i,input.route.as_deref())}),
        );
    }
    if updates.len() != ids.len() {
        return Err("Select a training issue".into());
    }
    // One project revision, one monotonically increasing review version per row.
    let count=a.db.client.execute(
        "WITH changed AS (
           UPDATE ariadne.projects SET revision=revision+1,candidate=NULL,evaluation=NULL
           WHERE project_key=$1 AND revision=$2 RETURNING project_key
         ), saved AS (
           INSERT INTO ariadne.label_reviews(project_key,version,issue_id,fingerprint,action,route)
           SELECT project_key,$3::bigint+pos,item->>'issue',item->>'fp',$5,$6
           FROM changed CROSS JOIN jsonb_array_elements($4::jsonb) WITH ORDINALITY AS changes(item,pos)
           RETURNING *
         ) INSERT INTO ariadne.events(project_key,category,action,actor,details)
           SELECT project_key,'model','label.'||action,'admin',
           jsonb_build_object('issue',issue_id,'version',version,'route',route) FROM saved",
         &[&key,&v.record.revision,&v.state.version,&json!(updates),&input.action,&input.route]).await.map_err(|_|DB)?;
    if count != ids.len() as u64 {
        return Err("conflict".into());
    }
    Ok(Json(json!({"ok":true})))
}

// Analyze only pairs reproduced from a current project snapshot. Never trust a
// client-supplied peer, route, prompt or issue body. No database writes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Analysis {
    snapshot: String,
    semantic: bool,
    issues: Vec<String>,
}

async fn analyze(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Analysis>,
) -> Api {
    access_api::admin(&a, &h).await?;
    if !(1..=LIMIT).contains(&input.issues.len())
        || input.issues.iter().collect::<BTreeSet<_>>().len() != input.issues.len()
    {
        return Err("Select 1 to 40 distinct issues".into());
    }
    let v = load_view(&a, &key, &h).await?;
    if input.snapshot != v.snapshot {
        return Err("conflict".into());
    }
    catalog_llm::require_ready().await?;
    let policy = policy(&a, &key).await?;
    let hits = findings(&a, &v.raw, &v.source, policy, input.semantic, false).await?;
    let rows: BTreeMap<_, _> = v.raw.issues.iter().map(|i| (i.id.as_str(), i)).collect();
    let mut pairs = Vec::new();
    for id in &input.issues {
        let peer = hits
            .get(id)
            .and_then(|f| f.peer.as_deref())
            .ok_or("Select issues with a matching example")?;
        let left = rows.get(id.as_str()).ok_or("Unknown review issue")?;
        let right = rows.get(peer).ok_or("Unknown review issue")?;
        pairs.push((*left, *right));
    }
    let _permit = a
        .training
        .try_acquire()
        .map_err(|_| "training in progress")?;
    let mut results = Vec::new();
    // Reciprocal findings use one inference with a canonical order.
    let mut seen = BTreeMap::new();
    for (issue, peer) in pairs {
        let (left, right) = if issue.id < peer.id {
            (issue, peer)
        } else {
            (peer, issue)
        };
        let answer = match seen.entry((&left.id, &right.id)) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(catalog_llm::pair_judge::compare(&left.text(), &right.text()).await?)
            }
        };
        let mut row = answer.clone();
        row["issue"] = json!(issue.id);
        row["peer"] = json!(peer.id);
        results.push(row);
    }
    // A simulator edit can change the source without bumping the project revision.
    if load_view(&a, &key, &h).await?.snapshot != v.snapshot {
        return Err("conflict".into());
    }
    Ok(Json(json!({"snapshot":v.snapshot,"results":results})))
}
