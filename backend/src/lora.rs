//! Project-specific adapters. Never change the global state of llama.cpp.
use super::{client, enabled, endpoint};
use serde::Deserialize;

pub const LORA: &str = "Qwen3 4B · LoRA";
pub const UNAVAILABLE: &str = "Project LoRA adapter unavailable";

#[derive(Deserialize)]
struct Entry {
    id: u32,
    path: String,
    scale: f32,
}

#[derive(Clone, Debug)]
pub struct Adapter {
    pub id: u32,
    pub digest: String,
}

fn select(entries: Vec<Entry>, project: &str) -> Option<Adapter> {
    let mut ids = std::collections::BTreeSet::new();
    if entries.iter().any(|e| e.scale != 0. || !ids.insert(e.id)) {
        return None;
    }
    let mut matches = entries.into_iter().filter_map(|entry| {
        let path = entry.path.strip_prefix("/adapters/")?;
        let (digest, name) = path.split_once('/')?;
        if name != format!("{project}.gguf")
            || digest.len() != 64
            || !digest.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return None;
        }
        Some(Adapter {
            id: entry.id,
            digest: digest.into(),
        })
    });
    let matched = matches.next()?;
    matches.next().is_none().then_some(matched)
}

pub fn configured() -> bool {
    enabled() && std::env::var("ARIADNE_LORA").as_deref() == Ok("1")
}

pub async fn resolve(project: &str) -> Result<Adapter, String> {
    if !configured() {
        return Err(UNAVAILABLE.into());
    }
    let entries = client(5)?
        .get(format!("{}/lora-adapters", endpoint()))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| UNAVAILABLE)?
        .json::<Vec<Entry>>()
        .await
        .map_err(|_| UNAVAILABLE)?;
    select(entries, project).ok_or_else(|| UNAVAILABLE.into())
}

pub async fn status(project: &str) -> &'static str {
    if !configured() {
        "disabled"
    } else if resolve(project).await.is_ok() {
        "ready"
    } else {
        "offline"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(id: u32, key: &str) -> Entry {
        Entry {
            id,
            path: format!("/adapters/{}/{key}.gguf", "a".repeat(64)),
            scale: 0.,
        }
    }
    #[test]
    fn exact_project_only_and_zero_global_scale() {
        assert_eq!(
            select(vec![entry(0, "LAB"), entry(1, "STD")], "STD")
                .unwrap()
                .id,
            1
        );
        assert!(select(vec![entry(0, "LAB")], "STD").is_none());
        assert!(select(vec![entry(0, "STD"), entry(1, "STD")], "STD").is_none());
        assert!(select(vec![entry(0, "STD"), entry(0, "LAB")], "STD").is_none());
        let mut active = entry(0, "LAB");
        active.scale = 1.;
        assert!(select(vec![entry(1, "STD"), active], "STD").is_none());
    }
}
