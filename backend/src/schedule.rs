//! Project schedules. One serial worker per workspace, independent of intake.
use super::*;
use chrono::{DateTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use croner::Cron;
use tokio_postgres::Client;

pub(super) const SCHEMA: &str = include_str!("schedule.sql");
const DB: &str = "database unavailable";
const INVALID: &str = "Expected a five-field numeric cron with future occurrences";

fn unavailable(_: tokio_postgres::Error) -> Error {
    DB.into()
}

#[derive(Deserialize)]
struct Rule {
    cron: String,
    timezone: String,
}

impl Rule {
    fn next(&self, now: DateTime<Utc>) -> Result<Vec<DateTime<Tz>>, Error> {
        let tz: Tz = self.timezone.parse().map_err(|_| "Invalid time zone")?;
        if self.cron.len() > 128
            || self.cron.split_whitespace().count() != 5
            || !self
                .cron
                .bytes()
                .all(|c| c.is_ascii_digit() || b" *,-/".contains(&c))
            || self
                .cron
                .split_whitespace()
                .any(|f| f.split(',').any(str::is_empty))
        {
            return Err(INVALID.into());
        }
        let cron: Cron = self.cron.trim().parse().map_err(|_| INVALID)?;
        // Enumerate wall times before resolving the zone. Skip nonexistent times
        // and choose the first instant only during a repeated local hour.
        let wall = now
            .with_timezone(&tz)
            .naive_local()
            .and_utc()
            .with_nanosecond(0)
            .ok_or(INVALID)?;
        let next: Vec<_> = cron
            .iter_after(wall)
            .filter_map(|t| tz.from_local_datetime(&t.naive_utc()).earliest())
            .filter(|t| t > &now)
            .take(5)
            .collect();
        if next.len() != 5 {
            return Err(INVALID.into());
        }
        Ok(next)
    }
}

#[derive(Deserialize)]
struct Edit {
    #[serde(flatten)]
    rule: Rule,
    enabled: bool,
    revision: i64,
}

async fn authorize(a: &App, h: &HeaderMap, key: &str, kind: &str) -> Result<Identity, Error> {
    let id = identity(a, h, key, Scope::Schedule).await?;
    if !matches!(kind, "train" | "index") {
        return Err("not found".into());
    }
    Ok(id)
}

type Target = Path<(String, String)>;

async fn preview(
    State(a): State<Shared>,
    Path((key, kind)): Target,
    h: HeaderMap,
    Json(rule): Json<Rule>,
) -> Api {
    authorize(&a, &h, &key, &kind).await?;
    Ok(Json(json!({"next":rule.next(Utc::now())?})))
}

async fn show(State(a): State<Shared>, Path((key, kind)): Target, h: HeaderMap) -> Api {
    authorize(&a, &h, &key, &kind).await?;
    details(&a.db.client, &key, &kind).await
}

async fn details(db: &Client, key: &str, kind: &str) -> Api {
    let row = db
        .query_opt(
            "SELECT cron,timezone,revision,due_at IS NOT NULL FROM ariadne.schedules
        WHERE project_key=$1 AND kind=$2",
            &[&key, &kind],
        )
        .await
        .map_err(unavailable)?;
    let (rule, revision, enabled) = match row {
        Some(row) => (
            Rule {
                cron: row.get(0),
                timezone: row.get(1),
            },
            row.get::<_, i64>(2),
            row.get::<_, bool>(3),
        ),
        None => (
            Rule {
                cron: "0 3 * * *".into(),
                timezone: "UTC".into(),
            },
            0,
            false,
        ),
    };
    let next = if enabled {
        rule.next(Utc::now())?
    } else {
        vec![]
    };
    let runs: Vec<Value> = db
        .query(
            "SELECT actor,status,planned_at IS NULL,COALESCE(planned_at,requested_at)
        FROM ariadne.schedule_runs WHERE project_key=$1 AND kind=$2 ORDER BY id DESC LIMIT 10",
            &[&key, &kind],
        )
        .await
        .map_err(unavailable)?
        .iter()
        .map(|r| {
            json!({
                "actor":r.get::<_,&str>(0),"status":r.get::<_,&str>(1),
                "source":if r.get::<_,bool>(2){"manual"}else{"scheduled"},
                "at":r.get::<_,DateTime<Utc>>(3)
            })
        })
        .collect();
    Ok(Json(
        json!({"cron":rule.cron,"timezone":rule.timezone,"revision":revision,
        "enabled":enabled,"next":next,"runs":runs}),
    ))
}

async fn update(
    State(a): State<Shared>,
    Path((key, kind)): Target,
    h: HeaderMap,
    Json(e): Json<Edit>,
) -> Api {
    let actor = authorize(&a, &h, &key, &kind).await?.user;
    store(&a.db.client, &key, &kind, &actor, e, Utc::now()).await?;
    details(&a.db.client, &key, &kind).await
}

async fn store(
    db: &Client,
    key: &str,
    kind: &str,
    actor: &str,
    e: Edit,
    now: DateTime<Utc>,
) -> Result<(), Error> {
    let first = e.rule.next(now)?[0].with_timezone(&Utc);
    let due = e.enabled.then_some(first);
    let sql = if e.revision == 0 {
        "INSERT INTO ariadne.schedules(project_key,kind,cron,timezone,edited_by,due_at,revision)
         VALUES($1,$2,$3,$4,$5,$6,$7::bigint+1) ON CONFLICT DO NOTHING"
    } else {
        "UPDATE ariadne.schedules SET cron=$3,timezone=$4,edited_by=$5,due_at=$6,revision=revision+1
         WHERE project_key=$1 AND kind=$2 AND revision=$7"
    };
    if db
        .execute(
            sql,
            &[
                &key,
                &kind,
                &e.rule.cron,
                &e.rule.timezone,
                &actor,
                &due,
                &e.revision,
            ],
        )
        .await
        .map_err(unavailable)?
        == 0
    {
        return Err("conflict".into());
    }
    Ok(())
}

async fn manual(State(a): State<Shared>, Path((key, kind)): Target, h: HeaderMap) -> Api {
    let actor = authorize(&a, &h, &key, &kind).await?.user;
    enqueue(&a.db.client, &key, &kind, &actor).await?;
    details(&a.db.client, &key, &kind).await
}

async fn enqueue(db: &Client, key: &str, kind: &str, actor: &str) -> Result<(), Error> {
    db.execute(
        "INSERT INTO ariadne.schedule_runs(project_key,kind,actor) VALUES($1,$2,$3)",
        &[&key, &kind, &actor],
    )
    .await
    .map_err(unavailable)?;
    Ok(())
}

// Coalesce downtime into one run at the oldest missed slot. Compare both
// revision and slot so a concurrent edit or tick cannot publish stale work.
async fn tick(db: &Client, now: DateTime<Utc>) -> Result<(), Error> {
    let due = db
        .query(
            "SELECT project_key,kind,cron,timezone,revision,due_at
        FROM ariadne.schedules WHERE due_at <= $1",
            &[&now],
        )
        .await
        .map_err(unavailable)?;
    for r in due {
        let rule = Rule {
            cron: r.get(2),
            timezone: r.get(3),
        };
        let next = rule.next(now)?[0].with_timezone(&Utc);
        db.execute(
            "WITH moved AS (
            UPDATE ariadne.schedules SET due_at=$5
            WHERE project_key=$1 AND kind=$2 AND revision=$3 AND due_at=$4
            RETURNING project_key,kind)
            INSERT INTO ariadne.schedule_runs(project_key,kind,actor,planned_at)
            SELECT project_key,kind,'scheduler',$4 FROM moved
            WHERE kind <> 'index' OR NOT EXISTS (
              SELECT FROM ariadne.search_settings s WHERE s.project_key=moved.project_key AND s.mode IN ('training','events')
            ) ON CONFLICT DO NOTHING",
            &[
                &r.get::<_, &str>(0),
                &r.get::<_, &str>(1),
                &r.get::<_, i64>(4),
                &r.get::<_, DateTime<Utc>>(5),
                &next,
            ],
        )
        .await
        .map_err(unavailable)?;
    }
    Ok(())
}

async fn claim(db: &Client) -> Result<Option<tokio_postgres::Row>, Error> {
    // A disconnected worker may have committed the artifact already. Do not retry blindly.
    db.execute(
        "UPDATE ariadne.schedule_runs SET status='failed',lease_until=NULL
        WHERE status='running' AND lease_until < now()",
        &[],
    )
    .await
    .map_err(unavailable)?;
    db.query_opt(
        "UPDATE ariadne.schedule_runs SET status='running',lease_until=now()+interval '2 minutes'
        WHERE id=(SELECT id FROM ariadne.schedule_runs WHERE status='queued'
        ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED)
        RETURNING id,project_key,kind,actor",
        &[],
    )
    .await
    .map_err(unavailable)
}

async fn execute(a: &App, key: &str, kind: &str, actor: &str) -> Result<(), Error> {
    match kind {
        "train" => {
            let r = a.db.get(key).await?;
            // Adapters are tied to the exact catalog they were trained on.
            // A mounted legacy adapter must not block base-model retraining
            // after route descriptions have been added to the project.
            let use_adapter = r.active.as_deref() == Some(LORA)
                || r.profile["route_metadata"]
                    .as_object()
                    .is_none_or(|metadata| metadata.is_empty());
            let mut input = Training {
                revision: r.revision,
                tuning: None,
                hybrid_threshold: None,
                qwen_per_route: None,
                qwen_neighbors: None,
                include_qwen: Some(catalog_llm::enabled()),
                include_lora: Some(use_adapter && lora::status(key).await == "ready"),
            };
            // Preserve the deployed hybrid gate, even when another candidate is pending.
            if r.active.as_deref() == Some(hybrid::NAME) {
                let bundle = a.cache.model(&r).await?.ok_or("Missing bundle")?;
                let row = hybrid::settings(&bundle)?;
                input.hybrid_threshold = row["hybrid_threshold"].as_f64();
                input.include_qwen = Some(true);
                input.include_lora = Some(false);
                if bundle.report["tuning"] != json!(crate::ml::Tuning::default()) {
                    input.tuning = Some(
                        serde_json::from_value(bundle.report["tuning"].clone())
                            .map_err(|_| "Invalid training parameters")?,
                    );
                }
                input.qwen_per_route = row["qwen_per_route"].as_u64().map(|n| n as u8);
                input.qwen_neighbors = row["qwen_neighbors"].as_u64().map(|n| n as u8);
            }
            train_candidate(a, key, input, actor, true).await
        }
        "index" => Ok(refresh_index(a, key, actor).await?),
        _ => Err("Unknown operation".into()),
    }
}

async fn cycle(a: &App) -> Result<(), Error> {
    let db = &a.db.client;
    tick(db, Utc::now()).await?;
    let Some(row) = claim(db).await? else {
        return Ok(());
    };
    let id: i64 = row.get(0);
    let job = execute(a, row.get(1), row.get(2), row.get(3));
    tokio::pin!(job);
    let status = loop {
        tokio::select! {
            done=&mut job=>break if done.is_ok(){"succeeded"}else{"failed"},
            _=tokio::time::sleep(Duration::from_secs(30))=>{
                if db.execute("UPDATE ariadne.schedule_runs SET lease_until=now()+interval '2 minutes'
                    WHERE id=$1 AND status='running'", &[&id]).await.map_err(unavailable)?==0 {
                    return Err("conflict".into())
                }
            }
        }
    };
    db.execute("UPDATE ariadne.schedule_runs SET status=$2,lease_until=NULL WHERE id=$1 AND status='running'",
        &[&id,&status]).await.map_err(unavailable)?;
    Ok(())
}

pub(super) fn start(a: Shared) -> Router<Shared> {
    tokio::spawn(async move {
        loop {
            if cycle(&a).await.is_err() {
                eprintln!("Schedule queue unavailable. Retrying.");
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });
    Router::new()
        .route(
            "/api/projects/{key}/schedules/{kind}",
            get(show).put(update),
        )
        .route(
            "/api/projects/{key}/schedules/{kind}/preview",
            post(preview),
        )
        .route("/api/projects/{key}/schedules/{kind}/run", post(manual))
}

pub(super) fn validate_yaml(v: &Value) -> Result<(), Error> {
    if v.as_object().is_none_or(|o| o.len() != 3) || !v["enabled"].is_boolean() {
        return Err(INVALID.into());
    }
    let rule: Rule = serde_json::from_value(v.clone()).map_err(|_| INVALID)?;
    rule.next(Utc::now())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(cron: &str, timezone: &str) -> Rule {
        Rule {
            cron: cron.into(),
            timezone: timezone.into(),
        }
    }

    fn utc(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    fn checked<T>(result: Result<T, Error>) -> T {
        result.unwrap_or_else(|e| panic!("{}", e.0))
    }

    #[test]
    fn preview_uses_local_dates_and_excludes_the_current_minute() {
        let r = rule("0 0 * * 1-5", "Asia/Novosibirsk");
        let next = checked(r.next(utc("2026-01-08T17:00:00.123Z")));
        assert_eq!(next.len(), 5);
        assert_eq!(next[0].to_rfc3339(), "2026-01-12T00:00:00+07:00");
        assert_eq!(next[4].to_rfc3339(), "2026-01-16T00:00:00+07:00");
        let minutes = checked(rule("*/15 * * * *", "UTC").next(utc("2026-01-02T03:59:59Z")));
        assert_eq!(minutes[0], utc("2026-01-02T04:00:00Z"));
        assert_eq!(minutes[4], utc("2026-01-02T05:00:00Z"));
    }

    #[test]
    fn dst_skips_gaps_and_fires_once_during_overlap() {
        let r = rule("30 2 * * *", "Europe/Berlin");
        let spring = checked(r.next(utc("2026-03-28T15:00:00Z")));
        assert_eq!(spring[0].to_rfc3339(), "2026-03-30T02:30:00+02:00");
        let fall = checked(r.next(utc("2026-10-24T15:00:00Z")));
        assert_eq!(fall[0].to_rfc3339(), "2026-10-25T02:30:00+02:00");
        assert_eq!(fall[1].to_rfc3339(), "2026-10-26T02:30:00+01:00");
        assert_eq!(checked(r.next(utc("2026-10-25T01:01:00Z")))[0], fall[1]);
    }

    #[test]
    fn rejects_bad_or_impossible_rules() {
        for expression in [
            "",
            "* * * * * *",
            "*/0 * * * *",
            "0 25 * * *",
            "0 0 31 2 *",
            "0,,1 * * * *",
        ] {
            assert!(
                rule(expression, "UTC").next(Utc::now()).is_err(),
                "{expression}"
            );
        }
        assert!(rule("* * * * *", "Unknown/Test").next(Utc::now()).is_err());
    }

    #[tokio::test]
    #[ignore = "requires a dedicated ARIADNE_TEST_DATABASE_URL"]
    async fn concurrent_ticks_and_manual_requests_have_distinct_slots() {
        let url = std::env::var("ARIADNE_TEST_DATABASE_URL").unwrap();
        let a = workstore::connect(&url).await.unwrap();
        let b = workstore::connect(&url).await.unwrap();
        let key = format!("test-{}", random_id());
        a.seed(&key, &json!({})).await.unwrap();
        let db = &a.client;
        db.batch_execute(SCHEMA).await.unwrap();
        db.batch_execute(SCHEMA).await.unwrap();
        let now = utc("2024-01-01T00:00:00Z");
        let edit = |revision, enabled| Edit {
            revision,
            enabled,
            rule: rule("*/15 * * * *", "UTC"),
        };
        checked(store(db, &key, "index", "test", edit(0, true), now).await);
        assert!(
            matches!(store(db,&key,"index","test",edit(0,false),now).await,Err(Error(e)) if e=="conflict")
        );
        checked(enqueue(db, &key, "index", "test").await);
        let after = utc("2024-01-01T01:01:00Z");
        let (one, two) = tokio::join!(tick(db, after), tick(&b.client, after));
        checked(one);
        checked(two);
        checked(tick(db, after).await);
        let view = checked(details(db, &key, "index").await).0;
        assert_eq!(view["revision"], 1);
        let history = view["runs"].as_array().unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0]["source"], "scheduled");
        assert_eq!(history[0]["at"], "2024-01-01T00:15:00Z");
        assert_eq!(history[1]["source"], "manual");
        assert_eq!(history[1]["actor"], "test");
        checked(store(db, &key, "index", "test", edit(1, false), after).await);
        checked(tick(db, utc("2024-01-02T00:00:00Z")).await);
        let view = checked(details(db, &key, "index").await).0;
        assert_eq!(view["next"], json!([]));
        assert_eq!(view["runs"].as_array().unwrap().len(), 2);
        let (one, two) = tokio::join!(claim(db), claim(&b.client));
        let one = checked(one).unwrap();
        let two = checked(two).unwrap();
        assert_eq!(one.get::<_, &str>(1), key);
        assert_eq!(two.get::<_, &str>(1), key);
        assert_ne!(one.get::<_, i64>(0), two.get::<_, i64>(0));
        db.execute(
            "UPDATE ariadne.schedule_runs SET lease_until=now()-interval '1 second'
            WHERE project_key=$1",
            &[&key],
        )
        .await
        .unwrap();
        assert!(checked(claim(db).await).is_none());
        let view = checked(details(db, &key, "index").await).0;
        assert_eq!(view["runs"][0]["status"], "failed");
        assert_eq!(view["runs"][1]["status"], "failed");
        for table in ["schedule_runs", "schedules", "audit", "projects"] {
            db.execute(
                &format!("DELETE FROM ariadne.{table} WHERE project_key=$1"),
                &[&key],
            )
            .await
            .unwrap();
        }
    }
}
