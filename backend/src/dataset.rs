//! Offline Northstar input. Labels and evaluation metadata are joined only by ID.
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Dataset {
    pub project: String,
    pub limit: usize,
    pub thresholds: crate::thresholds::Policy,
    pub routes: BTreeMap<String, Route>,
    pub issues: Vec<Issue>,
    pub relevance: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    // Admin-authored intent belongs to the project, never to offline route fixtures.
    #[serde(skip)]
    pub metadata: Option<serde_json::Value>,
    pub team: String,
    pub level1: String,
    pub level2: String,
    pub system: String,
}

#[derive(Debug, Clone)]
pub struct Issue {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub language: String,
    pub summary: String,
    pub description: String,
    pub split: String,
    pub route: Option<String>,
}

impl Issue {
    pub fn text(&self) -> String {
        format!("{}\n{}", self.summary, self.description)
    }
}

#[derive(Deserialize)]
struct Profile {
    project: String,
    features: Vec<String>,
    route_catalog: String,
    write_enabled: bool,
    automatic_routes: Vec<String>,
    search: Search,
}

#[derive(Deserialize)]
struct Search {
    history_split: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    thresholds: crate::thresholds::Policy,
    exclude_self: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    created_at: String,
    language: String,
    features: Features,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Features {
    summary: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    route: Option<String>,
    split: String,
    action: String,
}

// serde's default map deserializer would silently overwrite a duplicate ID.
struct Unique<T>(BTreeMap<String, T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Unique<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Entries<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
            type Value = Unique<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an object with unique IDs")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut entries = BTreeMap::new();
                while let Some((id, value)) = map.next_entry::<String, T>()? {
                    if id.trim().is_empty() || entries.insert(id, value).is_some() {
                        return Err(serde::de::Error::custom("empty or duplicate ID"));
                    }
                }
                Ok(Unique(entries))
            }
        }
        d.deserialize_map(Entries(std::marker::PhantomData))
    }
}

fn read<T: DeserializeOwned>(path: &Path, file: &str) -> Result<T, String> {
    let bytes = std::fs::read(path.join(file)).map_err(|e| format!("{file}: {e}"))?;
    // A serde error may include the invalid value, including ticket text.
    serde_json::from_slice(&bytes).map_err(|e| {
        format!(
            "{file}: invalid JSON or schema at line {}, column {}",
            e.line(),
            e.column()
        )
    })
}

fn default_limit() -> usize {
    5
}

pub fn load(path: &Path) -> Result<Dataset, String> {
    let profile: Profile = read(path, "profile.json")?;
    if profile.project.trim().is_empty()
        || profile.features != ["summary", "description"]
        || profile.route_catalog != "routes.json"
        || profile.write_enabled
        || !profile.automatic_routes.is_empty()
        || profile.search.limit == 0
        || profile.search.history_split != "train"
        || !profile.search.exclude_self
    {
        return Err("profile.json: expected a read-only Northstar profile, text features and train-only search".into());
    }
    let Unique(routes): Unique<Route> = read(path, "routes.json")?;
    let mut classes = BTreeSet::new();
    for (id, r) in &routes {
        if [&r.team, &r.level1, &r.level2, &r.system]
            .iter()
            .any(|s| s.trim().is_empty())
            || !classes.insert((&r.level1, &r.level2))
        {
            return Err(format!("routes.json: {id}: blank field or duplicate class"));
        }
    }
    let rows = read(path, "issues.json")?;
    let Unique(targets) = read(path, "targets.json")?;
    let Unique(relevance) = read(path, "relevance.json")?;
    let issues = join(rows, targets, &routes)?;
    validate_relevance(&issues, &relevance)?;
    Ok(Dataset {
        project: profile.project,
        limit: profile.search.limit,
        thresholds: profile.search.thresholds,
        routes,
        issues,
        relevance,
    })
}

fn join(
    rows: Vec<Record>,
    mut targets: BTreeMap<String, Target>,
    routes: &BTreeMap<String, Route>,
) -> Result<Vec<Issue>, String> {
    let mut issues = Vec::with_capacity(rows.len());
    let mut seen = BTreeSet::new();
    for (i, row) in rows.into_iter().enumerate() {
        let id = row.id;
        if id.trim().is_empty() || !seen.insert(id.clone()) {
            return Err(format!(
                "issues.json: record {}: empty or duplicate ID",
                i + 1
            ));
        }
        if row.features.summary.trim().is_empty() || row.language.trim().is_empty() {
            return Err(format!("issues.json: {id}: missing summary or language"));
        }
        let created_at = row
            .created_at
            .parse::<DateTime<Utc>>()
            .map_err(|_| format!("issues.json: {id}: invalid created_at"))?;
        let target = targets
            .remove(&id)
            .ok_or_else(|| format!("targets.json: {id}: missing target"))?;
        match (&target.route, target.action.as_str()) {
            (Some(route), "suggest") if routes.contains_key(route) => {}
            (None, "review") if target.split == "challenge" => {}
            _ => return Err(format!("targets.json: {id}: invalid route or action")),
        }
        issues.push(Issue {
            id,
            created_at,
            language: row.language,
            summary: row.features.summary,
            description: row.features.description,
            split: target.split,
            route: target.route,
        });
    }
    if let Some(id) = targets.keys().next() {
        return Err(format!("targets.json: {id}: unknown issue"));
    }
    issues.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut splits: Vec<_> = issues.iter().map(|x| x.split.as_str()).collect();
    splits.dedup();
    if splits != ["train", "validation", "test", "challenge"] {
        return Err(
            "targets.json: expected chronological train, validation, test and challenge splits"
                .into(),
        );
    }
    Ok(issues)
}

pub(crate) fn validate_relevance(
    issues: &[Issue],
    relevance: &BTreeMap<String, Vec<String>>,
) -> Result<(), String> {
    let rows: BTreeMap<_, _> = issues.iter().map(|x| (&x.id, x)).collect();
    for (id, refs) in relevance {
        let Some(query) = rows.get(id) else {
            return Err(format!("relevance.json: {id}: unknown query"));
        };
        if !matches!(query.split.as_str(), "validation" | "test") || refs.is_empty() {
            return Err(format!(
                "relevance.json: {id}: invalid split or empty references"
            ));
        }
        let mut seen = BTreeSet::new();
        for key in refs {
            let valid = rows.get(key).is_some_and(|item| {
                item.split == "train"
                    && item.created_at < query.created_at
                    && item.route == query.route
            });
            if !valid || !seen.insert(key) {
                return Err(format!(
                    "relevance.json: {id}: expected distinct earlier train examples of the same route"
                ));
            }
        }
    }
    Ok(())
}

/// Add held-out labeled examples only after validating their IDs against the catalog.
pub fn attach_blind(data: &mut Dataset, dir: &Path) -> Result<(), String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct BlindRow {
        id: String,
        language: String,
        features: Features,
    }
    let rows: Vec<BlindRow> = read(dir, "issues.json")?;
    let Unique(mut targets): Unique<String> = read(dir, "targets.json")?;
    let mut ids: BTreeSet<_> = data.issues.iter().map(|r| r.id.clone()).collect();
    let mut fresh = Vec::new();
    for row in rows {
        let id = targets.remove(&row.id).ok_or("Missing blind target")?;
        if !ids.insert(row.id.clone())
            || !data.routes.contains_key(&id)
            || row.features.summary.trim().is_empty()
        {
            return Err("Invalid blind case".into());
        }
        fresh.push(Issue {
            id: row.id,
            language: row.language,
            created_at: DateTime::UNIX_EPOCH,
            summary: row.features.summary,
            description: row.features.description,
            split: "blind".into(),
            route: Some(id),
        });
    }
    if !targets.is_empty() || fresh.is_empty() {
        return Err("Unmatched blind targets".into());
    }
    data.issues.extend(fresh);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/northstar")
    }

    #[test]
    fn northstar_import() {
        let data = load(&fixture()).unwrap();
        assert_eq!(data.project, "NS");
        assert_eq!(data.limit, 3);
        assert_eq!(data.routes.len(), 40);
        assert_eq!(data.relevance.len(), 104);
        assert_eq!(data.issues.len(), 174);
        for (split, count) in [
            ("train", 52),
            ("validation", 52),
            ("test", 52),
            ("challenge", 18),
        ] {
            assert_eq!(
                data.issues.iter().filter(|x| x.split == split).count(),
                count
            );
        }
        let mut first = data.issues[0].clone();
        let features = first.text();
        first.language.clear();
        first.route = None;
        first.id.clear();
        first.split.clear();
        assert_eq!(first.text(), features);
    }

    #[test]
    fn duplicate_json_keys_and_extra_features_are_invalid() {
        assert!(serde_json::from_str::<Unique<u8>>(r#"{"a":1,"a":2}"#).is_err());
        assert!(
            serde_json::from_str::<Features>(r#"{"summary":"s","description":"","route":"r"}"#)
                .is_err()
        );
    }

    #[test]
    fn rejects_bad_rows_before_training() {
        let path = fixture();
        let routes = read(&path, "routes.json").unwrap();
        let check = |rows| join(rows, read(&path, "targets.json").unwrap(), &routes).unwrap_err();
        let mut rows: Vec<Record> = read(&path, "issues.json").unwrap();
        rows[1].id = rows[0].id.clone();
        assert!(check(rows).contains("duplicate ID"));
        let mut rows: Vec<Record> = read(&path, "issues.json").unwrap();
        rows[0].created_at = "yesterday".into();
        assert!(check(rows).contains("created_at"));
    }

    #[test]
    fn rejects_leakage_from_query_into_history() {
        let mut data = load(&fixture()).unwrap();
        let (id, refs) = data.relevance.iter_mut().next().unwrap();
        refs[0] = id.clone();
        assert!(validate_relevance(&data.issues, &data.relevance).is_err());
    }
}
