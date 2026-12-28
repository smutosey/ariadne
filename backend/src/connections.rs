//! Admin-only Jira connections. Encrypted accounts and optional deployment aliases.
use super::*;
#[path = "jira_vault.rs"]
mod vault;
use reqwest::{Client, StatusCode as Http};
use serde::Serialize;
use vault::{ALIAS, Vault};

const DB: &str = "database unavailable";
const INVALID: &str = "Invalid connection settings";
const DENIED: &str = "Destination or credential not configured";
const BAD: &str = "Unexpected Jira response";
const PERMS: [&str; 4] = [
    "BROWSE_PROJECTS",
    "EDIT_ISSUES",
    "ADD_COMMENTS",
    "TRANSITION_ISSUES",
];

pub(super) async fn init(db: &Store) -> Result<(), String> {
    db.client.batch_execute("CREATE TABLE IF NOT EXISTS ariadne.jira_connections (
 id text PRIMARY KEY, rev bigint NOT NULL, config jsonb NOT NULL,
 report jsonb, checked timestamptz); ALTER TABLE ariadne.jira_connections ADD COLUMN IF NOT EXISTS sealed bytea; CREATE UNIQUE INDEX IF NOT EXISTS jira_connection_names ON ariadne.jira_connections(lower(config->>'name'))").await.map_err(|_|DB.to_owned())
}
pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/connections", get(list).post(save))
        .route("/api/connections/yaml", post(yaml))
        .route("/api/connections/{id}/check", post(check))
        .route("/api/connections/{id}/remove", post(remove))
        .route("/api/connections/{id}/edit", post(edit))
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Config {
    name: String,
    url: String,
    kind: String,
    auth: String,
    credential: String,
    custom_ca: bool,
    timeout: u64,
    retries: u8,
    mode: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    url: String,
    credential: String,
    #[serde(default)]
    secret: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    ca: String,
    #[serde(default)]
    write: bool,
}
fn targets() -> Result<Vec<Target>, String> {
    let raw = std::env::var("ARIADNE_JIRA_TARGETS").unwrap_or_default();
    let mut entries: Vec<Target> = if raw.is_empty() {
        vec![]
    } else {
        serde_json::from_str(&raw).map_err(|_| "Invalid Jira targets")?
    };
    let fixture =
        std::env::var("ARIADNE_JIRA_URL").unwrap_or_else(|_| "http://127.0.0.1:8790".into());
    if entries.iter().any(|t| {
        !t.url.starts_with("https://")
            || matches!(t.credential.as_str(), "fixture" | ALIAS)
            || t.credential.is_empty()
    }) {
        return Err(INVALID.into());
    }
    entries.insert(
        0,
        Target {
            url: fixture,
            credential: "fixture".into(),
            secret: String::new(),
            username: String::new(),
            ca: String::new(),
            write: false,
        },
    );
    Ok(entries)
}
fn write_urls() -> Vec<String> {
    std::env::var("ARIADNE_JIRA_WRITE_URLS")
        .unwrap_or_default()
        .split_whitespace()
        .filter(|s| s.starts_with("https://"))
        .map(str::to_owned)
        .collect()
}
impl vault::Credentials {
    fn target(self, c: &Config) -> Result<Target, String> {
        if !c.url.starts_with("https://") {
            return Err("Use HTTPS for manual connections".into());
        }
        if self.username.len() > 320
            || self.secret.len() > 8192
            || self.ca.len() > 65536
            || self.username.chars().any(char::is_control)
            || self.secret.chars().any(char::is_control)
            || self.username.trim() != self.username
            || (c.auth != "basic" && !self.username.is_empty())
            || (c.auth != "none" && self.secret.trim().is_empty())
            || (c.auth == "bearer" && !self.secret.bytes().all(|b| b.is_ascii_graphic()))
            || c.custom_ca == self.ca.is_empty()
            || self.ca.contains("PRIVATE KEY")
        {
            return Err(INVALID.into());
        }
        let write = write_urls().contains(&c.url);
        Ok(Target {
            url: c.url.clone(),
            credential: ALIAS.into(),
            username: self.username,
            secret: self.secret,
            ca: self.ca,
            write,
        })
    }
}
pub(crate) struct Connection {
    config: Config,
    target: Target,
    client: Client,
}
impl Config {
    fn validate(&self) -> Result<(), String> {
        let url = reqwest::Url::parse(&self.url).map_err(|_| INVALID)?;
        if self.name.trim().is_empty()
            || self.name.len() > 100
            || self.name.trim() != self.name
            || self.name.chars().any(char::is_control)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.as_str().trim_end_matches('/') != self.url
            || !url.has_host()
            || self.url.contains('@')
            || self.url.len() > 1024
            || !matches!(url.scheme(), "http" | "https")
            || !matches!(self.auth.as_str(), "none" | "basic" | "bearer")
            || !matches!(self.kind.as_str(), "server" | "dc" | "cloud")
            || !(1..=60).contains(&self.timeout)
            || self.retries > 3
            || !matches!(self.mode.as_str(), "read" | "dry" | "write")
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    fn for_save(mut self, targets: Vec<Target>) -> Result<Self, String> {
        self.url = self.url.trim().trim_end_matches('/').to_owned();
        self.validate()?;
        if self.credential.is_empty() {
            if self.mode == "write" || self.custom_ca {
                return Err(INVALID.into());
            }
            return Ok(self);
        }
        Ok(self.connect(targets)?.config)
    }
    fn connect(self, targets: Vec<Target>) -> Result<Connection, String> {
        self.validate()?;
        if self.credential.is_empty() {
            return Err(DENIED.into());
        }
        let mut matching = targets
            .into_iter()
            .filter(|t| self.url == t.url && self.credential == t.credential);
        let target = matching.next().ok_or(DENIED)?;
        if matching.next().is_some() || (self.mode == "write" && !target.write) {
            return Err("Connection policy forbids this operation".into());
        }
        match self.auth.as_str() {
            "none" if target.secret.is_empty() => (),
            "basic"
                if !target.secret.is_empty()
                    && !target.username.is_empty()
                    && !target.username.contains(':') => {}
            "bearer" if !target.secret.is_empty() && target.username.is_empty() => (),
            _ => return Err("Credential does not match authentication method".into()),
        }
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(self.timeout));
        if self.custom_ca {
            let roots = reqwest::Certificate::from_pem_bundle(target.ca.as_bytes())
                .map_err(|_| "Invalid CA bundle")?;
            if roots.is_empty() {
                return Err("Missing CA bundle".into());
            }
            for root in roots {
                builder = builder.add_root_certificate(root)
            }
        }
        Ok(Connection {
            config: self,
            target,
            client: builder.build().map_err(|_| "Invalid client settings")?,
        })
    }
}
impl Connection {
    async fn request(&self, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let c = &self.config;
        let version = if c.kind == "cloud" { 3 } else { 2 };
        let url = format!("{}/rest/api/{version}/{path}", c.url);
        for attempt in 0..=c.retries {
            let mut req = match body {
                Some(payload) if c.mode == "write" && self.target.write => {
                    self.client.put(&url).json(payload)
                }
                Some(_) => return Err("denied".into()),
                None => self.client.get(&url),
            };
            req = match c.auth.as_str() {
                "basic" => req.basic_auth(&self.target.username, Some(&self.target.secret)),
                "bearer" => req.bearer_auth(&self.target.secret),
                _ => req,
            };
            let response = req.send().await;
            let transient = match &response {
                Ok(r) => matches!(r.status().as_u16(), 502..=504),
                Err(e) => e.is_timeout() || e.is_connect(),
            };
            if body.is_none() && transient && attempt < c.retries {
                tokio::time::sleep(Duration::from_millis(250 << attempt)).await;
                continue;
            }
            let mut r = response.map_err(|e| {
                if e.is_timeout() {
                    "Jira timeout"
                } else {
                    "Network or TLS failure"
                }
            })?;
            if !r.status().is_success() {
                return Err(format!("Jira HTTP {}", r.status().as_u16()));
            }
            if body.is_some() && matches!(r.status(), Http::NO_CONTENT | Http::OK) {
                return Ok(json!({"applied":true}));
            }
            if r.status() != Http::OK {
                return Err(BAD.into());
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = r.chunk().await.map_err(|_| BAD)? {
                if bytes.len() + chunk.len() > 4_194_304 {
                    return Err("Jira response too large".into());
                }
                bytes.extend_from_slice(&chunk)
            }
            return serde_json::from_slice(&bytes).map_err(|_| BAD.into());
        }
        Err(BAD.into())
    }
    async fn permissions(&self, key: &str) -> Result<Value, String> {
        if !valid_key(key) {
            return Err("Invalid project key".into());
        }
        let raw = self
            .request(
                &format!(
                    "mypermissions?projectKey={key}&permissions={}",
                    PERMS.join(",")
                ),
                None,
            )
            .await?;
        let mut flags = json!({});
        for p in PERMS {
            flags[p] = json!(
                raw["permissions"][p]["havePermission"]
                    .as_bool()
                    .ok_or(BAD)?
            )
        }
        Ok(flags)
    }
    async fn probe(&self, key: &str) -> Result<Value, String> {
        let mut projects = Vec::new();
        let cloud = self.config.kind == "cloud";
        loop {
            let path = if cloud {
                format!("project/search?startAt={}&maxResults=100", projects.len())
            } else {
                "project".into()
            };
            let page = self.request(&path, None).await?;
            let rows = if cloud { &page["values"] } else { &page }
                .as_array()
                .ok_or(BAD)?;
            for row in rows {
                let k = row["key"].as_str().filter(|k| valid_key(k)).ok_or(BAD)?;
                projects.push(json!({"key":k,"name":row["name"].as_str().filter(|v|v.len()<=512).ok_or(BAD)?}));
            }
            if projects.len() > 5000 {
                return Err("Too many projects".into());
            }
            if !cloud || page["isLast"].as_bool().ok_or(BAD)? {
                break;
            }
            if rows.is_empty() {
                return Err(BAD.into());
            }
        }
        let key = if key.is_empty() {
            projects
                .first()
                .and_then(|p| p["key"].as_str())
                .ok_or("No visible projects")?
        } else {
            key
        };
        if !projects.iter().any(|p| p["key"] == key) {
            return Err("Project not visible".into());
        }
        let permissions = self.permissions(key).await?;
        Ok(
            json!({"ok":permissions["BROWSE_PROJECTS"]==true,"projects":projects,"project":key,"permissions":permissions}),
        )
    }
}
fn valid_key(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= 64
        && k.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}
async fn list(State(a): State<Shared>, h: HeaderMap) -> Api {
    access_api::admin(&a, &h).await?;
    let options=targets()?.into_iter().map(|t|json!({"url":t.url,"credential":t.credential,"write":t.write,"ca":!t.ca.is_empty(),"auth":if t.secret.is_empty(){"none"}else if t.username.is_empty(){"bearer"}else{"basic"}})).collect::<Vec<_>>();
    let rows=a.db.client.query("SELECT jsonb_build_object('id',id,'rev',rev,'config',config,'report',report,'checked',checked) FROM ariadne.jira_connections ORDER BY lower(config->>'name')",&[]).await.map_err(|_|DB)?;
    Ok(Json(
        json!({"write_urls":write_urls(),"vault":Vault::from_env().is_ok(),"targets":options,"items":rows.iter().map(|row|row.get::<_,Value>(0)).collect::<Vec<_>>()}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    #[serde(default)]
    clear: bool,
    credentials: Option<vault::Credentials>,
    #[serde(default)]
    id: String,
    rev: i64,
    config: Config,
}
async fn stored(a: &App, id: &str, rev: i64) -> Result<(Config, Option<Vec<u8>>), Error> {
    let row =
        a.db.client
            .query_opt(
                "SELECT config,sealed FROM ariadne.jira_connections WHERE id=$1 AND rev=$2",
                &[&id, &rev],
            )
            .await
            .map_err(|_| DB)?
            .ok_or("conflict")?;
    Ok((
        serde_json::from_value(row.get(0)).map_err(|_| INVALID)?,
        row.get(1),
    ))
}

async fn save(
    State(a): State<Shared>,
    h: HeaderMap,
    body: Result<Json<Change>, axum::extract::rejection::JsonRejection>,
) -> Api {
    access_api::admin(&a, &h).await?;
    let Json(input) = body.map_err(|_| INVALID)?;
    let create = input.id.is_empty() && input.rev == 0;
    let id = if create { random_id() } else { input.id };
    let mut c = input.config;
    c.url = c.url.trim().trim_end_matches('/').to_owned();
    c.validate()?;
    let (config, sealed) = if c.credential == ALIAS {
        let vault = Vault::from_env()?;
        let account = if let Some(new) = input.credentials {
            new
        } else {
            let (_, old) = stored(&a, &id, input.rev).await?;
            vault.open(&id, &c, old.ok_or("Enter Jira credentials")?)?
        };
        let ciphertext = vault.seal(&id, &c, &account)?;
        let t = account.target(&c)?;
        (json!(c.connect(vec![t])?.config), Some(ciphertext))
    } else {
        if input.credentials.is_some()
            || (!create && !input.clear && stored(&a, &id, input.rev).await?.1.is_some())
        {
            return Err(INVALID.into());
        }
        (json!(c.for_save(targets()?)?), None)
    };
    let _guard = a.connections.lock().await;
    if !create && in_use(&a, &id).await? {
        let (old, _) = stored(&a, &id, input.rev).await?;
        if old.url != config["url"] || old.kind != config["kind"] || config["credential"] == "" {
            return Err("Connection is in use by a project".into());
        }
    }
    let result = if create {
        a.db.client.query_opt("INSERT INTO ariadne.jira_connections(id,rev,config,sealed) VALUES ($1,1,$2,$3) RETURNING id",&[&id,&config,&sealed]).await
    } else {
        a.db.client.query_opt("UPDATE ariadne.jira_connections SET config=$3,sealed=$4,rev=rev+1,report=NULL,checked=NULL WHERE id=$1 AND rev=$2 RETURNING id",&[&id,&input.rev,&config,&sealed]).await
    };
    let row = result
        .map_err(|e| {
            if e.code() == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) {
                "Name already in use"
            } else {
                DB
            }
        })?
        .ok_or("conflict")?;
    Ok(Json(json!({"id":row.get::<_,String>(0)})))
}
#[derive(Deserialize)]
struct Revision {
    rev: i64,
    #[serde(default)]
    project: String,
}
async fn remove(
    State(a): State<Shared>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(r): Json<Revision>,
) -> Api {
    access_api::admin(&a, &h).await?;
    let _guard = a.connections.lock().await;
    if in_use(&a, &id).await? {
        return Err("Connection is in use by a project".into());
    }
    if a.db
        .client
        .execute(
            "DELETE FROM ariadne.jira_connections WHERE id=$1 AND rev=$2",
            &[&id, &r.rev],
        )
        .await
        .map_err(|_| DB)?
        != 1
    {
        return Err("conflict".into());
    }
    Ok(Json(json!({"removed":true})))
}
async fn load(a: &App, id: &str, rev: i64) -> Result<Connection, Error> {
    let (c, sealed) = stored(a, id, rev).await?;
    if c.credential == ALIAS {
        let account = Vault::from_env()?.open(id, &c, sealed.ok_or(DENIED)?)?;
        let t = account.target(&c)?;
        return Ok(c.connect(vec![t])?);
    }
    Ok(c.connect(targets()?)?)
}
async fn check(
    State(a): State<Shared>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(r): Json<Revision>,
) -> Api {
    access_api::admin(&a, &h).await?;
    let connection = load(&a, &id, r.rev).await?;
    let report =
        match tokio::time::timeout(Duration::from_secs(90), connection.probe(&r.project)).await {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => json!({"ok":false,"error":e}),
            Err(_) => json!({"ok":false,"error":"Jira timeout"}),
        };
    if a.db
        .client
        .execute(
            "UPDATE ariadne.jira_connections SET report=$3,checked=now() WHERE id=$1 AND rev=$2",
            &[&id, &r.rev, &report],
        )
        .await
        .map_err(|_| DB)?
        != 1
    {
        return Err("conflict".into());
    }
    Ok(Json(report))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    rev: i64,
    issue: String,
    fields: Value,
    #[serde(default)]
    confirm: String,
}
impl Connection {
    async fn edit(&self, e: Edit) -> Result<Value, String> {
        let (key, n) = e.issue.split_once('-').ok_or(INVALID)?;
        if !valid_key(key) || n.is_empty() || n.len() > 18 || !n.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(INVALID.into());
        }
        let apply = !e.confirm.is_empty();
        if self.config.mode == "read"
            || (apply
                && (self.config.mode != "write" || !self.target.write || e.issue != e.confirm))
        {
            return Err("denied".into());
        }
        let fields = e
            .fields
            .as_object()
            .filter(|o| !o.is_empty() && o.len() <= 16)
            .ok_or(INVALID)?;
        let perms = self.permissions(key).await?;
        if perms["BROWSE_PROJECTS"] != true || perms["EDIT_ISSUES"] != true {
            return Err("denied".into());
        }
        let path = format!("issue/{}", e.issue);
        let meta = self.request(&format!("{path}/editmeta"), None).await?;
        for name in fields.keys() {
            if !(name == "components"
                || name
                    .strip_prefix("customfield_")
                    .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())))
                || !meta["fields"][name]["operations"]
                    .as_array()
                    .is_some_and(|ops| ops.iter().any(|op| op == "set"))
            {
                return Err("Field is not editable".into());
            }
        }
        let body = json!({"fields":fields});
        if !apply {
            return Ok(json!({"applied":false,"issue":e.issue,"payload":body}));
        }
        self.request(&path, Some(&body)).await
    }
}
async fn edit(
    State(a): State<Shared>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(e): Json<Edit>,
) -> Api {
    access_api::admin(&a, &h).await?;
    let _guard = a.connections.lock().await;
    let connection = load(&a, &id, e.rev).await?;
    Ok(Json(connection.edit(e).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup(url: &str, mode: &str, write: bool) -> (Config, Target) {
        (
            Config {
                name: "Test".into(),
                url: url.into(),
                kind: "dc".into(),
                auth: "bearer".into(),
                credential: "test".into(),
                custom_ca: false,
                timeout: 2,
                retries: 1,
                mode: mode.into(),
            },
            Target {
                url: url.into(),
                credential: "test".into(),
                secret: "synthetic".into(),
                username: String::new(),
                ca: String::new(),
                write,
            },
        )
    }
    #[test]
    fn drafts_never_contact_a_destination() {
        for auth in ["none", "basic", "bearer"] {
            let (mut c, t) = setup("https://jira.invalid/", "read", false);
            c.credential.clear();
            c.auth = auth.into();
            let saved = c.for_save(vec![]).unwrap();
            assert_eq!(saved.url, "https://jira.invalid");
            assert!(saved.connect(vec![t]).is_err());
        }
    }

    #[test]
    fn destination_and_privilege_are_pinned() {
        let (mut c, t) = setup("https://jira.invalid/context", "read", false);
        c.url.push_str("/other");
        assert!(c.connect(vec![t]).is_err());
        for url in [
            "https://user:pass@jira.invalid",
            "https://jira.invalid?token=a",
            "https://jira.invalid/#test",
        ] {
            let (c, t) = setup(url, "read", false);
            assert!(c.connect(vec![t]).is_err());
        }
        let (c, t) = setup("https://jira.invalid", "write", false);
        assert!(c.connect(vec![t]).is_err());
        let (mut c, t) = setup("https://jira.invalid", "read", true);
        c.custom_ca = true;
        assert!(c.connect(vec![t]).is_err());
    }
    #[tokio::test]
    async fn permissions_preview_and_single_confirmed_write() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let writes = Arc::new(AtomicUsize::new(0));
        let counter = writes.clone();
        let app = Router::new()
            .route(
                "/rest/api/2/project",
                get(|| async { Json(json!([{"key":"ABC","name":"Example"}])) }),
            )
            .route(
                "/rest/api/2/mypermissions",
                get(|h: HeaderMap| async move {
                    assert_eq!(h["authorization"], "Bearer synthetic");
                    let mut flags = json!({});
                    for k in PERMS {
                        flags[k] = json!({"havePermission":true})
                    }
                    Json(json!({"permissions":flags}))
                }),
            )
            .route(
                "/rest/api/2/issue/ABC-1/editmeta",
                get(|| async { Json(json!({"fields":{"components":{"operations":["set"]}}})) }),
            )
            .route(
                "/rest/api/2/issue/ABC-1",
                axum::routing::put(move |Json(v): Json<Value>| async move {
                    assert_eq!(v, json!({"fields":{"components":[]}}));
                    counter.fetch_add(1, Ordering::SeqCst);
                    StatusCode::NO_CONTENT
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let edit = |confirm: &str| Edit {
            rev: 1,
            fields: json!({"components":[]}),
            issue: "ABC-1".into(),
            confirm: confirm.into(),
        };
        for mode in ["read", "dry", "write"] {
            let (c, t) = setup(&base, mode, true);
            let conn = c.connect(vec![t]).unwrap();
            assert_eq!(conn.probe("").await.unwrap()["project"], "ABC");
            assert!(conn.probe("DEF").await.is_err());
            assert_eq!(conn.edit(edit("")).await.is_ok(), mode != "read");
            assert!(conn.edit(edit("ABC-2")).await.is_err());
            assert_eq!(conn.edit(edit("ABC-1")).await.is_ok(), mode == "write");
        }
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        server.abort();
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Portable {
    config: Option<Config>,
    yaml: Option<String>,
}
async fn yaml(State(a): State<Shared>, h: HeaderMap, Json(input): Json<Portable>) -> Api {
    access_api::admin(&a, &h).await?;
    let c: Config = match (input.config, input.yaml) {
        (Some(config), None) => config,
        (None, Some(text)) if text.len() <= 16384 => {
            serde_yaml_ng::from_str(&text).map_err(|_| "Invalid connection YAML")?
        }
        _ => return Err(INVALID.into()),
    };
    c.validate()?;
    if !c.credential.is_empty() || c.custom_ca {
        return Err("Credentials and certificates cannot be imported".into());
    }
    let yaml = serde_yaml_ng::to_string(&c).map_err(|_| INVALID)?;
    Ok(Json(json!({"config":c,"yaml":yaml})))
}

async fn in_use(a: &App, id: &str) -> Result<bool, Error> {
    Ok(a.db
        .client
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM ariadne.projects WHERE profile->>'connection'=$1)",
            &[&id],
        )
        .await
        .map_err(|_| DB)?
        .get(0))
}

impl App {
    pub(super) async fn source(&self, p: &Value) -> Result<Jira, String> {
        self.source_id(p["connection"].as_str(), None).await
    }
    pub(super) async fn source_id(
        &self,
        id: Option<&str>,
        expected: Option<i64>,
    ) -> Result<Jira, String> {
        let Some(id) = id else {
            return Ok(self.jira.clone());
        };
        let row = self
            .db
            .client
            .query_opt(
                "SELECT rev FROM ariadne.jira_connections WHERE id=$1",
                &[&id],
            )
            .await
            .map_err(|_| DB)?
            .ok_or("Connection not found")?;
        let rev: i64 = row.get(0);
        if expected.is_some_and(|r| r != rev) {
            return Err("Connection changed. Reload the project list.".into());
        }
        let c = load(self, id, rev).await.map_err(|e| e.0)?;
        if c.config.credential == "fixture" {
            return Ok(self.jira.clone());
        }
        Ok(Jira::connected(c))
    }
    pub(super) async fn source_key(&self, key: &str) -> Result<Jira, String> {
        self.source(&self.db.get(key).await?.profile).await
    }
}
impl Connection {
    pub(crate) fn cloud(&self) -> bool {
        self.config.kind == "cloud"
    }
    pub(crate) async fn read(
        &self,
        resource: &str,
        params: &[(&str, &str)],
    ) -> Result<Value, String> {
        let mut url = reqwest::Url::parse("https://jira.invalid").map_err(|_| INVALID)?;
        url.query_pairs_mut().extend_pairs(params);
        let path = format!("{resource}?{}", url.query().unwrap_or_default());
        self.request(&path, None).await
    }
    pub(crate) async fn catalog(&self, key: Option<&str>) -> Result<Value, String> {
        let Some(key) = key else {
            return Ok(self.probe("").await?["projects"].take());
        };
        if self.permissions(key).await?["BROWSE_PROJECTS"] != true {
            return Err("denied".into());
        }
        let detail = self
            .request(&format!("project/{key}?expand=issueTypes"), None)
            .await?;
        if detail["key"] != key {
            return Err(BAD.into());
        }
        let kinds = detail["issueTypes"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect::<Vec<_>>();
        let raw = self.request("field", None).await?;
        let mut fields = Vec::new();
        for f in raw.as_array().ok_or(BAD)? {
            let Some(id) = f["id"].as_str() else { continue };
            if !(matches!(id, "priority" | "components" | "versions" | "fixVersions")
                || id
                    .strip_prefix("customfield_")
                    .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())))
            {
                continue;
            }
            if matches!(
                f["schema"]["type"].as_str(),
                Some("datetime" | "date" | "user" | "group" | "any")
            ) {
                continue;
            }
            fields.push(json!({"id":id,"name":f["name"].as_str().unwrap_or(id),"multiple":f["schema"]["type"]=="array","options":[]}));
        }
        if fields.is_empty() || kinds.is_empty() {
            return Err("No supported fields or issue types".into());
        }
        Ok(
            json!([{"key":key,"name":detail["name"],"issue_types":kinds,"features":["summary","description","labels"],"fields":fields,"combinations":[],"remote":true}]),
        )
    }
}
