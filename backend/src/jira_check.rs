//! Offline integration rehearsal against an explicitly configured loopback server.
use super::*;
use crate::{ml::Bundle, project, replay};
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetadataPage {
    start_at: usize,
    total: usize,
    is_last: bool,
    values: Vec<Value>,
}

impl Jira {
    async fn metadata_pages(&self, resource: &str) -> Result<Vec<Value>, String> {
        let mut rows = Vec::new();
        let mut expected = None;
        loop {
            let start = rows.len();
            let page: MetadataPage = self
                .get(
                    resource,
                    &[("startAt", &start.to_string()), ("maxResults", "50")],
                )
                .await?;
            let end = start + page.values.len();
            if page.start_at != start
                || page.total > 10_000
                || page.values.len() > 50
                || end > page.total
                || page.is_last != (end == page.total)
                || (!page.is_last && page.values.is_empty())
                || expected
                    .replace(page.total)
                    .is_some_and(|n| n != page.total)
            {
                return Err("Inconsistent metadata pagination".into());
            }
            rows.extend(page.values);
            if page.is_last {
                return Ok(rows);
            }
        }
    }

    async fn context(&self, style: &str, profile: &Value) -> Result<ProjectMeta, String> {
        let key = profile["project"].as_str().ok_or("Missing project")?;
        let kind = profile["issue_type"].as_str().ok_or("Missing issue type")?;
        let fields: Vec<String> = serde_json::from_value(profile["class_fields"].clone())
            .map_err(|_| "Invalid class fields")?;
        let mut combinations = Vec::new();
        for row in profile["routes"]
            .as_object()
            .ok_or("Missing routes")?
            .values()
            .chain(
                profile["aliases"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| &r["outputs"]),
            )
            .chain(
                profile["new_classes"]["excluded"]
                    .as_array()
                    .into_iter()
                    .flatten(),
            )
        {
            combinations.push(row.as_object().ok_or("Invalid route mapping")?.clone());
        }
        let grants: Value = self
            .get(
                "mypermissions",
                &[("projectKey", key), ("permissions", "BROWSE_PROJECTS")],
            )
            .await?;
        if grants["permissions"]["BROWSE_PROJECTS"]["havePermission"] != true {
            return Err("Missing browse permission".into());
        }
        if style == "legacy" {
            let payload: Value = self
                .get(
                    "issue/createmeta",
                    &[
                        ("projectKeys", key),
                        ("issuetypeNames", kind),
                        ("expand", "projects.issuetypes.fields"),
                    ],
                )
                .await?;
            return jira_metadata::project(&payload, key, kind, &fields, &combinations);
        }
        let path = format!("issue/createmeta/{key}/issuetypes");
        let types = self.metadata_pages(&path).await?;
        let mut matches = types.iter().filter(|t| t["name"] == kind);
        let id = matches
            .next()
            .and_then(|t| t["id"].as_str())
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or("Missing Jira issue type ID")?;
        if matches.next().is_some() || types.iter().filter(|t| t["id"] == id).count() != 1 {
            return Err("Ambiguous Jira issue type".into());
        }
        let rows = self.metadata_pages(&format!("{path}/{id}")).await?;
        jira_metadata::split_project(&rows, key, kind, &fields, &combinations)
    }

    async fn check_profile(&self, style: &str, p: &Value) -> Result<Value, String> {
        let meta = self.context(style, p).await?;
        let key = &meta.key;
        let kind = &meta.issue_types[0];
        let fields = project::fields(p);
        if fields
            .iter()
            .any(|id| !meta.features.contains(id) && !meta.fields.iter().any(|f| f.id == *id))
        {
            return Err("Profile references an unavailable field".into());
        }
        let training = p["training_jql"].as_str().unwrap_or("");
        let related = p["search"]["jql"].as_str().unwrap_or("");
        let rows = self
            .search(key, kind, &fields, true, usize::MAX, training)
            .await?;
        let dataset = project::dataset(p, rows)?;
        let rows = self
            .search(key, kind, &fields, true, usize::MAX, related)
            .await?;
        let candidates = project::search_rows(p, rows)?;
        let mut incoming = self.incoming(key, kind, &fields).await?;
        let sample = incoming
            .pop()
            .ok_or("No open issue available for the contract check")?;
        let raw: Raw = self
            .get(
                &format!("issue/{}", sample.key),
                &[("fields", &columns(&fields)?)],
            )
            .await?;
        if raw.key != sample.key || !raw.fields.get("resolution").is_some_and(Value::is_null) {
            return Err("Unexpected issue identity or resolution".into());
        }
        let issue = normalize(raw, key, &columns(&fields)?)?;
        if issue.issue_type != *kind {
            return Err("Issue type changed during contract check".into());
        }
        let mut model = Bundle::train(&dataset, false, false)?;
        let name = "Char TF-IDF";
        let result = project::decide(p, &issue, Some((&mut model, name)))?;
        let count = candidates.len();
        let (snapshot, _, _) = model.reconcile(name, json!([]), candidates)?;
        let (title, body) = project::text(p, &issue);
        let similar = model.retrieve(
            name,
            snapshot,
            format!("{title}\n{body}"),
            &issue.key,
            &result,
        )?;
        let required = meta
            .fields
            .iter()
            .filter(|f| f.required == Some(true))
            .count();
        Ok(
            json!({"project":key,"route_fields":meta.fields.len(),"required_route_fields":required,
          "mapped_history":dataset.issues.len(),"indexed":count,"decision":result["decision"],
          "route":result["route"],"similar_count":similar.as_array().ok_or("Invalid retrieval result")?.len()}),
        )
    }
}

/// Synthetic fixtures only. Does not start the workspace, persist models or call write APIs.
pub async fn check_contract(style: &str, yaml: &str) -> Result<Value, String> {
    if !matches!(style, "legacy" | "split") {
        return Err("Expected legacy or split metadata".into());
    }
    let url = Url::parse(&env::var("ARIADNE_JIRA_URL").map_err(|_| "Set a loopback fixture URL")?)
        .map_err(|_| "Invalid fixture URL")?;
    if url.scheme() != "http"
        || url.host_str() != Some("127.0.0.1")
        || url.port().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || env::var_os("ARIADNE_JIRA_TOKEN").is_some()
    {
        return Err(
            "Contract check requires an explicit HTTP loopback fixture without credentials".into(),
        );
    }
    let profiles = replay::workspace_profiles(yaml).map_err(|_| "Invalid contract profiles")?;
    if profiles.is_empty() {
        return Err("Missing contract profiles".into());
    }
    let jira = Jira {
        remote: None,
        client: Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| "Cannot create local HTTP client")?,
        base: url.as_str().trim_end_matches('/').to_owned(),
        token: None,
    };
    let mut reports = Vec::new();
    for p in profiles {
        let key = p["project"].as_str().ok_or("Missing project")?.to_owned();
        let p = project::validated(&key, p)?;
        reports.push(jira.check_profile(style, &p).await?);
    }
    Ok(json!({"metadata":style,"profiles":reports}))
}
