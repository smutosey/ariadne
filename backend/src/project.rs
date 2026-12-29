//! Profile-specific mapping at the edge of the shared ML pipeline.
use crate::{
    dataset::{Dataset, Issue, Route},
    jira,
    ml::Bundle,
    replay,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn validated(key: &str, profile: Value) -> Result<Value, String> {
    let yaml = serde_yaml_ng::to_string(&json!({"schema_version":1,"profiles":[profile]}))
        .map_err(|_| "Invalid profile")?;
    let p = replay::workspace_profiles(&yaml)?.remove(0);
    if p["project"] != key
        || key.is_empty()
        || !key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err("Project key mismatch".into());
    }
    let routes = p["routes"].as_object().ok_or("Missing routes")?;
    let unique: BTreeSet<_> = routes.values().map(Value::to_string).collect();
    if unique.len() != routes.len() {
        return Err("Each route must have distinct outputs".into());
    }
    Ok(p)
}
pub fn fields(p: &Value) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for field in ["features", "class_fields"] {
        for key in p[field].as_array().unwrap() {
            keys.insert(key.as_str().unwrap().to_owned());
        }
    }
    for rule in p["rules"].as_array().unwrap() {
        let alternatives = rule["any_of"].as_array().into_iter().flatten();
        for group in std::iter::once(&rule["when"]).chain(alternatives) {
            keys.extend(group.as_object().unwrap().keys().cloned());
        }
    }
    keys.into_iter().collect()
}
pub(crate) fn text(p: &Value, issue: &jira::Issue) -> (String, String) {
    let mut parts = p["features"].as_array().unwrap().iter().map(|k| {
        let v = &issue.fields[k.as_str().unwrap()];
        if let Some(items) = v.as_array() {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            v.as_str().unwrap_or("").to_string()
        }
    });
    let summary = parts.next().unwrap_or_default();
    (summary, parts.collect::<Vec<_>>().join("\n"))
}

pub(crate) fn eligible(p: &Value, history: Vec<jira::Issue>) -> Result<Vec<Issue>, String> {
    let routes = p["routes"].as_object().unwrap();
    let aliases = p["aliases"].as_array().into_iter().flatten();
    let mut mapping: Vec<_> = routes
        .iter()
        .map(|(key, value)| (key.as_str(), value))
        .collect();
    mapping.extend(aliases.map(|a| (a["route"].as_str().unwrap(), &a["outputs"])));
    let mut issues = vec![];
    for ticket in history {
        if !jira::scoped(p["project"].as_str().ok_or("Missing project")?, &ticket.key) {
            return Err("Project mismatch".into());
        }

        if ticket.issue_type != p["issue_type"] {
            continue;
        }
        let mut matches = mapping.iter().copied().filter(|(_, r)| {
            r.as_object()
                .unwrap()
                .iter()
                .all(|(k, v)| ticket.fields.get(k) == Some(v))
        });
        let Some((id, _)) = matches.next() else {
            continue;
        };
        if matches.next().is_some() {
            continue;
        }
        let (summary, description) = text(p, &ticket);
        if summary.trim().is_empty() {
            continue;
        }
        issues.push(Issue {
            id: ticket.key,
            created_at: ticket.created,
            language: "unknown".into(),
            summary,
            description,
            split: "train".into(),
            route: Some(id.to_owned()),
        })
    }
    issues.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    Ok(issues)
}
fn filtered_rows(p: &Value, mut rows: Vec<jira::Issue>, query: &str) -> Result<Vec<Issue>, String> {
    let project = p["project"].as_str().ok_or("Missing project")?;
    let filter = crate::filter::parse(query, project)?;
    // Reject a mixed source even if the user's expression would hide the foreign row.
    if rows.iter().any(|row| !jira::scoped(project, &row.key)) {
        return Err("Project mismatch".into());
    }
    rows.retain(|row| filter.matches(row));
    eligible(p, rows)
}

pub(crate) fn search_rows(p: &Value, rows: Vec<jira::Issue>) -> Result<Vec<Issue>, String> {
    filtered_rows(p, rows, p["search"]["jql"].as_str().unwrap_or(""))
}

pub fn dataset(p: &Value, history: Vec<jira::Issue>) -> Result<Dataset, String> {
    let routes = p["routes"].as_object().unwrap();
    let mut issues = filtered_rows(p, history, p["training_jql"].as_str().unwrap_or(""))?;
    if issues.len() < 5 {
        return Err("Need at least five resolved issues matching configured routes".into());
    }
    let split = issues.len() * 4 / 5;
    for row in &mut issues[split..] {
        row.split = "validation".into()
    }
    if issues[..split]
        .iter()
        .map(|i| &i.route)
        .collect::<BTreeSet<_>>()
        .len()
        < 2
    {
        return Err("Need at least two routes in the training split".into());
    }
    let catalog = routes
        .keys()
        .map(|id| {
            (
                id.clone(),
                Route {
                    metadata: p["route_metadata"].get(id).cloned(),
                    team: String::new(),
                    level1: id.clone(),
                    level2: String::new(),
                    system: String::new(),
                },
            )
        })
        .collect();
    Ok(Dataset {
        project: p["project"].as_str().unwrap().into(),
        limit: p["search"]["limit"].as_u64().unwrap_or(5) as usize,
        thresholds: search_policy(p)?,
        issues,
        routes: catalog,
        relevance: BTreeMap::new(),
    })
}

pub fn decide(
    p: &Value,
    issue: &jira::Issue,
    model: Option<(&mut Bundle, &str)>,
) -> Result<Value, String> {
    decide_with_route(p, issue, model, None)
}
pub(crate) fn decide_with_route(
    p: &Value,
    issue: &jira::Issue,
    model: Option<(&mut Bundle, &str)>,
    external: Option<Option<String>>,
) -> Result<Value, String> {
    let key = p["project"].as_str().ok_or("Missing project")?;
    if !jira::scoped(key, &issue.key) {
        return Ok(
            json!({"decision":"review","route":null,"reason":"unknown_context","confidence":null,"outputs":{},"similar":[]}),
        );
    }
    let mut result = replay::evaluate_profile(p, key, &issue.issue_type, &issue.fields)?;
    result["confidence"] = Value::Null;
    if !matches!(
        result["reason"].as_str(),
        Some("rule_match" | "no_match" | "confidence_unavailable")
    ) {
        return Ok(result);
    }
    if let Some((bundle, name)) = model {
        if bundle.report["project"] != key {
            return Err("Model scope mismatch".into());
        }
        let (summary, description) = text(p, issue);
        if summary.trim().is_empty() {
            return Ok(result);
        }
        let prediction = match external {
            Some(route) if name == crate::hybrid::NAME => bundle.score(
                &summary,
                &description,
                Some(crate::hybrid::WORD),
                &issue.key,
                Some(route),
            )?,
            Some(route) => {
                bundle.predict_catalog_excluding(&summary, &description, route, &issue.key)?
            }
            None => bundle.predict_excluding(&summary, &description, Some(name), &issue.key)?,
        };
        if result["reason"] == "confidence_unavailable" {
            result = replay::evaluate_with_prediction(
                p,
                key,
                &issue.issue_type,
                &issue.fields,
                Some(&prediction),
            )?;
        }
        let route = prediction["route"]["id"].as_str();
        if result["reason"] == "no_match" {
            if let Some(id) = route
                && !p["routes"][id].is_null()
            {
                result = json!({"decision":"suggest","reason":"model_match","route":id,"outputs":p["routes"][id],"similar":[]});
            } else {
                result["reason"] = json!("model_review");
                result["cross_class"] =
                    json!(route.is_none() && prediction["confidence"].is_number());
            }
        }
        let agrees = route.is_some() && result["route"] == prediction["route"]["id"];
        result["confidence"] = if agrees {
            prediction["confidence"].clone()
        } else {
            Value::Null
        };
        // Training rows lack filter metadata. Only a refreshed index can prove eligibility.
        if (agrees || cross_class(&result))
            && p["search"]["jql"].as_str().unwrap_or("").trim().is_empty()
        {
            result["similar"] = prediction["similar"].clone();
        }
    }
    Ok(result)
}

pub(crate) fn cross_class(result: &Value) -> bool {
    result["reason"] == "model_review" && result["route"].is_null() && result["cross_class"] == true
}

fn search_policy(p: &Value) -> Result<crate::thresholds::Policy, String> {
    serde_json::from_value::<Option<replay::Search>>(p["search"].clone())
        .map(|s| s.map_or_else(Default::default, |s| s.policy()))
        .map_err(|_| "Invalid search preferences".into())
}
pub(crate) fn comment(p: &Value, result: &Value) -> Option<String> {
    let class = result["route"].as_str()?;
    let hits = result["similar"].as_array()?;
    if hits.is_empty() {
        return None;
    }
    let template = p["search"]["comment_template"]
        .as_str()
        .unwrap_or("Найдены похожие заявки\n{issues}");
    let rows = hits
        .iter()
        .map(|row| {
            let id = row["id"].as_str()?;
            Some(match (row["summary"].as_str(), row["score"].as_f64()) {
                (Some(title), Some(score)) => format!(
                    "{id} — {} ({:.0}%)",
                    title.split_whitespace().collect::<Vec<_>>().join(" "),
                    100.0 * score.clamp(0.0, 1.0)
                ),
                _ => id.to_string(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(
        template
            .replace("{route}", class)
            .replace("{issues}", &rows.join("\n")),
    )
}
#[test]
fn legacy_high_minimum_only_lifts_automatic_raised_cutoff() {
    let mut profile = json!({"project":"OPS","issue_type":"Incident","features":["summary"],
        "class_fields":["area"],"rules":[],"write_enabled":false,
        "routes":{"auth":{"area":"login"},"net":{"area":"vpn"}},
        "search":{"limit":5,"minimum":0.83,"per_route":{"auth":0.95},"comment_template":"{issues}"}
    });
    let saved = validated("OPS", profile.clone()).unwrap();
    assert!(saved["search"].get("raised").is_none());
    assert!(saved["search"].get("raised_per_route").is_none());
    let policy = search_policy(&saved).unwrap();
    assert_eq!(policy.resolve("auth", 0.5, 0.75).unwrap(), (0.95, 0.95));
    assert_eq!(policy.resolve("net", 0.5, 0.75).unwrap(), (0.83, 0.83));
    profile["search"]["raised"] = json!(0.8);
    assert!(validated("OPS", profile.clone()).is_err());
    profile["search"]["raised"] = json!(0.9);
    assert!(validated("OPS", profile.clone()).is_err());
    profile["search"]["raised_per_route"] = json!({"auth":0.96});
    assert!(validated("OPS", profile).is_ok());
}

#[test]
fn scoped_search_preferences() {
    let p = json!({"search":{"limit":5,"minimum":0.4,"per_route":{"one":0.95},"raised_per_route":{"one":0.99},"comment_template":"{route} / {issues}"}});
    let policy = search_policy(&p).unwrap();
    assert_eq!(policy.resolve("one", 0.5, 0.7).unwrap(), (0.95, 0.99));
    assert_eq!(policy.resolve("two", 0.5, 0.7).unwrap().0, 0.4);
    assert_eq!(comment(&p, &json!({"route":"one","similar":[]})), None);
    assert_eq!(
        comment(&p, &json!({"route":"one","similar":[{"id":"STD-3"}]})).as_deref(),
        Some("one / STD-3")
    );
}

#[test]
fn merged_history_respects_scope_and_training_filter() {
    let profile = validated(
        "OPS",
        json!({
            "project":"OPS","issue_type":"Incident","features":["summary"],
            "class_fields":["area"],"rules":[],"write_enabled":false,
            "routes":{"auth":{"area":"login"},"net":{"area":"vpn"}},
            "route_metadata":{"auth":{"name":"Sign in","keywords":["password reset"]}},
            "aliases":[{"outputs":{"area":"password"},"route":"auth"}],
            "training_jql":"project=OPS AND (labels=priority OR labels=urgent)",
            "search":{"limit":1,"jql":"labels = other OR (project=OPS AND labels=urgent)","comment_template":"{issues}","raised":0.85}
        }),
    )
    .unwrap();
    let rows: Vec<_>=["password","vpn","login","vpn","password","unknown","vpn"].iter().enumerate().map(|(i,area)|jira::Issue {
        key:format!("OPS-{}",i+1), issue_type:"Incident".into(),
        created:"2025-01-03T00:00:00Z".parse().unwrap(),
        fields:json!({"summary":"Synthetic example","area":area,"labels":[if i==6{"other"}else{"priority"}]})
    }).collect();
    let ds = dataset(&profile, rows.clone()).unwrap();
    assert_eq!(ds.issues.len(), 5);
    assert_eq!(
        ds.routes["auth"].metadata.as_ref(),
        Some(&profile["route_metadata"]["auth"])
    );
    assert!(ds.routes["net"].metadata.is_none());
    assert_eq!(ds.issues[0].text(), "Synthetic example\n");
    assert_eq!(ds.issues[0].route.as_deref(), Some("auth"));
    assert_eq!(ds.issues[4].split, "validation");
    let index = search_rows(&profile, rows.clone()).unwrap();
    assert_eq!(index.len(), 1);
    assert_eq!(index[0].id, "OPS-7");
    let mut model = Bundle::train(&ds, false, false).unwrap();
    let result = decide(&profile, &rows[6], Some((&mut model, "Char TF-IDF"))).unwrap();
    assert!(cross_class(&result));
    assert_eq!(result["similar"], json!([]));
    let qwen = decide_with_route(
        &profile,
        &rows[6],
        Some((&mut model, "Char TF-IDF")),
        Some(None),
    )
    .unwrap();
    assert!(!cross_class(&qwen));
    assert!(qwen["confidence"].is_null());
    let mut invalid = profile.clone();
    invalid["search"]["jql"] = json!("project = LAB OR labels = priority");
    assert!(validated("OPS", invalid).is_err());
    let mut invalid = profile.clone();
    invalid["search"]["raised_per_route"] = json!({"auth":0.2});
    assert!(validated("OPS", invalid).is_err());
    let mut mixed = rows.clone();
    mixed[0].key = "LAB-1".into();
    assert!(matches!(search_rows(&profile, mixed), Err(e) if e=="Project mismatch"));
    let mut equivalent = profile.clone();
    equivalent["search"]["jql"] = json!("labels=other");
    assert_eq!(
        search_rows(&equivalent, rows.clone()).unwrap()[0].id,
        index[0].id
    );
    assert_eq!(eligible(&profile, rows).unwrap().len(), 6);
}

#[test]
fn comment_formats_only_returned_matches() {
    let result =
        json!({"route":"vpn","similar":[{"id":"STD-1","summary":"VPN\n{route}","score":0.897}]});
    assert_eq!(
        comment(&json!({}), &result).unwrap(),
        "Найдены похожие заявки\nSTD-1 — VPN {route} (90%)"
    );
    assert_eq!(
        comment(
            &json!({"search":{"comment_template":"{route} / {issues}"}}),
            &result
        )
        .unwrap(),
        "vpn / STD-1 — VPN {route} (90%)"
    );
}
