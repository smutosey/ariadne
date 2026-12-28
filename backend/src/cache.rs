//! One active artifact and one immutable index snapshot per process.
//! The audience is always resolved per request, never cached.
use super::*;
use crate::ml::Entry;
use tokio::sync::Mutex;

type ModelSlot = (String, std::time::SystemTime, u64, Bundle);
type IndexSlot = (String, String, String, i64, Arc<Vec<Entry>>);
#[derive(Default)]
pub(super) struct Cache {
    model: Mutex<Option<ModelSlot>>,
    index: Mutex<Option<IndexSlot>>,
}

impl Cache {
    pub(super) async fn model(&self, r: &Record) -> Result<Option<Bundle>, String> {
        let Some(id) = &r.artifact else {
            return Ok(None);
        };
        let file = path(id)?;
        let mut slot = self.model.lock().await;
        let metadata = file.metadata().map_err(|_| "Cannot read model")?;
        let timestamp = metadata.modified().map_err(|_| "Cannot read model")?;
        let size = metadata.len();
        if let Some((prev, time, len, model)) = &*slot
            && prev == id
            && *time == timestamp
            && *len == size
            && model.report["project"] == r.profile["project"]
        {
            return Ok(Some(model.for_request()));
        }
        let model = tokio::task::spawn_blocking(move || artifact::load(&file))
            .await
            .map_err(|_| "Cannot read model")??;
        if model.report["project"] != r.profile["project"] {
            return Err("Model scope mismatch".into());
        }
        let request = model.for_request();
        *slot = Some((id.clone(), timestamp, size, model));
        Ok(Some(request))
    }
    pub(super) async fn index(
        &self,
        db: &Store,
        key: &str,
        r: &Record,
    ) -> Result<Option<Arc<Vec<Entry>>>, String> {
        let (Some(artifact), Some(model)) = (&r.artifact, &r.active) else {
            return Ok(None);
        };
        let mut slot = self.index.lock().await;
        let cached = slot
            .as_ref()
            .and_then(|(project, id, name, generation, _)| {
                (project == key && id == artifact && name == model).then_some(*generation)
            });
        let row = db
            .client
            .query_opt(
                "SELECT generation,CASE WHEN generation IS DISTINCT FROM $4 THEN entries::text END
        FROM ariadne.search_index WHERE project_key=$1 AND artifact=$2 AND model=$3",
                &[&key, artifact, model, &cached],
            )
            .await
            .map_err(|_| "database unavailable")?;
        let Some(row) = row else { return Ok(None) };
        let generation: i64 = row.get(0);
        if let Some(raw) = row.get::<_, Option<String>>(1) {
            let entries =
                tokio::task::spawn_blocking(move || serde_json::from_str::<Vec<Entry>>(&raw))
                    .await
                    .map_err(|_| "Index unavailable")?
                    .map_err(|_| "Invalid search snapshot")?;
            *slot = Some((
                key.into(),
                artifact.clone(),
                model.clone(),
                generation,
                Arc::new(entries),
            ));
        }
        Ok(slot.as_ref().map(|(_, _, _, _, entries)| entries.clone()))
    }
}
