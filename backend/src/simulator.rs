//! Control plane for synthetic tickets only. Real Jira mutations are unsupported.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn router() -> Router<Shared> {
    Router::new().route("/api/projects/{key}/simulator", get(state).post(change))
}

async fn state(State(a): State<Shared>, Path(key): Path<String>, h: HeaderMap) -> Api {
    access_api::admin(&a, &h).await?;
    if !a.source_key(&key).await?.local() {
        return Err("Simulator unavailable".into());
    }
    let (mut data, catalog) = tokio::try_join!(a.jira.simulator(&key), a.jira.metadata())?;
    let source = catalog
        .as_array()
        .and_then(|list| list.iter().find(|m| m["key"] == key))
        .ok_or("not found")?;
    if !data.is_object() {
        return Err("Invalid simulator response".into());
    }
    data["metadata"] = source.clone();
    data["webhook"] = json!(intake::webhook_enabled());
    Ok(Json(data))
}

async fn change(
    State(a): State<Shared>,
    Path(key): Path<String>,
    h: HeaderMap,
    Json(mut input): Json<Value>,
) -> Api {
    access_api::admin(&a, &h).await?;
    if !a.source_key(&key).await?.local() {
        return Err("Simulator unavailable".into());
    }
    let action = match input["action"].as_str() {
        Some(action @ ("create" | "update" | "delete" | "replay")) => format!("simulator.{action}"),
        _ => return Err("Invalid simulator action".into()),
    };
    if let Some(issue) = input.get("key")
        && !issue
            .as_str()
            .is_some_and(|id| crate::jira::scoped(&key, id))
    {
        return Err("denied".into());
    }
    if !intake::webhook_enabled() {
        input["notify"] = json!(false);
    }
    let result = a.jira.change_simulator(&key, &input).await?;
    let id = result["key"]
        .as_str()
        .filter(|id| crate::jira::scoped(&key, id))
        .ok_or("Invalid simulator response")?;
    let details = json!({"issue":id,"version":result["version"],"delivery":result["delivery"]});
    // A simulator commit cannot be undone if the separate audit database goes down.
    if a.db
        .client
        .execute(
            "INSERT INTO ariadne.events(project_key,category,action,actor,details)
        VALUES ($1,'issue',$2,'admin',$3)",
            &[&key, &action, &details],
        )
        .await
        .is_err()
    {
        eprintln!("Simulator audit unavailable after mutation.");
    }
    Ok(Json(result))
}

pub(super) async fn readable(a: &App, key: &str, issue: &str) -> Result<(), Error> {
    if !crate::jira::scoped(key, issue)
        || !a
            .source_key(key)
            .await?
            .visibility(key, false)
            .await?
            .contains_key(issue)
    {
        return Err("not found".into());
    }
    Ok(())
}

type Readers = BTreeSet<String>;
fn common(audience: Option<&Readers>, history: BTreeMap<String, Readers>) -> BTreeSet<String> {
    let Some(readers) = audience.filter(|r| !r.is_empty()) else {
        return BTreeSet::new();
    };
    history
        .into_iter()
        .filter_map(|(id, visible)| readers.is_subset(&visible).then_some(id))
        .collect()
}

pub(super) async fn candidates(a: &App, key: &str, issue: &str) -> BTreeSet<String> {
    if !a.source_key(key).await.is_ok_and(|j| j.local()) {
        return BTreeSet::new();
    }
    // Missing permission information suppresses all hits, including cached summaries.
    let Ok((all, resolved)) =
        tokio::try_join!(a.jira.visibility(key, false), a.jira.visibility(key, true))
    else {
        return BTreeSet::new();
    };
    if issue == format!("{key}-0") {
        // Ad-hoc text search has no Jira audience. Show only universally visible examples.
        common(
            Some(&Readers::from(["alice".into(), "bob".into()])),
            resolved,
        )
    } else {
        common(all.get(issue), resolved)
    }
}
pub(super) fn restrict(entries: &mut Vec<Value>, allowed: &BTreeSet<String>) {
    entries.retain(|e| e["id"].as_str().is_some_and(|id| allowed.contains(id)));
}

#[test]
fn visibility_requires_every_reader() {
    let both = Readers::from(["alice".into(), "bob".into()]);
    let one = Readers::from(["alice".into()]);
    let history = BTreeMap::from([("A-1".into(), one.clone()), ("A-2".into(), both.clone())]);
    assert!(common(None, history.clone()).is_empty());
    assert!(common(Some(&Readers::new()), history.clone()).is_empty());
    assert_eq!(common(Some(&one), history.clone()).len(), 2);
    assert_eq!(common(Some(&both), history), BTreeSet::from(["A-2".into()]));
}
