//! Admin-only configuration against a selected Jira connection. Nothing is written to Jira.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/setup/catalog", get(catalog).post(selected_catalog))
        .route("/api/setup/yaml", post(convert))
        .route(
            "/api/projects/{key}/settings/{kind}/yaml",
            post(settings_yaml),
        )
        .route("/api/setup/preview", post(preview))
        .route("/api/projects", post(create))
}

async fn catalog(State(a): State<Shared>, h: HeaderMap) -> Api {
    access_api::admin(&a, &h).await?;
    Ok(Json(a.jira.metadata().await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    connection: Option<String>,
    connection_revision: Option<i64>,
    project: Option<String>,
}
async fn selected_catalog(State(a): State<Shared>, h: HeaderMap, Json(input): Json<Source>) -> Api {
    access_api::admin(&a, &h).await?;
    let source = a
        .source_id(input.connection.as_deref(), input.connection_revision)
        .await?;
    Ok(Json(source.catalog(input.project.as_deref()).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Conversion {
    profile: Option<Value>,
    yaml: Option<String>,
}
async fn convert(State(a): State<Shared>, h: HeaderMap, Json(input): Json<Conversion>) -> Api {
    request(&h)?;
    let user = a.auth.current(&h).await?;
    let raw = match (input.profile, input.yaml) {
        (Some(p), None) => p,
        (None, Some(text)) if text.len() <= 262144 => {
            serde_yaml_ng::from_str::<Value>(&text).map_err(|_| "Invalid project YAML")?
        }
        _ => return Err("Expected one profile".into()),
    };
    let key = raw["project"].as_str().ok_or("Missing project")?.to_owned();
    if user.user != "admin" {
        identity(&a, &h, &key, Scope::Configure).await?;
    }
    let profile = project::validated(&key, raw)?;
    let yaml = serde_yaml_ng::to_string(&profile).map_err(|_| "Invalid project YAML")?;
    Ok(Json(json!({"yaml":yaml,"profile":profile})))
}
#[derive(Deserialize)]
struct Selection {
    connection: Option<String>,
    connection_revision: Option<i64>,
    project: String,
    issue_type: String,
    features: Vec<String>,
    class_fields: Vec<String>,
    #[serde(default)]
    training_jql: String,
}

impl Selection {
    async fn combinations(
        &self,
        a: &App,
        conditions: &[String],
        snapshot: Option<&[crate::jira::Issue]>,
    ) -> Result<Vec<Value>, Error> {
        let jira = a
            .source_id(self.connection.as_deref(), self.connection_revision)
            .await?;
        let metadata = jira.catalog(Some(&self.project)).await?;
        let source = metadata
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["key"] == self.project)
            .ok_or("Unknown project")?;
        let allowed = |items: &[String], list: &Value| {
            !items.is_empty()
                && items.iter().collect::<BTreeSet<_>>().len() == items.len()
                && items.iter().all(|id| {
                    list.as_array()
                        .unwrap()
                        .iter()
                        .any(|e| e == id || e["id"] == *id)
                })
        };
        if conditions.iter().any(|key| {
            !source["features"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item == key)
                && !source["fields"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"] == *key)
        }) {
            return Err("Unknown rule field".into());
        }
        if !allowed(
            std::slice::from_ref(&self.issue_type),
            &source["issue_types"],
        ) || !allowed(&self.features, &source["features"])
            || !allowed(&self.class_fields, &source["fields"])
        {
            return Err("Invalid issue type or project fields".into());
        }
        if !jira.local() {
            if let Some(rows) = snapshot {
                return Ok(self.observed(rows));
            }
            let rows = jira
                .history(&self.project, &self.issue_type, &self.class_fields)
                .await?;
            return Ok(self.observed(&rows));
        }
        Ok(source["combinations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|combination| self.outputs(combination))
            .collect())
    }

    fn observed(&self, rows: &[crate::jira::Issue]) -> Vec<Value> {
        let mut keys = BTreeSet::new();
        rows.iter()
            .map(|r| self.outputs(&r.fields))
            .filter(|o| {
                self.class_fields.iter().all(|f| {
                    o[f].as_str().is_some_and(|s| !s.trim().is_empty())
                        || o[f].as_array().is_some_and(|a| !a.is_empty())
                }) && keys.insert(o.to_string())
            })
            .collect()
    }
    fn outputs(&self, row: &Value) -> Value {
        Value::Object(
            self.class_fields
                .iter()
                .map(|k| (k.clone(), row[k].clone()))
                .collect(),
        )
    }
}

pub(super) async fn validate(a: &App, p: &Value) -> Result<(), Error> {
    let selection: Selection =
        serde_json::from_value(p.clone()).map_err(|_| "Invalid project settings")?;
    let allowed = selection.combinations(a, &project::fields(p), None).await?;
    let aliases = p["aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| &x["outputs"]);
    if !p["routes"]
        .as_object()
        .unwrap()
        .values()
        .chain(aliases)
        .chain(
            p["new_classes"]["excluded"]
                .as_array()
                .into_iter()
                .flatten(),
        )
        .all(|out| allowed.contains(out))
    {
        return Err("Unknown or incompatible field combination".into());
    }
    Ok(())
}

async fn preview(State(a): State<Shared>, h: HeaderMap, Json(input): Json<Selection>) -> Api {
    access_api::admin(&a, &h).await?;

    let columns = input
        .features
        .iter()
        .chain(&input.class_fields)
        .cloned()
        .collect::<Vec<_>>();
    let rows = a
        .source_id(input.connection.as_deref(), input.connection_revision)
        .await?
        .history(&input.project, &input.issue_type, &columns)
        .await?;
    let allowed = input.combinations(&a, &[], Some(&rows)).await?;
    Ok(Json(summarize(&input, &allowed, &rows)?))
}

fn summarize(
    input: &Selection,
    allowed: &[Value],
    rows: &[crate::jira::Issue],
) -> Result<Value, Error> {
    let filter = crate::filter::parse(&input.training_jql, &input.project)?;
    let mut seen = BTreeSet::new();
    let mut groups = BTreeMap::new();
    let mut sample = vec![];
    let mut matched = 0;
    let profile = json!({"features":input.features});
    for row in rows {
        if !crate::jira::scoped(&input.project, &row.key) || !seen.insert(&row.key) {
            return Err("Invalid or duplicate history key".into());
        }
        if row.issue_type != input.issue_type
            || !filter.matches(row)
            || project::text(&profile, row).0.trim().is_empty()
        {
            continue;
        }
        let outputs = input.outputs(&row.fields);
        if !allowed.contains(&outputs) {
            continue;
        }
        let (_, count) = groups.entry(outputs.to_string()).or_insert((outputs, 0));
        *count += 1;
        matched += 1;
        if sample.len() < 5 {
            sample.push(&row.key);
        }
    }
    let classes = groups
        .into_values()
        .map(|(outputs, count)| json!({"outputs":outputs,"count":count}))
        .collect::<Vec<_>>();
    Ok(json!({"classes":classes,"sample":sample,"total":rows.len(),"matched":matched}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    connection_revision: Option<i64>,
    profile: Value,
}

async fn create(State(a): State<Shared>, h: HeaderMap, Json(input): Json<Create>) -> Api {
    access_api::admin(&a, &h).await?;
    let key = input.profile["project"]
        .as_str()
        .ok_or("Missing project")?
        .to_owned();
    let p = project::validated(&key, input.profile)?;
    if let Some(id) = p["connection"].as_str() {
        if input.connection_revision.is_none() {
            return Err("Select the Jira connection again".into());
        }
        a.source_id(Some(id), input.connection_revision).await?;
    }
    validate(&a, &p).await?;
    let _guard = a.connections.lock().await;
    a.source_id(p["connection"].as_str(), input.connection_revision)
        .await?;
    if !a.db.create_project(&key, &p, "admin").await? {
        return Err("conflict".into());
    }
    Ok(Json(json!({"project":key})))
}

// Discovery and training share one history snapshot. Only the successful
// experiment commits this expanded profile, under the same revision check.
pub(super) async fn discover(
    a: &App,
    p: &mut Value,
    rows: &[crate::jira::Issue],
) -> Result<Vec<String>, Error> {
    let minimum = match p["new_classes"]["mode"].as_str() {
        Some("next") => 1,
        Some("threshold") => p["new_classes"]["minimum"]
            .as_u64()
            .ok_or("Missing class minimum")?,
        _ => return Ok(vec![]),
    };
    let input: Selection =
        serde_json::from_value(p.clone()).map_err(|_| "Invalid project settings")?;
    let allowed = input
        .combinations(a, &project::fields(p), Some(rows))
        .await?;
    let summary = summarize(&input, &allowed, rows)?;
    let added = extend_routes(p, &summary["classes"], minimum);
    if !added.is_empty() {
        *p = project::validated(&input.project, p.take())?;
    }
    Ok(added)
}

fn extend_routes(p: &mut Value, classes: &Value, minimum: u64) -> Vec<String> {
    let mut known: BTreeSet<_> = p["routes"]
        .as_object()
        .unwrap()
        .values()
        .chain(
            p["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| &a["outputs"]),
        )
        .chain(
            p["new_classes"]["excluded"]
                .as_array()
                .into_iter()
                .flatten(),
        )
        .map(Value::to_string)
        .collect();
    let mut added = vec![];
    for group in classes.as_array().unwrap() {
        let outputs = &group["outputs"];
        if group["count"].as_u64().unwrap_or_default() < minimum
            || !known.insert(outputs.to_string())
        {
            continue;
        }
        // Never derive an ID from a retired name with an old transition.
        let id = loop {
            // Ten letters keep the route within the local Qwen token budget.
            use rand::Rng;
            let id: String = (0..10)
                .map(|_| rand::rngs::OsRng.gen_range('A'..='Z'))
                .collect();
            if p["routes"].get(&id).is_none() {
                break id;
            }
        };
        p["routes"][&id] = outputs.clone();
        added.push(id);
    }
    added
}

#[test]
fn discovery_preserves_exclusions_aliases_and_the_inclusive_boundary() {
    let mut p = json!({"routes":{"main":{"a":"x"}},"aliases":[{"outputs":{"a":"y"},"route":"main"}],
        "new_classes":{"excluded":[{"a":"z"}]}});
    let classes = json!([{"outputs":{"a":"x"},"count":3},{"outputs":{"a":"y"},"count":3},
        {"outputs":{"a":"z"},"count":3},{"outputs":{"a":"new"},"count":2}]);
    assert!(extend_routes(&mut p, &classes, 3).is_empty());
    let added = extend_routes(&mut p, &classes, 2);
    assert_eq!(added.len(), 1);
    assert!(Catalog::new(vec![(added[0].clone(), "new".into())]).is_ok());
    assert_eq!(p["routes"][&added[0]], json!({"a":"new"}));
    assert!(extend_routes(&mut p, &classes, 1).is_empty());
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsInput {
    settings: Option<Value>,
    yaml: Option<String>,
}
async fn settings_yaml(
    State(a): State<Shared>,
    h: HeaderMap,
    Path((key, kind)): Path<(String, String)>,
    Json(input): Json<SettingsInput>,
) -> Api {
    access_api::admin(&a, &h).await?;
    let settings = match (input.settings, input.yaml) {
        (Some(v), None) => v,
        (None, Some(text)) if text.len() <= 65536 => {
            serde_yaml_ng::from_str::<Value>(&text).map_err(|_| "Invalid settings YAML")?
        }
        _ => return Err("Expected settings or YAML".into()),
    };
    match kind.as_str() {
        "routing" => routing::validate_yaml(&a, &key, &settings).await?,
        "train" | "index" => schedule::validate_yaml(&settings)?,
        _ => return Err("not found".into()),
    }
    let yaml = serde_yaml_ng::to_string(&settings).map_err(|_| "Invalid settings YAML")?;
    Ok(Json(json!({"settings":settings,"yaml":yaml})))
}
