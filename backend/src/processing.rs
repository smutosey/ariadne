//! Read-only shadow evaluation. Results stay bound to the mapping used for prediction.
use super::*;
use crate::jira::RouteEdit;
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashMap};

const DB: &str = "database unavailable";

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/projects/{key}/processing", get(report).put(configure))
        .route("/api/projects/{key}/processing/retry", post(retry))
        .route(
            "/api/projects/{key}/processing/priority",
            axum::routing::put(prioritize),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Priority {
    issue: String,
    attempt: i64,
    priority_revision: i64,
    priority: i32,
}

async fn prioritize(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Priority>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::System).await?;
    if !(0..=2).contains(&input.priority) {
        return Err("Expected priority from 0 to 2".into());
    }
    simulator::readable(&a, &key, &input.issue).await?;
    let changed=a.db.client.execute("WITH adjusted AS (
        UPDATE ariadne.imports SET priority=$4, priority_revision=priority_revision+1
        WHERE project_key=$1 AND issue_id=$2 AND attempt=$3 AND priority_revision=$5
          AND result IS NULL AND (lease_until IS NULL OR lease_until<=statement_timestamp())
        RETURNING project_key,issue_id,attempt,priority,priority_revision)
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'issue','import.priority',$6,jsonb_build_object(
            'issue',issue_id,'attempt',attempt,'priority',priority,'priority_revision',priority_revision)
        FROM adjusted",
        &[&key,&input.issue,&input.attempt,&input.priority,&input.priority_revision,&id.user])
        .await.map_err(|_|DB)?;
    if changed == 0 {
        return Err("conflict".into());
    }
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    enabled: bool,
}

async fn configure(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Setting>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::System).await?;
    let _guard = a.routing_lock.lock().await;
    a.db.client.execute("WITH setting AS (
        INSERT INTO ariadne.shadow_settings(project_key,enabled) VALUES($1,$2)
        ON CONFLICT(project_key) DO UPDATE SET enabled=excluded.enabled
        WHERE ariadne.shadow_settings.enabled IS DISTINCT FROM excluded.enabled
        RETURNING project_key,enabled)
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'settings','shadow',$3,jsonb_build_object('enabled',enabled) FROM setting",
        &[&key,&input.enabled,&id.user]).await.map_err(|_|DB)?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Retry {
    issue: String,
    attempt: i64,
}

async fn retry(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Retry>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::System).await?;
    simulator::readable(&a, &key, &input.issue).await?;
    a.db.retry_import(&key, &input.issue, input.attempt, &id.user)
        .await?;
    Ok(Json(json!({})))
}

fn route<'a>(catalog: &'a Value, fields: &Value) -> Option<&'a str> {
    let primary = catalog["routes"]
        .as_object()?
        .iter()
        .map(|(k, v)| (k.as_str(), v));
    let aliases = catalog["aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row["route"].as_str()?, &row["outputs"])));
    let mut matched = primary.chain(aliases).filter(|(_, mapping)| {
        mapping
            .as_object()
            .is_some_and(|m| !m.is_empty() && m.iter().all(|(k, v)| fields.get(k) == Some(v)))
    });
    let (name, _) = matched.next()?;
    matched.next().is_none().then_some(name)
}

struct Feedback {
    at: DateTime<Utc>,
    status: String,
    mapping: Value,
}

fn compare(
    item: &mut Value,
    catalog: &Value,
    edits: &[RouteEdit],
    feedback: &[Feedback],
    completed: Option<DateTime<Utc>>,
) {
    let mut history = vec![];
    let mut resolved = false;
    let mut confirmed = None;
    let version = item["source_version"].as_i64();
    for edit in edits {
        let status = if edit.resolved {
            "resolved"
        } else if resolved {
            "reopened"
        } else {
            "changed"
        };
        resolved = edit.resolved;
        let current = route(catalog, &edit.after);
        history.push((
            edit.at,
            json!({"at":edit.at,"source":"jira","status":status,"route":current,
            "previous":route(catalog,&edit.before),"version":edit.version}),
        ));
        // A pre-labelled input must never count as a successful prediction.
        confirmed = if resolved
            && version.is_some_and(|n| edit.version > n)
            && completed.is_some_and(|at| edit.at > at)
        {
            current.map(|r| (r, "resolved"))
        } else {
            None
        };
    }
    for f in feedback {
        let current = route(catalog, &f.mapping);
        history.push((
            f.at,
            json!({"at":f.at,"source":"feedback","status":f.status,
            "route":current,"version":null}),
        ));
        // The latest explicit approval overrides an inferred resolution.
        if f.status == "accepted" && completed.is_some_and(|at| f.at >= at) {
            confirmed = current.map(|r| (r, "feedback"));
        }
    }
    history.sort_by_key(|(at, _)| *at);
    item["history"] = Value::Array(history.into_iter().map(|(_, e)| e).collect());
    let comparison = confirmed.map(|(actual, _)| match item["route"].as_str() {
        None => "review",
        Some(predicted) if predicted == actual => "match",
        Some(_) => "mismatch",
    });
    item["actual"] = json!(confirmed.map(|c| c.0));
    item["source"] = json!(confirmed.map(|c| c.1));
    item["comparison"] = json!(comparison);
}

pub(super) struct Evidence {
    visible: std::collections::BTreeSet<String>,
    edits: HashMap<String, Vec<RouteEdit>>,
    proposals: HashMap<String, Vec<Feedback>>,
}

impl Evidence {
    pub(super) async fn load(a: &App, key: &str) -> Result<Self, Error> {
        let jira = a.source_key(key).await?;
        let (visible, changes) = tokio::try_join!(jira.visibility(key, false), jira.edits(key))?;
        let mut edits = HashMap::<String, Vec<RouteEdit>>::new();
        for edit in changes {
            edits.entry(edit.key.clone()).or_default().push(edit)
        }
        let db = &a.db.client;
        let mut proposals = HashMap::<String, Vec<Feedback>>::new();
        for row in db
            .query(
                "SELECT issue_id,COALESCE(reviewed_at,created_at),status,mapping
        FROM ariadne.feedback WHERE project_key=$1 ORDER BY id",
                &[&key],
            )
            .await
            .map_err(|_| DB)?
        {
            proposals.entry(row.get(0)).or_default().push(Feedback {
                at: row.get(1),
                status: row.get(2),
                mapping: row.get(3),
            });
        }
        Ok(Self {
            visible: visible.into_keys().collect(),
            edits,
            proposals,
        })
    }

    pub(super) fn visible(&self, issue: &str) -> bool {
        self.visible.contains(issue)
    }

    pub(super) fn compare(
        &self,
        issue: &str,
        item: &mut Value,
        catalog: Option<&Value>,
        completed: Option<DateTime<Utc>>,
    ) {
        compare(
            item,
            catalog.unwrap_or(&Value::Null),
            self.edits.get(issue).map_or(&[], Vec::as_slice),
            self.proposals.get(issue).map_or(&[], Vec::as_slice),
            completed,
        );
    }
}

async fn report(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    if h.contains_key(header::AUTHORIZATION) {
        return Err("denied".into());
    }
    let id = identity(&a, &h, &key, Scope::Inbox).await?;
    let evidence = Evidence::load(&a, &key).await?;
    let db = &a.db.client;
    let enabled: bool = db
        .query_one(
            "SELECT EXISTS(SELECT FROM ariadne.shadow_settings WHERE project_key=$1 AND enabled)",
            &[&key],
        )
        .await
        .map_err(|_| DB)?
        .get(0);
    let rows=db.query("SELECT issue_id,route_catalog,completed_at,jsonb_build_object(
        'issue',issue_id,'shadow',shadow,'attempt',attempt,'cycle_attempt',cycle_attempt,
        'priority',priority,'priority_revision',priority_revision,
        'received_at',received_at,'completed_at',completed_at,'retry_at',retry_at,
        'attempt_log',attempt_log,'last_error',last_error,'decision',result->'decision',
        'model',result->'model','artifact',result->'artifact','source_version',result->'source_version',
        'revision',result->'revision','reason',result->'reason','route',result->'route',
        'state',CASE WHEN result IS NOT NULL THEN 'completed' WHEN failed_at IS NOT NULL THEN 'failed'
          WHEN retry_at IS NOT NULL THEN 'retrying' WHEN lease_until>statement_timestamp() THEN 'running'
          ELSE 'pending' END)
        FROM ariadne.imports WHERE project_key=$1 ORDER BY received_at DESC,issue_id DESC",&[&key]).await.map_err(|_|DB)?;
    let mut items = Vec::new();
    let mut counts = BTreeMap::from([
        ("completed".to_string(), 0),
        ("pending".into(), 0),
        ("running".into(), 0),
        ("retrying".into(), 0),
        ("failed".into(), 0),
    ]);
    let (mut matched, mut compared, mut review) = (0, 0, 0);
    for row in rows {
        let issue: String = row.get(0);
        let mut item: Value = row.get(3);
        if !(evidence.visible(&issue)
            || id.user == "admin"
                && item["last_error"] == "access_denied"
                && item["decision"].is_null())
        {
            continue;
        }
        let catalog: Option<Value> = row.get(1);
        evidence.compare(&issue, &mut item, catalog.as_ref(), row.get(2));
        *counts
            .entry(item["state"].as_str().ok_or(DB)?.to_owned())
            .or_default() += 1;
        if item["shadow"] == true {
            match item["comparison"].as_str() {
                Some("match") => {
                    matched += 1;
                    compared += 1
                }
                Some("mismatch") => compared += 1,
                Some("review") => review += 1,
                _ => {}
            }
        }
        items.push(item);
    }
    Ok(Json(
        json!({"enabled":enabled,"counts":counts,"items":items,
        "metrics":{"confirmed":compared+review,"compared":compared,"matched":matched,"review":review}}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_catalog_and_confirmation_boundary() {
        let catalog = json!({"routes":{"network":{"area":"vpn"},"billing":{"area":"pay"}},
            "aliases":[{"route":"network","outputs":{"area":"access"}}]});
        let mut item = json!({"route":"network","source_version":1});
        let at = Utc::now();
        let mut edits = vec![RouteEdit {
            key: "STD-1".into(),
            at,
            version: 1,
            before: Value::Null,
            after: json!({"area":"vpn"}),
            resolved: true,
        }];
        let completion = Some(at - chrono::Duration::seconds(1));
        compare(&mut item, &catalog, &edits, &[], completion);
        assert!(item["comparison"].is_null());
        edits.push(RouteEdit {
            key: "STD-1".into(),
            at,
            version: 2,
            before: json!({"area":"vpn"}),
            after: json!({"area":"access","team":"other"}),
            resolved: true,
        });
        compare(&mut item, &catalog, &edits, &[], completion);
        assert_eq!(item["comparison"], "match");
        edits[1].resolved = false;
        compare(&mut item, &catalog, &edits, &[], completion);
        assert!(item["actual"].is_null());
        let mut feedback = vec![Feedback {
            at,
            status: "pending".into(),
            mapping: json!({"area":"pay"}),
        }];
        compare(&mut item, &catalog, &edits, &feedback, completion);
        assert!(item["actual"].is_null());
        feedback[0].status = "accepted".into();
        compare(&mut item, &catalog, &edits, &feedback, completion);
        assert_eq!(item["comparison"], "mismatch");
        item["route"] = Value::Null;
        compare(&mut item, &catalog, &edits, &feedback, completion);
        assert_eq!(item["comparison"], "review");
        compare(&mut item, &Value::Null, &edits, &feedback, completion);
        assert!(item["comparison"].is_null());
    }
}
