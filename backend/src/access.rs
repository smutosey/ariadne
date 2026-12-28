//! Local accounts and independently scoped API credentials.
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::http::{HeaderMap, header};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio_postgres::{Client, NoTls};

pub fn random_id() -> String {
    let mut secret = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut secret);
    digest(&secret)
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    View,
    Configure,
    Train,
    Models,
    Check,
    Inbox,
    Classify,
    Search,
    Stats,
    Results,
    Manage,
    Schedule,
    System,
}
const SCOPES: &[Scope] = &[
    Scope::View,
    Scope::Configure,
    Scope::Train,
    Scope::Models,
    Scope::Check,
    Scope::Inbox,
    Scope::Classify,
    Scope::Search,
    Scope::Stats,
    Scope::Results,
    Scope::Manage,
];
type Roles = BTreeMap<String, String>;
const ROLES: &[&str] = &["project_admin", "ml_engineer", "operator", "viewer"];
const RESERVED: &[&str] = &["admin", "operator", "viewer"];
const AUTH: &str = "authentication required";
pub(crate) const SCHEMA: &str = "BEGIN;
SELECT pg_advisory_xact_lock(716549, 3);
CREATE TABLE IF NOT EXISTS ariadne.accounts (
    username text PRIMARY KEY CHECK(username NOT IN ('admin','operator','viewer')),
    password_hash text NOT NULL,
    roles jsonb NOT NULL,
    enabled boolean NOT NULL,
    revision bigint NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS ariadne.api_tokens (
    id text PRIMARY KEY,
    name text NOT NULL,
    projects text[] NOT NULL,
    scopes jsonb NOT NULL,
    token_hash text UNIQUE NOT NULL,
    expires_at timestamptz NOT NULL
);
COMMIT;";
const DB: &str = "database unavailable";

fn group_roles(groups: &[String], keys: &[String]) -> Result<Roles, String> {
    let mut roles = Roles::new();
    for group in groups {
        let Some(value) = group.strip_prefix("ariadne:") else {
            continue;
        };
        let (key, role) = value.split_once(':').ok_or("denied")?;
        if !keys.iter().any(|k| k == key)
            || !ROLES.contains(&role)
            || roles.insert(key.into(), role.into()).is_some()
        {
            return Err("denied".into());
        }
    }
    if roles.is_empty() {
        return Err("denied".into());
    }
    Ok(roles)
}

#[test]
fn oidc_groups_do_not_grant_global_or_ambiguous_access() {
    let keys = ["STD".into(), "LAB".into()];
    for bad in [
        vec![],
        vec!["admin"],
        vec!["ariadne:STD:admin"],
        vec!["ariadne:OTHER:viewer"],
        vec!["ariadne:STD:viewer", "ariadne:STD:operator"],
    ] {
        assert!(
            group_roles(
                &bad.into_iter().map(String::from).collect::<Vec<_>>(),
                &keys
            )
            .is_err()
        );
    }
    let roles = group_roles(
        &["ariadne:STD:operator".into(), "ariadne:LAB:viewer".into()],
        &keys,
    )
    .unwrap();
    let id = Identity::new("oidc:example", &keys, roles, None);
    assert!(id.allows("STD", Scope::Check));
    assert!(!id.allows("LAB", Scope::Check));
    assert!(!id.allows("STD", Scope::System));
}

fn permits(role: &str, scope: Scope) -> bool {
    use Scope::*;
    if role == "admin" {
        return true;
    }
    if !ROLES.contains(&role) {
        return false;
    }
    match scope {
        View | Stats | Results => true,
        Configure => role == "project_admin",
        Train | Models | Manage => role == "ml_engineer",
        Check | Inbox | Classify | Search => role == "operator",
        Schedule | System => false,
    }
}

#[derive(Clone)]
pub struct Identity {
    pub user: String,
    display: Option<String>,
    pub role: String,
    pub projects: Vec<String>,
    roles: Roles,
    revision: Option<i64>,
}
impl Identity {
    fn new(user: &str, projects: &[String], roles: Roles, revision: Option<i64>) -> Self {
        let projects: Vec<_> = projects
            .iter()
            .filter(|k| roles.contains_key(*k))
            .cloned()
            .collect();
        let role = projects
            .first()
            .and_then(|k| roles.get(k))
            .cloned()
            .unwrap_or_else(|| user.into());
        Self {
            user: user.into(),
            display: None,
            role,
            projects,
            roles,
            revision,
        }
    }
    pub fn public(&self) -> Value {
        let mut data =
            json!({"user":self.user,"role":self.role,"projects":self.projects,"roles":self.roles});
        if let Some(name) = &self.display {
            data["display"] = json!(name);
        }
        data
    }
    fn allows(&self, key: &str, scope: Scope) -> bool {
        self.projects.iter().any(|k| k == key)
            && self.roles.get(key).is_some_and(|role| permits(role, scope))
    }
}
async fn hash(password: String) -> Result<String, String> {
    if password.chars().count() < 16 || password.len() > 1024 {
        return Err("Use at least 16 characters and at most 1024 bytes".into());
    }
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut rand::rngs::OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|p| p.to_string())
            .map_err(|_| "Password hashing failed".to_owned())
    })
    .await
    .map_err(|_| "Password hashing failed")?
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Account {
    #[serde(default)]
    create_only: bool,
    user: String,
    password: Option<String>,
    enabled: bool,
    roles: Roles,
}
impl Account {
    fn validate(&self, projects: &[String]) -> Result<(), String> {
        if self.user.is_empty()
            || self.user.len() > 64
            || !self
                .user
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-_.".contains(&c))
            || RESERVED.contains(&self.user.as_str())
        {
            return Err("Use a non-reserved lowercase account name (a-z, 0-9, -, _, .)".into());
        }
        if (self.enabled && self.roles.is_empty())
            || self
                .roles
                .iter()
                .any(|(k, r)| !projects.contains(k) || !ROLES.contains(&r.as_str()))
        {
            return Err("Invalid project roles".into());
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Grant {
    name: String,
    projects: Vec<String>,
    scopes: Vec<Scope>,
    days: i32,
}
impl Grant {
    fn validate(&self, projects: &[String]) -> Result<(), String> {
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.projects.is_empty()
            || self.scopes.is_empty()
            || !self.projects.iter().all(|k| projects.contains(k))
            || !self.scopes.iter().all(|s| SCOPES.contains(s))
            || !(1..=365).contains(&self.days)
        {
            return Err("Invalid name, projects, scopes or lifetime".into());
        }
        Ok(())
    }
}

pub struct Access {
    db: Client,
    projects: Vec<String>,
    users: Vec<(Identity, String)>,
    sessions: Mutex<HashMap<String, (Instant, Identity)>>,
    failures: Mutex<Vec<Instant>>,
    passwords: tokio::sync::Semaphore,
}
impl Access {
    pub(crate) fn disconnected(&self) -> bool {
        self.db.is_closed()
    }
    pub async fn from_env(projects: &[String]) -> Result<Self, String> {
        let mut users = vec![];
        for &name in RESERVED {
            let base = format!("ARIADNE_{}", name.to_uppercase());
            let Ok(password) = std::env::var(format!("{base}_PASSWORD")) else {
                if name == "admin" {
                    return Err("Set ARIADNE_ADMIN_PASSWORD (at least 16 characters)".into());
                }
                continue;
            };
            let keys = std::env::var(format!("{base}_PROJECTS")).unwrap_or_default();
            let roles = projects
                .iter()
                .filter(|k| name == "admin" || keys.split(',').any(|s| s.trim() == *k))
                .map(|k| (k.clone(), name.into()))
                .collect();
            users.push((
                Identity::new(name, projects, roles, None),
                hash(password).await?,
            ));
        }
        Self::connect(
            &std::env::var("ARIADNE_DATABASE_URL").map_err(|_| DB)?,
            projects,
            users,
        )
        .await
    }
    async fn connect(
        url: &str,
        projects: &[String],
        users: Vec<(Identity, String)>,
    ) -> Result<Self, String> {
        let (db, connection) = tokio_postgres::connect(url, NoTls).await.map_err(|_| DB)?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        db.batch_execute(SCHEMA).await.map_err(|_| DB)?;
        Ok(Self {
            db,
            projects: projects.to_vec(),
            users,
            sessions: Mutex::default(),
            failures: Mutex::default(),
            passwords: tokio::sync::Semaphore::new(2),
        })
    }
    // Keep bundled profile order, then append projects created through setup.
    pub(crate) async fn keys(&self) -> Result<Vec<String>, String> {
        let mut keys = self.projects.clone();
        let rows = self.db.query("SELECT project_key FROM ariadne.projects WHERE NOT (project_key = ANY($1)) ORDER BY project_key", &[&keys]).await.map_err(|_|DB)?;
        keys.extend(rows.into_iter().map(|row| row.get::<_, String>(0)));
        Ok(keys)
    }
    async fn refresh_admin(&self, mut id: Identity) -> Result<Identity, String> {
        if id.user == "admin" {
            id.projects = self.keys().await?;
            id.roles = id
                .projects
                .iter()
                .map(|k| (k.clone(), "admin".into()))
                .collect();
        }
        Ok(id)
    }
    pub async fn login(&self, user: &str, password: &str) -> Result<(Identity, String), String> {
        let _permit = self
            .passwords
            .try_acquire()
            .map_err(|_| "too many attempts")?;
        {
            let mut failures = self.failures.lock().map_err(|_| "denied")?;
            failures.retain(|t| t.elapsed() < Duration::from_secs(60));
            if failures.len() >= 10 {
                return Err("too many attempts".into());
            }
        }
        let mut found = self.users.iter().find(|(i, _)| i.user == user).cloned();
        if found.is_none()
            && let Some(row) = self.db.query_opt(
            "SELECT roles,revision,password_hash FROM ariadne.accounts WHERE username=$1 AND enabled",
            &[&user],
            ).await.map_err(|_| DB)?
        {
            let roles=serde_json::from_value(row.get(0)).map_err(|_|"denied")?;
            found=Some((Identity::new(user,&self.keys().await?,roles,Some(row.get(1))),row.get(2)));
        }
        // Keep unknown accounts on the same password verification path.
        let (id, phc) = found
            .map(|(i, h)| (Some(i), h))
            .unwrap_or_else(|| (None, self.users[0].1.clone()));
        let password = password.to_owned();
        let verified = tokio::task::spawn_blocking(move || {
            PasswordHash::new(&phc).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &hash)
                    .is_ok()
            })
        })
        .await
        .map_err(|_| "denied")?;
        let Some(id) = id.filter(|_| verified) else {
            self.failures
                .lock()
                .map_err(|_| "denied")?
                .push(Instant::now());
            return Err(AUTH.into());
        };
        let id = self.refresh_admin(id).await?;
        self.issue_session(id, Duration::from_secs(8 * 3600))
    }
    pub(crate) async fn federated(
        &self,
        subject: &str,
        display: String,
        groups: &[String],
        ttl: Duration,
    ) -> Result<String, String> {
        let keys = self.keys().await?;
        let roles = group_roles(groups, &keys)?;
        let mut id = Identity::new(&format!("oidc:{subject}"), &keys, roles, None);
        id.display = Some(display);
        self.issue_session(id, ttl).map(|(_, token)| token)
    }
    fn issue_session(&self, id: Identity, ttl: Duration) -> Result<(Identity, String), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "denied")?;
        sessions.retain(|_, (end, _)| *end > Instant::now());
        if sessions.len() >= 128 {
            return Err("too many attempts".into());
        }
        let token = random_id();
        sessions.insert(digest(token.as_bytes()), (Instant::now() + ttl, id.clone()));
        Ok((id, token))
    }
    fn cookie(headers: &HeaderMap) -> Option<String> {
        headers
            .get(header::COOKIE)?
            .to_str()
            .ok()?
            .split(';')
            .find_map(|s| s.trim().strip_prefix("ariadne="))
            .map(|token| digest(token.as_bytes()))
    }
    pub async fn current(&self, headers: &HeaderMap) -> Result<Identity, String> {
        if headers.contains_key(header::AUTHORIZATION) {
            return Err("denied".into());
        }
        let token = Self::cookie(headers).ok_or(AUTH)?;
        let id = self
            .sessions
            .lock()
            .map_err(|_| "denied")?
            .get(&token)
            .filter(|(end, _)| *end > Instant::now())
            .map(|(_, i)| i.clone())
            .ok_or(AUTH)?;
        if let Some(rev) = id.revision
            && self
                .db
                .query_opt(
                    "SELECT 1 FROM ariadne.accounts WHERE username=$1 AND revision=$2 AND enabled",
                    &[&id.user, &rev],
                )
                .await
                .map_err(|_| DB)?
                .is_none()
        {
            self.logout(headers);
            return Err(AUTH.into());
        }
        self.refresh_admin(id).await
    }
    pub fn logout(&self, headers: &HeaderMap) {
        if let Some(token) = Self::cookie(headers)
            && let Ok(mut map) = self.sessions.lock()
        {
            map.remove(&token);
        }
    }
    pub async fn authorize(
        &self,
        h: &HeaderMap,
        key: &str,
        scope: Scope,
    ) -> Result<Identity, String> {
        if let Some(raw) = h.get(header::AUTHORIZATION) {
            let token = raw
                .to_str()
                .ok()
                .and_then(|v| v.strip_prefix("Bearer "))
                .ok_or(AUTH)?;
            let row = self
                .db
                .query_opt(
                    "SELECT id,projects,scopes FROM ariadne.api_tokens
                 WHERE token_hash=$1 AND expires_at>clock_timestamp()",
                    &[&digest(token.as_bytes())],
                )
                .await
                .map_err(|_| DB)?
                .ok_or(AUTH)?;
            let projects: Vec<String> = row.get(1);
            let scopes: Vec<Scope> = serde_json::from_value(row.get(2)).map_err(|_| "denied")?;
            if !SCOPES.contains(&scope)
                || !scopes.contains(&scope)
                || !projects.iter().any(|k| k == key)
                || !self.keys().await?.iter().any(|k| k == key)
            {
                return Err("denied".into());
            }
            return Ok(Identity {
                user: format!("token:{}", row.get::<_, String>(0)),
                display: None,
                role: "token".into(),
                projects,
                roles: Roles::new(),
                revision: None,
            });
        }
        let id = self.current(h).await?;
        if !id.allows(key, scope) {
            return Err("denied".into());
        }
        Ok(id)
    }
    pub(crate) async fn list(&self) -> Result<Value, String> {
        let mut users: Vec<_> = self
            .users
            .iter()
            .map(|(i, _)| json!({"user":i.user,"roles":i.roles,"enabled":true,"managed":false}))
            .collect();
        if let Some(admin) = users.iter_mut().find(|u| u["user"] == "admin") {
            admin["roles"] = json!(
                self.keys()
                    .await?
                    .into_iter()
                    .map(|k| (k, "admin"))
                    .collect::<BTreeMap<_, _>>()
            );
        }
        for row in self
            .db
            .query(
                "SELECT username,roles,enabled FROM ariadne.accounts ORDER BY username",
                &[],
            )
            .await
            .map_err(|_| DB)?
        {
            users.push(json!({"user":row.get::<_,String>(0),"roles":row.get::<_,Value>(1),"enabled":row.get::<_,bool>(2),"managed":true}));
        }
        let tokens: Vec<Value> = self
            .db
            .query(
                "SELECT to_jsonb(t) FROM (SELECT id,name,projects,scopes,expires_at
             FROM ariadne.api_tokens WHERE expires_at>clock_timestamp() ORDER BY name,id) t",
                &[],
            )
            .await
            .map_err(|_| DB)?
            .iter()
            .map(|row| row.get(0))
            .collect();
        Ok(json!({"users":users,"tokens":tokens,"scopes":SCOPES}))
    }
    pub(crate) async fn save(&self, input: Account) -> Result<(), String> {
        input.validate(&self.keys().await?)?;
        let roles = json!(input.roles);
        if input.create_only && input.password.is_none() {
            return Err("New accounts require a password".into());
        }
        if let Some(password)=input.password {
            let _permit=self.passwords.try_acquire().map_err(|_|"too many attempts")?;
            let phc=hash(password).await?;
            let count=self.db.execute(
                "INSERT INTO ariadne.accounts(username,password_hash,roles,enabled)
                 VALUES($1,$2,$3,$4) ON CONFLICT(username) DO UPDATE
                 SET password_hash=$2,roles=$3,enabled=$4,revision=accounts.revision+1 WHERE NOT $5",
                &[&input.user,&phc,&roles,&input.enabled,&input.create_only],
            ).await.map_err(|_|DB)?;
            if count!=1{return Err("This account already exists. Use Edit to change it.".into())}
        } else if self.db.execute(
            "UPDATE ariadne.accounts SET roles=$2,enabled=$3,revision=revision+1 WHERE username=$1",
            &[&input.user,&roles,&input.enabled],
        ).await.map_err(|_|DB)? == 0 {
            return Err("New accounts require a password".into());
        }
        Ok(())
    }
    pub(crate) async fn issue(&self, input: Grant) -> Result<String, String> {
        input.validate(&self.keys().await?)?;
        let secret = random_id();
        self.db
            .execute(
                "INSERT INTO ariadne.api_tokens (id,name,projects,scopes,token_hash,expires_at)
            VALUES($1,$2,$3,$4,$5,clock_timestamp()+make_interval(days=>$6))",
                &[
                    &random_id(),
                    &input.name,
                    &input.projects,
                    &json!(input.scopes),
                    &digest(secret.as_bytes()),
                    &input.days,
                ],
            )
            .await
            .map_err(|_| DB)?;
        Ok(secret)
    }
    pub(crate) async fn revoke(&self, id: &str) -> Result<(), String> {
        if self
            .db
            .execute("DELETE FROM ariadne.api_tokens WHERE id=$1", &[&id])
            .await
            .map_err(|_| DB)?
            == 0
        {
            return Err("not found".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Scope::*;

    #[test]
    fn roles_are_project_specific_and_closed() {
        let projects = ["STD".into(), "LAB".into()];
        let roles = Roles::from([
            ("STD".into(), "operator".into()),
            ("LAB".into(), "viewer".into()),
        ]);
        let id = Identity::new("tester", &projects, roles, Some(1));
        assert!(id.allows("STD", Check));
        assert!(id.allows("LAB", Results));
        assert!(!id.allows("LAB", Check));
        assert!(!id.allows("XXX", View));
        for scope in SCOPES.iter().chain([System, Schedule].iter()) {
            assert!(permits("admin", *scope));
            assert!(!permits("custom", *scope));
            let read = matches!(scope, View | Stats | Results);
            assert_eq!(permits("viewer", *scope), read);
            assert_eq!(
                permits("operator", *scope),
                read || matches!(scope, Check | Inbox | Classify | Search)
            );
            assert_eq!(
                permits("ml_engineer", *scope),
                read || matches!(scope, Train | Models | Manage)
            );
            assert_eq!(
                permits("project_admin", *scope),
                read || matches!(scope, Configure)
            );
        }
    }

    #[test]
    fn grant_validation_rejects_escalation() {
        let projects = vec!["STD".into()];
        let mut grant = Grant {
            name: "test".into(),
            projects: projects.clone(),
            scopes: vec![Classify],
            days: 30,
        };
        assert!(grant.validate(&projects).is_ok());
        grant.projects.push("LAB".into());
        assert!(grant.validate(&projects).is_err());
        grant.projects.pop();
        grant.days = 0;
        assert!(grant.validate(&projects).is_err());
        grant.days = 1;
        for scopes in [vec![System], vec![Schedule], vec![]] {
            grant.scopes = scopes;
            assert!(grant.validate(&projects).is_err());
        }
        let mut input = Account {
            create_only: false,
            user: "admin".into(),
            password: None,
            roles: Roles::from([("STD".into(), "viewer".into())]),
            enabled: true,
        };
        assert!(input.validate(&projects).is_err());
        input.user = "tester".into();
        for role in ["custom", "admin"] {
            input.roles.insert("STD".into(), role.into());
            assert!(input.validate(&projects).is_err());
        }
    }

    #[tokio::test]
    #[ignore = "requires an isolated ARIADNE_TEST_DATABASE_URL"]
    async fn database_credentials_are_scoped_and_revocable() {
        let url = std::env::var("ARIADNE_TEST_DATABASE_URL").unwrap();
        let _store = crate::workstore::connect(&url).await.unwrap();
        let projects = vec!["STD".into(), "LAB".into()];
        let admin = Identity::new(
            "admin",
            &projects,
            Roles::from([("STD".into(), "admin".into())]),
            None,
        );
        let auth = Access::connect(
            &url,
            &projects,
            vec![(admin, hash(random_id()).await.unwrap())],
        )
        .await
        .unwrap();
        let user = random_id();
        let password = random_id();
        let account = |enabled, password| Account {
            create_only: false,
            user: user.clone(),
            roles: Roles::from([("STD".into(), "operator".into())]),
            enabled,
            password,
        };
        auth.save(account(true, Some(password.clone())))
            .await
            .unwrap();
        let mut duplicate = account(true, Some(random_id()));
        duplicate.create_only = true;
        assert!(auth.save(duplicate).await.is_err());
        let (_, session) = auth.login(&user, &password).await.unwrap();
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            format!("ariadne={session}").parse().unwrap(),
        );
        assert!(auth.authorize(&h, "STD", Check).await.is_ok());
        assert!(auth.authorize(&h, "LAB", Check).await.is_err());
        let mut updated = account(true, None);
        updated.roles.insert("STD".into(), "viewer".into());
        auth.save(updated).await.unwrap();
        assert!(auth.current(&h).await.is_err());
        auth.save(account(false, None)).await.unwrap();
        assert!(auth.login(&user, &password).await.is_err());

        let grant = || Grant {
            name: user.clone(),
            projects: vec!["STD".into()],
            scopes: vec![Classify],
            days: 1,
        };
        let secret = auth.issue(grant()).await.unwrap();
        let listed = auth.list().await.unwrap();
        assert!(!listed.to_string().contains(&password));
        assert!(!listed.to_string().contains(&secret));
        assert!(!listed.to_string().contains(&digest(secret.as_bytes())));
        let id = listed["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == user)
            .unwrap()["id"]
            .as_str()
            .unwrap();
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {secret}").parse().unwrap(),
        );
        assert!(auth.current(&h).await.is_err());
        assert!(auth.authorize(&h, "STD", Classify).await.is_ok());
        for scope in [Train, Search, View, Models, System] {
            assert!(auth.authorize(&h, "STD", scope).await.is_err());
        }
        assert!(auth.authorize(&h, "LAB", Classify).await.is_err());
        auth.revoke(id).await.unwrap();
        assert!(auth.authorize(&h, "STD", Classify).await.is_err());
        let expired = auth.issue(grant()).await.unwrap();
        auth.db
            .execute(
                "UPDATE ariadne.api_tokens SET expires_at=now() WHERE name=$1",
                &[&user],
            )
            .await
            .unwrap();
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {expired}").parse().unwrap(),
        );
        assert!(auth.authorize(&h, "STD", Classify).await.is_err());
        auth.db
            .execute("DELETE FROM ariadne.api_tokens WHERE name=$1", &[&user])
            .await
            .unwrap();
        auth.db
            .execute("DELETE FROM ariadne.accounts WHERE username=$1", &[&user])
            .await
            .unwrap();
    }
}
