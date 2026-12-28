//! Shared operator queue. Keep ticket text in the source, never in the audit log.
use super::*;
use std::collections::HashMap;

const DB: &str = "database unavailable";

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/projects/{key}/desk", get(list))
        .route("/api/projects/{key}/desk/defer", post(defer))
}

async fn operator(a: &App, key: &str, h: &HeaderMap) -> Result<Identity, Error> {
    if h.contains_key(header::AUTHORIZATION) {
        return Err("denied".into());
    }
    let id = identity(a, h, key, Scope::Check).await?;
    if !a.source_key(key).await?.local() {
        return Err("denied".into());
    }
    Ok(id)
}

fn blockers(s: &Value) -> Vec<&'static str> {
    let mut reasons = Vec::new();
    if s["shadow"] == true {
        reasons.push("shadow");
    }
    let manual = s["policy"]["manual"] == true;
    if !manual {
        reasons.push("manual_disabled");
    }
    if s["global_enabled"] != true {
        reasons.push("writes_disabled");
    }
    if s["can_dispatch"] != true
        || (manual
            && s["fields"].as_array().is_none_or(|fields| {
                fields.is_empty()
                    || fields.iter().any(|f| {
                        s["policy"]["fields"]
                            .as_array()
                            .is_none_or(|v| !v.contains(f))
                    })
            }))
    {
        reasons.push("incomplete");
    }
    reasons
}

#[test]
fn report_all_dispatch_restrictions() {
    let mut s =
        json!({"can_dispatch":true,"global_enabled":false,"fields":["components"],"policy":{}});
    assert_eq!(blockers(&s), ["manual_disabled", "writes_disabled"]);
    s["policy"] = json!({"manual":true,"fields":["components"]});
    s["global_enabled"] = json!(true);
    assert!(blockers(&s).is_empty());
    s["shadow"] = json!(true);
    s["policy"]["fields"] = json!([]);
    assert_eq!(blockers(&s), ["shadow", "incomplete"]);
}

async fn list(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    operator(&a, &key, &h).await?;
    let record = a.db.get(&key).await?;
    let kind = record.profile["issue_type"]
        .as_str()
        .ok_or("Missing type")?;
    let (incoming, s, snapshot, metadata) = tokio::try_join!(
        a.jira.incoming(&key, kind, &[]),
        routing::settings(&a, &key),
        a.jira.simulator(&key),
        a.jira.metadata()
    )?;
    let fields = metadata
        .as_array()
        .and_then(|projects| projects.iter().find(|p| p["key"] == key))
        .and_then(|p| p["fields"].as_array())
        .ok_or("Invalid simulator metadata")?
        .iter()
        .filter_map(|f| Some((f["id"].as_str()?, &f["name"])))
        .collect::<HashMap<_, _>>();
    let issues = snapshot["issues"]
        .as_array()
        .ok_or("Invalid simulator response")?
        .iter()
        .filter(|item| item["readable"] == true && item["resolved"] == false)
        .filter_map(|item| Some((item["key"].as_str()?, item)))
        .collect::<HashMap<_, _>>();
    // Built-in, immutable examples also appear in Processing. They have no simulator version.
    let samples = incoming
        .into_iter()
        .filter(|i| !issues.contains_key(i.key.as_str()))
        .map(|i| (i.key, i.fields))
        .collect::<HashMap<_, _>>();
    let rows=a.db.client.query(
        "SELECT issue_id,result,routing_outcome,desk_deferred,shadow,routing_intent IS NOT NULL,failed_at IS NOT NULL
         FROM ariadne.imports WHERE project_key=$1 ORDER BY priority DESC,received_at DESC,issue_id",&[&key]
    ).await.map_err(|_|DB)?;
    let mut items = Vec::new();
    for row in rows {
        let id: &str = row.get(0);
        let result = row.get::<_, Option<Value>>(1).unwrap_or_default();
        let Some(item) = issues.get(id) else {
            if let Some(fields) = samples.get(id) {
                items.push(json!({"issue":id,"summary":fields["summary"],"version":0,
                    "route":result["route"],"decision":result["decision"],"status":"locked","manual":false}));
            }
            continue;
        };
        let outcome = row.get::<_, Option<Value>>(2).unwrap_or_default();
        let status = if item["automation"]["transition"] == "dispatch"
            && outcome["status"] == "applied"
            && outcome["transition"] == "dispatch"
            && (outcome["manual"] != true
                || item["automation"]["operation"] == outcome["operation"])
        {
            "dispatched"
        } else if row.get::<_, bool>(6) {
            "locked"
        } else if result.is_null() || row.get::<_, bool>(5) {
            "processing"
        } else if row.get::<_, bool>(4)
            || item["version"] != 1
            || result["source_version"] != 1
            || !item["automation"].is_null()
            || !item["outputs"].is_null()
            || !matches!(outcome["status"].as_str(), Some("review" | "skipped"))
        {
            "locked"
        } else if row.get::<_, bool>(3) {
            "deferred"
        } else {
            "open"
        };
        let route = if status == "dispatched" {
            &outcome["route"]
        } else {
            &result["route"]
        };
        items.push(json!({"issue":id,"summary":item["summary"],"version":item["version"],
            "route":route,"decision":result["decision"],"status":status,"manual":outcome["manual"]==true}));
    }
    let reasons = blockers(&s);
    Ok(Json(
        json!({"items":items,"fields":fields,"revision":record.revision,"policy_revision":s["revision"],"blocked":reasons.first(),"blockers":reasons}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Defer {
    issue: String,
    version: i64,
    deferred: bool,
}

async fn defer(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Defer>,
) -> Api {
    let id = operator(&a, &key, &h).await?;
    let _guard = a.routing_lock.lock().await;
    if input.version != 1 || !crate::jira::scoped(&key, &input.issue) {
        return Err("conflict".into());
    }
    let snapshot = a.jira.simulator(&key).await?;
    if !snapshot["issues"].as_array().is_some_and(|issues| {
        issues.iter().any(|i| {
            i["key"] == input.issue
                && i["readable"] == true
                && i["resolved"] == false
                && i["version"] == input.version
                && i["automation"].is_null()
                && i["outputs"].is_null()
        })
    }) {
        return Err("conflict".into());
    }
    let changed=a.db.client.execute("WITH changed AS (
        UPDATE ariadne.imports SET desk_deferred=$3
        WHERE project_key=$1 AND issue_id=$2 AND desk_deferred<>$3 AND NOT shadow
        AND result->>'source_version'='1' AND routing_intent IS NULL AND routing_outcome->>'status' IN ('review','skipped')
        RETURNING project_key,issue_id)
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'issue',CASE WHEN $3 THEN 'desk.defer' ELSE 'desk.resume' END,$4,jsonb_build_object('issue',issue_id)
        FROM changed",&[&key,&input.issue,&input.deferred,&id.user]).await.map_err(|_|DB)?;
    if changed != 1 {
        return Err("conflict".into());
    }
    Ok(Json(json!({"deferred":input.deferred})))
}
