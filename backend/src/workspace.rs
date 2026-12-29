use crate::{
    access::{Access, Identity, Scope, random_id},
    artifact,
    catalog_llm::{
        self, Catalog, NAME,
        lora::{self, LORA},
    },
    hybrid,
    jira::Jira,
    ml::Bundle,
    project, replay,
    workstore::{self, Record, Store},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tower_http::services::{ServeDir, ServeFile};

#[path = "access_api.rs"]
mod access_api;
#[path = "activation.rs"]
mod activation;
#[path = "analytics.rs"]
mod analytics;
#[path = "audit.rs"]
mod audit;
#[path = "cache.rs"]
mod cache;
#[path = "connections.rs"]
pub(crate) mod connections;
#[path = "experiments.rs"]
mod experiments;
#[path = "feedback.rs"]
mod feedback;
#[path = "impact.rs"]
mod impact;
#[path = "intake.rs"]
mod intake;
#[path = "oidc.rs"]
mod oidc;
use crate::label_scan;
#[path = "desk.rs"]
mod desk;
#[path = "labels.rs"]
mod labels;
#[path = "processing.rs"]
mod processing;
#[path = "relevance.rs"]
mod relevance;
#[path = "routing.rs"]
mod routing;
#[path = "schedule.rs"]
mod schedule;
#[path = "search_index.rs"]
mod search_index;
#[path = "setup.rs"]
mod setup;
#[path = "simulator.rs"]
mod simulator;
use search_index::refresh_index;

struct App {
    db: Store,
    cache: cache::Cache,
    scans: labels::ScanCache,
    jira: Jira,
    auth: Access,
    oidc: Option<oidc::Provider>,
    fixture: bool,
    connections: tokio::sync::Mutex<()>,
    routing_lock: tokio::sync::Mutex<()>,
    index_lock: tokio::sync::Mutex<()>,
    training: Arc<tokio::sync::Semaphore>,
}
type Shared = Arc<App>;
struct Error(String);
impl From<String> for Error {
    fn from(s: String) -> Self {
        Self(s)
    }
}
impl From<&str> for Error {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let code = match self.0.as_str() {
            "authentication required" => StatusCode::UNAUTHORIZED,
            "Jira HTTP 404" => StatusCode::NOT_FOUND,
            "Simulator unavailable" => StatusCode::SERVICE_UNAVAILABLE,
            "Jira HTTP 403" | "denied" => StatusCode::FORBIDDEN,
            "conflict" => StatusCode::CONFLICT,
            "not found" => StatusCode::NOT_FOUND,
            "too many attempts" | "training in progress" => StatusCode::TOO_MANY_REQUESTS,
            "database unavailable"
            | "Local Qwen server unavailable"
            | lora::UNAVAILABLE
            | "Qwen disabled for this installation" => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::BAD_REQUEST,
        };
        (code, Json(json!({"error":self.0}))).into_response()
    }
}
type Api = Result<Json<Value>, Error>;
fn request(headers: &HeaderMap) -> Result<(), Error> {
    if headers.get("x-ariadne").is_none_or(|v| v != "1") {
        return Err("denied".into());
    }
    Ok(())
}
async fn identity(app: &App, h: &HeaderMap, key: &str, scope: Scope) -> Result<Identity, Error> {
    if !h.contains_key(header::AUTHORIZATION) {
        request(h)?;
    }
    Ok(app.auth.authorize(h, key, scope).await?)
}
#[derive(Deserialize)]
struct Credentials {
    user: String,
    password: String,
}
async fn login(
    State(a): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Credentials>,
) -> Result<Response, Error> {
    request(&headers)?;
    let (id, token) = a.auth.login(&input.user, &input.password).await?;
    Ok((
        [(
            header::SET_COOKIE,
            format!("ariadne={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=28800"),
        )],
        Json(id.public()),
    )
        .into_response())
}
async fn session(State(a): State<Shared>, headers: HeaderMap) -> Api {
    Ok(Json(a.auth.current(&headers).await?.public()))
}
async fn logout(State(a): State<Shared>, headers: HeaderMap) -> Result<Response, Error> {
    request(&headers)?;
    a.auth.logout(&headers);
    Ok((
        [(
            header::SET_COOKIE,
            "ariadne=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0",
        )],
        Json(json!({})),
    )
        .into_response())
}
fn path(id: &str) -> Result<PathBuf, String> {
    if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid model ID".into());
    }
    Ok(PathBuf::from("models").join(format!("{id}.json")))
}
fn load(r: &Record, id: Option<&String>) -> Result<Option<Bundle>, String> {
    let Some(id) = id else {
        return Ok(None);
    };
    let b = artifact::load(&path(id)?)?;
    if b.report["project"] != r.profile["project"] {
        return Err("Model scope mismatch".into());
    }
    Ok(Some(b))
}
async fn view(a: &App, key: &str) -> Api {
    let r = a.db.get(key).await?;
    let yaml = serde_yaml_ng::to_string(&r.profile).map_err(|_| "Invalid stored profile")?;
    let models = load(&r, r.candidate.as_ref().or(r.artifact.as_ref()))?
        .map(|b| b.report["models"].clone())
        .unwrap_or(json!([]));
    let active_report = if r.candidate.is_some() {
        load(&r, r.artifact.as_ref())?.and_then(|b| {
            b.report["models"]
                .as_array()?
                .iter()
                .find(|row| row["name"] == json!(r.active))
                .cloned()
        })
    } else {
        None
    };
    let (simulator, connection_name) = if let Some(id) = r.profile["connection"].as_str() {
        let row=a.db.client.query_opt("SELECT config->>'name',config->>'credential'='fixture' FROM ariadne.jira_connections WHERE id=$1",&[&id]).await.map_err(|_|"database unavailable")?.ok_or("Connection not found")?;
        (row.get::<_, bool>(1), row.get::<_, String>(0))
    } else {
        (true, "Jira simulator".into())
    };
    // The second fixture issue has no routing label, so it exercises the selected classifier.
    let (sample, model_sample) = if simulator {
        (format!("{key}-101"), format!("{key}-102"))
    } else {
        (String::new(), String::new())
    };
    Ok(Json(
        json!({"simulator":simulator,"connection_name":connection_name,"profile":r.profile,"revision":r.revision,"activation":r.activation,"evaluation":r.evaluation,"yaml":yaml,"model":r.active,
        "trained":r.artifact.is_some()||r.candidate.is_some(),"candidate":r.candidate.is_some(),"previous":r.previous_model,"models":models,"active_report":active_report,"sample":sample,"model_sample":model_sample,"qwen":catalog_llm::status().await,"hybrid_name":hybrid::NAME,"qwen_name":NAME,"lora_name":LORA,"lora":lora::status(key).await}),
    ))
}
async fn get_project(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    identity(&a, &h, &key, Scope::View).await?;
    view(&a, &key).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    revision: i64,
    profile: Option<Value>,
    yaml: Option<String>,
}
async fn save(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Update>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::Configure).await?;
    let p = match (input.profile, input.yaml) {
        (Some(p), None) => p,
        (None, Some(text)) => {
            let mut profiles = replay::workspace_profiles(&format!(
                "schema_version: 1\nprofiles:\n  - {}",
                text.trim().replace('\n', "\n    ")
            ))?;
            if profiles.len() != 1 {
                return Err("Expected one profile".into());
            }
            profiles.remove(0)
        }
        _ => return Err("Expected a single profile or YAML document".into()),
    };
    let p = project::validated(&key, p)?;
    if p["connection"] != a.db.get(&key).await?.profile["connection"] {
        return Err("The project connection cannot be changed".into());
    }
    setup::validate(&a, &p).await?;
    let _guard = a.routing_lock.lock().await;
    a.db.save(&key, input.revision, &p, &id.user).await?;
    view(&a, &key).await
}
#[derive(Deserialize)]
struct Revision {
    revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Training {
    qwen_per_route: Option<u8>,
    qwen_neighbors: Option<u8>,
    tuning: Option<crate::ml::Tuning>,
    revision: i64,
    include_qwen: Option<bool>,
    hybrid_threshold: Option<f64>,
    include_lora: Option<bool>,
}
async fn train(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Training>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::Train).await?;
    train_candidate(&a, &key, input, &id.user, id.role == "admin").await?;
    view(&a, &key).await
}

async fn train_candidate(
    a: &App,
    key: &str,
    input: Training,
    user: &str,
    allow_activation: bool,
) -> Result<(), Error> {
    let revision = input.revision;
    let include_qwen = input.include_qwen.unwrap_or_else(catalog_llm::enabled);
    let include_lora = input.include_lora.unwrap_or(false);
    let tuning = input.tuning.unwrap_or_default();
    tuning.validate()?;
    let custom_examples = input.qwen_per_route.is_some() || input.qwen_neighbors.is_some();
    let threshold = input.hybrid_threshold;
    if let Some(value) = threshold
        && (!include_qwen || include_lora || !hybrid::valid(value))
    {
        return Err(
            "Hybrid requires base Qwen without LoRA and a threshold above 0 up to 1".into(),
        );
    }
    let allow_discovery = allow_activation && input.tuning.is_none() && !custom_examples;
    let allow_activation = allow_discovery && threshold.is_none();
    if let Some(k) = input.qwen_neighbors
        && (!include_qwen
            || include_lora
            || input.qwen_per_route.is_some()
            || !(1..=8).contains(&k))
    {
        return Err(
            "Retrieval requires base Qwen, 1 to 8 neighbors and no per-route limit or LoRA".into(),
        );
    }
    if let Some(cap) = input.qwen_per_route
        && (!include_qwen || include_lora || !(1..=8).contains(&cap))
    {
        return Err("A limit requires base Qwen without LoRA and 1 to 8 examples per route".into());
    }
    if include_lora && !include_qwen {
        return Err("Include Qwen to evaluate LoRA".into());
    }
    let _permit = a
        .training
        .try_acquire()
        .map_err(|_| "training in progress")?;
    let mut r = a.db.get(key).await?;
    if revision != r.revision {
        return Err("conflict".into());
    }
    audit::training(&a.db, key, revision, user).await?;
    let history = relevance::history(a, key, &r.profile).await?;
    let additions = if allow_discovery {
        setup::discover(a, &mut r.profile, &history).await?
    } else {
        Vec::new()
    };
    let mut ds = project::dataset(&r.profile, history)?;
    feedback::labels(&a.db, key, &r.profile, &mut ds).await?;
    let source_id = relevance::snapshot(&ds);
    let (version, quality) = labels::prepare(a, &r.profile, &mut ds, &source_id).await?;
    let snapshot = relevance::snapshot(&ds);
    let labels_revision = relevance::attach(a, &mut ds, &snapshot).await?;
    if include_qwen {
        catalog_llm::require_ready().await?;
    }
    let (mut bundle, ds, word_routes) =
        tokio::task::spawn_blocking(move || -> Result<_, String> {
            let mut bundle = Bundle::train_with(
                &ds,
                std::env::var_os("ARIADNE_PYTHON").is_some(),
                false,
                tuning,
            )?;
            bundle.record_inputs(&ds);
            bundle.report["tuning"] = json!(tuning);
            let word_routes = threshold
                .map(|t| hybrid::validation(&mut bundle, &ds, t))
                .transpose()?;
            Ok((bundle, ds, word_routes))
        })
        .await
        .map_err(|_| "Training unavailable")??;
    let external = if include_qwen {
        let examples = std::env::var("ARIADNE_FEWSHOT").as_deref() == Ok("1") || custom_examples;
        let model = if let Some(k) = input.qwen_neighbors {
            Catalog::retrieved(&ds, k)?
        } else if let Some(limit) = input.qwen_per_route {
            Catalog::capped(&ds, limit)?
        } else {
            Catalog::from_dataset(&ds, examples)?
        };
        if include_lora {
            model.verify_prompt(key)?;
        }
        if ds.routes.values().any(|r| r.metadata.is_some()) {
            model.check_context().await?;
        }
        let mut row = if let (Some(t), Some(routes)) = (threshold, word_routes) {
            let mut row = model
                .evaluate(&ds, "validation", None, examples, Some(&routes))
                .await?;
            row["hybrid_threshold"] = json!(t);
            row["n"] = row["routable"].clone();
            row["model"] = json!(hybrid::NAME);
            row["name"] = json!(hybrid::NAME);
            row
        } else {
            let mut row = model.measure(&ds, "validation", None, examples).await?;
            row["name"] = json!(NAME);
            row
        };
        row["qwen_per_route"] = json!(input.qwen_per_route);
        row["qwen_neighbors"] = json!(input.qwen_neighbors);
        row["recall_at_3"] = Value::Null;
        let mut rows = vec![row];
        if include_lora {
            let adapter = lora::resolve(key).await?;
            let mut row = model
                .measure(&ds, "validation", Some(&adapter), examples)
                .await?;
            row["name"] = json!(LORA);
            row["adapter_sha256"] = json!(adapter.digest);
            row["recall_at_3"] = Value::Null;
            rows.push(row);
        }
        Some((model, rows))
    } else {
        None
    };
    let (file, name, report) = tokio::task::spawn_blocking(move || -> Result<_, String> {
        if let Some((model, rows)) = external {
            bundle.external = Some(model);
            bundle.report["models"]
                .as_array_mut()
                .ok_or("Invalid metrics")?
                .extend(rows);
        }
        for row in bundle.report["models"]
            .as_array_mut()
            .ok_or("Invalid metrics")?
        {
            row["dataset_id"] = json!(snapshot);
            row["review_version"] = json!(version);
            row["data_quality"] = quality.clone();
            row["labels_revision"] = json!(labels_revision);
        }
        let file = random_id();
        artifact::save(&bundle, &path(&file)?)?;
        let verified = artifact::load(&path(&file)?)?;
        Ok((
            file,
            verified.report["selected"]
                .as_str()
                .ok_or("No model")?
                .to_owned(),
            verified.report,
        ))
    })
    .await
    .map_err(|_| "Training unavailable")??;
    let decision = r
        .activation
        .as_ref()
        .map(|v| activation::evaluate(v, &report, allow_activation));
    let target = if threshold.is_some() {
        hybrid::NAME
    } else {
        r.activation
            .as_ref()
            .and_then(|v| v["model"].as_str())
            .unwrap_or(&name)
    };
    let mut run = experiments::validation(&r, &file, target, &report, decision.as_ref());
    run["source_id"] = json!(source_id);
    run["review_version"] = json!(version);
    let updated = (!additions.is_empty()).then_some(&r.profile);
    if updated.is_some() {
        run["added_routes"] = json!(additions);
    }
    a.db.experiment(key, r.revision, user, &run, updated, decision.as_ref())
        .await?;
    Ok(())
}
#[derive(Deserialize)]
struct Selection {
    revision: i64,
    model: String,
}
async fn activate(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Selection>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::Models).await?;
    let r = a.db.get(&key).await?;
    if input.revision != r.revision {
        return Err("conflict".into());
    }
    let b = load(&r, r.candidate.as_ref().or(r.artifact.as_ref()))?.ok_or("Train first")?;
    if !b.report["models"]
        .as_array()
        .is_some_and(|models| models.iter().any(|m| m["name"] == input.model))
    {
        return Err("Unknown model".into());
    }
    if input.model == LORA {
        checked_adapter(&b, &key).await?;
    }
    if matches!(input.model.as_str(), NAME | hybrid::NAME) {
        catalog_llm::require_ready().await?;
    }
    a.db.activate(&key, r.revision, &input.model, &id.user)
        .await?;
    view(&a, &key).await
}
async fn rollback(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Revision>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::Models).await?;
    let r = a.db.get(&key).await?;
    if input.revision != r.revision {
        return Err("conflict".into());
    }
    let b = load(&r, r.previous.as_ref())?.ok_or("No previous model")?;
    let name = r
        .previous_model
        .as_deref()
        .ok_or("Missing previous model")?;
    if !b.report["models"]
        .as_array()
        .is_some_and(|models| models.iter().any(|m| m["name"] == name))
    {
        return Err("Invalid previous model".into());
    }
    if name == LORA {
        checked_adapter(&b, &key).await?;
    }
    if matches!(name, NAME | hybrid::NAME) {
        catalog_llm::require_ready().await?;
    }
    a.db.rollback(&key, input.revision, &id.user).await?;
    view(&a, &key).await
}

#[derive(Deserialize)]
struct Check {
    issue: String,
}
async fn inspect(a: &App, key: &str, issue: &str) -> Result<Value, String> {
    let r = a.db.get(key).await?;
    let source = a.source(&r.profile).await?;
    let mut fields = project::fields(&r.profile);
    if source.local() {
        fields.push("reporter".into());
    }
    let (ticket, version) = source.versioned_issue(key, issue, &fields).await?;
    let empty = r.profile["class_fields"]
        .as_array()
        .unwrap()
        .iter()
        .all(|k| {
            let v = &ticket.fields[k.as_str().unwrap()];
            v.is_null() || v.as_array().is_some_and(Vec::is_empty)
        });
    let detail = json!({"summary":ticket.fields["summary"],"description":ticket.fields["description"],"author":ticket.fields["reporter"]});
    let mut result = predict_record(a, key, ticket, r).await?;
    result["source_unassigned"] = json!(empty);
    result["source_version"] = json!(version);
    result["ticket"] = detail;
    Ok(result)
}
async fn predict_ticket(a: &App, key: &str, ticket: crate::jira::Issue) -> Result<Value, String> {
    predict_record(a, key, ticket, a.db.get(key).await?).await
}
async fn checked_adapter(b: &Bundle, key: &str) -> Result<lora::Adapter, String> {
    let adapter = lora::resolve(key).await?;
    if !b.report["models"].as_array().is_some_and(|rows| {
        rows.iter()
            .any(|r| r["name"] == LORA && r["adapter_sha256"] == adapter.digest)
    }) {
        return Err(lora::UNAVAILABLE.into());
    }
    Ok(adapter)
}
async fn predict_record(
    a: &App,
    key: &str,
    ticket: crate::jira::Issue,
    r: Record,
) -> Result<Value, String> {
    let snapshot = a.cache.index(&a.db, key, &r).await?;
    let allowed = if r.active.is_some() {
        simulator::candidates(a, key, &ticket.key).await
    } else {
        Default::default()
    };
    let revision = r.revision;
    let mut b = a.cache.model(&r).await?;
    let adapter = if r.active.as_deref() == Some(LORA) {
        Some(checked_adapter(b.as_ref().ok_or("Missing bundle")?, key).await?)
    } else {
        None
    };
    let hybrid_result = if r.active.as_deref() == Some(hybrid::NAME) {
        Some(hybrid::predict(b.as_ref().ok_or("Missing bundle")?, &r.profile, &ticket).await?)
    } else {
        None
    };
    let external = if r.active.as_deref() == Some(NAME) || adapter.is_some() {
        let Some(model) = b.as_ref().and_then(|b| b.external.as_ref()) else {
            return Err("Unavailable catalog".into());
        };
        let (summary, description) = project::text(&r.profile, &ticket);
        if !catalog_llm::enabled() {
            return Err("Qwen disabled for this installation".into());
        }
        Some(
            model
                .classify_with(&summary, &description, adapter.as_ref())
                .await?,
        )
    } else {
        None
    };
    let verify = r.profile["search"]["jql"]
        .as_str()
        .is_some_and(|s| !s.trim().is_empty())
        .then(|| r.profile.clone());
    let mut result = tokio::task::spawn_blocking(move || {
        let mut result = match hybrid_result {
            Some(result) => result,
            None => project::decide_with_route(
                &r.profile,
                &ticket,
                b.as_mut().zip(r.active.as_deref()),
                external,
            )?,
        };
        if let (Some(entries), Some(bundle), Some(name)) =
            (snapshot, b.as_mut(), r.active.as_deref())
        {
            let (s, d) = project::text(&r.profile, &ticket);
            result["similar"] = if s.trim().is_empty() {
                json!([])
            } else {
                bundle.retrieve_visible(
                    name,
                    entries,
                    format!("{s}\n{d}"),
                    &ticket.key,
                    &result,
                    Some(&allowed),
                )?
            };
        }
        // Also filter fallback hits from the immutable training bundle.
        if let Some(entries) = result["similar"].as_array_mut() {
            simulator::restrict(entries, &allowed);
        }
        result["comment_preview"] = json!(project::comment(&r.profile, &result));
        result["revision"] = json!(revision);
        result["model"] = json!(r.active);
        result["artifact"] = json!(r.artifact);
        Ok::<_, String>(result)
    })
    .await
    .map_err(|_| "Prediction unavailable")??;
    // A frozen or scheduled snapshot can outlive a change to an issue's labels.
    if let Some(profile) = verify {
        let fields = project::fields(&profile);
        let mut checked = vec![];
        for hit in result["similar"].as_array().into_iter().flatten() {
            if let Some(id) = hit["id"].as_str()
                && let Ok(Some(row)) = a
                    .source(&profile)
                    .await?
                    .resolved_issue(key, id, &fields)
                    .await
                && let Ok(rows) = project::search_rows(&profile, vec![row])
                && rows.first().is_some_and(|r| r.summary == hit["summary"])
            {
                checked.push(hit.clone());
            }
        }
        result["similar"] = json!(checked);
        result["comment_preview"] = json!(project::comment(&profile, &result));
    }
    if a.db.get(key).await?.revision != revision {
        return Err("conflict".into());
    }
    Ok(result)
}
async fn check(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Check>,
) -> Api {
    identity(&a, &h, &key, Scope::Check).await?;
    Ok(Json(inspect(&a, &key, &input.issue).await?))
}
async fn process_import(a: &App, key: &str) -> Result<bool, String> {
    if let Some(job) = a.db.claim(key).await? {
        let prediction = inspect(a, key, &job.issue_id);
        tokio::pin!(prediction);
        let outcome = loop {
            tokio::select! {
                done = &mut prediction => break done,
                _ = tokio::time::sleep(Duration::from_secs(60)) => {
                    if !a.db.renew_import(key, &job).await? {
                        break Err("conflict".to_owned());
                    }
                }
            }
        };
        let mut decision = match outcome {
            Ok(decision) => decision,
            Err(error) if error == "Jira HTTP 404" => {
                let revision = a.db.get(key).await?.revision;
                json!({"decision":"review","reason":"issue_removed","outputs":{},"route":null,"revision":revision})
            }
            Err(error) => {
                a.db.fail_import(key, &job, &error).await?;
                return Ok(true);
            }
        };
        if decision.get("confidence").is_none() {
            decision["confidence"] = Value::Null;
        }
        let mut plan = routing::prepare(a, key, &job.issue_id, &decision).await?;
        if let Some(summary) = decision["ticket"]["summary"].as_str() {
            plan["input"] = json!({"summary_chars":summary.trim().chars().count(),
                "empty_description":decision["ticket"]["description"].as_str().unwrap_or("").trim().is_empty()});
        }
        decision
            .as_object_mut()
            .ok_or("Invalid result")?
            .retain(|key, _| {
                matches!(
                    key.as_str(),
                    "decision"
                        | "reason"
                        | "outputs"
                        | "revision"
                        | "route"
                        | "model"
                        | "artifact"
                        | "confidence"
                        | "source_version"
                )
            });
        match a.db.finish_routing(key, &job, &decision, &plan).await {
            Err(error) if error == "conflict" => a.db.fail_import(key, &job, &error).await?,
            result => result?,
        }
        return Ok(true);
    }
    Ok(false)
}
async fn inbox(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    identity(&a, &h, &key, Scope::Inbox).await?;
    let p = a.db.get(&key).await?.profile;
    let rows = a
        .source(&p)
        .await?
        .incoming(
            &key,
            p["issue_type"].as_str().ok_or("Missing type")?,
            &project::fields(&p),
        )
        .await?;
    let mut items = Vec::new();
    for row in rows {
        let r =
            a.db.get_result(&key, &row.key)
                .await?
                .unwrap_or(Value::Null);
        items.push(json!({"issue":row.key,"decision":r["decision"],"route":r["route"],"reason":r["reason"],"revision":r["revision"]}));
    }
    Ok(Json(json!({"items":items})))
}

async fn result(
    State(a): State<Shared>,
    Path((key, issue)): Path<(String, String)>,
    h: HeaderMap,
) -> Api {
    identity(&a, &h, &key, Scope::Results).await?;
    simulator::readable(&a, &key, &issue).await?;
    Ok(Json(
        a.db.get_result(&key, &issue).await?.ok_or("not found")?,
    ))
}
pub async fn start() -> Result<(), String> {
    let text = std::fs::read_to_string("examples/contracts/profiles.yaml")
        .map_err(|_| "Missing profiles")?;
    let profiles = replay::workspace_profiles(&text)?;
    let mut keys = vec![];
    let db = workstore::connect(
        &std::env::var("ARIADNE_DATABASE_URL").map_err(|_| "Set ARIADNE_DATABASE_URL")?,
    )
    .await?;
    for p in profiles {
        let key = p["project"].as_str().ok_or("Project missing")?.to_string();
        let profile = project::validated(&key, p)?;
        db.seed(&key, &profile).await?;
        keys.push(key);
    }
    let fixture = matches!(
        std::env::var("ARIADNE_JIRA_URL").as_deref(),
        Err(_) | Ok("http://127.0.0.1:8790" | "http://fixture:8790")
    );
    if !fixture {
        return Err("Workspace pilot supports only the local synthetic Jira fixture".into());
    }
    std::fs::create_dir_all("models").map_err(|_| "Cannot create model directory")?;
    feedback::init(&db).await?;
    connections::init(&db).await?;
    search_index::init(&db).await?;
    let app = Arc::new(App {
        connections: Default::default(),
        routing_lock: Default::default(),
        cache: Default::default(),
        scans: Default::default(),
        index_lock: tokio::sync::Mutex::new(()),
        auth: Access::from_env(&keys).await?,
        oidc: oidc::Provider::configured()?,
        db,
        jira: Jira::from_env()?,
        fixture,
        training: Arc::new(tokio::sync::Semaphore::new(1)),
    });
    app.db
        .client
        .batch_execute(schedule::SCHEMA)
        .await
        .map_err(|_| "database unavailable")?;
    let audit = audit::start(app.clone()).await?;
    let monitor = app.clone();
    let queue = app.clone();
    tokio::spawn(async move {
        loop {
            let current = queue.auth.keys().await;
            for key in current.as_ref().unwrap_or(&keys) {
                if search_index::poll(&queue, key).await.is_err() {
                    eprintln!("Index reconciliation unavailable. Retrying in the next cycle.")
                }
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
    let router = Router::new()
        .merge(labels::router())
        .merge(feedback::router())
        .merge(access_api::router())
        .merge(connections::router())
        .merge(oidc::router())
        .merge(impact::router())
        .merge(setup::router())
        .merge(processing::router())
        .merge(experiments::router())
        .merge(relevance::router())
        .merge(desk::router())
        .merge(routing::start(app.clone()))
        .merge(simulator::router())
        .merge(intake::start(app.clone())?)
        .merge(schedule::start(app.clone()))
        .merge(audit)
        .route("/", get(|| async { Redirect::temporary("/workspace") }))
        .route_service("/workspace", ServeFile::new("frontend/dist/index.html"))
        .nest_service("/assets", ServeDir::new("frontend/dist/assets"))
        .route(
            "/api/projects/{key}/index",
            get(search_index::status).put(search_index::save_settings),
        )
        .route(
            "/health",
            get(|State(a): State<Shared>| async move {
                if a.db.client.simple_query("SELECT 1").await.is_ok() && !a.auth.disconnected() {
                    StatusCode::OK
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                }
            }),
        )
        .route("/api/login", post(login))
        .route("/api/session", get(session))
        .route("/api/logout", post(logout))
        .route("/api/projects/{key}", get(get_project).put(save))
        .route("/api/projects/{key}/train", post(train))
        .route(
            "/api/projects/{key}/activation",
            axum::routing::put(activation::save),
        )
        .route("/api/projects/{key}/activate", post(activate))
        .route("/api/projects/{key}/rollback", post(rollback))
        .route("/api/projects/{key}/check", post(check))
        .route("/api/projects/{key}/inbox", get(inbox))
        .route("/api/projects/{key}/results/{issue}", get(result))
        .layer(DefaultBodyLimit::max(262144))
        .with_state(app);
    let bind = std::env::var("ARIADNE_BIND").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .map_err(|e| e.to_string())?;
    eprintln!("Ariadne workspace at http://{bind}/workspace");
    tokio::select! {
        result=axum::serve(listener,router)=>result.map_err(|e|e.to_string()),
        _=async {
            while !monitor.db.client.is_closed() && !monitor.auth.disconnected(){
                tokio::time::sleep(Duration::from_secs(2)).await
            }
        }=>Err("Database connection closed. Restart the workspace.".into())
    }
}
