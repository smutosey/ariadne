//! Project-level estimates from comparable human handling-time samples.
use super::*;
use axum::extract::Query;
use serde::Serialize;

const DB: &str = "database unavailable";

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/projects/{key}/analytics", get(report))
        .route(
            "/api/projects/{key}/analytics/measurements",
            axum::routing::put(save),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Period {
    days: Option<u32>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    source: String,
    before_seconds: f64,
    after_seconds: f64,
    before_count: u32,
    after_count: u32,
    comparable: bool,
}
impl Sample {
    fn valid(&self) -> bool {
        self.comparable
            && matches!(self.source.as_str(), "observation" | "time_tracking")
            && self.before_count > 0
            && self.after_count > 0
            && (0.0..=86400.0).contains(&self.before_seconds)
            && self.before_seconds > 0.0
            && (0.0..=86400.0).contains(&self.after_seconds)
    }
    fn estimate(&self, dispatched: u64) -> f64 {
        (self.before_seconds - self.after_seconds) * dispatched as f64
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateStudy {
    revision: i64,
    sample: Value,
}

async fn save(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<UpdateStudy>,
) -> Api {
    access_api::admin(&a, &h).await?;
    a.db.get(&key).await?;
    let sample: Option<Sample> =
        serde_json::from_value(input.sample).map_err(|_| "Invalid measurements")?;
    if sample.as_ref().is_some_and(|s| !s.valid()) {
        return Err("Invalid measurements".into());
    }
    let sample = sample.map(|v| json!(v));
    let updated=a.db.client.execute("WITH saved AS (
 INSERT INTO ariadne.time_studies AS study(project_key,revision,sample)
 SELECT $1::text,1,$2::jsonb WHERE $3::bigint=0 OR EXISTS (SELECT 1 FROM ariadne.time_studies WHERE project_key=$1)
 ON CONFLICT(project_key) DO UPDATE SET revision=study.revision+1,sample=excluded.sample,updated_at=clock_timestamp()
 WHERE study.revision=$3 RETURNING revision,sample)
 INSERT INTO ariadne.events(project_key,category,action,actor,details)
 SELECT $1,'settings','analytics.measurements','admin',jsonb_build_object('revision',revision,'sample',sample) FROM saved",
 &[&key,&sample,&input.revision]).await.map_err(|_|DB)?;
    if updated != 1 {
        return Err("conflict".into());
    }
    Ok(Json(json!({"revision":input.revision+1})))
}

async fn estimate(a: &App, key: &str, dispatched: u64, editable: bool) -> Result<Value, Error> {
    let row=a.db.client.query_opt("SELECT revision,sample,to_jsonb(updated_at) FROM ariadne.time_studies WHERE project_key=$1",&[&key]).await.map_err(|_|DB)?;
    let (revision, raw, updated_at) = row
        .map(|r| {
            (
                r.get::<_, i64>(0),
                r.get::<_, Option<Value>>(1),
                r.get::<_, Value>(2),
            )
        })
        .unwrap_or((0, None, Value::Null));
    let sample: Option<Sample> = raw
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| DB)?;
    let saved = sample
        .as_ref()
        .filter(|s| s.valid())
        .map(|s| s.estimate(dispatched));
    Ok(
        json!({"revision":revision,"editable":editable,"updated_at":updated_at,"sample":sample,"dispatched":dispatched,"saved_seconds":saved}),
    )
}

fn counter(file: &str) -> Option<u64> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}
fn cpu_us() -> Option<u64> {
    let text = std::fs::read_to_string("/sys/fs/cgroup/cpu.stat").ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("usage_usec ")?.parse().ok())
}
async fn resources() -> Value {
    // Report only counters available in the workspace cgroup.
    let start = std::time::Instant::now();
    let first = cpu_us();
    let cores = if let Some(first) = first {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cpu_us()
            .and_then(|last| last.checked_sub(first))
            .map(|delta| delta as f64 / 1e6 / start.elapsed().as_secs_f64())
    } else {
        None
    };
    json!({"cpu_cores":cores,"memory_bytes":counter("/sys/fs/cgroup/memory.current"),"memory_limit_bytes":counter("/sys/fs/cgroup/memory.max")})
}

async fn report(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Query(period): Query<Period>,
) -> Api {
    if h.contains_key(header::AUTHORIZATION) {
        return Err("denied".into());
    }
    let id = identity(&a, &h, &key, Scope::Stats).await?;
    let days = period.days.unwrap_or(30);
    if !(1..=90).contains(&days) {
        return Err("Expected 1 to 90 days".into());
    }
    let length = days as i32;
    let params: &[&(dyn tokio_postgres::types::ToSql + Sync)] = &[&key, &length];
    let (result,qwen,resource,sql)=tokio::join!(
 analytics::report(&a,&key,days),catalog_llm::status(),resources(),
 a.db.client.query_one("SELECT count(*) FILTER(WHERE status='queued'),count(*) FILTER(WHERE status='running'),
 count(*) FILTER(WHERE status='failed' AND requested_at >= date_trunc('day',now(),'UTC') - ($2::int-1)*interval '24 hours')
 FROM ariadne.schedule_runs WHERE project_key=$1",params));
    let jobs = sql.map_err(|_| DB)?;
    let mut health = json!({"simulator":true,"database":true,"qwen":qwen,"resources":resource,
 "jobs":{"queued":jobs.get::<_,i64>(0),"running":jobs.get::<_,i64>(1),"failed":jobs.get::<_,i64>(2)}});
    let mut report = match result {
        Ok(v) => v,
        Err(e)
            if e.0.starts_with("Jira ")
                || e.0.starts_with("Invalid Jira")
                || e.0.starts_with("Invalid simulator")
                || e.0 == "Simulator unavailable" =>
        {
            health["simulator"] = json!(false);
            return Ok(Json(json!({"unavailable":true,"health":health})));
        }
        Err(e) => return Err(e),
    };
    report["health"] = health;
    report["unavailable"] = json!(false);
    report["impact"] = estimate(
        &a,
        &key,
        report["summary"]["dispatched"].as_u64().ok_or(DB)?,
        id.user == "admin",
    )
    .await?;
    Ok(Json(report))
}

#[test]
fn study_handles_cost_and_incomplete_measurements() {
    let mut study = Sample {
        before_seconds: 45.,
        after_seconds: 55.,
        before_count: 3,
        after_count: 3,
        source: "observation".into(),
        comparable: true,
    };
    assert!(study.valid());
    assert_eq!(study.estimate(4), -40.);
    study.after_seconds = 0.;
    assert_eq!(study.estimate(2), 90.);
    study.before_count = 0;
    assert!(!study.valid());
    study.before_count = 3;
    study.comparable = false;
    assert!(!study.valid());
}
