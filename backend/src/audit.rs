//! Admin-only cursor pagination over allowlisted PostgreSQL audit events.
use super::*;
use axum::extract::Query;
use chrono::{DateTime, NaiveDate, Utc};

const SCHEMA: &str = include_str!("audit.sql");
const DB: &str = "database unavailable";

fn retention() -> Result<Option<i32>, String> {
    match std::env::var("ARIADNE_AUDIT_DAYS") {
        Ok(raw) => raw
            .parse::<i32>()
            .ok()
            .filter(|n| (1..=36500).contains(n))
            .map(Some)
            .ok_or_else(|| "ARIADNE_AUDIT_DAYS must be between 1 and 36500".into()),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => Err("Invalid ARIADNE_AUDIT_DAYS".into()),
    }
}

async fn prune(db: &Store, days: i32) -> Result<(), String> {
    db.client
        .execute(
            "WITH expired AS (
        DELETE FROM ariadne.audit WHERE recorded_at < now()-make_interval(days=>$1))
        DELETE FROM ariadne.events WHERE recorded_at < now()-make_interval(days=>$1)",
            &[&days],
        )
        .await
        .map_err(|_| DB)?;
    Ok(())
}

pub(super) async fn start(a: Shared) -> Result<Router<Shared>, String> {
    let days = retention()?;
    a.db.client.batch_execute(SCHEMA).await.map_err(|_| DB)?;
    if let Some(days) = days {
        prune(&a.db, days).await?;
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3600)).await;
                if prune(&a.db, days).await.is_err() {
                    eprintln!("Audit retention unavailable. Retrying.");
                }
            }
        });
    }
    Ok(Router::new().route("/api/projects/{key}/audit", get(list)))
}

pub(super) async fn training(
    db: &Store,
    key: &str,
    revision: i64,
    user: &str,
) -> Result<(), Error> {
    db.client
        .execute(
            "INSERT INTO ariadne.events(project_key,category,action,actor,details)
         VALUES($1,'model','training.started',$2,jsonb_build_object('revision',$3::bigint))",
            &[&key, &user, &revision],
        )
        .await
        .map_err(|_| DB)?;
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    category: String,
    q: String,
    from: String,
    to: String,
    before: Option<i64>,
}

fn date(s: &str, end: bool) -> Result<Option<DateTime<Utc>>, Error> {
    if s.is_empty() {
        return Ok(None);
    }
    let day = s.parse::<NaiveDate>().map_err(|_| "Invalid date")?;
    let day = if end {
        day.succ_opt().ok_or("Invalid date")?
    } else {
        day
    };
    Ok(Some(
        day.and_hms_opt(0, 0, 0).ok_or("Invalid date")?.and_utc(),
    ))
}

async fn list(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Query(f): Query<Filter>,
) -> Api {
    identity(&a, &h, &key, Scope::System).await?;
    page(&a.db, &key, f).await
}

async fn page(db: &Store, key: &str, f: Filter) -> Api {
    let from = date(&f.from, false)?;
    let until = date(&f.to, true)?;
    if f.q.chars().count() > 120
        || f.category.len() > 24
        || from.zip(until).is_some_and(|(a, b)| a >= b)
    {
        return Err("Invalid audit filters".into());
    }
    let rows=db.client.query(
        "SELECT id,jsonb_build_object('at',recorded_at,'actor',actor,'action',action,'category',category,'details',details)
         FROM ariadne.events WHERE project_key=$1 AND ($2='' OR category=$2)
         AND ($3='' OR strpos(lower(concat_ws(' ',actor,action,details::text)),lower($3))>0)
         AND ($4::timestamptz IS NULL OR recorded_at >= $4)
         AND ($5::timestamptz IS NULL OR recorded_at < $5)
         AND ($6::bigint IS NULL OR id < $6) ORDER BY id DESC LIMIT 101",
         &[&key,&f.category,&f.q,&from,&until,&f.before]).await.map_err(|_|DB)?;
    let before = (rows.len() > 100).then(|| rows[99].get::<_, i64>(0).to_string());
    let entries: Vec<Value> = rows.iter().take(100).map(|row| row.get(1)).collect();
    Ok(Json(
        json!({"entries":entries,"before":before,"days":retention()?}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_include_entire_last_day_in_utc() {
        assert!(date("2025-02-29", false).is_err());
        assert_eq!(
            date("2024-02-29", true)
                .ok()
                .flatten()
                .unwrap()
                .to_rfc3339(),
            "2024-03-01T00:00:00+00:00"
        );
    }

    #[tokio::test]
    #[ignore = "requires a dedicated ARIADNE_TEST_DATABASE_URL"]
    async fn audit_filters_never_export_raw_fields() {
        let url = std::env::var("ARIADNE_TEST_DATABASE_URL").unwrap();
        let db = workstore::connect(&url).await.unwrap();
        for schema in [crate::access::SCHEMA, schedule::SCHEMA] {
            db.client.batch_execute(schema).await.unwrap();
        }
        feedback::init(&db).await.unwrap();
        search_index::init(&db).await.unwrap();
        db.client.batch_execute(SCHEMA).await.unwrap();
        let key = random_id();
        db.seed(&key, &json!({"summary":"private-marker"}))
            .await
            .unwrap();
        db.trained(&key, 1, "file", "model", "admin").await.unwrap();
        db.activate(&key, 2, "model", "admin").await.unwrap();
        let issue = random_id();
        db.enqueue(&key, &issue).await.unwrap();
        db.finish(
            &key,
            &db.claim(&key).await.unwrap().unwrap(),
            &json!({"revision":3,"summary":"private-marker","decision":"review"}),
        )
        .await
        .unwrap();
        db.client
            .execute(
                "INSERT INTO ariadne.accounts(username,password_hash,roles,enabled)
            VALUES($1,'private-marker',jsonb_build_object($1::text,'operator'),true)",
                &[&key],
            )
            .await
            .unwrap();
        db.client
            .execute(
                "INSERT INTO ariadne.api_tokens(id,name,projects,scopes,token_hash,expires_at)
            VALUES($1,'private-marker',ARRAY[$1::text],'[]',$2,now())",
                &[&key, &format!("private-marker-{key}")],
            )
            .await
            .unwrap();
        db.client
            .execute("DELETE FROM ariadne.api_tokens WHERE id=$1", &[&key])
            .await
            .unwrap();
        let all = page(&db, &key, Filter::default())
            .await
            .unwrap_or_else(|e| panic!("{}", e.0))
            .0;
        assert!(!all.to_string().contains("private-marker"));
        assert_eq!(all["entries"].as_array().unwrap().len(), 7);
        assert_eq!(all["entries"][4]["details"]["artifact"], "file");
        assert_eq!(all["entries"][5]["details"]["artifact"], "file");
        let filter = Filter {
            category: "issue".into(),
            q: issue,
            ..Default::default()
        };
        let result = page(&db, &key, filter)
            .await
            .unwrap_or_else(|e| panic!("{}", e.0))
            .0;
        assert_eq!(result["entries"][0]["details"]["artifact"], "file");
        // Keep synthetic history and retention testing in a rolled-back transaction.
        db.client.batch_execute("BEGIN").await.unwrap();
        let changed = json!({
            "rules":[{"when":{"private-marker":"private-marker"}}],
            "features":["private-marker"],
            "route_metadata":{"private-marker":{"description":"private-marker"}},
            "private-marker":"never export unknown keys"
        });
        db.save(&key, 3, &changed, "editor").await.unwrap();
        db.save(&key, 4, &changed, "editor").await.unwrap();
        // Simulate an interrupted event backfill. Legacy audit rows have no diff.
        db.client
            .execute(
                "DELETE FROM ariadne.events WHERE project_key=$1 AND audit_revision=4",
                &[&key],
            )
            .await
            .unwrap();
        db.client.batch_execute(SCHEMA).await.unwrap();
        db.client.batch_execute(SCHEMA).await.unwrap();
        let entries = page(&db, &key, Filter::default())
            .await
            .unwrap_or_else(|e| panic!("{}", e.0))
            .0;
        assert!(!entries.to_string().contains("private-marker"));
        let saves: Vec<_> = entries["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["action"] == "save")
            .collect();
        assert_eq!(saves.len(), 2);
        for entry in saves {
            assert_eq!(entry["actor"], "editor");
            let expected = match entry["details"]["revision"].as_i64() {
                Some(4) => json!(["features", "route_metadata", "rules"]),
                Some(5) => json!([]),
                _ => panic!("Unexpected revision"),
            };
            assert_eq!(entry["details"]["changed_sections"], expected);
        }
        db.client.batch_execute("ROLLBACK; BEGIN").await.unwrap();
        db.client.execute("INSERT INTO ariadne.events(project_key,category,action,actor,details,recorded_at)
            SELECT $1,'job','queued','scheduler','{}',now()-interval '2 days' FROM generate_series(1,101)",&[&key]).await.unwrap();
        let first = page(&db, &key, Filter::default())
            .await
            .unwrap_or_else(|e| panic!("{}", e.0))
            .0;
        assert_eq!(first["entries"].as_array().unwrap().len(), 100);
        let second = page(
            &db,
            &key,
            Filter {
                before: Some(first["before"].as_str().unwrap().parse().unwrap()),
                ..Default::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{}", e.0))
        .0;
        assert_eq!(second["entries"].as_array().unwrap().len(), 8);
        assert!(second["before"].is_null());
        prune(&db, 1).await.unwrap();
        let kept = page(&db, &key, Filter::default())
            .await
            .unwrap_or_else(|e| panic!("{}", e.0))
            .0;
        assert_eq!(kept, all);
        db.client.batch_execute("ROLLBACK").await.unwrap();
        db.client
            .execute("DELETE FROM ariadne.accounts WHERE username=$1", &[&key])
            .await
            .unwrap();
        for table in ["imports", "audit", "projects"] {
            db.client
                .execute(
                    &format!("DELETE FROM ariadne.{table} WHERE project_key=$1"),
                    &[&key],
                )
                .await
                .unwrap();
        }
    }
}
