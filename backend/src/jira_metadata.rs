//! Read-only projection of Jira v2 create metadata for one explicitly selected context.
//! Create metadata does not establish edit permissions on an existing issue.
use super::{FieldMeta, ProjectMeta};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

const INVALID: &str = "Invalid Jira metadata";
const MISSING: &str = "Metadata unavailable for the selected project, issue type or field";
const CASCADE: &str = "Cascading fields need a parent and child mapping";
const BAD_OPTIONS: &str = "Expected distinct option IDs in Jira metadata";

fn selected<'a>(rows: &'a Value, attr: &str, id: &str) -> Result<&'a Value, String> {
    let mut found = rows
        .as_array()
        .ok_or(MISSING)?
        .iter()
        .filter(|row| row[attr] == id);
    let first = found.next().ok_or(MISSING)?;
    if found.next().is_some() {
        return Err("Ambiguous Jira metadata context".into());
    }
    Ok(first)
}

pub(super) fn project(
    payload: &Value,
    key: &str,
    issue_type: &str,
    field_ids: &[String],
    combinations: &[Map<String, Value>],
) -> Result<ProjectMeta, String> {
    let project = selected(&payload["projects"], "key", key)?;
    let kind = selected(&project["issuetypes"], "name", issue_type)?;
    let fields = kind["fields"]
        .as_object()
        .ok_or(MISSING)?
        .iter()
        .map(|(id, field)| (id.as_str(), field))
        .collect();
    build(
        fields,
        key,
        project["name"].as_str().ok_or(INVALID)?,
        issue_type,
        field_ids,
        combinations,
    )
}

// The caller scopes the endpoint and validates pagination before passing rows here.
pub(super) fn split_project(
    fields: &[Value],
    key: &str,
    issue_type: &str,
    field_ids: &[String],
    combinations: &[Map<String, Value>],
) -> Result<ProjectMeta, String> {
    let mut indexed = BTreeMap::new();
    for field in fields {
        let id = field["fieldId"].as_str().ok_or(INVALID)?;
        if id.is_empty() || indexed.insert(id, field).is_some() {
            return Err(INVALID.into());
        }
    }
    build(indexed, key, key, issue_type, field_ids, combinations)
}

fn route_field(id: &str, field: &Value) -> Result<FieldMeta, String> {
    let schema = &field["schema"];
    let custom = schema["custom"].as_str().unwrap_or_default();
    if custom.ends_with(":cascadingselect") || schema["type"] == "option-with-child" {
        return Err(CASCADE.into());
    }
    let kind = schema["type"].as_str().ok_or(INVALID)?;
    let items = schema["items"].as_str();
    let custom_id = id
        .strip_prefix("customfield_")
        .and_then(|n| n.parse::<u64>().ok());
    if schema
        .get("customId")
        .is_some_and(|n| n.as_u64() != custom_id)
        || schema.get("system").is_some_and(|value| value != id)
        || field.get("fieldId").is_some_and(|value| value != id)
    {
        return Err("Inconsistent Jira field identifier".into());
    }
    let multiple = match (id, kind, items) {
        ("components", "array", Some("component")) => true,
        (_, "option", None) if custom_id.is_some() => false,
        (_, "array", Some("option")) if custom_id.is_some() => true,
        _ => return Err("Unsupported Jira route field type".into()),
    };
    if !field["operations"]
        .as_array()
        .is_some_and(|ops| ops.iter().any(|op| op == "set"))
    {
        return Err("Selected Jira field does not allow set on creation".into());
    }
    let mut options = vec![];
    let mut seen = BTreeSet::new();
    for option in field["allowedValues"].as_array().ok_or(BAD_OPTIONS)? {
        if option.get("children").is_some() || option.get("child").is_some() {
            return Err(CASCADE.into());
        }
        let option_id = option["id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or(BAD_OPTIONS)?;
        if !seen.insert(option_id) {
            return Err(BAD_OPTIONS.into());
        }
        match option.get("disabled") {
            Some(Value::Bool(true)) => continue,
            None | Some(Value::Bool(false)) => options.push(option_id.to_owned()),
            _ => return Err(BAD_OPTIONS.into()),
        }
    }
    if options.is_empty() {
        return Err(BAD_OPTIONS.into());
    }
    Ok(FieldMeta {
        id: id.into(),
        name: field["name"].as_str().ok_or(INVALID)?.into(),
        multiple,
        options,
        required: Some(field["required"].as_bool().ok_or(INVALID)?),
    })
}

fn build(
    catalog: BTreeMap<&str, &Value>,
    key: &str,
    title: &str,
    issue_type: &str,
    field_ids: &[String],
    combinations: &[Map<String, Value>],
) -> Result<ProjectMeta, String> {
    if !catalog
        .get("summary")
        .is_some_and(|field| field.is_object())
    {
        return Err(MISSING.into());
    }
    let features = ["summary", "description", "labels"]
        .into_iter()
        .filter(|id| catalog.get(id).is_some_and(|field| field.is_object()))
        .map(String::from)
        .collect();
    let fields = field_ids
        .iter()
        .map(|id| route_field(id, catalog.get(id.as_str()).ok_or(MISSING)?))
        .collect::<Result<Vec<_>, _>>()?;
    // Separate lists of values do not prove that every cross-product is valid.
    let combinations = if combinations.is_empty() {
        let [field] = fields.as_slice() else {
            return Err("Declare allowed combinations for multiple route fields".into());
        };
        field
            .options
            .iter()
            .map(|id| {
                let value = if field.multiple {
                    json!([id])
                } else {
                    json!(id)
                };
                Map::from_iter([(field.id.clone(), value)])
            })
            .collect()
    } else {
        let mut seen = BTreeSet::new();
        for row in combinations {
            if !seen.insert(serde_json::to_string(row).map_err(|_| INVALID)?)
                || row.values().any(|v| {
                    v.as_array().is_some_and(|values| {
                        let mut ids = BTreeSet::new();
                        values.iter().any(|id| !ids.insert(id.as_str()))
                    })
                })
            {
                return Err("Duplicate Jira option or combination".into());
            }
        }
        combinations.to_vec()
    };
    let meta = ProjectMeta {
        key: key.into(),
        name: title.into(),
        issue_types: vec![issue_type.into()],
        features,
        fields,
        combinations,
    };
    if !meta.valid() {
        return Err("Invalid Jira project or unknown option in combination".into());
    }
    Ok(meta)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn old() -> Value {
        serde_json::from_str(include_str!("../../examples/jira/createmeta.json")).unwrap()
    }
    fn rows() -> Vec<Value> {
        serde_json::from_str(include_str!("../../examples/jira/createmeta-fields.json")).unwrap()
    }

    #[test]
    fn only_selected_context_and_options_are_visible() {
        let data = old();
        let ids = ["components".to_owned()];
        let meta = project(&data, "META", "Incident", &ids, &[]).unwrap();
        assert_eq!(meta.fields[0].required, Some(false));
        assert_eq!(meta.combinations.len(), 2);
        assert_eq!(meta.combinations[0]["components"], json!(["711"]));
        assert!(project(&data, "CATS", "Incident", &ids, &[]).is_err());
        assert!(project(&data, "META", "Request", &ids, &[]).is_err());
        assert!(project(&json!({"projects":[]}), "META", "Incident", &ids, &[]).is_err());
        let duplicate = json!({"projects":[data["projects"][0],data["projects"][0]]});
        assert!(project(&duplicate, "META", "Incident", &ids, &[]).is_err());
    }

    #[test]
    fn split_metadata_requires_field_access_and_unambiguous_values() {
        let parse = |fields: &[Value]| {
            split_project(fields, "CATS", "Request", &["customfield_731".into()], &[])
        };
        let mut fields = rows();
        let meta = parse(&fields).unwrap();
        assert_eq!(meta.fields[0].required, Some(true));
        assert_eq!(meta.combinations[1]["customfield_731"], "812");
        assert!(parse(&fields[..3]).is_err());
        fields.push(fields[3].clone());
        assert!(parse(&fields).is_err());
        for (attr, bad) in [
            ("operations", json!(["add"])),
            ("schema", json!({"type":"option","customId":732})),
            ("required", Value::Null),
            ("allowedValues", json!([])),
            ("allowedValues", json!([{"id":"811","disabled":true}])),
            ("allowedValues", json!([{"id":"811"},{"id":"811"}])),
            ("allowedValues", json!([{"value":"missing id"}])),
            (
                "allowedValues",
                json!([{"id":"811","children":[{"id":"812"}]}]),
            ),
            (
                "schema",
                json!({"type":"option","custom":"jira:cascadingselect"}),
            ),
        ] {
            let mut fields = rows();
            fields[3][attr] = bad;
            assert!(parse(&fields).is_err());
        }
    }

    #[test]
    fn configuration_never_invents_combinations() {
        let mut fields = rows();
        let mut components = old()["projects"][0]["issuetypes"][0]["fields"]["components"].clone();
        components["fieldId"] = json!("components");
        fields.push(components);
        let ids = ["components".into(), "customfield_731".into()];
        let parse = |allowed: &[Map<String, Value>]| {
            split_project(&fields, "CATS", "Request", &ids, allowed)
        };
        assert!(parse(&[]).is_err());
        let mut row = Map::from_iter([
            ("components".into(), json!(["711"])),
            ("customfield_731".into(), json!("812")),
        ]);
        assert_eq!(
            parse(std::slice::from_ref(&row))
                .unwrap()
                .combinations
                .len(),
            1
        );
        assert!(parse(&[row.clone(), row.clone()]).is_err());
        for value in [
            json!("711"),
            json!(["811"]),
            json!(["711", "711"]),
            json!([]),
        ] {
            row.insert("components".into(), value);
            assert!(parse(std::slice::from_ref(&row)).is_err());
        }
    }
}
