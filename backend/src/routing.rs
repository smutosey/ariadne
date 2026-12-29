//! Simulator-only routing. Persist a single immutable operation before contacting the fixture.
use super::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const DB: &str = "database unavailable";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    manual: bool,
    mode: String,
    fields: Vec<String>,
    transitions: BTreeMap<String, String>,
    publish: bool,
    fill_threshold: f64,
    transition_threshold: f64,
}

fn policy(v: Value) -> Result<Policy, String> {
    if v == json!({}) {
        return Ok(Policy {
            enabled: false,
            manual: false,
            mode: "semi".into(),
            fields: vec![],
            transitions: BTreeMap::new(),
            publish: false,
            fill_threshold: 0.8,
            transition_threshold: 0.95,
        });
    }
    serde_json::from_value(v).map_err(|_| "Invalid policy".into())
}
pub(super) async fn settings(a: &App, key: &str) -> Result<Value, String> {
    let p = a.db.get(key).await?.profile;
    if !a.source(&p).await?.local() {
        return Err("Simulator unavailable".into());
    }
    let metadata = a.jira.metadata().await?;
    let source = metadata
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["key"] == key)
        .ok_or("not found")?;
    let fields = p["class_fields"].as_array().unwrap();
    let routes = p["routes"].as_object().unwrap().keys().collect::<Vec<_>>();
    let can_dispatch = source["fields"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| fields.contains(&f["id"]));
    let row=a.db.client.query_one("SELECT g.enabled,coalesce(s.enabled,false),coalesce(r.revision,0),coalesce(r.policy,'{}')
 FROM ariadne.routing_global g LEFT JOIN ariadne.shadow_settings s ON s.project_key=$1
 LEFT JOIN ariadne.routing_settings r ON r.project_key=$1",&[&key]).await.map_err(|_|DB)?;
    Ok(
        json!({"policy":policy(row.get(3))?,"revision":row.get::<_,i64>(2),"global_enabled":row.get::<_,bool>(0),"shadow":row.get::<_,bool>(1),"fields":fields,"routes":routes,"can_dispatch":can_dispatch}),
    )
}
fn validate(p: &Policy, s: &Value) -> Result<(), Error> {
    let fields = s["fields"].as_array().unwrap();
    if !(matches!(p.mode.as_str(), "semi" | "auto" | "adaptive" | "recommend")
        && 0.0 <= p.fill_threshold
        && p.fill_threshold <= p.transition_threshold
        && p.transition_threshold <= 1.0)
        || p.fields.iter().collect::<BTreeSet<_>>().len() != p.fields.len()
        || p.fields.iter().any(|k| !fields.contains(&json!(k)))
        || (p.enabled && p.mode != "recommend" && p.fields.is_empty() && !p.publish)
        || (p.manual
            && (s["can_dispatch"] != true || fields.is_empty() || fields.len() != p.fields.len()))
        || (!p.transitions.is_empty()
            && (!matches!(p.mode.as_str(), "auto" | "adaptive")
                || s["can_dispatch"] != true
                || fields.len() != p.fields.len()
                || p.transitions.iter().any(|(k, v)| {
                    v != "dispatch" || !s["routes"].as_array().unwrap().contains(&json!(k))
                })))
    {
        return Err("Invalid routing policy".into());
    }
    Ok(())
}

async fn get_settings(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    access_api::admin(&a, &h).await?;
    let mut s = settings(&a, &key).await?;
    let visible = a.jira.visibility(&key, false).await?;
    let rows=a.db.client.query("SELECT issue_id,routing_outcome || jsonb_build_object('at',routed_at)
 FROM ariadne.imports WHERE project_key=$1 AND routed_at IS NOT NULL AND routing_outcome IS NOT NULL ORDER BY routed_at DESC LIMIT 100",&[&key]).await.map_err(|_|DB)?;
    s["recent"] = json!(
        rows.iter()
            .filter(|r| visible.contains_key(r.get::<_, &str>(0)))
            .map(|r| r.get::<_, Value>(1))
            .collect::<Vec<_>>()
    );
    Ok(Json(s))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdatePolicy {
    revision: i64,
    policy: Policy,
}
async fn save_policy(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<UpdatePolicy>,
) -> Api {
    access_api::admin(&a, &h).await?;
    let _guard = a.routing_lock.lock().await;
    let s = settings(&a, &key).await?;
    if s["revision"] != input.revision {
        return Err("conflict".into());
    }
    validate(&input.policy, &s)?;
    let changed=a.db.client.execute("WITH saved AS (
 INSERT INTO ariadne.routing_settings AS r(project_key,revision,policy)
 VALUES($1,1,$2) ON CONFLICT(project_key) DO UPDATE SET revision=r.revision+1, policy=excluded.policy
 WHERE r.revision=$3 RETURNING revision,policy)
 INSERT INTO ariadne.events(project_key,category,action,actor,details)
 SELECT $1,'settings','routing.policy','admin',policy || jsonb_build_object('revision',revision) FROM saved",
 &[&key,&json!(input.policy),&input.revision]).await.map_err(|_|DB)?;
    if changed != 1 {
        return Err("conflict".into());
    }
    drop(_guard);
    get_settings(State(a), Path(key), h).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    enabled: bool,
}
async fn global(State(a): State<Shared>, h: HeaderMap, Json(input): Json<Switch>) -> Api {
    access_api::admin(&a, &h).await?;
    let _guard = a.routing_lock.lock().await;
    a.db.client.execute("WITH toggled AS (UPDATE ariadne.routing_global SET enabled=$1,epoch=epoch+1 WHERE enabled<>$1 RETURNING enabled)
 INSERT INTO ariadne.events(project_key,category,action,actor,details)
 SELECT project_key,'settings','routing.global','admin',jsonb_build_object('enabled',enabled) FROM ariadne.projects CROSS JOIN toggled",&[&input.enabled]).await.map_err(|_|DB)?;
    Ok(Json(json!({})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    issue: String,
    policy: Policy,
}
async fn preview(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Preview>,
) -> Api {
    access_api::admin(&a, &h).await?;
    let s = settings(&a, &key).await?;
    validate(&input.policy, &s)?;
    let d = inspect(&a, &key, &input.issue).await?;
    let mut plan = plan(
        &input.issue,
        &d,
        &input.policy,
        s["global_enabled"] == true,
        s["shadow"] == true,
    );
    if plan["intent"].is_object() {
        plan["outcome"]["status"] = json!("planned");
    }
    Ok(Json(plan["outcome"].take()))
}

fn plan(issue: &str, d: &Value, p: &Policy, enabled: bool, shadow: bool) -> Value {
    let mut out = json!({"issue":issue,"status":"skipped","route":d["route"],"confidence":d["confidence"],"fields":[],"transition":null,"commented":false,"at":null});
    let adaptive = p.mode == "adaptive";
    let score = d["confidence"].as_f64().filter(|v| (0.0..=1.0).contains(v));
    let route = d["route"].as_str().unwrap_or_default();
    let reason = if shadow {
        "shadow"
    } else if !enabled || !p.enabled {
        "writes_disabled"
    } else if p.mode == "recommend" {
        "recommend_only"
    } else if d["source_version"] != 1 || d["source_unassigned"] != true {
        "protected_issue"
    } else if d["decision"] != "suggest"
        || route.is_empty()
        || p.fields.iter().any(|k| d["outputs"][k].is_null())
    {
        "manual_review"
    } else if d["classifier_stage"] == "qwen" || (adaptive && score.is_none()) {
        "confidence_unavailable"
    } else if adaptive && score < Some(p.fill_threshold) {
        "low_confidence"
    } else {
        let outputs: BTreeMap<_, _> = p.fields.iter().map(|k| (k, &d["outputs"][k])).collect();
        let transition = p
            .transitions
            .get(route)
            .filter(|_| p.mode == "auto" || (adaptive && score >= Some(p.transition_threshold)));
        let comment = d["comment_preview"]
            .as_str()
            .filter(|v| p.publish && !v.trim().is_empty() && v.len() <= 32767);
        if !outputs.is_empty() || comment.is_some() {
            let related: Vec<_> = d["similar"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v["id"].as_str())
                .filter(|_| comment.is_some())
                .collect();
            out["fields"] = json!(p.fields);
            out["commented"] = json!(comment.is_some());
            out["transition"] = json!(transition);
            out["status"] = json!("pending");
            out["reason"] = json!("ready");
            return json!({"outcome":out,"intent":{"action":"apply","version":1,"operation":random_id(),"key":issue,"outputs":outputs,"transition":transition,"comment":comment,"related":related}});
        }
        "no_action"
    };
    if matches!(
        reason,
        "manual_review" | "confidence_unavailable" | "low_confidence"
    ) {
        out["status"] = json!("review")
    }
    out["reason"] = json!(reason);
    json!({"outcome":out})
}

const STATE:&str="SELECT coalesce(r.policy,'{}'),coalesce(i.routing_epoch=g.epoch AND i.routing_revision=r.revision AND g.enabled,false),
 i.shadow OR coalesce(s.enabled,false),i.routing_intent,i.routing_outcome,
 (p.revision=(i.result->>'revision')::bigint OR (
   p.active IS NOT DISTINCT FROM i.result->>'model' AND p.artifact IS NOT DISTINCT FROM i.result->>'artifact'
   AND p.revision>(i.result->>'revision')::bigint AND p.revision-(i.result->>'revision')::bigint=
    (SELECT count(*) FROM ariadne.audit a WHERE a.project_key=p.project_key
      AND a.revision>(i.result->>'revision')::bigint AND a.revision<=p.revision AND a.action='trained')))
 FROM ariadne.imports i JOIN ariadne.projects p USING(project_key) CROSS JOIN ariadne.routing_global g
 LEFT JOIN ariadne.routing_settings r ON r.project_key=i.project_key
 LEFT JOIN ariadne.shadow_settings s ON s.project_key=i.project_key WHERE i.project_key=$1 AND issue_id=$2";

pub(super) async fn prepare(a: &App, key: &str, issue: &str, d: &Value) -> Result<Value, String> {
    let row =
        a.db.client
            .query_one(STATE, &[&key, &issue])
            .await
            .map_err(|_| DB)?;
    Ok(plan(issue, d, &policy(row.get(0))?, row.get(1), row.get(2)))
}
async fn deliver(a: &App, key: &str, issue: &str) -> Result<(), String> {
    let _guard = a.routing_lock.lock().await;
    let row =
        a.db.client
            .query_one(STATE, &[&key, &issue])
            .await
            .map_err(|_| DB)?;
    let Some(intent) = row.get::<_, Option<Value>>(3) else {
        return Ok(());
    };
    let mut out: Value = row.get(4);
    let allowed = row.get::<_, bool>(1) && !row.get::<_, bool>(2) && row.get::<_, bool>(5);
    // A crash after a successful POST must never cause a second comment.
    if !a.source_key(key).await?.local() {
        return Err("Simulator unavailable".into());
    }
    let receipt = match a.jira.receipt(key, issue).await? {
        Some(v) => Ok(v),
        None if !allowed => Err("stale_policy"),
        None => match a.jira.change_simulator(key, &intent).await {
            Ok(r) => Ok(r),
            Err(e) => a.jira.receipt(key, issue).await?.ok_or(if e == "conflict" {
                "conflict"
            } else {
                "uncertain"
            }),
        },
    };
    let (status, reason) = match receipt.and_then(|v| verify_receipt(issue, &intent, v)) {
        Ok(v) => {
            out["fields"] = v["applied"].clone();
            out["transition"] = v["transition"].clone();
            out["commented"] = v["commented"].clone();
            if out["commented"] == false && !intent["comment"].is_null() {
                (
                    if out["fields"] == json!([]) {
                        "skipped"
                    } else {
                        "applied"
                    },
                    "comment_suppressed",
                )
            } else {
                ("applied", "applied")
            }
        }
        Err(reason) => {
            out["fields"] = json!([]);
            out["transition"] = Value::Null;
            out["commented"] = json!(false);
            ("review", reason)
        }
    };
    out["status"] = json!(status);
    out["reason"] = json!(reason);
    a.db.client.execute("WITH done AS (UPDATE ariadne.imports SET routing_intent=NULL,routing_outcome=$3,routed_at=clock_timestamp()
 WHERE project_key=$1 AND issue_id=$2 AND routing_intent=$4 RETURNING routing_outcome)
 INSERT INTO ariadne.events(project_key,category,action,actor,details)
 SELECT $1,'issue','routing.result','system',routing_outcome FROM done",&[&key,&issue,&out,&intent]).await.map_err(|_|DB)?;
    Ok(())
}
// A response may describe a partial write. Consume the pending intent without
// replaying any side effects unless the fixture confirms the exact operation.
fn verify_receipt(issue: &str, intent: &Value, receipt: Value) -> Result<Value, &'static str> {
    if receipt["key"] != issue
        || intent["operation"].as_str().is_none_or(str::is_empty)
        || receipt["operation"] != intent["operation"]
    {
        return Err("conflict");
    }
    let fields = intent["outputs"].as_object().ok_or("uncertain")?;
    let applied = receipt["applied"].as_array().ok_or("uncertain")?;
    let commented = receipt["commented"].as_bool().ok_or("uncertain")?;
    // Suppressing a comment for visibility reasons is an allowed partial result.
    let version = if fields.is_empty() && !commented {
        1
    } else {
        2
    };
    if receipt["version"] != version
        || receipt.get("transition") != intent.get("transition")
        || (commented && !intent["comment"].is_string())
        || applied.len() != fields.len()
        || fields.keys().any(|key| !applied.iter().any(|v| v == key))
    {
        return Err("uncertain");
    }
    Ok(receipt)
}

#[test]
fn incomplete_receipts_are_reviewed_without_retrying_side_effects() {
    let intent = json!({"operation":"op","outputs":{"area":"access","service":"vpn"},
        "transition":"dispatch","comment":"Synthetic reference"});
    let complete = json!({"operation":"op","key":"LAB-1","version":2,
        "applied":["service","area"],"transition":"dispatch","commented":true});
    let check = |v| verify_receipt("LAB-1", &intent, v);
    assert!(check(complete.clone()).is_ok());
    for (field, value) in [
        ("key", json!("LAB-2")),
        ("operation", json!("other")),
        ("version", json!(1)),
        ("applied", json!(["area"])),
        ("applied", json!(["area", "area"])),
        ("transition", Value::Null),
        ("commented", json!("unknown")),
    ] {
        let mut partial = complete.clone();
        partial[field] = value;
        assert!(check(partial).is_err());
    }
    let mut suppressed = complete;
    suppressed["commented"] = json!(false);
    assert!(check(suppressed).is_ok());
}

pub(super) fn start(a: Shared) -> Router<Shared> {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if let Ok(rows)=a.db.client.query("SELECT project_key,issue_id FROM ariadne.imports WHERE routing_intent IS NOT NULL ORDER BY routed_at LIMIT 50",&[]).await{
 for row in rows{
 if deliver(&a,row.get(0),row.get(1)).await.is_err(){eprintln!("Routing reconciliation unavailable. Retrying.");break}
 }
 }
        }
    });
    Router::new()
        .route(
            "/api/projects/{key}/routing",
            get(get_settings).put(save_policy),
        )
        .route("/api/projects/{key}/routing/preview", post(preview))
        .route("/api/projects/{key}/desk/dispatch", post(dispatch))
        .route("/api/routing/global", axum::routing::put(global))
}

#[test]
fn adaptive_limits_and_approval() {
    let mut p=policy(json!({"enabled":true,"mode":"adaptive","fields":["area"],"transitions":{"vpn":"dispatch"},"publish":true,"fill_threshold":0.8,"transition_threshold":0.95})).unwrap();
    let mut d = json!({"source_version":1,"source_unassigned":true,"route":"vpn","outputs":{"area":"network","other":"never"},"decision":"suggest"});
    assert_eq!(
        plan("LAB-1", &d, &p, true, false)["outcome"]["reason"],
        "confidence_unavailable"
    );
    d["confidence"] = json!(0.79);
    assert!(plan("LAB-1", &d, &p, true, false)["intent"].is_null());
    d["confidence"] = json!(0.8);
    let v = plan("LAB-1", &d, &p, true, false);
    assert_eq!(v["intent"]["outputs"], json!({"area":"network"}));
    assert!(v["intent"]["transition"].is_null());
    assert!(v["intent"]["comment"].is_null());
    d["confidence"] = json!(0.95);
    assert_eq!(
        plan("LAB-1", &d, &p, true, false)["intent"]["transition"],
        "dispatch"
    );
    p.transitions.clear();
    assert!(plan("LAB-1", &d, &p, true, false)["intent"]["transition"].is_null());
    for (on, shadow) in [(true, true), (false, false)] {
        assert!(plan("LAB-1", &d, &p, on, shadow)["intent"].is_null())
    }
    d["source_version"] = json!(2);
    assert!(plan("LAB-1", &d, &p, true, false)["intent"].is_null());
}

pub(super) async fn validate_yaml(a: &App, key: &str, v: &Value) -> Result<(), Error> {
    let p: Policy = serde_json::from_value(v.clone()).map_err(|_| "Invalid policy")?;
    if p.mode == "recommend" && ((!p.manual && !p.fields.is_empty()) || p.publish) {
        return Err("Invalid policy".into());
    }
    validate(&p, &settings(a, key).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dispatch {
    issue: String,
    route: String,
    revision: i64,
    policy_revision: i64,
    version: i64,
}

fn dispatch_allowed(s: &Value) -> Result<(), Error> {
    let p = policy(s["policy"].clone())?;
    if !p.manual || s["global_enabled"] != true || s["shadow"] != false {
        return Err("denied".into());
    }
    validate(&p, s)
}

// The fixture owns the issue version and rejects a second operation. Never
// replay a manual POST after an ambiguous response. Re-read its receipt.
async fn apply_manual(a: &App, key: &str, issue: &str, intent: &Value) -> Result<Value, String> {
    let receipt = match a.jira.change_simulator(key, intent).await {
        Ok(v) => v,
        Err(e) => a.jira.receipt(key, issue).await?.ok_or(e)?,
    };
    let receipt = verify_receipt(issue, intent, receipt).map_err(|_| "conflict")?;
    let snapshot = a.jira.simulator(key).await?;
    let row = snapshot["issues"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["key"] == issue))
        .ok_or("conflict")?;
    if row["readable"] != true
        || row["version"] != receipt["version"]
        || row["outputs"] != intent["outputs"]
        || row["automation"]["operation"] != intent["operation"]
        || row["automation"]["transition"] != "dispatch"
    {
        return Err("conflict".into());
    }
    Ok(receipt)
}

async fn dispatch(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Dispatch>,
) -> Api {
    if h.contains_key(header::AUTHORIZATION) {
        return Err("denied".into());
    }
    let id = identity(&a, &h, &key, Scope::Check).await?;
    let _guard = a.routing_lock.lock().await;
    let issue = &input.issue;
    if input.version != 1 || !crate::jira::scoped(&key, issue) {
        return Err("conflict".into());
    }
    let record = a.db.get(&key).await?;
    let s = settings(&a, &key).await?;
    if record.revision != input.revision || s["revision"] != input.policy_revision {
        return Err("conflict".into());
    }
    dispatch_allowed(&s)?;
    let outputs = &record.profile["routes"][&input.route];
    if !outputs.is_object()
        || s["fields"].as_array().is_none_or(|fields| {
            fields
                .iter()
                .any(|f| f.as_str().is_none_or(|n| outputs[n].is_null()))
        })
    {
        return Err("Unknown route".into());
    }
    simulator::readable(&a, &key, issue).await?;
    let (ticket, version) = a
        .jira
        .versioned_issue(&key, issue, &project::fields(&record.profile))
        .await?;
    if version != Some(input.version) || record.profile["issue_type"] != ticket.issue_type {
        return Err("conflict".into());
    }
    let snapshot = a.jira.simulator(&key).await?;
    let item = snapshot["issues"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["key"] == *issue))
        .ok_or("not found")?;
    if item["readable"] != true
        || item["resolved"] != false
        || item["version"] != input.version
        || !item["outputs"].is_null()
        || !item["automation"].is_null()
    {
        return Err("conflict".into());
    }
    let operation = random_id();
    let intent = json!({"action":"apply","version":1,"operation":operation,"key":issue,
        "outputs":outputs,"transition":"dispatch","comment":null,"related":[]});
    let details = json!({"issue":issue,"route":input.route,"operation":operation,
        "revision":input.revision,"policy_revision":input.policy_revision,"version":input.version});
    // Recheck the revisions immediately before recording the attempt. Automatic
    // delivery, policy changes and manual submissions share the routing lock.
    let inserted =
        a.db.client
            .execute(
                "INSERT INTO ariadne.events(project_key,category,action,actor,details)
         SELECT i.project_key,'issue','desk.dispatch.requested',$3,$4
         FROM ariadne.imports i JOIN ariadne.projects p USING(project_key)
         JOIN ariadne.routing_settings r USING(project_key)
         WHERE i.project_key=$1 AND i.issue_id=$2 AND p.revision=$5 AND r.revision=$6
           AND i.completed_at IS NOT NULL AND i.result IS NOT NULL AND NOT i.shadow AND NOT i.desk_deferred
           AND i.routing_intent IS NULL AND i.routing_outcome->>'status' IN ('skipped','review')
           AND i.result->>'source_version'='1'",
                &[
                    &key,
                    issue,
                    &id.user,
                    &details,
                    &input.revision,
                    &input.policy_revision,
                ],
            )
            .await
            .map_err(|_| DB)?;
    if inserted != 1 {
        return Err("conflict".into());
    }
    let receipt = match apply_manual(&a, &key, issue, &intent).await {
        Ok(r) => r,
        Err(e) => {
            a.db.client
                .execute(
                    "INSERT INTO ariadne.events(project_key,category,action,actor,details)
                VALUES ($1,'issue','desk.dispatch.unconfirmed',$2,$3)",
                    &[&key, &id.user, &details],
                )
                .await
                .map_err(|_| DB)?;
            return Err(e.into());
        }
    };
    let out = json!({"issue":issue,"route":input.route,"status":"applied","reason":"manual_dispatch",
        "fields":receipt["applied"],"transition":"dispatch","commented":false,"manual":true,
        "confidence":null,"version":receipt["version"],"operation":operation});
    let updated=a.db.client.execute("WITH done AS (
         UPDATE ariadne.imports SET desk_deferred=false,routing_outcome=$3,routed_at=clock_timestamp()
         WHERE project_key=$1 AND issue_id=$2 AND routing_intent IS NULL
         RETURNING routing_outcome)
         INSERT INTO ariadne.events(project_key,category,action,actor,details)
         SELECT $1,'issue','desk.dispatch',$4,routing_outcome FROM done",
         &[&key,issue,&out,&id.user]).await.map_err(|_|DB)?;
    if updated != 1 {
        return Err("conflict".into());
    }
    Ok(Json(out))
}

#[test]
fn manual_dispatch_requires_separate_consent_and_complete_mapping() {
    let mut s = json!({"global_enabled":true,"shadow":false,"can_dispatch":true,"fields":["a","b"],
      "policy":{"enabled":false,"mode":"semi","fields":["a","b"],"transitions":{},"publish":false,"fill_threshold":0.8,"transition_threshold":0.95}});
    assert!(dispatch_allowed(&s).is_err());
    s["policy"]["manual"] = json!(true);
    assert!(dispatch_allowed(&s).is_ok());
    for (flag, value) in [
        ("global_enabled", false),
        ("shadow", true),
        ("can_dispatch", false),
    ] {
        let mut blocked = s.clone();
        blocked[flag] = json!(value);
        assert!(dispatch_allowed(&blocked).is_err());
    }
    s["policy"]["fields"] = json!(["a"]);
    assert!(dispatch_allowed(&s).is_err());
}

#[test]
fn hybrid_catalog_suggestions_require_human_confirmation_in_every_write_mode() {
    let mut p = policy(json!({})).unwrap();
    p.enabled = true;
    p.fields.push("area".into());
    let mut d = json!({"source_version":1,"source_unassigned":true,
        "decision":"suggest","route":"net","outputs":{"area":"vpn"},"confidence":null,
        "classifier_stage":"qwen"});
    for mode in ["auto", "semi", "adaptive"] {
        p.mode = mode.into();
        let action = plan("OPS-1", &d, &p, true, false);
        assert!(action.get("intent").is_none());
        assert_eq!(action["outcome"]["status"], "review");
    }
    d["classifier_stage"] = json!("word");
    d["confidence"] = json!(0.95);
    assert!(plan("OPS-1", &d, &p, true, false).get("intent").is_some());
}
