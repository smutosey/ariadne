//! PostgreSQL persistence for a single Jira installation.
//! Mutations use one statement each so a shared client needs no transaction lock.
use serde_json::Value;
use tokio_postgres::{Client, NoTls};

pub struct Store {
    pub(crate) client: Client,
}

#[derive(Debug)]
pub struct Record {
    pub profile: Value,
    pub revision: i64,
    pub active: Option<String>,
    pub artifact: Option<String>,
    pub candidate: Option<String>,
    pub previous: Option<String>,
    pub previous_model: Option<String>,
    pub activation: Option<Value>,
    pub evaluation: Option<Value>,
}

#[derive(Debug)]
pub struct Job {
    pub issue_id: String,
    pub attempt: i64,
    pub revision: i64,
}

fn unavailable(_: tokio_postgres::Error) -> String {
    "database unavailable".into()
}

/// For a trusted local database connection. The caller supplies the URL.
pub async fn connect(url: &str) -> Result<Store, String> {
    let (mut client, connection) = tokio_postgres::connect(url, NoTls)
        .await
        .map_err(unavailable)?;
    tokio::spawn(async move {
        // Never log driver errors containing query arguments or connection details.
        let _ = connection.await;
    });
    let tx = client.transaction().await.map_err(unavailable)?;
    // A replayed ALTER TABLE still takes an exclusive lock even with IF NOT EXISTS.
    // Avoid locking application tables once the migration has committed.
    tx.batch_execute(
        "SELECT pg_advisory_xact_lock(716549, 1);
                      CREATE SCHEMA IF NOT EXISTS ariadne;
                      CREATE TABLE IF NOT EXISTS ariadne.migrations(version integer PRIMARY KEY);",
    )
    .await
    .map_err(unavailable)?;
    let version: i32 = tx
        .query_one(
            "SELECT COALESCE(max(version),0) FROM ariadne.migrations",
            &[],
        )
        .await
        .map_err(unavailable)?
        .get(0);
    if version > 15 {
        return Err("Database schema is newer than this build".into());
    }
    if version < 2 {
        tx.batch_execute(include_str!("schema.sql"))
            .await
            .map_err(unavailable)?;
        tx.execute("INSERT INTO ariadne.migrations(version) VALUES(2)", &[])
            .await
            .map_err(unavailable)?;
    }
    if version < 3 {
        tx.batch_execute(include_str!("retries.sql"))
            .await
            .map_err(unavailable)?;
    }
    if version < 4 {
        tx.batch_execute(include_str!("routing.sql"))
            .await
            .map_err(unavailable)?;
    }
    if version < 5 {
        tx.batch_execute(include_str!("relevance.sql"))
            .await
            .map_err(unavailable)?;
    }
    if version < 6 {
        tx.batch_execute(include_str!("impact.sql"))
            .await
            .map_err(unavailable)?;
    }
    if version < 7 {
        tx.batch_execute(
            "ALTER TABLE ariadne.imports ADD COLUMN input_shape jsonb;
            INSERT INTO ariadne.migrations(version) VALUES(7);",
        )
        .await
        .map_err(unavailable)?;
    }
    if version < 8 {
        tx.batch_execute(include_str!("priority.sql"))
            .await
            .map_err(unavailable)?;
    }
    if version < 9 {
        tx.batch_execute("ALTER TABLE ariadne.projects ADD COLUMN activation jsonb, ADD COLUMN evaluation jsonb;
        ALTER TABLE ariadne.audit DROP CONSTRAINT audit_action_check,
            ADD CONSTRAINT audit_action_check CHECK (action IN ('seed','save','trained','activate','rollback','activation_policy','auto_activate'));
        INSERT INTO ariadne.migrations(version) VALUES(9);").await.map_err(unavailable)?;
    }
    if version < 10 {
        tx.batch_execute(
            "CREATE TABLE ariadne.experiments(
            id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
            project_key text NOT NULL REFERENCES ariadne.projects ON DELETE CASCADE,
            revision bigint NOT NULL, recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
            report jsonb NOT NULL);
        CREATE INDEX experiment_history ON ariadne.experiments(project_key,id DESC);
        INSERT INTO ariadne.migrations(version) VALUES(10);",
        )
        .await
        .map_err(unavailable)?;
    }
    if version < 11 {
        tx.batch_execute(include_str!("labels.sql"))
            .await
            .map_err(unavailable)?;
    }
    if version < 12 {
        tx.batch_execute(r#"ALTER TABLE ariadne.projects ADD COLUMN review_policy jsonb NOT NULL DEFAULT '{"lexical":0.8,"semantic":0.94,"auto_scan":false}';
        INSERT INTO ariadne.migrations(version) VALUES(12);"#).await.map_err(unavailable)?;
    }
    if version < 13 {
        tx.batch_execute("CREATE TABLE IF NOT EXISTS ariadne.search_settings(
            project_key text PRIMARY KEY REFERENCES ariadne.projects, polling boolean NOT NULL, edited_by text);
            ALTER TABLE ariadne.search_settings ADD COLUMN mode text NOT NULL DEFAULT 'hybrid'
                CHECK(mode IN ('training','schedule','events','hybrid'));
            UPDATE ariadne.search_settings SET mode='schedule' WHERE NOT polling;
            INSERT INTO ariadne.migrations(version) VALUES(13);").await.map_err(unavailable)?;
    }
    if version < 14 {
        tx.batch_execute(
            "ALTER TABLE ariadne.audit ADD COLUMN changed_sections text[];
             INSERT INTO ariadne.migrations(version) VALUES(14);",
        )
        .await
        .map_err(unavailable)?;
    }
    if version < 15 {
        tx.batch_execute(
            "ALTER TABLE ariadne.imports ADD COLUMN desk_deferred boolean NOT NULL DEFAULT false;
             INSERT INTO ariadne.migrations(version) VALUES(15);",
        )
        .await
        .map_err(unavailable)?;
    }
    tx.commit().await.map_err(unavailable)?;
    Ok(Store { client })
}

enum Change<'a> {
    Save(&'a Value),
    Trained {
        artifact: &'a str,
        model: &'a str,
        evaluation: Option<&'a Value>,
        profile: Option<&'a Value>,
        experiment: Option<&'a Value>,
    },
    Policy(Option<&'a Value>),
    Activate(&'a str),
    Rollback,
}

impl Store {
    pub async fn seed(&self, key: &str, profile: &Value) -> Result<(), String> {
        self.create_project(key, profile, "system")
            .await
            .map(|_| ())
    }

    pub(crate) async fn create_project(
        &self,
        key: &str,
        profile: &Value,
        actor: &str,
    ) -> Result<bool, String> {
        let inserted = self
            .client
            .execute(
                "WITH created AS (
                 INSERT INTO ariadne.projects(project_key, profile) VALUES ($1, $2)
                 ON CONFLICT (project_key) DO NOTHING RETURNING project_key, revision
             )
             INSERT INTO ariadne.audit(project_key, revision, actor, action)
             SELECT project_key, revision, $3, 'seed' FROM created",
                &[&key, profile, &actor],
            )
            .await
            .map_err(unavailable)?;
        Ok(inserted == 1)
    }

    pub async fn get(&self, key: &str) -> Result<Record, String> {
        let row = self
            .client
            .query_opt(
                "SELECT profile, revision, active, artifact, candidate, previous, previous_model, activation, evaluation
             FROM ariadne.projects WHERE project_key = $1",
                &[&key],
            )
            .await
            .map_err(unavailable)?
            .ok_or("not found")?;
        Ok(Record {
            profile: row.try_get(0).map_err(unavailable)?,
            revision: row.try_get(1).map_err(unavailable)?,
            active: row.try_get(2).map_err(unavailable)?,
            artifact: row.try_get(3).map_err(unavailable)?,
            candidate: row.try_get(4).map_err(unavailable)?,
            previous: row.try_get(5).map_err(unavailable)?,
            previous_model: row.try_get(6).map_err(unavailable)?,
            activation: row.get(7),
            evaluation: row.get(8),
        })
    }

    pub async fn save(
        &self,
        key: &str,
        revision: i64,
        profile: &Value,
        user: &str,
    ) -> Result<(), String> {
        self.apply(key, revision, user, Change::Save(profile)).await
    }

    pub(crate) async fn policy(
        &self,
        key: &str,
        revision: i64,
        policy: Option<&Value>,
        user: &str,
    ) -> Result<(), String> {
        self.apply(key, revision, user, Change::Policy(policy))
            .await
    }

    #[cfg(test)]
    pub(crate) async fn evaluated(
        &self,
        key: &str,
        revision: i64,
        artifact: &str,
        model: &str,
        user: &str,
        evaluation: &Value,
    ) -> Result<(), String> {
        self.apply(
            key,
            revision,
            user,
            Change::Trained {
                artifact,
                model,
                evaluation: Some(evaluation),
                profile: None,
                experiment: None,
            },
        )
        .await
    }

    pub(crate) async fn experiment(
        &self,
        key: &str,
        revision: i64,
        user: &str,
        report: &Value,
        profile: Option<&Value>,
        evaluation: Option<&Value>,
    ) -> Result<(), String> {
        let artifact = report["artifact"].as_str().ok_or("Missing artifact")?;
        let model = report["target"].as_str().ok_or("Missing model")?;
        self.apply(
            key,
            revision,
            user,
            Change::Trained {
                artifact,
                model,
                evaluation,
                profile,
                experiment: Some(report),
            },
        )
        .await
    }

    pub async fn trained(
        &self,
        key: &str,
        revision: i64,
        artifact: &str,
        model: &str,
        user: &str,
    ) -> Result<(), String> {
        self.apply(
            key,
            revision,
            user,
            Change::Trained {
                artifact,
                model,
                evaluation: None,
                profile: None,
                experiment: None,
            },
        )
        .await
    }

    pub async fn activate(
        &self,
        key: &str,
        revision: i64,
        model: &str,
        user: &str,
    ) -> Result<(), String> {
        self.apply(key, revision, user, Change::Activate(model))
            .await
    }

    pub async fn rollback(&self, key: &str, revision: i64, user: &str) -> Result<(), String> {
        self.apply(key, revision, user, Change::Rollback).await
    }

    // The caller verifies the artifact and checks model membership before CAS.
    async fn apply(
        &self,
        key: &str,
        revision: i64,
        user: &str,
        change: Change<'_>,
    ) -> Result<(), String> {
        let mut run = None;
        let (action, profile, artifact, model, details) = match change {
            Change::Policy(policy) => ("activation_policy", None, None, None, policy),
            Change::Save(p) => ("save", Some(p), None, None, None),
            Change::Trained {
                artifact,
                model,
                evaluation,
                experiment,
                profile,
            } => {
                run = experiment;
                let action = if evaluation.is_some_and(|e| e["result"] == "passed") {
                    "auto_activate"
                } else {
                    "trained"
                };
                (action, profile, Some(artifact), Some(model), evaluation)
            }
            Change::Activate(model) => ("activate", None, None, Some(model), None),
            Change::Rollback => ("rollback", None, None, None, None),
        };
        let row = self
            .client
            .query_one(
                "WITH changed AS (
                UPDATE ariadne.projects SET
                    profile = COALESCE($4::jsonb, profile),
                    activation = CASE WHEN $3='activation_policy' THEN $8::jsonb
                        WHEN $3 IN ('trained','auto_activate') THEN activation END,
                    evaluation = CASE WHEN $3 IN ('trained','auto_activate') THEN $8::jsonb END,
                    candidate = CASE WHEN $3='trained' THEN $5::text WHEN $3='activation_policy' THEN candidate END,
                    artifact = CASE $3::text
                        WHEN 'auto_activate' THEN $5::text WHEN 'activation_policy' THEN artifact WHEN 'trained' THEN artifact
                        WHEN 'activate' THEN COALESCE(candidate, artifact)
                        WHEN 'rollback' THEN previous END,
                    active = CASE $3
                        WHEN 'auto_activate' THEN $6::text WHEN 'activation_policy' THEN active WHEN 'trained' THEN active
                        WHEN 'activate' THEN $6::text
                        WHEN 'rollback' THEN previous_model END,
                    previous = CASE
                        WHEN $3 = 'save' THEN NULL
                        WHEN $3 IN ('trained','activation_policy') OR ($3 = 'activate' AND active = $6
                            AND COALESCE(candidate, artifact) = artifact) THEN previous
                        ELSE artifact END,
                    previous_model = CASE
                        WHEN $3 = 'save' THEN NULL
                        WHEN $3 IN ('trained','activation_policy') OR ($3 = 'activate' AND active = $6
                            AND COALESCE(candidate, artifact) = artifact) THEN previous_model
                        ELSE active END,
                    revision = revision + 1
                WHERE project_key = $1 AND revision = $2
                  AND ($3 <> 'activate' OR COALESCE(candidate, artifact) IS NOT NULL)
                  AND ($3 <> 'rollback' OR previous IS NOT NULL)
                RETURNING project_key, revision, active
             ), recorded AS (
                INSERT INTO ariadne.experiments(project_key,revision,report)
                SELECT project_key,revision,$9::jsonb FROM changed WHERE $9::jsonb IS NOT NULL
             ), logged AS (
                -- Sibling CTEs share the pre-update snapshot. Only the successful
                -- revision produces a log row. Never copy user-supplied field names.
                INSERT INTO ariadne.audit(project_key, revision, actor, action, model, changed_sections)
                SELECT project_key, revision, $7, $3, COALESCE($6, active),
                    CASE WHEN $3='save' THEN ARRAY(
                        SELECT section FROM ariadne.projects prior
                        CROSS JOIN unnest(ARRAY['issue_type','features','class_fields','routes','route_metadata',
                            'aliases','new_classes','training_jql','rules','search','write_enabled'])
                            WITH ORDINALITY AS sections(section,position)
                        WHERE prior.project_key=$1 AND prior.revision=$2
                          AND prior.profile->section IS DISTINCT FROM ($4::jsonb)->section
                        ORDER BY position
                    ) END
                FROM changed
                RETURNING revision
             )
             SELECT EXISTS (SELECT FROM logged),
                    EXISTS (SELECT FROM ariadne.projects WHERE project_key = $1)",
                &[&key, &revision, &action, &profile, &artifact, &model, &user, &details,&run],
            )
            .await
            .map_err(unavailable)?;
        if row.get::<_, bool>(0) {
            Ok(())
        } else if row.get::<_, bool>(1) {
            Err("conflict".into())
        } else {
            Err("not found".into())
        }
    }

    /// False means another event already scheduled this stable Jira ID.
    pub async fn enqueue(&self, key: &str, issue_id: &str) -> Result<bool, String> {
        let inserted = self
            .client
            .execute(
                "INSERT INTO ariadne.imports(project_key, issue_id,shadow,routing_epoch,routing_revision)
             SELECT $1,$2,coalesce(s.enabled,false),CASE WHEN g.enabled THEN g.epoch END,
                    CASE WHEN r.policy->'enabled'='true' THEN r.revision END
             FROM ariadne.routing_global g LEFT JOIN ariadne.routing_settings r ON r.project_key=$1
             LEFT JOIN ariadne.shadow_settings s ON s.project_key=$1
             ON CONFLICT (issue_id) DO NOTHING",
                &[&key, &issue_id],
            )
            .await
            .map_err(|e| {
                if e.code() == Some(&tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION) {
                    "not found".into()
                } else {
                    unavailable(e)
                }
            })?;
        Ok(inserted == 1)
    }

    /// Lease one read-only import. Never use lease expiry to resend Jira writes.
    pub async fn claim(&self, key: &str) -> Result<Option<Job>, String> {
        let row = self
            .client
            .query_opt(
                "WITH exhausted AS (
                UPDATE ariadne.imports SET failed_at = clock_timestamp(), lease_until = NULL,
                  last_error='lease_expired', attempt_log=attempt_log || jsonb_build_object(
                    'attempt',attempt,'at',clock_timestamp(),'reason','lease_expired')
                WHERE project_key=$1 AND cycle_attempt=3 AND lease_until <= statement_timestamp()
             ), candidate AS (
                SELECT issue_id FROM ariadne.imports
                WHERE project_key = $1 AND result IS NULL
                  AND failed_at IS NULL AND cycle_attempt < 3
                  AND (retry_at IS NULL OR retry_at <= statement_timestamp())
                  AND (lease_until IS NULL OR lease_until <= statement_timestamp())
                ORDER BY (received_at AT TIME ZONE 'UTC') - priority * INTERVAL '5 minutes',
                    received_at, issue_id LIMIT 1 FOR UPDATE SKIP LOCKED
             )
             UPDATE ariadne.imports AS job SET
                attempt_log=CASE WHEN lease_until IS NOT NULL THEN
                    attempt_log || jsonb_build_object('attempt',attempt,'at',clock_timestamp(),'reason','lease_expired')
                    ELSE attempt_log END,
                cycle_attempt=cycle_attempt+1, retry_at=NULL,
                attempt = attempt + 1, lease_until = clock_timestamp() + INTERVAL '5 minutes'
             FROM candidate WHERE job.issue_id = candidate.issue_id
             RETURNING job.issue_id, job.attempt,
                (SELECT revision FROM ariadne.projects WHERE project_key=$1)",
                &[&key],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.map(|r| Job {
            issue_id: r.get(0),
            attempt: r.get(1),
            revision: r.get(2),
        }))
    }

    pub(crate) async fn renew_import(&self, key: &str, job: &Job) -> Result<bool, String> {
        let renewed = self
            .client
            .execute(
                "UPDATE ariadne.imports SET lease_until=clock_timestamp()+interval '5 minutes'
             WHERE project_key=$1 AND issue_id=$2 AND attempt=$3 AND lease_until>clock_timestamp()",
                &[&key, &job.issue_id, &job.attempt],
            )
            .await
            .map_err(unavailable)?;
        Ok(renewed == 1)
    }

    /// Store only the caller's sanitized decision, never the incoming issue body.
    #[cfg(test)]
    pub async fn finish(&self, key: &str, job: &Job, result: &Value) -> Result<(), String> {
        self.finish_routing(key, job, result, &Value::Null).await
    }
    pub async fn finish_routing(
        &self,
        key: &str,
        job: &Job,
        result: &Value,
        plan: &Value,
    ) -> Result<(), String> {
        if result
            .get("revision")
            .is_some_and(|v| v.as_i64() != Some(job.revision))
        {
            return Err("conflict".into());
        }
        let updated = self
            .client
            .execute(
                "UPDATE ariadne.imports SET result = $4, lease_until = NULL, completed_at=clock_timestamp(),last_error=NULL,
                input_shape=$6::jsonb->'input',routing_intent=$6::jsonb->'intent', routing_outcome=$6::jsonb->'outcome', routed_at=clock_timestamp(),
                route_catalog = jsonb_build_object('routes',p.profile->'routes','aliases',p.profile->'aliases')
             FROM (SELECT profile FROM ariadne.projects WHERE project_key=$1 AND revision=$5 FOR SHARE) p
             WHERE project_key = $1 AND issue_id = $2 AND attempt = $3
               AND lease_until > clock_timestamp() AND result IS NULL",
                &[&key, &job.issue_id, &job.attempt, result,&job.revision,plan],
            )
            .await
            .map_err(unavailable)?;
        if updated == 0 {
            return Err("conflict".into());
        }
        Ok(())
    }

    pub(crate) async fn fail_import(
        &self,
        key: &str,
        job: &Job,
        error: &str,
    ) -> Result<(), String> {
        // Store stable diagnostics only, never raw request or model errors.
        let reason = match error {
            "Jira HTTP 403" => "access_denied",
            "conflict" => "revision_changed",
            s if s.starts_with("Jira ") => "jira_unavailable",
            _ => "prediction_unavailable",
        };
        self.client.execute(
             "UPDATE ariadne.imports SET lease_until=NULL, last_error=$4,
                failed_at=CASE WHEN cycle_attempt>=3 THEN clock_timestamp() END,
                retry_at=CASE WHEN cycle_attempt<3 THEN clock_timestamp()+interval '2 seconds'*cycle_attempt END,
                attempt_log=attempt_log || jsonb_build_object('attempt',attempt,'at',clock_timestamp(),'reason',$4::text)
             WHERE project_key = $1 AND issue_id = $2 AND attempt = $3
               AND lease_until > clock_timestamp() AND result IS NULL",
                &[&key, &job.issue_id, &job.attempt,&reason],
            ).await.map_err(unavailable)?;
        Ok(())
    }

    pub async fn retry_import(
        &self,
        key: &str,
        issue: &str,
        attempt: i64,
        actor: &str,
    ) -> Result<(), String> {
        let updated=self.client.execute(
            "WITH resumed AS (
                UPDATE ariadne.imports SET cycle_attempt=0, failed_at=NULL, last_error=NULL
                WHERE project_key=$1 AND issue_id=$2 AND attempt=$3 AND failed_at IS NOT NULL
                RETURNING project_key, issue_id, attempt
            )
            INSERT INTO ariadne.events(project_key,category,action,actor,details)
            SELECT project_key,'issue','manual_retry',$4,jsonb_build_object('issue',issue_id,'attempt',attempt)
            FROM resumed",
                &[&key,&issue,&attempt,&actor],
            )
            .await
            .map_err(unavailable)?;
        if updated == 0 {
            return Err("conflict".into());
        }
        Ok(())
    }

    pub async fn get_result(&self, key: &str, issue_id: &str) -> Result<Option<Value>, String> {
        let row = self
            .client
            .query_opt(
                "SELECT result FROM ariadne.imports WHERE project_key = $1 AND issue_id = $2",
                &[&key, &issue_id],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.and_then(|r| r.get(0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn store_is_shareable() {
        fn check<T: Send + Sync>() {}
        check::<Store>();
    }

    // Use a dedicated test database. Two sessions also exercise repeated migrations.
    async fn sessions() -> (String, Store, Store) {
        let url = std::env::var("ARIADNE_TEST_DATABASE_URL").expect("test database URL required");
        let id = format!("test-{:032x}", rand::random::<u128>());
        let (a, b) = tokio::join!(connect(&url), connect(&url));
        (id, a.unwrap(), b.unwrap())
    }

    async fn cleanup(store: &Store, key: &str) {
        for table in ["imports", "audit", "projects"] {
            store
                .client
                .execute(
                    &format!("DELETE FROM ariadne.{table} WHERE project_key = $1"),
                    &[&key],
                )
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    #[ignore = "requires ARIADNE_TEST_DATABASE_URL"]
    async fn policy_edit_invalidates_in_flight_promotion() {
        let (key, a, b) = sessions().await;
        a.seed(&key, &json!({})).await.unwrap();
        a.trained(&key, 1, "original", "first", "admin")
            .await
            .unwrap();
        a.activate(&key, 2, "first", "admin").await.unwrap();
        a.policy(&key, 3, Some(&json!({"model":"second"})), "admin")
            .await
            .unwrap();
        let before = a.get(&key).await.unwrap();
        b.policy(&key, before.revision, None, "admin")
            .await
            .unwrap();
        let stale = a
            .evaluated(
                &key,
                before.revision,
                "new",
                "second",
                "scheduler",
                &json!({"result":"passed"}),
            )
            .await;
        assert_eq!(stale.unwrap_err(), "conflict");
        let current = b.get(&key).await.unwrap();
        assert_eq!(current.artifact.as_deref(), Some("original"));
        assert!(current.activation.is_none() && current.candidate.is_none());
        cleanup(&a, &key).await;
    }

    #[tokio::test]
    #[ignore = "requires ARIADNE_TEST_DATABASE_URL"]
    async fn priority_is_bounded_and_only_ready_work_can_win() {
        let (key, a, b) = sessions().await;
        a.seed(&key, &json!({})).await.unwrap();
        for (suffix, priority, age) in [
            ("late", 1, 1_i32),
            ("early", 1, 2),
            ("low", 0, 3),
            ("urgent", 2, 0),
            ("old", 0, 11),
            ("blocked", 2, 20),
        ] {
            let id = format!("{key}-{suffix}");
            a.enqueue(&key, &id).await.unwrap();
            a.client
                .execute(
                    "UPDATE ariadne.imports SET priority=$2,
                received_at=now()-$3::int*interval '1 minute',
                retry_at=CASE WHEN $4 THEN now()+interval '10 minutes' END
                WHERE issue_id=$1",
                    &[&id, &priority, &age, &(suffix == "blocked")],
                )
                .await
                .unwrap();
        }
        for suffix in ["old", "urgent", "early", "late", "low"] {
            let job = b.claim(&key).await.unwrap().unwrap();
            assert_eq!(job.issue_id, format!("{key}-{suffix}"));
        }
        assert!(a.claim(&key).await.unwrap().is_none());
        cleanup(&a, &key).await;
    }

    #[tokio::test]
    #[ignore = "requires ARIADNE_TEST_DATABASE_URL"]
    async fn repeated_lease_expiry_becomes_terminal() {
        let (key, a, b) = sessions().await;
        let issue = format!("{key}-1");
        a.seed(&key, &json!({})).await.unwrap();
        a.enqueue(&key, &issue).await.unwrap();
        for n in 1..=3 {
            let job = a.claim(&key).await.unwrap().unwrap();
            assert_eq!(job.attempt, n);
            b.client
                .execute(
                    "UPDATE ariadne.imports SET lease_until=now() WHERE issue_id=$1",
                    &[&issue],
                )
                .await
                .unwrap();
        }
        assert!(b.claim(&key).await.unwrap().is_none());
        let row=a.client.query_one("SELECT failed_at IS NOT NULL,jsonb_array_length(attempt_log),last_error FROM ariadne.imports WHERE issue_id=$1",&[&issue]).await.unwrap();
        assert!(row.get::<_, bool>(0));
        assert_eq!(row.get::<_, i32>(1), 3);
        assert_eq!(row.get::<_, String>(2), "lease_expired");
        cleanup(&a, &key).await;
    }

    #[tokio::test]
    #[ignore = "requires ARIADNE_TEST_DATABASE_URL"]
    async fn stale_prediction_backoff_and_explicit_recovery() {
        let (key, a, b) = sessions().await;
        // A standalone store test has no workspace router to install audit tables.
        a.client
            .batch_execute(
                include_str!("audit.sql")
                    .split("-- Only copy")
                    .next()
                    .unwrap(),
            )
            .await
            .unwrap();
        let issue = format!("{key}-1");
        a.seed(&key, &json!({})).await.unwrap();
        a.client
            .execute(
                "INSERT INTO ariadne.shadow_settings VALUES ($1,true)",
                &[&key],
            )
            .await
            .unwrap();
        a.enqueue(&key, &issue).await.unwrap();
        b.client
            .execute(
                "UPDATE ariadne.shadow_settings SET enabled=false WHERE project_key=$1",
                &[&key],
            )
            .await
            .unwrap();
        let job = a.claim(&key).await.unwrap().unwrap();
        let profile = json!({"routes":{"billing":{"components":["accounts"]}}});
        b.save(&key, job.revision, &profile, "admin").await.unwrap();
        assert_eq!(
            a.finish(&key, &job, &json!({"revision":job.revision}))
                .await
                .unwrap_err(),
            "conflict"
        );
        a.fail_import(&key, &job, "conflict").await.unwrap();
        for n in 2..=3 {
            assert!(b.claim(&key).await.unwrap().is_none());
            b.client
                .execute(
                    "UPDATE ariadne.imports SET retry_at=now() WHERE issue_id=$1",
                    &[&issue],
                )
                .await
                .unwrap();
            let retry = b.claim(&key).await.unwrap().unwrap();
            assert_eq!(retry.attempt, n);
            b.fail_import(&key, &retry, "Jira HTTP 403").await.unwrap();
        }
        let row=a.client.query_one("SELECT shadow, failed_at IS NOT NULL, last_error, attempt_log FROM ariadne.imports WHERE issue_id=$1",&[&issue]).await.unwrap();
        assert!(row.get::<_, bool>(0) && row.get::<_, bool>(1));
        assert_eq!(row.get::<_, String>(2), "access_denied");
        let log = row.get::<_, Value>(3);
        assert_eq!(log.as_array().unwrap().len(), 3);
        assert_eq!(log[0]["reason"], "revision_changed");
        assert!(a.claim(&key).await.unwrap().is_none());
        assert_eq!(
            a.retry_import(&key, &issue, 2, "admin").await.unwrap_err(),
            "conflict"
        );
        let (one, two) = tokio::join!(
            a.retry_import(&key, &issue, 3, "admin"),
            b.retry_import(&key, &issue, 3, "admin")
        );
        assert_ne!(one.is_ok(), two.is_ok());
        let next = a.claim(&key).await.unwrap().unwrap();
        assert_eq!(next.attempt, 4);
        a.finish(&key, &next, &json!({"revision":next.revision}))
            .await
            .unwrap();
        let row=a.client.query_one("SELECT completed_at IS NOT NULL,route_catalog FROM ariadne.imports WHERE issue_id=$1",&[&issue]).await.unwrap();
        assert!(row.get::<_, bool>(0));
        assert_eq!(row.get::<_, Value>(1)["routes"], profile["routes"]);
        let row=a.client.query_one("SELECT count(*) FROM ariadne.events WHERE project_key=$1 AND action='manual_retry'",&[&key]).await.unwrap();
        assert_eq!(row.get::<_, i64>(0), 1);
        cleanup(&a, &key).await;
    }

    #[tokio::test]
    #[ignore = "requires ARIADNE_TEST_DATABASE_URL"]
    async fn revision_conflicts_and_audit_are_atomic() {
        let (key, a, b) = sessions().await;
        let profile = json!({"limit": 4});
        let revised = json!({"limit": 7});
        assert_eq!(a.get(&key).await.unwrap_err(), "not found");
        assert_eq!(
            a.save(&key, 1, &profile, "test").await.unwrap_err(),
            "not found"
        );
        a.seed(&key, &profile).await.unwrap();
        b.seed(&key, &revised).await.unwrap();
        let first = b.get(&key).await.unwrap();
        assert_eq!(first.revision, 1);
        assert_eq!(first.profile, profile);
        assert_eq!(
            a.activate(&key, 1, "m1", "test").await.unwrap_err(),
            "conflict"
        );
        let (left, right) = tokio::join!(
            a.trained(&key, 1, "aa", "m1", "alice"),
            b.trained(&key, 1, "bb", "m1", "bob")
        );
        let winner = match (left, right) {
            (Ok(()), Err(e)) if e == "conflict" => "aa",
            (Err(e), Ok(())) if e == "conflict" => "bb",
            _ => panic!("expected exactly one successful writer"),
        };
        let pending = a.get(&key).await.unwrap();
        assert_eq!(pending.candidate.as_deref(), Some(winner));
        assert!(pending.active.is_none() && pending.artifact.is_none());
        b.activate(&key, 2, "m2", "alice").await.unwrap();
        let active = a.get(&key).await.unwrap();
        assert_eq!(active.revision, 3);
        assert_eq!(active.active.as_deref(), Some("m2"));
        assert_eq!(active.artifact.as_deref(), Some(winner));
        assert!(active.candidate.is_none() && active.previous.is_none());
        assert_eq!(a.rollback(&key, 3, "bob").await.unwrap_err(), "conflict");
        assert_eq!(
            a.save(&key, 2, &revised, "bob").await.unwrap_err(),
            "conflict"
        );
        b.save(&key, 3, &revised, "bob").await.unwrap();
        let saved = a.get(&key).await.unwrap();
        assert_eq!(saved.revision, 4);
        assert_eq!(saved.profile, revised);
        assert!(saved.active.is_none() && saved.artifact.is_none());
        let rows = a
            .client
            .query(
                "SELECT action, model FROM ariadne.audit WHERE project_key = $1 ORDER BY revision",
                &[&key],
            )
            .await
            .unwrap();
        let actions: Vec<&str> = rows.iter().map(|r| r.get(0)).collect();
        assert_eq!(actions, ["seed", "trained", "activate", "save"]);
        assert_eq!(rows[1].get::<_, &str>(1), "m1");
        assert_eq!(rows[2].get::<_, &str>(1), "m2");
        cleanup(&a, &key).await;
    }

    #[tokio::test]
    #[ignore = "requires ARIADNE_TEST_DATABASE_URL"]
    async fn rollback_swaps_versions_and_discarded_candidates_stay_inactive() {
        let (key, a, b) = sessions().await;
        a.seed(&key, &json!({})).await.unwrap();
        a.trained(&key, 1, "aa", "m1", "admin").await.unwrap();
        a.activate(&key, 2, "m1", "admin").await.unwrap();
        b.activate(&key, 3, "m2", "admin").await.unwrap();
        a.trained(&key, 4, "bb", "m3", "admin").await.unwrap();
        let pending = b.get(&key).await.unwrap();
        assert_eq!(pending.active.as_deref(), Some("m2"));
        assert_eq!(pending.artifact.as_deref(), Some("aa"));
        assert_eq!(pending.previous_model.as_deref(), Some("m1"));
        assert_eq!(pending.previous.as_deref(), Some("aa"));
        assert_eq!(pending.candidate.as_deref(), Some("bb"));
        assert_eq!(
            b.activate(&key, 4, "m2", "admin").await.unwrap_err(),
            "conflict"
        );
        b.activate(&key, 5, "m3", "admin").await.unwrap();
        a.trained(&key, 6, "cc", "m4", "admin").await.unwrap();
        assert_eq!(b.rollback(&key, 6, "admin").await.unwrap_err(), "conflict");
        b.rollback(&key, 7, "admin").await.unwrap();
        let restored = a.get(&key).await.unwrap();
        assert_eq!(restored.active.as_deref(), Some("m2"));
        assert_eq!(restored.artifact.as_deref(), Some("aa"));
        assert_eq!(restored.previous_model.as_deref(), Some("m3"));
        assert_eq!(restored.previous.as_deref(), Some("bb"));
        assert!(restored.candidate.is_none());
        a.rollback(&key, 8, "admin").await.unwrap();
        let redone = b.get(&key).await.unwrap();
        assert_eq!(redone.active.as_deref(), Some("m3"));
        assert_eq!(redone.artifact.as_deref(), Some("bb"));
        b.activate(&key, 9, "m3", "admin").await.unwrap();
        let unchanged = a.get(&key).await.unwrap();
        assert_eq!(unchanged.previous.as_deref(), Some("aa"));
        assert_eq!(unchanged.previous_model.as_deref(), Some("m2"));
        b.trained(&key, 10, "dd", "m5", "admin").await.unwrap();
        a.save(&key, 11, &json!({"limit": 1}), "admin")
            .await
            .unwrap();
        let saved = b.get(&key).await.unwrap();
        assert!(saved.previous.is_none() && saved.previous_model.is_none());
        assert!(saved.active.is_none() && saved.artifact.is_none());
        assert!(saved.candidate.is_none());
        assert_eq!(b.rollback(&key, 12, "admin").await.unwrap_err(), "conflict");
        cleanup(&a, &key).await;
    }

    #[tokio::test]
    #[ignore = "requires ARIADNE_TEST_DATABASE_URL"]
    async fn import_deduplication_and_lease_recovery() {
        let (key, a, b) = sessions().await;
        let issue = format!("{key}-issue");
        let result = json!({"action":"review"});
        a.seed(&key, &json!({})).await.unwrap();
        let (first, duplicate) = tokio::join!(a.enqueue(&key, &issue), b.enqueue(&key, &issue));
        assert_ne!(first.unwrap(), duplicate.unwrap());
        let (left, right) = tokio::join!(a.claim(&key), b.claim(&key));
        let job = match (left.unwrap(), right.unwrap()) {
            (Some(j), None) | (None, Some(j)) => j,
            _ => panic!("expected one claim"),
        };
        assert_eq!(job.attempt, 1);
        assert!(a.renew_import(&key, &job).await.unwrap());
        assert_eq!(job.issue_id, issue);
        assert!(b.get_result(&key, &issue).await.unwrap().is_none());
        a.client
            .execute(
                "UPDATE ariadne.imports SET lease_until = clock_timestamp() - INTERVAL '1 second'
             WHERE project_key = $1 AND issue_id = $2",
                &[&key, &issue],
            )
            .await
            .unwrap();
        assert_eq!(a.finish(&key, &job, &result).await.unwrap_err(), "conflict");
        assert!(!a.renew_import(&key, &job).await.unwrap());
        let retry = b.claim(&key).await.unwrap().unwrap();
        assert_eq!(retry.attempt, 2);
        assert!(!a.renew_import(&key, &job).await.unwrap());
        a.fail_import(&key, &job, "conflict").await.unwrap();
        assert!(b.renew_import(&key, &retry).await.unwrap());
        assert_eq!(a.finish(&key, &job, &result).await.unwrap_err(), "conflict");
        assert_eq!(
            a.finish("other", &retry, &result).await.unwrap_err(),
            "conflict"
        );
        b.finish(&key, &retry, &result).await.unwrap();
        assert_eq!(
            b.finish(&key, &retry, &result).await.unwrap_err(),
            "conflict"
        );
        assert!(!a.enqueue(&key, &issue).await.unwrap());
        assert!(a.claim(&key).await.unwrap().is_none());
        assert!(a.get_result("other", &issue).await.unwrap().is_none());
        assert_eq!(a.get_result(&key, &issue).await.unwrap(), Some(result));
        cleanup(&a, &key).await;
    }
}
