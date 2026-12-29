//! Offline profile validation and deterministic replay. No Jira write port is exposed.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const PROFILE_BYTES: usize = 1024 * 1024;
const CASE_BYTES: usize = 16 * PROFILE_BYTES;

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Field {
    Single(String),
    Many(Vec<String>),
}

impl Field {
    fn matches(&self, value: &str) -> bool {
        match self {
            Self::Single(s) => s == value,
            Self::Many(items) => items.iter().any(|s| s == value),
        }
    }

    fn valid(&self) -> bool {
        match self {
            Self::Single(s) => !s.trim().is_empty(),
            Self::Many(items) => valid_names(items),
        }
    }
}

type Fields = BTreeMap<String, Field>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profiles {
    schema_version: u32,
    profiles: Vec<Profile>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connection: Option<String>,
    project: String,
    issue_type: String,
    features: Vec<String>,
    class_fields: Vec<String>,
    routes: BTreeMap<String, Fields>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    route_metadata: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<Alias>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new_classes: Option<Discovery>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    training_jql: String,
    rules: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    search: Option<Search>,
    write_enabled: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Discovery {
    mode: String,
    minimum: u32,
    excluded: Vec<Fields>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Alias {
    outputs: Fields,
    route: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    jql: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    raised: Option<f32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    raised_per_route: BTreeMap<String, f32>,
    limit: usize,
    minimum: Option<f32>,
    #[serde(default)]
    per_route: BTreeMap<String, f32>,
    comment_template: String,
}

impl Search {
    pub(crate) fn policy(&self) -> crate::thresholds::Policy {
        let mut policy = crate::thresholds::Policy {
            normal: self.minimum,
            raised: self.raised,
            auto_raise: true,
            ..Default::default()
        };
        for (route, &value) in &self.per_route {
            policy.per_class.entry(route.clone()).or_default().normal = Some(value);
        }
        for (route, &value) in &self.raised_per_route {
            policy.per_class.entry(route.clone()).or_default().raised = Some(value);
        }
        policy
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    when: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    any_of: Vec<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    minimum_confidence: Option<f64>,
    route: String,
}

impl Rule {
    fn groups(&self) -> impl Iterator<Item = &BTreeMap<String, String>> {
        std::iter::once(&self.when).chain(self.any_of.iter())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    project: String,
    issue_type: String,
    fields: Fields,
    expected: Value,
}

fn read(path: &Path, limit: usize) -> Result<String, String> {
    let mut text = String::new();
    File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_string(&mut text))
        .map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if text.len() > limit {
        return Err(format!("Input exceeds {limit} bytes"));
    }
    Ok(text)
}

fn valid_names(names: &[String]) -> bool {
    let mut seen = BTreeSet::new();
    !names.is_empty() && names.iter().all(|n| !n.trim().is_empty() && seen.insert(n))
}

// Keep free text out of validation errors, including errors returned to API clients.
fn validate_metadata(value: &Value) -> Result<(), String> {
    const INVALID: &str = "Invalid route metadata";
    fn text(value: &Value, multiline: bool) -> Result<&str, String> {
        let s = value.as_str().ok_or(INVALID)?;
        let limit = if multiline { 1000 } else { 120 };
        if s.trim().is_empty()
            || s.chars().count() > limit
            || s.chars().any(|c| {
                (c.is_control() && !(multiline && c == '\n'))
                    || matches!(c, '\u{2028}' | '\u{2029}')
            })
        {
            return Err(INVALID.into());
        }
        Ok(s)
    }
    let fields = value.as_object().filter(|o| !o.is_empty()).ok_or(INVALID)?;
    let mut terms = BTreeSet::new();
    for (field, entry) in fields {
        match field.as_str() {
            "name" | "description" => {
                text(entry, field == "description")?;
            }
            "keywords" | "exclude" => {
                let items = entry
                    .as_array()
                    .filter(|a| (1..=12).contains(&a.len()))
                    .ok_or(INVALID)?;
                for term in items {
                    if !terms.insert(text(term, false)?.trim().to_lowercase()) {
                        return Err("Duplicate or conflicting route terms".into());
                    }
                }
            }
            _ => return Err(INVALID.into()),
        }
    }
    Ok(())
}

fn plain_yaml(node: &serde_yaml_ng::Value, depth: usize) -> bool {
    use serde_yaml_ng::Value as Yaml;
    if depth > 16 {
        return false;
    }
    match node {
        Yaml::Tagged(_) => false,
        Yaml::Mapping(map) => map.iter().all(|(k, v)| {
            k.as_str()
                .is_some_and(|s| !matches!(s, "<<" | "$ref" | "$include"))
                && plain_yaml(v, depth + 1)
        }),
        Yaml::Sequence(seq) => seq.iter().all(|v| plain_yaml(v, depth + 1)),
        _ => true,
    }
}

fn parse_profiles(text: &str) -> Result<Profiles, String> {
    // Parse once as YAML values to reject duplicate keys and preserve scalar types.
    let yaml: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(text).map_err(|e| match e.location() {
            Some(p) => format!("Invalid profile YAML at {}:{}", p.line(), p.column()),
            None => "Expected one valid YAML document".to_owned(),
        })?;
    if !plain_yaml(&yaml, 0) {
        return Err("Unsupported YAML tag, reference, key or nesting depth".into());
    }
    let config: Profiles = serde_json::to_value(yaml)
        .and_then(serde_json::from_value)
        .map_err(|_| "Invalid v1 profile structure or unknown field".to_owned())?;
    if config.schema_version != 1 || config.profiles.is_empty() {
        return Err("Expected schema_version 1 and at least one profile".into());
    }
    let mut contexts = BTreeSet::new();
    for (i, p) in config.profiles.iter().enumerate() {
        if let Some(search) = &p.search {
            if !(1..=50).contains(&search.limit)
                || search.comment_template.len() > 2000
                || !search.comment_template.contains("{issues}")
            {
                return Err("Invalid search limits or missing {issues} in template".into());
            }
            crate::filter::parse(&search.jql, &p.project)
                .map_err(|e| format!("Search JQL: {e}"))?;
            // Check fallback bounds here. Training rechecks against the calibrated values.
            search.policy().validate(
                p.routes.keys().cloned(),
                crate::ml::NORMAL,
                crate::ml::RAISED,
            )?;
        }
        if p.write_enabled {
            return Err(format!("profiles[{i}].write_enabled must be false"));
        }
        if p.project.trim().is_empty()
            || p.issue_type.trim().is_empty()
            || !contexts.insert((&p.project, &p.issue_type))
        {
            return Err(format!("profiles[{i}]: missing or duplicate context"));
        }
        if !valid_names(&p.features)
            || !valid_names(&p.class_fields)
            || p.features.iter().any(|f| p.class_fields.contains(f))
        {
            return Err(format!(
                "profiles[{i}]: invalid or overlapping feature and class fields"
            ));
        }
        if p.routes.is_empty()
            || p.routes.iter().any(|(id, outputs)| {
                id.trim().is_empty()
                    || outputs.len() != p.class_fields.len()
                    || !p
                        .class_fields
                        .iter()
                        .all(|f| outputs.get(f).is_some_and(Field::valid))
            })
        {
            return Err(format!(
                "profiles[{i}].routes: invalid route name or output fields"
            ));
        }
        for (id, metadata) in &p.route_metadata {
            if !p.routes.contains_key(id) {
                return Err("Unknown route in route_metadata".into());
            }
            validate_metadata(metadata)?;
        }
        crate::filter::parse(&p.training_jql, &p.project)?;
        let mut known: BTreeSet<_> = p.routes.values().map(|r| json!(r).to_string()).collect();
        for alias in &p.aliases {
            if !p.routes.contains_key(&alias.route)
                || alias.outputs.len() != p.class_fields.len()
                || !p
                    .class_fields
                    .iter()
                    .all(|f| alias.outputs.get(f).is_some_and(Field::valid))
                || !known.insert(json!(alias.outputs).to_string())
            {
                return Err("Invalid or ambiguous class merge".into());
            }
        }
        if let Some(policy) = &p.new_classes
            && (!matches!(policy.mode.as_str(), "manual" | "next" | "threshold")
                || !(1..=1_000_000).contains(&policy.minimum)
                || policy.excluded.iter().any(|out| {
                    out.len() != p.class_fields.len()
                        || !p
                            .class_fields
                            .iter()
                            .all(|f| out.get(f).is_some_and(Field::valid))
                        || !known.insert(json!(out).to_string())
                }))
        {
            return Err("Invalid discovery policy or overlapping exclusions".into());
        }
        for (j, rule) in p.rules.iter().enumerate() {
            if !p.routes.contains_key(&rule.route)
                || rule
                    .minimum_confidence
                    .is_some_and(|x| !(0.0..=1.0).contains(&x))
                || rule.groups().any(|g| {
                    g.is_empty()
                        || g.iter()
                            .any(|(k, v)| k.trim().is_empty() || v.trim().is_empty())
                })
            {
                return Err(format!(
                    "profiles[{i}].rules[{j}]: invalid conditions or unknown route"
                ));
            }
        }
    }
    Ok(config)
}

pub fn workspace_profiles(text: &str) -> Result<Vec<Value>, String> {
    let cfg = parse_profiles(text)?;
    cfg.profiles
        .into_iter()
        .map(|p| serde_json::to_value(p).map_err(|_| "Invalid profile".into()))
        .collect()
}

pub fn evaluate_profile(
    profile: &Value,
    project: &str,
    issue_type: &str,
    fields: &Value,
) -> Result<Value, String> {
    evaluate_with_prediction(profile, project, issue_type, fields, None)
}

pub(crate) fn evaluate_with_prediction(
    profile: &Value,
    project: &str,
    issue_type: &str,
    fields: &Value,
    prediction: Option<&Value>,
) -> Result<Value, String> {
    let profile: Profile =
        serde_json::from_value(profile.clone()).map_err(|_| "Invalid profile")?;
    let fields = serde_json::from_value(fields.clone()).map_err(|_| "Invalid fields")?;
    let cfg = Profiles {
        schema_version: 1,
        profiles: vec![profile],
    };
    let (decision, outputs) = decide(&cfg, project, issue_type, &fields, prediction);
    let mut result = decision;
    result["decision"] = result.as_object_mut().unwrap().remove("action").unwrap();
    result["outputs"] = outputs;
    result["similar"] = json!([]);
    Ok(result)
}

pub fn validate(path: &Path) -> Result<String, String> {
    let config = parse_profiles(&read(path, PROFILE_BYTES)?)?;
    Ok(
        json!({"schema_version": 1, "profiles": config.profiles.len(), "write_enabled": false})
            .to_string(),
    )
}

fn review(reason: &str) -> Value {
    json!({"action":"review","route":null,"reason":reason})
}

fn suggest(route: &str, reason: &str) -> Value {
    json!({"action":"suggest","route":route,"reason":reason})
}

// Neither the case ID nor the expected decision is available to the evaluator.
fn decide(
    profiles: &Profiles,
    project: &str,
    issue_type: &str,
    fields: &Fields,
    prediction: Option<&Value>,
) -> (Value, Value) {
    let Some(p) = profiles
        .profiles
        .iter()
        .find(|p| p.project == project && p.issue_type == issue_type)
    else {
        return (review("unknown_context"), json!({}));
    };
    let mut matched = None;
    let mut threshold: Option<f64> = None;
    for rule in &p.rules {
        let hit = rule.groups().any(|group| {
            group
                .iter()
                .all(|(k, v)| fields.get(k).is_some_and(|field| field.matches(v)))
        });
        if !hit {
            if rule
                .groups()
                .any(|g| g.keys().any(|k| !fields.contains_key(k)))
            {
                return (review("missing_input"), json!({}));
            }
            continue;
        }
        let route = rule.route.as_str();
        if matched.is_some_and(|previous| previous != route) {
            return (review("rule_conflict"), json!({}));
        }
        matched = Some(route);
        // A second matching rule must never bypass the stricter threshold.
        if let Some(min) = rule.minimum_confidence {
            threshold = Some(threshold.map_or(min, |old| old.max(min)));
        }
    }
    let Some(id) = matched else {
        return (review("no_match"), json!({}));
    };
    if let Some(min) = threshold {
        let Some(model) = prediction.filter(|m| m["confidence"].is_number()) else {
            return (review("confidence_unavailable"), json!({}));
        };
        if model["route"]["id"] != id || !model["confidence"].as_f64().is_some_and(|c| c >= min) {
            return (review("confidence_not_met"), json!({}));
        }
    }
    (suggest(id, "rule_match"), json!(p.routes[id]))
}

fn run_cases(profiles: &Profiles, cases: &[Case]) -> Result<Vec<Value>, String> {
    let mut results = Vec::new();
    let mut ids = BTreeSet::new();
    for (i, case) in cases.iter().enumerate() {
        if case.id.trim().is_empty() || !ids.insert(&case.id) {
            return Err(format!("cases[{i}]: missing or duplicate ID"));
        }
        let (decision, outputs) = decide(
            profiles,
            &case.project,
            &case.issue_type,
            &case.fields,
            None,
        );
        if decision != case.expected {
            return Err(format!("cases[{i}]: decision mismatch"));
        }
        results.push(json!({"id":case.id, "decision":decision, "outputs":outputs}));
    }
    Ok(results)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    issue: Fields,
    profiles: Vec<LegacyProfile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyProfile {
    project: String,
    #[serde(rename = "type")]
    issue_type: String,
    service_field: String,
    routes: BTreeMap<String, String>,
    expected: Value,
}

fn legacy(input: Legacy) -> Result<Vec<Value>, String> {
    let mut results = Vec::new();
    for (i, p) in input.profiles.into_iter().enumerate() {
        let decision = if !input
            .issue
            .get("type")
            .is_some_and(|t| t.matches(&p.issue_type))
        {
            review("unknown_context")
        } else {
            match input.issue.get(&p.service_field) {
                None => review("missing_service"),
                Some(Field::Single(service)) => match p.routes.get(service) {
                    Some(route) => suggest(route, "service_match"),
                    None => review("no_match"),
                },
                Some(Field::Many(_)) => return Err("Expected a scalar service field".into()),
            }
        };
        let mut expected = p.expected;
        if let Some(obj) = expected.as_object_mut() {
            obj.entry("route").or_insert(Value::Null);
        }
        if expected != decision {
            return Err(format!("profiles[{i}]: decision mismatch"));
        }
        results.push(json!({"id":p.project,"decision":decision,"outputs":{}}));
    }
    Ok(results)
}

/// A v1 directory contains profiles.yaml and cases.json. The original single-file
/// replay fixture is also supported, without interpreting it as a v1 profile.
pub fn replay(path: &Path) -> Result<String, String> {
    let file = if path.is_dir() {
        path.join("cases.json")
    } else {
        path.to_owned()
    };
    let text = read(&file, CASE_BYTES)?;
    let results = if text.trim_start().starts_with('[') {
        let config = parse_profiles(&read(&file.with_file_name("profiles.yaml"), PROFILE_BYTES)?)?;
        let cases: Vec<Case> = serde_json::from_str(&text).map_err(|_| "Invalid cases JSON")?;
        run_cases(&config, &cases)?
    } else {
        legacy(serde_json::from_str(&text).map_err(|_| "Invalid legacy replay JSON")?)?
    };
    if results.is_empty() {
        return Err("Expected at least one replay case".into());
    }
    Ok(json!({"write_enabled":false,"cases":results}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    const YAML: &str = include_str!("../../examples/contracts/profiles.yaml");
    const CASES: &str = include_str!("../../examples/contracts/cases.json");

    #[test]
    fn route_metadata_roundtrips_without_changing_rule_outputs() {
        let base = workspace_profiles(YAML).unwrap().remove(0);
        assert!(base.get("route_metadata").is_none());
        let mut p = base.clone();
        p["route_metadata"] = json!({"network":{
            "name":"Удалённая сеть","description":"Доступ через VPN.\nОшибки туннеля.",
            "keywords":["VPN","туннель"],"exclude":["Payment"]
        }});
        let yaml = serde_yaml_ng::to_string(&json!({"schema_version":1,"profiles":[p]})).unwrap();
        let saved = workspace_profiles(&yaml).unwrap().remove(0);
        assert_eq!(saved, p);
        for fields in [
            json!({"summary":"Payment","description":"VPN","labels":["vpn"]}),
            json!({"summary":"VPN","description":"Tunnel"}),
        ] {
            assert_eq!(
                evaluate_profile(&saved, "STD", "Incident", &fields).unwrap(),
                evaluate_profile(&base, "STD", "Incident", &fields).unwrap()
            );
        }
    }

    #[test]
    fn route_metadata_rejects_malformed_or_conflicting_input() {
        let mut p = workspace_profiles(YAML).unwrap().remove(0);
        for bad in [
            json!({"name":"  "}),
            json!({"name":"a\nb"}),
            json!({"keywords":["a\tb"]}),
            json!({"description":null}),
            json!({}),
            json!({"prompt":"private-marker"}),
            json!({"keywords":[" Один ","ОДИН"]}),
            json!({"keywords":["vpn"],"exclude":["VPN"]}),
            json!({"exclude":[123]}),
            json!({"keywords":[]}),
            json!({"keywords":"abc"}),
            json!({"name":"я".repeat(121)}),
            json!({"description":"x".repeat(1001)}),
            json!({"exclude":(0..13).map(|i|i.to_string()).collect::<Vec<_>>()}),
        ] {
            p["route_metadata"] = json!({"network":bad});
            assert!(
                !crate::project::validated("STD", p.clone())
                    .unwrap_err()
                    .contains("private-marker")
            );
        }
        p["route_metadata"] = json!({"orphan":{"name":"Sample"}});
        assert_eq!(
            crate::project::validated("STD", p.clone()).unwrap_err(),
            "Unknown route in route_metadata"
        );
        p["route_metadata"] =
            json!({"network":{"name":"я".repeat(120),"description":"x".repeat(1000)}});
        assert!(crate::project::validated("STD", p).is_ok());
    }

    #[test]
    fn examples_are_deterministic_and_read_only() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        let contracts = dir.join("contracts");
        let actual = replay(&contracts).unwrap();
        assert_eq!(actual, replay(&contracts.join("cases.json")).unwrap());
        let result: Value = serde_json::from_str(&actual).unwrap();
        assert_eq!(result["write_enabled"], false);
        assert_eq!(result["cases"].as_array().unwrap().len(), 8);
        assert_eq!(result["cases"][1]["outputs"]["customfield_102"], "tunnel");
        assert_eq!(result["cases"][2]["outputs"]["customfield_102"], "identity");
        assert!(validate(&contracts.join("profiles.yaml")).is_ok());
        assert!(replay(&dir.join("replay.json")).is_ok());
    }

    #[test]
    fn reject_invalid_profiles() {
        for bad in [
            YAML.replace("false", "true"),
            YAML.replace("schema_version: 1", "extra: 1\nschema_version: 1"),
            YAML.replace("project: LAB", "project: STD"),
            YAML.replace("summary, description", "summary, summary"),
            YAML.replace("summary, description", "summary, components"),
            YAML.replace("route: remote", "route: nonexistent"),
            YAML.replace("components: [net]", "unexpected: [net]"),
            YAML.replace("labels: vpn", "labels: vpn, labels: other"),
            YAML.replace("project: STD", "project: !custom STD"),
            YAML.replace("project: STD", "project: 42"),
            YAML.replace("components: [net]", "components: [net, net]"),
            YAML.replace("labels: vpn", "$ref: external"),
            YAML.replace("labels: vpn", "labels: ' '"),
            YAML.replace("route: network", "route: network\n        unknown: secret"),
            YAML.replace("schema_version: 1", "schema_version: 2"),
            format!("{YAML}\n---\n{YAML}"),
        ] {
            assert!(parse_profiles(&bad).is_err());
        }
    }

    #[test]
    fn write_requests_fail_even_in_a_later_profile() {
        let (before, after) = YAML.rsplit_once("write_enabled: false").unwrap();
        let unsafe_profile = format!("{before}write_enabled: true{after}");
        assert_eq!(
            parse_profiles(&unsafe_profile).err().as_deref(),
            Some("profiles[1].write_enabled must be false")
        );
        let legacy = include_str!("../../examples/replay.json").replace(
            "\"service_field\":",
            "\"write_enabled\":true,\"service_field\":",
        );
        assert!(serde_json::from_str::<Legacy>(&legacy).is_err());
        let modified = CASES.replace("\"fields\":", "\"write_enabled\":true,\"fields\":");
        assert!(serde_json::from_str::<Vec<Case>>(&modified).is_err());
    }

    #[test]
    fn unrecognized_input_cannot_substitute_for_a_required_field() {
        let config = parse_profiles(YAML).unwrap();
        let fields = Fields::from([("customfield_999".into(), Field::Single("vpn".into()))]);
        assert_eq!(
            decide(&config, "STD", "Incident", &fields, None),
            (review("missing_input"), json!({}))
        );
        assert_eq!(
            decide(&config, "OTHER", "Incident", &fields, None),
            (review("unknown_context"), json!({}))
        );
    }

    #[test]
    fn rule_groups_validate_and_round_trip() {
        let yaml = YAML.replacen("route: network", "route: network\n        any_of: [{a: x, b: y}, {a: one, b: two, c: three}]\n        minimum_confidence: 0.8", 1);
        for bad in [
            yaml.replace("0.8", "1.1"),
            yaml.replace("0.8", "-0.1"),
            yaml.replace("{a: x, b: y}", "{}"),
        ] {
            assert!(workspace_profiles(&bad).is_err());
        }
        let profile = workspace_profiles(&yaml).unwrap().remove(0);
        let saved =
            serde_yaml_ng::to_string(&json!({"schema_version":1,"profiles":[profile]})).unwrap();
        let reloaded = workspace_profiles(&saved).unwrap().remove(0);
        assert!(profile == reloaded);
        let check = |label: &str, a: &str, b: &str, c: &str, route: &str, score: Option<f64>| {
            let prediction = json!({"route":{"id":route},"confidence":score});
            let fields = json!({"labels":[label],"a":a,"b":b,"c":c});
            evaluate_with_prediction(&reloaded, "STD", "Incident", &fields, Some(&prediction))
                .unwrap()["reason"]
                .clone()
        };
        assert_eq!(
            check("vpn", "x", "z", "z", "network", Some(0.8)),
            "rule_match"
        );
        assert_eq!(
            check("other", "x", "y", "z", "network", Some(0.85)),
            "rule_match"
        );
        assert_eq!(
            check("other", "one", "two", "three", "network", Some(0.85)),
            "rule_match"
        );
        assert_eq!(
            check("other", "one", "two", "z", "network", Some(0.85)),
            "no_match"
        );
        assert_eq!(
            check("other", "x", "y", "z", "network", None),
            "confidence_unavailable"
        );
        assert_eq!(
            check("other", "x", "y", "z", "network", Some(0.79)),
            "confidence_not_met"
        );
        assert_eq!(
            check("other", "x", "y", "z", "billing", Some(0.99)),
            "confidence_not_met"
        );
        assert_eq!(
            check("payment", "x", "y", "z", "network", Some(0.99)),
            "rule_conflict"
        );
    }

    #[test]
    fn mismatches_are_errors_without_echoing_input_or_route_values() {
        let config = parse_profiles(&YAML.replace("network", "private-route")).unwrap();
        let mut cases: Vec<Case> = serde_json::from_str(CASES).unwrap();
        cases[0]
            .fields
            .insert("summary".into(), Field::Single("private-summary".into()));
        cases[0].id = "private-id".into();
        assert_eq!(
            run_cases(&config, &cases).unwrap_err(),
            "cases[0]: decision mismatch"
        );

        let fixture =
            include_str!("../../examples/replay.json").replacen("connectivity", "private-route", 1);
        assert_eq!(
            legacy(serde_json::from_str(&fixture).unwrap()).unwrap_err(),
            "profiles[0]: decision mismatch"
        );
    }

    #[test]
    fn case_ids_are_unique_and_review_never_returns_outputs() {
        let config = parse_profiles(YAML).unwrap();
        let mut cases: Vec<Case> = serde_json::from_str(CASES).unwrap();
        for result in run_cases(&config, &cases).unwrap() {
            if result["decision"]["action"] == "review" {
                assert_eq!(result["outputs"], json!({}));
            }
        }
        cases[1].id = cases[0].id.clone();
        assert!(run_cases(&config, &cases).is_err());
    }

    #[test]
    fn conditions_use_and_and_same_route_is_not_a_conflict() {
        let custom = YAML
            .replace("labels: payment", "labels: vpn, channel: email")
            .replace("route: billing", "route: network");
        let config = parse_profiles(&custom).unwrap();
        let mut cases: Vec<Case> = serde_json::from_str(CASES).unwrap();
        let first = &mut cases[0];
        assert_eq!(
            decide(&config, "STD", "Incident", &first.fields, None).0,
            review("missing_input")
        );
        first
            .fields
            .insert("channel".into(), Field::Single("email".into()));
        assert!(run_cases(&config, &cases[..1]).is_ok());
        cases[0].expected = review("no_match");
        assert!(run_cases(&config, &cases[..1]).is_err());
    }
}
