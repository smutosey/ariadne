//! Synthetic CLI inputs. The exporter itself does not require Python or a server.
use ariadne::{
    catalog_llm::export_sft,
    dataset::{self, Dataset},
    jira, project, replay,
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn northstar(path: &Path) -> Result<Dataset, String> {
    let mut ds = dataset::load(path)?;
    let blind = path.join("../blind");
    if ds.project == "NS"
        && blind
            .try_exists()
            .map_err(|_| "Cannot check blind dataset")?
    {
        dataset::attach_blind(&mut ds, &blind)?;
    }
    Ok(ds)
}

fn fixture(path: &Path, key: &str) -> Result<Dataset, String> {
    if !matches!(key, "STD" | "LAB") {
        return Err("Choose STD or LAB".into());
    }
    let profiles =
        fs::read_to_string(path.join("profiles.yaml")).map_err(|_| "Missing profiles")?;
    let profile = replay::workspace_profiles(&profiles)?
        .into_iter()
        .find(|p| p["project"] == key)
        .ok_or("Missing project")?;
    let profile = project::validated(key, profile)?;
    // Load only the repository simulator, never Python code from the input directory.
    // run_path uses a non-main module name, so the HTTP server is never started.
    let script = r#"import json,runpy,sys
fixtures = runpy.run_path('examples/jira/mock.py')['fixtures']
def scalar(v):
    return v['id'] if isinstance(v,dict) else v
def field(v):
    return [scalar(i) for i in v] if isinstance(v,list) else scalar(v)
rows=[]
for row in fixtures():
    f=row['fields']
    if f['project']['key']==sys.argv[1] and f['resolution']:
        fields={k:field(v) for k,v in f.items() if k not in ('project','issuetype','created','resolution')}
        rows.append([row['key'],f['issuetype']['name'],f['created'],fields])
print(json.dumps(rows))"#;
    let output =
        Command::new(std::env::var_os("ARIADNE_PYTHON").unwrap_or_else(|| "python".into()))
            .env_remove("ARIADNE_JIRA_KEY")
            .env_remove("ARIADNE_JIRA_TARGETS")
            .args(["-I", "-B", "-c", script, key])
            .output()
            .map_err(|_| "Python required to read fixtures")?;
    if !output.status.success() {
        return Err("Cannot load examples/jira/mock.py from project root".into());
    }
    let raw: Vec<(String, String, String, Value)> =
        serde_json::from_slice(&output.stdout).map_err(|_| "Invalid fixtures")?;
    let mut history = Vec::new();
    for (key, issue_type, time, fields) in raw {
        let created = chrono::DateTime::parse_from_str(&time, "%Y-%m-%dT%H:%M:%S%.f%z")
            .map_err(|_| "Invalid fixture date")?
            .with_timezone(&chrono::Utc);
        history.push(jira::Issue {
            key,
            issue_type,
            created,
            fields,
        });
    }
    project::dataset(&profile, history)
}

pub fn save(path: &Path, project: Option<&str>, out: &Path) -> Result<String, String> {
    let ds = match project {
        Some(key) => fixture(path, key)?,
        None => northstar(path)?,
    };
    let data = export_sft(&ds)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(out)
        .map_err(|_| "Choose a new writable output file")?;
    let result = serde_json::to_writer(&mut file, &data).is_ok() && file.sync_all().is_ok();
    if !result {
        drop(file);
        let _ = fs::remove_file(out);
        return Err("Cannot write SFT file".into());
    }
    Ok(json!({"project":ds.project,"rows":ds.issues.len(),"saved":true}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ariadne::catalog_llm::Catalog;

    fn data() -> Dataset {
        northstar(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/northstar")).unwrap()
    }

    #[test]
    fn sft_prompts_match_inference_excluding_each_training_row() {
        let ds = data();
        let export = export_sft(&ds).unwrap();
        let expected = serde_json::to_value(Catalog::from_dataset(&ds, true).unwrap()).unwrap();
        for field in ["system", "grammar", "allowed"] {
            assert!(export[field] == expected[field]);
        }
        let rows = export["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 254);
        for (r, issue) in rows.iter().zip(&ds.issues) {
            assert!(r["id"] == issue.id && r["split"] == issue.split);
            assert!(
                serde_json::from_str::<serde_json::Value>(r["user"].as_str().unwrap()).unwrap()
                    == json!({"summary":issue.summary,"description":issue.description})
            );
            assert!(r["answer"] == issue.route.as_deref().unwrap_or("REVIEW"));
            if issue.split == "train" {
                let mut excluded = ds.clone();
                excluded.issues.retain(|i| i.id != issue.id);
                let other =
                    serde_json::to_value(Catalog::from_dataset(&excluded, true).unwrap()).unwrap();
                assert!(r["system"] == other["system"] && r["system"] != export["system"]);
            } else {
                assert!(r.get("system").is_none());
            }
        }
        assert!(export == export_sft(&ds).unwrap());
    }

    #[test]
    fn sft_rejects_leaked_inputs_and_unknown_routes() {
        let mut ds = data();
        let mut duplicate = ds.issues[0].clone();
        duplicate.id = "new-id".into();
        duplicate.split = "blind".into();
        ds.issues.push(duplicate);
        assert!(export_sft(&ds).is_err());
        ds.issues.pop();
        ds.issues[0].route = Some("missing".into());
        assert!(export_sft(&ds).is_err());
    }
}
