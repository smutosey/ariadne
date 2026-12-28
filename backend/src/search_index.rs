use super::*;

fn db_error(_: tokio_postgres::Error) -> String {
    "database unavailable".into()
}

pub(super) async fn init(db: &Store) -> Result<(), String> {
    db.client.batch_execute("CREATE TABLE IF NOT EXISTS ariadne.search_index(
        project_key text PRIMARY KEY REFERENCES ariadne.projects, artifact text NOT NULL,
        model text NOT NULL, entries jsonb NOT NULL, changed integer NOT NULL,
        removed integer NOT NULL, refreshed timestamptz NOT NULL DEFAULT now(), actor text NOT NULL);
        ALTER TABLE ariadne.search_index ADD COLUMN IF NOT EXISTS generation bigint NOT NULL DEFAULT 1;
        CREATE TABLE IF NOT EXISTS ariadne.search_settings(
        project_key text PRIMARY KEY REFERENCES ariadne.projects, polling boolean NOT NULL); ALTER TABLE ariadne.search_settings ADD COLUMN IF NOT EXISTS edited_by text;").await.map_err(db_error)
}

pub(super) async fn snapshot(a: &App, key: &str, r: &Record) -> Result<Option<Value>, String> {
    Ok(a.db.client.query_opt("SELECT entries FROM ariadne.search_index WHERE project_key=$1 AND artifact=$2 AND model=$3",
        &[&key,&r.artifact,&r.active]).await.map_err(db_error)?.map(|row|row.get(0)))
}

pub(super) async fn refresh_index(a: &App, key: &str, user: &str) -> Result<(), String> {
    let _guard = a.index_lock.lock().await;
    let policy = mode(a, key).await?;
    if (user == "poll" && policy != Mode::Hybrid)
        || (user == "scheduler" && !matches!(policy, Mode::Schedule | Mode::Hybrid))
    {
        return Ok(());
    }
    if policy == Mode::Training {
        return Err("Index refresh requires schedule, events or hybrid mode".into());
    }
    let r = a.db.get(key).await?;
    let Some(mut b) = a.cache.model(&r).await? else {
        return Err("Activate a model first".into());
    };
    let previous = snapshot(a, key, &r).await?;
    let p = &r.profile;
    let rows = a
        .source(p)
        .await?
        .history(
            key,
            p["issue_type"].as_str().ok_or("Missing type")?,
            &project::fields(p),
        )
        .await?;
    let issues = project::search_rows(p, rows)?;
    let name = r.active.ok_or("Missing active model")?;
    let initial = previous.is_none();
    let (entries, changed, removed) = tokio::task::spawn_blocking(move || {
        b.reconcile(&name, previous.unwrap_or(json!([])), issues)
    })
    .await
    .map_err(|_| "Index unavailable")??;
    if !initial && changed + removed == 0 && user == "poll" {
        return Ok(());
    }
    let updated=a.db.client.execute("INSERT INTO ariadne.search_index(project_key,artifact,model,entries,changed,removed,actor)
        SELECT project_key,artifact,active,$3,$4,$5,$6 FROM ariadne.projects WHERE project_key=$1 AND revision=$2
        FOR UPDATE ON CONFLICT(project_key) DO UPDATE SET artifact=excluded.artifact,model=excluded.model,
        generation=ariadne.search_index.generation+1,entries=excluded.entries,changed=excluded.changed,removed=excluded.removed,actor=excluded.actor,refreshed=now()",
        &[&key,&r.revision,&entries,&(changed as i32),&(removed as i32),&user]).await.map_err(db_error)?;
    if updated != 1 {
        return Err("conflict".into());
    }
    Ok(())
}

pub(super) async fn poll(a: &App, key: &str) -> Result<(), String> {
    let r = a.db.get(key).await?;
    if r.active.is_some() && mode(a, key).await? == Mode::Hybrid {
        refresh_index(a, key, "poll").await?
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Training,
    Schedule,
    Events,
    Hybrid,
}

async fn mode(a: &App, key: &str) -> Result<Mode, String> {
    let Some(row) =
        a.db.client
            .query_opt(
                "SELECT mode FROM ariadne.search_settings WHERE project_key=$1",
                &[&key],
            )
            .await
            .map_err(db_error)?
    else {
        return Ok(Mode::Hybrid);
    };
    serde_json::from_value(json!(row.get::<_, &str>(0))).map_err(|_| "Invalid index mode".into())
}

/// Reconcile one key against its current state, including delayed and repeated events.
/// Only the matching JSON entry crosses the database boundary after initialization.
pub(super) async fn event(a: &App, key: &str, issue: &str) -> Result<bool, String> {
    let _guard = a.index_lock.lock().await;
    if !matches!(mode(a, key).await?, Mode::Events | Mode::Hybrid) {
        return Ok(false);
    }
    let r = a.db.get(key).await?;
    let Some(name) = r.active.clone() else {
        return Ok(false);
    };
    let p = &r.profile;
    let row = a
        .source(p)
        .await?
        .resolved_issue(key, issue, &project::fields(p))
        .await?;
    let rows = project::search_rows(p, row.into_iter().collect())?;
    let prior = a.db.client.query_opt(
        "SELECT generation,hit.item,hit.pos FROM ariadne.search_index s
        LEFT JOIN LATERAL (
          SELECT item,(ord-1)::integer AS pos FROM jsonb_array_elements(s.entries) WITH ORDINALITY AS x(item,ord)
          WHERE item->>'id'=$4 LIMIT 1
        ) hit ON true WHERE project_key=$1 AND artifact=$2 AND model=$3",
        &[&key,&r.artifact,&name,&issue]).await.map_err(db_error)?;
    let Some(mut bundle) = a.cache.model(&r).await? else {
        return Err("Missing active model".into());
    };
    let previous = prior
        .as_ref()
        .and_then(|row| row.get::<_, Option<Value>>(1));
    let initial = prior.is_none();
    let filtered = !p["search"]["jql"].as_str().unwrap_or("").trim().is_empty();
    let issue = issue.to_owned();
    let (entries, changed, removed) = tokio::task::spawn_blocking(move || {
        // With a custom JQL, training entries have not passed the search predicate.
        let mut base = if initial && !filtered {
            bundle.initial_index(&name)?
        } else {
            json!([])
        };
        let previous =
            previous.or_else(|| base.as_array()?.iter().find(|e| e["id"] == issue).cloned());
        let (patch, changed, removed) =
            bundle.reconcile(&name, json!(previous.into_iter().collect::<Vec<_>>()), rows)?;
        if initial {
            let entries = base.as_array_mut().ok_or("Invalid search snapshot")?;
            entries.retain(|e| e["id"] != issue);
            entries.extend(patch.as_array().ok_or("Invalid patch")?.iter().cloned());
            Ok::<_, String>((base, changed, removed))
        } else {
            Ok((patch, changed, removed))
        }
    })
    .await
    .map_err(|_| "Index unavailable")??;
    if changed + removed == 0 {
        return Ok(false);
    }
    let generation = prior.as_ref().map(|r| r.get::<_, i64>(0));
    let pos = prior.as_ref().and_then(|r| r.get::<_, Option<i32>>(2));
    let updated=a.db.client.execute(
        "INSERT INTO ariadne.search_index AS s(project_key,artifact,model,entries,changed,removed,actor)
         SELECT project_key,artifact,active,$3,$4,$5,'webhook' FROM ariadne.projects WHERE project_key=$1 AND revision=$2
         FOR UPDATE ON CONFLICT(project_key) DO UPDATE SET artifact=excluded.artifact,model=excluded.model,
         generation=s.generation+1, entries=CASE
           WHEN $6::bigint IS NULL THEN excluded.entries
           WHEN $7::integer IS NULL THEN s.entries || excluded.entries
           WHEN excluded.removed=1 THEN s.entries - $7::integer
           ELSE jsonb_set(s.entries,ARRAY[$7::integer::text],excluded.entries->0) END,
         changed=excluded.changed,removed=excluded.removed,actor=excluded.actor,refreshed=now()
         WHERE ($6 IS NULL AND (s.artifact,s.model) IS DISTINCT FROM (excluded.artifact,excluded.model))
         OR s.generation=$6",
         &[&key,&r.revision,&entries,&(changed as i32),&(removed as i32),&generation,&pos]).await.map_err(db_error)?;
    if updated != 1 {
        return Err("conflict".into());
    }
    Ok(true)
}

pub(super) async fn status(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    identity(&a, &h, &key, Scope::Manage).await?;
    let info:Option<Value>=a.db.client.query_opt("SELECT jsonb_build_object('total',jsonb_array_length(entries),'changed',changed,'removed',removed,'at',refreshed,'actor',actor,'model',model)
        FROM ariadne.search_index s JOIN ariadne.projects p USING(project_key,artifact) WHERE project_key=$1 AND model=active",
        &[&key]).await.map_err(db_error)?.map(|row|row.get(0));
    let policy = mode(&a, &key).await?;
    Ok(Json(
        json!({"mode":policy,"polling":policy==Mode::Hybrid,"events_available":intake::webhook_enabled(),"snapshot":info}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    polling: Option<bool>,
    mode: Option<Mode>,
}
pub(super) async fn save_settings(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(input): Json<Settings>,
) -> Api {
    let id = identity(&a, &h, &key, Scope::Manage).await?;
    let policy = match (input.mode, input.polling) {
        (Some(m), None) => m,
        (None, Some(true)) => Mode::Hybrid,
        (None, Some(false)) => Mode::Schedule,
        _ => return Err("Choose one index mode".into()),
    };
    let _guard = a.index_lock.lock().await;
    a.db.client.execute("INSERT INTO ariadne.search_settings(project_key,polling,edited_by,mode) VALUES($1,$2,$3,$4) ON CONFLICT(project_key) DO UPDATE SET polling=excluded.polling,edited_by=excluded.edited_by,mode=excluded.mode",
        &[&key,&(policy==Mode::Hybrid),&id.user,&json!(policy).as_str().unwrap()]).await.map_err(db_error)?;
    status(State(a.clone()), Path(key), h).await
}
