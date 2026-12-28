use ariadne::{artifact, dataset, ml::Bundle, replay};
mod sft;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    process::ExitCode,
    sync::{Arc, Mutex},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    summary: String,
    #[serde(default)]
    description: String,
    model: Option<String>,
}
use ariadne::catalog_llm::{
    Catalog, NAME,
    lora::{self, LORA},
};
struct Lab {
    bundle: Mutex<Bundle>,
    catalog: Option<Catalog>,
    adapter: Option<lora::Adapter>,
}
type Shared = Arc<Lab>;

async fn predict(
    State(state): State<Shared>,
    Json(q): Json<Query>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let fail = || {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Prediction unavailable"})),
        )
    };
    let tuned = q.model.as_deref() == Some(LORA);
    let adapter = if tuned {
        Some(state.adapter.as_ref().ok_or_else(fail)?)
    } else {
        None
    };
    let external = if tuned || q.model.as_deref() == Some(NAME) {
        Some(
            state
                .catalog
                .as_ref()
                .ok_or_else(fail)?
                .classify_with(&q.summary, &q.description, adapter)
                .await
                .map_err(|msg| (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":msg}))))?,
        )
    } else {
        None
    };
    tokio::task::spawn_blocking(move || {
        let mut bundle = state.bundle.lock().map_err(|_| fail())?;
        match external {
            Some(route) => bundle.predict_catalog(&q.summary, &q.description, route),
            None => bundle.predict(&q.summary, &q.description, q.model.as_deref()),
        }
        .map(|mut result| {
            if tuned {
                result["model"] = json!(LORA)
            }
            Json(result)
        })
        .map_err(|msg| (StatusCode::BAD_REQUEST, Json(json!({"error":msg}))))
    })
    .await
    .map_err(|_| fail())?
}

async fn serve(bundle: Bundle, northstar: bool) -> Result<(), String> {
    let mut report = bundle.report.clone();
    let mut adapter = None;
    let catalog = if ariadne::catalog_llm::enabled() {
        if !northstar {
            return Err("Qwen demo requires serve examples/northstar".into());
        }
        let ds = dataset::load(Path::new("examples/northstar"))?;
        let mut row = Catalog::benchmark(&ds, "validation").await?;
        row["name"] = json!(NAME);
        row["recall_at_3"] = Value::Null;
        report["models"].as_array_mut().unwrap().push(row);
        report["selected"] = json!(NAME);
        if lora::configured() {
            Catalog::from_dataset(&ds, true)?.verify_prompt(&ds.project)?;
            adapter = Some(lora::resolve(&ds.project).await?);
            let mut row = Catalog::benchmark_with(&ds, "validation", adapter.as_ref()).await?;
            row["name"] = json!(LORA);
            row["recall_at_3"] = Value::Null;
            report["models"].as_array_mut().unwrap().push(row);
        }
        Some(Catalog::from_dataset(
            &ds,
            std::env::var("ARIADNE_FEWSHOT").as_deref() == Ok("1"),
        )?)
    } else {
        None
    };
    let report = Arc::new(report);
    let app = Router::new()
        .route(
            "/api/report",
            get(move || async move { Json((*report).clone()) }),
        )
        .route("/api/predict", post(predict))
        .route("/health", get(|| async { "ready" }))
        .layer(DefaultBodyLimit::max(65536))
        .fallback_service(tower_http::services::ServeDir::new("frontend/dist"))
        .with_state(Arc::new(Lab {
            bundle: Mutex::new(bundle),
            catalog,
            adapter,
        }));
    let addr = std::env::var("ARIADNE_BIND").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("Cannot listen: {e}"))?;
    eprintln!("Ariadne offline demo at http://{addr}");
    axum::serve(listener, app).await.map_err(|e| e.to_string())
}

fn train(path: &str, evaluate_holdout: bool) -> Result<Bundle, String> {
    Bundle::train(
        &dataset::load(Path::new(path))?,
        std::env::var_os("ARIADNE_PYTHON").is_some(),
        evaluate_holdout,
    )
}

async fn run(args: &[String]) -> Result<(), String> {
    let usage = "Ariadne | health | jira-check legacy|split PROFILES.yaml | judge-pairs < pairs.json | qwen SPLIT | qwen-scale DATA SPLIT (static K|retrieved K|all|lora) | qwen-study | export-sft DATA [STD|LAB] NEW_FILE | workspace | replay FILE | validate YAML | inspect DATA | audit-labels DATA lexical|e5 | evaluate DATA [BLIND_DIR] | experiment DATA [BLIND_DIR] < settings.json | train DATA NEW_FILE | predict MODEL < query.json | serve DATA_OR_MODEL";
    let result = match args {
        [cmd, style, file] if cmd == "jira-check" => {
            let input = std::fs::read_to_string(file).map_err(|_| "Cannot read profiles")?;
            ariadne::jira::check_contract(style, &input)
                .await?
                .to_string()
        }
        [cmd, path, out] if cmd == "export-sft" => {
            sft::save(Path::new(path), None, Path::new(out))?
        }
        [cmd, path, project, out] if cmd == "export-sft" => {
            sft::save(Path::new(path), Some(project), Path::new(out))?
        }
        [cmd] if cmd == "judge-pairs" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Pair {
                left: String,
                right: String,
            }
            let pairs: Vec<Pair> = serde_json::from_reader(std::io::stdin().lock())
                .map_err(|_| "Expected JSON pairs with left and right text only")?;
            if !(1..=100).contains(&pairs.len()) {
                return Err("Use 1 to 100 synthetic pairs".into());
            }
            ariadne::catalog_llm::require_ready().await?;
            let mut rows = Vec::new();
            for pair in pairs {
                rows.push(ariadne::catalog_llm::pair_judge::judge(&pair.left, &pair.right).await?);
            }
            json!({"model":NAME,"results":rows}).to_string()
        }
        [cmd, root, method] if cmd == "audit-labels" => {
            let ds = dataset::load(Path::new(root))?;
            let findings = match method.as_str() {
                "lexical" => ariadne::label_scan::scan(&ds),
                "e5" => ariadne::label_scan::semantic(&ds)?,
                _ => return Err("Use lexical or e5".into()),
            };
            json!({"project":ds.project,"method":method,"findings":findings}).to_string()
        }
        [cmd, root, split, mode]
            if cmd == "qwen-scale" && matches!(mode.as_str(), "all" | "lora") =>
        {
            let ds = dataset::load(Path::new(root))?;
            let model = Catalog::from_dataset(&ds, true)?;
            let adapter = if mode == "lora" {
                model.verify_prompt(&ds.project)?;
                Some(lora::resolve(&ds.project).await?)
            } else {
                None
            };
            let mut row = model.measure(&ds, split, adapter.as_ref(), true).await?;
            row["strategy"] = json!(mode);
            row["project"] = json!(ds.project);
            if let Some(adapter) = adapter {
                row["adapter_sha256"] = json!(adapter.digest);
            }
            row.to_string()
        }
        [cmd, root, split, mode, count] if cmd == "qwen-scale" => {
            let ds = dataset::load(Path::new(root))?;
            let k = count
                .parse::<u8>()
                .map_err(|_| "Expected 1 to 8 examples")?;
            let model = match mode.as_str() {
                "retrieved" => Catalog::retrieved(&ds, k)?,
                "static" => Catalog::capped(&ds, k)?,
                _ => return Err("Unknown Qwen example strategy".into()),
            };
            let mut row = model.measure(&ds, split, None, true).await?;
            row["strategy"] = json!(mode);
            row["limit"] = json!(k);
            row["project"] = json!(ds.project);
            row.to_string()
        }
        [cmd] if cmd == "qwen-study" => {
            let mut ds = dataset::load(Path::new("examples/northstar"))?;
            dataset::attach_blind(&mut ds, Path::new("examples/blind"))?;
            let mut report = json!({});
            for (name, model) in [
                ("all", Catalog::from_dataset(&ds, true)?),
                ("one", Catalog::capped(&ds, 1)?),
            ] {
                for split in ["validation", "test", "blind", "challenge"] {
                    report[name][split] = model.measure(&ds, split, None, true).await?;
                }
            }
            serde_json::to_string(&report).unwrap()
        }
        [cmd, split] if cmd == "qwen" => {
            let mut ds = dataset::load(Path::new("examples/northstar"))?;
            if split == "blind" {
                dataset::attach_blind(&mut ds, Path::new("examples/blind"))?
            }
            Catalog::benchmark(&ds, split).await?.to_string()
        }
        [cmd] if cmd == "health" => {
            let response = reqwest::Client::builder()
                .no_proxy()
                .timeout(std::time::Duration::from_secs(3))
                .build()
                .map_err(|_| "Probe unavailable")?
                .get("http://127.0.0.1:8787/health")
                .send()
                .await
                .map_err(|_| "Service unavailable")?;
            if !response.status().is_success() {
                return Err("Service unavailable".into());
            }
            "ready".into()
        }
        [cmd] if cmd == "workspace" => return ariadne::workspace::start().await,
        [cmd] if cmd == "--help" => usage.into(),
        [cmd, path] if cmd == "replay" => replay::replay(Path::new(path))?,
        [cmd, path] if cmd == "validate" => replay::validate(Path::new(path))?,
        [cmd, path] if cmd == "inspect" => {
            let ds = dataset::load(Path::new(path))?;
            json!({"project":ds.project,"classes":ds.routes.len(),"issues":ds.issues.len(),"references":ds.relevance.len()}).to_string()
        }
        [cmd, path, extra @ ..]
            if matches!(cmd.as_str(), "evaluate" | "experiment") && extra.len() <= 1 =>
        {
            let mut ds = dataset::load(Path::new(path))?;
            if let Some(dir) = extra.first() {
                dataset::attach_blind(&mut ds, Path::new(dir))?;
            }
            let mut report = if cmd == "experiment" {
                let settings = serde_json::from_reader(std::io::stdin().lock())
                    .map_err(|_| "Invalid settings JSON")?;
                Bundle::experiment(&ds, settings)?
            } else {
                Bundle::train(&ds, std::env::var_os("ARIADNE_PYTHON").is_some(), true)?.report
            };
            report.as_object_mut().unwrap().remove("examples");
            serde_json::to_string_pretty(&report).unwrap()
        }
        [cmd, path, out] if cmd == "train" => {
            let bundle = train(path, false)?;
            artifact::save(&bundle, Path::new(out))?;
            json!({"selected":bundle.report["selected"],"saved":true}).to_string()
        }
        [cmd, path] if cmd == "predict" => {
            let q: Query = serde_json::from_reader(std::io::stdin().lock())
                .map_err(|_| "Invalid query JSON")?;
            artifact::load(Path::new(path))?
                .predict(&q.summary, &q.description, q.model.as_deref())?
                .to_string()
        }
        [cmd, path] if cmd == "serve" => {
            let path_ref = Path::new(path);
            return serve(
                if path_ref.is_dir() {
                    train(path, false)?
                } else {
                    artifact::load(path_ref)?
                },
                path == "examples/northstar",
            )
            .await;
        }
        _ => return Err(usage.into()),
    };
    println!("{result}");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}
