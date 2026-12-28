use super::*;
use crate::access::{Account, Grant};

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/access", get(list))
        .route("/api/access/users", post(save_user))
        .route("/api/access/tokens", post(issue_token))
        .route("/api/access/tokens/{id}/revoke", post(revoke))
        .route("/api/projects/{key}/classify", post(classify))
        .route("/api/projects/{key}/search", post(search))
        .route("/api/projects/{key}/stats", get(stats))
}

pub(super) async fn admin(a: &App, h: &HeaderMap) -> Result<(), Error> {
    request(h)?;
    let id = a.auth.current(h).await?;
    if id.user != "admin" {
        return Err("denied".into());
    }
    Ok(())
}
async fn list(State(a): State<Shared>, h: HeaderMap) -> Api {
    admin(&a, &h).await?;
    Ok(Json(a.auth.list().await?))
}
async fn save_user(State(a): State<Shared>, h: HeaderMap, Json(input): Json<Account>) -> Api {
    admin(&a, &h).await?;
    a.auth.save(input).await?;
    Ok(Json(json!({})))
}
async fn issue_token(
    State(a): State<Shared>,
    h: HeaderMap,
    Json(input): Json<Grant>,
) -> Result<Response, Error> {
    admin(&a, &h).await?;
    let token = a.auth.issue(input).await?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"token":token})),
    )
        .into_response())
}
async fn revoke(State(a): State<Shared>, Path(id): Path<String>, h: HeaderMap) -> Api {
    admin(&a, &h).await?;
    a.auth.revoke(&id).await?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    summary: String,
    #[serde(default)]
    description: String,
}
async fn predict(a: &App, key: &str, input: Text) -> Result<Value, Error> {
    if input.summary.trim().is_empty() {
        return Err("Summary required".into());
    }
    let profile = a.db.get(key).await?.profile;
    let ticket = crate::jira::Issue {
        key: format!("{key}-0"),
        issue_type: profile["issue_type"]
            .as_str()
            .ok_or("Missing type")?
            .to_owned(),
        created: chrono::Utc::now(),
        fields: json!({"summary":input.summary,"description":input.description,"labels":[]}),
    };
    Ok(predict_ticket(a, key, ticket).await?)
}
async fn classify(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Text>,
) -> Api {
    identity(&a, &h, &key, Scope::Classify).await?;
    let result = predict(&a, &key, input).await?;
    Ok(Json(
        json!({"decision":result["decision"],"reason":result["reason"],"route":result["route"],"outputs":result["outputs"]}),
    ))
}
async fn search(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Text>,
) -> Api {
    identity(&a, &h, &key, Scope::Search).await?;
    let result = predict(&a, &key, input).await?;
    Ok(Json(json!({"similar":result["similar"]})))
}
async fn stats(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    identity(&a, &h, &key, Scope::Stats).await?;
    let row =
        a.db.client
            .query_one(
                "SELECT count(*), count(result),
         count(*) FILTER(WHERE result->>'decision'='review'),
         count(*) FILTER(WHERE result->>'decision'='suggest'),
         (SELECT jsonb_object_agg(route,n) FROM
            (SELECT result->>'route' AS route,count(*) AS n FROM ariadne.imports
            WHERE project_key=$1 AND result->>'route' IS NOT NULL GROUP BY 1) totals),
         (SELECT jsonb_object_agg(status,n) FROM
            (SELECT status,count(*) AS n FROM ariadne.feedback WHERE project_key=$1 GROUP BY status) labels),
         (SELECT count(*) FROM ariadne.schedule_runs WHERE project_key=$1 AND status='failed')
         FROM ariadne.imports WHERE project_key=$1",
                &[&key],
            )
            .await
            .map_err(|_| "database unavailable")?;
    Ok(Json(json!({
        "total":row.get::<_,i64>(0),
        "completed":row.get::<_,i64>(1),
        "review":row.get::<_,i64>(2),
        "suggest":row.get::<_,i64>(3),
        "routes":row.get::<_,Option<Value>>(4).unwrap_or(json!({})),
        "feedback":row.get::<_,Option<Value>>(5).unwrap_or(json!({})),
        "failed_jobs":row.get::<_,i64>(6)
    })))
}
