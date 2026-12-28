//! Read-only Jira Server REST v2 with separate simulator-only controls. Never forward a token on a redirect.
use chrono::{DateTime, Utc};
use reqwest::{Client, Url, redirect::Policy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{collections::BTreeSet, env, time::Duration};

#[path = "jira_check.rs"]
mod jira_check;
#[path = "jira_metadata.rs"]
mod jira_metadata;
pub use jira_check::check_contract;

const RECENT_LIMIT: usize = 50;
const PAGE_SIZE: usize = 50;

#[derive(Clone)]
pub struct Jira {
    remote: Option<std::sync::Arc<crate::workspace::connections::Connection>>,
    client: Client,
    base: String,
    token: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Issue {
    pub key: String,
    pub issue_type: String,
    pub created: DateTime<Utc>,
    pub fields: Value,
}

#[derive(Deserialize)]
pub(crate) struct RouteEdit {
    pub key: String,
    pub version: i64,
    pub at: DateTime<Utc>,
    pub before: Value,
    pub after: Value,
    pub resolved: bool,
}

#[derive(Deserialize)]
struct Raw {
    version: Option<i64>,
    key: String,
    fields: Value,
}

#[derive(Deserialize)]
struct Page {
    #[serde(rename = "startAt")]
    start: usize,
    total: usize,
    issues: Vec<Raw>,
}

#[derive(Deserialize, Serialize)]
struct ProjectMeta {
    key: String,
    name: String,
    issue_types: Vec<String>,
    features: Vec<String>,
    fields: Vec<FieldMeta>,
    combinations: Vec<Map<String, Value>>,
}

#[derive(Deserialize, Serialize)]
struct FieldMeta {
    id: String,
    name: String,
    multiple: bool,
    options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    required: Option<bool>,
}

impl FieldMeta {
    fn accepts(&self, value: &Value) -> bool {
        let valid = |v: &Value| {
            v.as_str()
                .is_some_and(|s| self.options.iter().any(|o| o == s))
        };
        if self.multiple {
            value
                .as_array()
                .is_some_and(|vs| !vs.is_empty() && vs.iter().all(valid))
        } else {
            valid(value)
        }
    }
}

impl ProjectMeta {
    fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        name(&self.key)
            && !self.name.trim().is_empty()
            && !self.issue_types.is_empty()
            && self.issue_types.iter().all(|s| !s.trim().is_empty())
            && !self.features.is_empty()
            && self.features.iter().all(|f| name(f) && ids.insert(f))
            && !self.fields.is_empty()
            && self.fields.iter().all(|f| {
                name(&f.id)
                    && ids.insert(&f.id)
                    && !f.name.trim().is_empty()
                    && !f.options.is_empty()
                    && f.options.iter().all(|v| !v.trim().is_empty())
            })
            && !self.combinations.is_empty()
            && self.combinations.iter().all(|c| {
                c.len() == self.fields.len()
                    && self
                        .fields
                        .iter()
                        .all(|f| c.get(&f.id).is_some_and(|v| f.accepts(v)))
            })
    }
}

fn name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub(crate) fn scoped(project: &str, key: &str) -> bool {
    name(project)
        && key.split_once('-').is_some_and(|(prefix, n)| {
            prefix == project && !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())
        })
}

fn columns(fields: &[String]) -> Result<String, String> {
    if !fields.iter().all(|f| name(f)) {
        return Err("Invalid Jira field identifier".into());
    }
    let mut keys = BTreeSet::from([
        "project",
        "issuetype",
        "created",
        "resolution",
        "summary",
        "description",
        "labels",
    ]);
    keys.extend(fields.iter().map(String::as_str));
    Ok(keys.into_iter().collect::<Vec<_>>().join(","))
}

fn description_text(value: &Value) -> String {
    if let Some(text) = value["text"].as_str() {
        return text.to_owned();
    }
    value["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(description_text)
        .collect::<Vec<_>>()
        .join(" ")
}
fn scalar(value: &Value) -> Result<String, String> {
    let v = value.get("id").unwrap_or(value);
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        _ => Err("Unsupported Jira field shape".into()),
    }
}

fn normalize(raw: Raw, project: &str, columns: &str) -> Result<Issue, String> {
    let f = raw.fields;
    if !scoped(project, &raw.key) || f["project"]["key"].as_str() != Some(project) {
        return Err("Jira issue outside project scope".into());
    }
    let issue_type = f["issuetype"]["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing Jira issue type")?
        .to_owned();
    let timestamp = f["created"].as_str().ok_or("Missing Jira timestamp")?;
    let created = DateTime::parse_from_rfc3339(timestamp)
        .or_else(|_| DateTime::parse_from_str(timestamp, "%Y-%m-%dT%H:%M:%S%.f%z"))
        .map_err(|_| "Invalid Jira timestamp")?
        .with_timezone(&Utc);
    let mut fields = Map::new();
    for key in columns.split(',') {
        if matches!(key, "project" | "issuetype" | "created" | "resolution") {
            continue;
        }
        let value = match &f[key] {
            v if key == "description" && v["type"] == "doc" => Value::String(description_text(v)),
            Value::Null => continue,
            Value::Array(values) => {
                Value::from(values.iter().map(scalar).collect::<Result<Vec<_>, _>>()?)
            }
            other => Value::String(scalar(other)?),
        };
        fields.insert(key.to_owned(), value);
    }
    Ok(Issue {
        key: raw.key,
        issue_type,
        created,
        fields: Value::Object(fields),
    })
}

impl Jira {
    pub(crate) fn connected(c: crate::workspace::connections::Connection) -> Self {
        Self {
            remote: Some(std::sync::Arc::new(c)),
            client: Client::new(),
            base: String::new(),
            token: None,
        }
    }
    pub(crate) fn local(&self) -> bool {
        self.remote.is_none()
    }
    pub(crate) async fn catalog(&self, key: Option<&str>) -> Result<Value, String> {
        if let Some(remote) = &self.remote {
            return remote.catalog(key).await;
        }
        self.metadata().await
    }
    pub fn from_env() -> Result<Self, String> {
        let base = env::var("ARIADNE_JIRA_URL").unwrap_or_else(|_| "http://127.0.0.1:8790".into());
        let url = Url::parse(&base).map_err(|_| "Invalid Jira URL")?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(
                "Expected a Jira HTTP(S) base URL without credentials, query or fragment".into(),
            );
        }
        let token = env::var("ARIADNE_JIRA_TOKEN")
            .ok()
            .filter(|s| !s.trim().is_empty());
        if token.is_some() && url.scheme() != "https" {
            return Err("Jira token requires HTTPS".into());
        }
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| "Cannot initialize Jira client")?;
        Ok(Self {
            remote: None,
            client,
            base: url.as_str().trim_end_matches('/').to_owned(),
            token,
        })
    }

    async fn get<T: DeserializeOwned>(
        &self,
        resource: &str,
        params: &[(&str, &str)],
    ) -> Result<T, String> {
        if let Some(remote) = &self.remote {
            return serde_json::from_value(remote.read(resource, params).await?)
                .map_err(|_| "Invalid Jira response".into());
        }
        let mut req = self
            .client
            .get(format!("{}/rest/api/2/{resource}", self.base))
            .query(params);
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        let response = req.send().await.map_err(|_| "Jira request failed")?;
        if !response.status().is_success() {
            return Err(format!("Jira HTTP {}", response.status().as_u16()));
        }
        response
            .json()
            .await
            .map_err(|_| "Invalid Jira response".into())
    }

    /// The workspace uses the simulator catalog. REST v2 projections are checked separately.
    pub async fn metadata(&self) -> Result<Value, String> {
        let projects: Vec<ProjectMeta> = self.get("ariadne/metadata", &[]).await?;
        let mut keys = BTreeSet::new();
        if projects.iter().any(|p| !p.valid() || !keys.insert(&p.key)) {
            return Err("Invalid simulator metadata".into());
        }
        serde_json::to_value(projects).map_err(|_| "Invalid simulator metadata".into())
    }

    pub async fn issue(
        &self,
        project: &str,
        key: &str,
        fields: &[String],
    ) -> Result<Issue, String> {
        Ok(self.versioned_issue(project, key, fields).await?.0)
    }

    /// Re-read a single simulator issue. Never trust a webhook's copy of its state.
    pub(crate) async fn resolved_issue(
        &self,
        project: &str,
        key: &str,
        fields: &[String],
    ) -> Result<Option<Issue>, String> {
        if !scoped(project, key) {
            return Err("Invalid Jira issue key for project".into());
        }
        let columns = columns(fields)?;
        let raw: Raw = match self
            .get(&format!("issue/{key}"), &[("fields", &columns)])
            .await
        {
            Err(message) if matches!(message.as_str(), "Jira HTTP 403" | "Jira HTTP 404") => {
                return Ok(None);
            }
            other => other?,
        };
        if raw.key != key {
            return Err("Unexpected Jira issue key".into());
        }
        if raw
            .fields
            .get("resolution")
            .ok_or("Missing resolution field")?
            .is_null()
        {
            return Ok(None);
        }
        normalize(raw, project, &columns).map(Some)
    }

    pub(crate) async fn versioned_issue(
        &self,
        project: &str,
        key: &str,
        fields: &[String],
    ) -> Result<(Issue, Option<i64>), String> {
        if !scoped(project, key) {
            return Err("Invalid Jira issue key for project".into());
        }
        let columns = columns(fields)?;
        let raw: Raw = self
            .get(&format!("issue/{key}"), &[("fields", &columns)])
            .await?;
        if raw.key != key {
            return Err("Unexpected Jira issue key".into());
        }
        let version = raw.version;
        Ok((normalize(raw, project, &columns)?, version))
    }

    pub(crate) async fn edits(&self, project: &str) -> Result<Vec<RouteEdit>, String> {
        self.simulator_base(project)?;
        let rows: Vec<RouteEdit> = self.get(&format!("ariadne/history/{project}"), &[]).await?;
        if rows
            .iter()
            .any(|e| !scoped(project, &e.key) || e.version <= 0)
        {
            return Err("Invalid simulator history".into());
        }
        Ok(rows)
    }

    pub async fn history(
        &self,
        project: &str,
        issue_type: &str,
        fields: &[String],
    ) -> Result<Vec<Issue>, String> {
        self.search(project, issue_type, fields, true, usize::MAX, "")
            .await
    }

    pub async fn incoming(
        &self,
        project: &str,
        issue_type: &str,
        fields: &[String],
    ) -> Result<Vec<Issue>, String> {
        self.search(project, issue_type, fields, false, RECENT_LIMIT, "")
            .await
    }

    pub(crate) async fn discover(
        &self,
        project: &str,
        issue_type: &str,
        fields: &[String],
    ) -> Result<Vec<Issue>, String> {
        self.search(project, issue_type, fields, false, usize::MAX, "")
            .await
    }

    fn simulator_base(&self, project: &str) -> Result<String, String> {
        if self.token.is_some()
            || !matches!(
                self.base.as_str(),
                "http://127.0.0.1:8790" | "http://fixture:8790"
            )
            || !name(project)
        {
            return Err("denied".into());
        }
        Ok(format!("ariadne/simulator/{project}"))
    }

    pub(crate) async fn visibility(
        &self,
        project: &str,
        resolved: bool,
    ) -> Result<std::collections::BTreeMap<String, BTreeSet<String>>, String> {
        self.simulator_base(project)?;
        let params = if resolved {
            vec![("resolved", "true")]
        } else {
            vec![]
        };
        self.get(&format!("ariadne/visibility/{project}"), &params)
            .await
    }

    pub(crate) async fn simulator(&self, project: &str) -> Result<Value, String> {
        self.get(&self.simulator_base(project)?, &[]).await
    }

    pub(crate) async fn receipt(&self, project: &str, key: &str) -> Result<Option<Value>, String> {
        self.simulator_base(project)?;
        if !scoped(project, key) {
            return Err("denied".into());
        }
        match self
            .get(&format!("ariadne/receipt/{project}/{key}"), &[])
            .await
        {
            Err(e) if e == "Jira HTTP 404" => Ok(None),
            r => r.map(Some),
        }
    }

    pub(crate) async fn change_simulator(
        &self,
        project: &str,
        input: &Value,
    ) -> Result<Value, String> {
        let path = self.simulator_base(project)?;
        let response = self
            .client
            .post(format!("{}/rest/api/2/{path}", self.base))
            .header("X-Ariadne-Simulator", "1")
            .json(input)
            .send()
            .await
            .map_err(|_| "Simulator unavailable")?;
        match response.status().as_u16() {
            200 => response
                .json()
                .await
                .map_err(|_| "Invalid simulator response".into()),
            409 => Err("conflict".into()),
            404 => Err("not found".into()),
            400 | 413 | 422 => Err("Invalid synthetic issue or field combination".into()),
            _ => Err("Simulator unavailable".into()),
        }
    }

    async fn search(
        &self,
        project: &str,
        issue_type: &str,
        fields: &[String],
        resolved: bool,
        mut limit: usize,
        predicate: &str,
    ) -> Result<Vec<Issue>, String> {
        if !name(project)
            || issue_type.trim().is_empty()
            || issue_type
                .chars()
                .any(|c| c.is_control() || matches!(c, '"' | '\\'))
        {
            return Err("Invalid Jira project or issue type".into());
        }
        let columns = columns(fields)?;
        let (resolution, order) = if resolved {
            ("NOT EMPTY", "ASC")
        } else {
            ("EMPTY", "DESC")
        };
        // User clauses are always subordinate to the profile context.
        let filter = crate::filter::parse(predicate, project)?;
        let extra = if predicate.trim().is_empty() {
            String::new()
        } else if resolved {
            format!(" AND ({predicate})")
        } else {
            return Err("History filters require resolved issues".into());
        };
        let jql = format!(
            r#"project = "{project}" AND issuetype = "{issue_type}" AND resolution IS {resolution}{extra} ORDER BY created {order}, key {order}"#
        );
        let mut issues = Vec::new();
        let mut ids = BTreeSet::new();

        let cloud = self.remote.as_ref().is_some_and(|c| c.cloud());
        let mut cursor = String::new();
        let mut tokens = BTreeSet::new();
        let mut expected = None;
        while issues.len() < limit {
            let start = issues.len();
            let size = if resolved { 500 } else { PAGE_SIZE }.min(limit - start);
            let page: Page = if cloud {
                let size = size.min(100).to_string();
                let mut params = vec![
                    ("fields", columns.as_str()),
                    ("jql", jql.as_str()),
                    ("maxResults", size.as_str()),
                ];
                if !cursor.is_empty() {
                    params.push(("nextPageToken", &cursor))
                }
                let mut page: Value = self.get("search/jql", &params).await?;
                let rows: Vec<Raw> = serde_json::from_value(page["issues"].take())
                    .map_err(|_| "Invalid Jira page")?;
                cursor = page["nextPageToken"].as_str().unwrap_or("").to_string();
                if cursor.is_empty() {
                    if page["isLast"] == false {
                        return Err("Missing Jira page token".into());
                    }
                    limit = limit.min(start + rows.len());
                } else if !tokens.insert(cursor.clone()) {
                    return Err("Repeated Jira page token".into());
                }
                Page {
                    start,
                    total: usize::MAX,
                    issues: rows,
                }
            } else {
                self.get(
                    "search",
                    &[
                        ("fields", &columns),
                        ("jql", &jql),
                        ("startAt", &start.to_string()),
                        ("maxResults", &size.to_string()),
                    ],
                )
                .await?
            };
            limit = limit.min(page.total);
            if expected
                .replace(page.total)
                .is_some_and(|n| n != page.total)
                || start + page.issues.len() > limit
                || page.start != start
                || page.issues.len() > size
                || (page.issues.is_empty() && start < limit)
            {
                return Err("Inconsistent Jira pagination".into());
            }
            for raw in page.issues {
                let unresolved = raw
                    .fields
                    .get("resolution")
                    .ok_or("Missing resolution field")?
                    .is_null();
                let issue = normalize(raw, project, &columns)?;
                if issue.issue_type != issue_type
                    || unresolved == resolved
                    || !filter.matches(&issue)
                    || !ids.insert(issue.key.clone())
                {
                    return Err("Duplicate or out-of-scope Jira search result".into());
                }
                issues.push(issue);
            }
        }
        issues.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.key.cmp(&b.key)));
        Ok(issues)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn metadata_checks_field_shapes_and_options() {
        let mut meta: ProjectMeta = serde_json::from_value(json!({
            "key":"TEST","name":"Example","issue_types":["Incident"],"features":["summary"],
            "fields":[{"id":"components","name":"Components","multiple":true,"options":["net"]}],
            "combinations":[{"components":["net"]}]
        }))
        .unwrap();
        assert!(meta.valid());
        for invalid in [json!("net"), json!(["other"]), json!([])] {
            meta.combinations[0].insert("components".into(), invalid);
            assert!(!meta.valid());
        }
        meta.combinations[0].clear();
        assert!(!meta.valid());
    }

    #[test]
    fn limits_fields_and_scope() {
        assert!(!scoped("STD", "LAB-1"));
        assert!(!scoped("STD", "STD-1/../LAB-1"));
        assert!(columns(&["*all".into()]).is_err());
        let raw = || Raw {
            version: None,
            key: "STD-1".into(),
            fields: json!({"project":{"key":"STD"}, "issuetype":{"name":"Incident"},
                "created":"2025-01-01T10:00:00.000+0700", "components":[{"id":"net","name":"Network"}],
                "customfield_101":{"id":"access","value":"Visible"}, "other":"unrequested"}),
        };
        assert!(normalize(raw(), "LAB", "components").is_err());
        let issue = normalize(raw(), "STD", "components,customfield_101").unwrap();
        assert_eq!(
            issue.fields,
            json!({"components":["net"],"customfield_101":"access"})
        );
        assert_eq!(issue.created.to_rfc3339(), "2025-01-01T03:00:00+00:00");
    }

    #[tokio::test]
    #[ignore = "start python examples/jira/mock.py on loopback first"]
    async fn synthetic_jira_pages() {
        let jira = Jira {
            remote: None,
            client: Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .build()
                .unwrap(),
            base: "http://127.0.0.1:8790".into(),
            token: None,
        };
        let catalog = jira.metadata().await.unwrap();
        for (project, count) in [("STD", 16), ("LAB", 24), ("OPS", 32), ("DESK", 16)] {
            let meta = catalog
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["key"] == project)
                .unwrap();
            let fields: Vec<_> = meta["fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(|field| field["id"].as_str().unwrap().to_string())
                .collect();
            let history = jira.history(project, "Incident", &fields).await.unwrap();
            assert_eq!(history.len(), count);
            let combos = meta["combinations"].as_array().unwrap();
            for issue in &history {
                assert!(
                    combos
                        .iter()
                        .any(|combo| fields.iter().all(|id| combo[id] == issue.fields[id]))
                );
            }
            if project == "OPS" {
                assert_eq!(fields.len(), 3);
                assert_eq!(combos.len(), 5);
                assert!(
                    history
                        .iter()
                        .all(|issue| issue.fields["customfield_203"] != "refunds")
                );
                assert_eq!(
                    history
                        .iter()
                        .filter(|issue| issue.fields["labels"][1] == "priority")
                        .count(),
                    16
                );
            }
            let fresh = jira.incoming(project, "Incident", &fields).await.unwrap();
            assert_eq!(fresh.len(), 5);
            assert!(fresh.windows(2).all(|a| a[0].created < a[1].created));
            let item = jira
                .issue(project, &format!("{project}-101"), &fields)
                .await
                .unwrap();
            assert_eq!(fresh[0].key, item.key);
            assert_eq!(item.fields["labels"], json!(["vpn"]));
        }
    }
}
