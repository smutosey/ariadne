//! Human labels are versioned separately from the original intake decision.
use super::*;
// One workspace process. Serialize policy changes and repeated submissions.
static POLICY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const DB: &str = "database unavailable";

pub(super) async fn init(db: &Store) -> Result<(), String> {
    db.client.batch_execute("CREATE TABLE IF NOT EXISTS ariadne.feedback(
        id bigserial PRIMARY KEY,project_key text NOT NULL REFERENCES ariadne.projects,
        issue_id text NOT NULL REFERENCES ariadne.imports,route text NOT NULL,actor text NOT NULL,
        status text NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','accepted','rejected')),
        reviewer text,created_at timestamptz NOT NULL DEFAULT now(),
        mapping jsonb NOT NULL);
        ALTER TABLE ariadne.feedback ADD COLUMN IF NOT EXISTS reviewed_at timestamptz;
        ALTER TABLE ariadne.feedback ADD COLUMN IF NOT EXISTS reasons text[] NOT NULL DEFAULT ARRAY['all'];
        ALTER TABLE ariadne.feedback ADD COLUMN IF NOT EXISTS policy_revision bigint NOT NULL DEFAULT 0;
        CREATE TABLE IF NOT EXISTS ariadne.feedback_policy(
            project_key text PRIMARY KEY REFERENCES ariadne.projects ON DELETE CASCADE,
            revision bigint NOT NULL,
            policy jsonb NOT NULL);
        CREATE INDEX IF NOT EXISTS feedback_by_issue ON ariadne.feedback(issue_id,id);
        CREATE UNIQUE INDEX IF NOT EXISTS pending_feedback ON ariadne.feedback(issue_id) WHERE status='pending';")
        .await.map_err(|_|DB.to_string())
}

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/projects/{key}/feedback", get(list).post(propose))
        .route(
            "/api/projects/{key}/feedback/policy",
            get(settings).put(configure),
        )
        .route("/api/projects/{key}/feedback/{id}", post(review))
}
async fn human(a: &App, h: &HeaderMap, key: &str) -> Result<Identity, Error> {
    request(h)?;
    if h.contains_key(header::AUTHORIZATION) {
        return Err("denied".into());
    }
    identity(a, h, key, Scope::Inbox).await
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    revision: i64,
    mode: String,
    high_confidence: bool,
    repeated: bool,
    threshold: f64,
    #[serde(default, skip_serializing)]
    confirm_auto: bool,
}

impl Policy {
    fn valid(&self) -> bool {
        (0.0..=1.0).contains(&self.threshold)
            && match self.mode.as_str() {
                "all" => true,
                "selective" => self.confirm_auto && (self.high_confidence || self.repeated),
                "off" => self.confirm_auto,
                _ => false,
            }
    }

    fn reasons(&self, result: &Value, route: &str, prior: bool) -> Vec<&'static str> {
        let mut reasons = vec![];
        match self.mode.as_str() {
            "off" => (),
            "selective" => {
                if self.high_confidence
                    && result["route"].as_str().is_some_and(|id| id != route)
                    && result["confidence"]
                        .as_f64()
                        .is_some_and(|v| v >= self.threshold)
                {
                    reasons.push("high_confidence");
                }
                if self.repeated && prior {
                    reasons.push("repeated");
                }
            }
            _ => reasons.push("all"),
        }
        if reasons.is_empty() {
            reasons.push("auto");
        }
        reasons
    }
}

async fn policy(a: &App, key: &str) -> Result<Policy, Error> {
    let row =
        a.db.client
            .query_opt(
                "SELECT policy FROM ariadne.feedback_policy WHERE project_key=$1",
                &[&key],
            )
            .await
            .map_err(|_| DB)?;
    match row {
        Some(row) => serde_json::from_value(row.get(0)).map_err(|_| DB.into()),
        None => Ok(Policy {
            revision: 0,
            mode: "all".into(),
            high_confidence: true,
            repeated: true,
            threshold: 0.8,
            confirm_auto: false,
        }),
    }
}
async fn settings(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    human(&a, &h, &key).await?;
    Ok(Json(json!(policy(&a, &key).await?)))
}
async fn configure(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(mut input): Json<Policy>,
) -> Api {
    access_api::admin(&a, &h).await?;
    if !input.valid() {
        return Err("Invalid review policy or missing confirmation".into());
    }
    let _guard = POLICY_LOCK.lock().await;
    let previous = policy(&a, &key).await?.revision;
    if input.revision != previous {
        return Err("conflict".into());
    }
    input.revision += 1;
    let value = json!(input);
    let count =
        a.db.client
            .execute(
                "WITH saved AS (
        INSERT INTO ariadne.feedback_policy AS current_policy(project_key,revision,policy)
        SELECT project_key, $2, $3 FROM ariadne.projects WHERE project_key=$1
        ON CONFLICT(project_key) DO UPDATE SET revision=excluded.revision, policy=excluded.policy
        WHERE current_policy.revision=$4 RETURNING project_key,policy)
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'settings','feedback.policy','admin',policy FROM saved",
                &[&key, &input.revision, &value, &previous],
            )
            .await
            .map_err(|_| DB)?;
    if count != 1 {
        return Err("conflict".into());
    }
    Ok(Json(value))
}
async fn list(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    human(&a, &h, &key).await?;
    let visible = a.source_key(&key).await?.visibility(&key, false).await?;
    let rows=a.db.client.query("SELECT jsonb_build_object('id',id,'issue',issue_id,'route',route,'actor',actor,'status',status,'reviewer',reviewer,'policy_revision',policy_revision,'reasons',reasons,'at',created_at)
        FROM ariadne.feedback WHERE project_key=$1 ORDER BY (status='pending') DESC,id DESC LIMIT 200",&[&key]).await.map_err(|_|DB)?;
    Ok(Json(
        json!({"items":rows.iter().map(|r|r.get::<_,Value>(0)).filter(|r|r["issue"].as_str().is_some_and(|id|visible.contains_key(id))).collect::<Vec<_>>()}),
    ))
}
#[derive(Deserialize)]
struct Change {
    issue: String,
    route: String,
    revision: i64,
}
async fn propose(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Change>,
) -> Api {
    let id = human(&a, &h, &key).await?;
    simulator::readable(&a, &key, &input.issue).await?;
    let r = a.db.get(&key).await?;
    if r.revision != input.revision {
        return Err("conflict".into());
    }
    let mapping = &r.profile["routes"][&input.route];
    if mapping.is_null() {
        return Err("Unknown route".into());
    }
    let _guard = POLICY_LOCK.lock().await;
    let policy = policy(&a, &key).await?;
    let data =
        a.db.client
            .query_opt(
                "SELECT result,
        EXISTS(SELECT 1 FROM ariadne.feedback WHERE issue_id=$2)
        FROM ariadne.imports WHERE project_key=$1 AND issue_id=$2 AND result IS NOT NULL",
                &[&key, &input.issue],
            )
            .await
            .map_err(|_| DB)?
            .ok_or("conflict")?;
    let reasons = policy.reasons(&data.get(0), &input.route, data.get(1));
    let automatic = reasons == ["auto"];
    let row =
        a.db.client
            .query_opt(
                "INSERT INTO ariadne.feedback(
        project_key,issue_id,route,actor,mapping,reasons,policy_revision,status,reviewed_at)
        SELECT project_key,$2,$3,$4,$5,$6,$7,
        CASE WHEN $8 THEN 'accepted' ELSE 'pending' END,
        CASE WHEN $8 THEN clock_timestamp() END
        FROM ariadne.projects WHERE project_key=$1 AND revision=$9
        AND NOT EXISTS(SELECT 1 FROM ariadne.feedback WHERE issue_id=$2 AND status='pending')
        ON CONFLICT DO NOTHING RETURNING id",
                &[
                    &key,
                    &input.issue,
                    &input.route,
                    &id.user,
                    &mapping,
                    &reasons,
                    &policy.revision,
                    &automatic,
                    &r.revision,
                ],
            )
            .await
            .map_err(|_| DB)?
            .ok_or("conflict")?;
    Ok(Json(json!({"id":row.get::<_,i64>(0)})))
}
#[derive(Deserialize)]
struct Review {
    accept: bool,
}
async fn review(
    State(a): State<Shared>,
    Path((key, id)): Path<(String, i64)>,
    h: HeaderMap,
    Json(input): Json<Review>,
) -> Api {
    let admin = identity(&a, &h, &key, Scope::System).await?;
    let status = if input.accept { "accepted" } else { "rejected" };
    if a.db
        .client
        .execute(
            "UPDATE ariadne.feedback f SET status=$3,reviewer=$4,reviewed_at=clock_timestamp() FROM ariadne.projects p
        WHERE f.project_key=$1 AND f.id=$2 AND f.status='pending' AND p.project_key=f.project_key
        AND ($3='rejected' OR p.profile->'routes'->f.route=f.mapping)",
            &[&key, &id, &status, &admin.user],
        )
        .await
        .map_err(|_| DB)?
        != 1
    {
        return Err("conflict".into());
    }
    Ok(Json(json!({})))
}

// Only labels for resolved issues enter training. Never replace validation labels.
pub(super) async fn labels(
    db: &Store,
    key: &str,
    p: &Value,
    ds: &mut crate::dataset::Dataset,
) -> Result<(), Error> {
    let rows = db
        .client
        .query(
            "SELECT DISTINCT ON(issue_id) issue_id,route,mapping FROM ariadne.feedback
        WHERE project_key=$1 AND status='accepted' ORDER BY issue_id,id DESC",
            &[&key],
        )
        .await
        .map_err(|_| DB)?;
    let labels: std::collections::HashMap<String, String> = rows
        .iter()
        .filter_map(|row| {
            let route: String = row.get(1);
            (p["routes"][&route] == row.get::<_, Value>(2)).then(|| (row.get(0), route))
        })
        .collect();
    for issue in ds.issues.iter_mut().filter(|i| i.split == "train") {
        if let Some(route) = labels.get(&issue.id) {
            issue.route = Some(route.clone())
        }
    }
    if ds
        .issues
        .iter()
        .filter(|i| i.split == "train")
        .map(|i| &i.route)
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        < 2
    {
        return Err("Need two distinct training classes".into());
    }
    Ok(())
}

#[test]
fn selective_review_matches_either_dispute() {
    let mut p = Policy {
        revision: 0,
        mode: "selective".into(),
        high_confidence: true,
        repeated: true,
        threshold: 0.8,
        confirm_auto: true,
    };
    let d = json!({"route":"a","confidence":0.8});
    let low = json!({"route":"a","confidence":0.79});
    assert_eq!(p.reasons(&d, "b", false), ["high_confidence"]);
    assert_eq!(p.reasons(&d, "b", true), ["high_confidence", "repeated"]);
    assert_eq!(p.reasons(&low, "b", true), ["repeated"]);
    assert_eq!(p.reasons(&low, "b", false), ["auto"]);
    assert_eq!(p.reasons(&d, "a", false), ["auto"]);
    assert_eq!(p.reasons(&d, "a", true), ["repeated"]);
    for unknown in [
        json!({"route":"a","confidence":null}),
        json!({"route":null,"confidence":0.95}),
    ] {
        assert_eq!(p.reasons(&unknown, "b", false), ["auto"]);
        assert_eq!(p.reasons(&unknown, "b", true), ["repeated"]);
    }
    p.repeated = false;
    assert!(p.valid());
    assert_eq!(p.reasons(&d, "b", true), ["high_confidence"]);
    assert_eq!(p.reasons(&low, "b", true), ["auto"]);
    p.repeated = true;
    p.high_confidence = false;
    assert!(p.valid());
    assert_eq!(p.reasons(&d, "b", false), ["auto"]);
    assert_eq!(p.reasons(&d, "b", true), ["repeated"]);
    p.repeated = false;
    assert!(!p.valid());
    p.mode = "off".into();
    assert_eq!(p.reasons(&d, "b", true), ["auto"]);
    p.confirm_auto = false;
    assert!(!p.valid());
    p.mode = "all".into();
    assert_eq!(p.reasons(&low, "b", false), ["all"]);
}
