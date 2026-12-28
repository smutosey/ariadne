use crate::ml::Bundle;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    schema: u8,
    sha256: String,
    payload: String,
}

pub fn save(bundle: &Bundle, path: &Path) -> Result<(), String> {
    let payload = serde_json::to_string(bundle).map_err(|_| "Cannot serialize model")?;
    let snapshot = Snapshot {
        schema: 1,
        sha256: format!("{:x}", Sha256::digest(&payload)),
        payload,
    };
    let mut file = std::fs::File::create_new(path)
        .map_err(|_| "Choose a new model path in an existing directory")?;
    serde_json::to_writer(&mut file, &snapshot).map_err(|_| "Cannot write model")?;
    file.flush()
        .and_then(|_| file.sync_all())
        .map_err(|_| "Cannot sync model".into())
}
pub fn load(path: &Path) -> Result<Bundle, String> {
    let bytes = std::fs::read(path).map_err(|_| "Cannot read model")?;
    let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(|_| "Invalid model")?;
    if snapshot.schema != 1 || snapshot.sha256 != format!("{:x}", Sha256::digest(&snapshot.payload))
    {
        return Err("Model checksum or version mismatch".into());
    }
    serde_json::from_str(&snapshot.payload).map_err(|_| "Incompatible model".into())
}
