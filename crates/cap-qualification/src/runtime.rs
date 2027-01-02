//! Runtime lock verification, SHA-256 helpers, and qualification receipt generation.
//!
//! This module is a source-only Rust parity helper and is not yet a qualified
//! runtime replacement: the current `cap-qualification` CLI does not invoke
//! [`verify_runtime_lock`], and `docs/design-system/qualification/render.py`
//! remains authoritative.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::QualificationError;
use crate::mesh::MeshSummary;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeProfile {
    pub versions: BTreeMap<String, String>,
    pub executables: BTreeMap<String, String>,
    pub package_inventory_sha256: String,
    pub npm_lock_sha256: String,
    pub fonts: BTreeMap<String, String>,
}

#[must_use]
pub fn sha256_bytes(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

pub fn sha256_file(path: &Path) -> Result<String, QualificationError> {
    let data = fs::read(path)
        .map_err(|e| QualificationError(format!("cannot read '{}': {e}", path.display())))?;
    Ok(sha256_bytes(&data))
}

/// Verify an observed runtime profile, source npm lock hash, and deterministic environment against `runtime-lock.json`.
///
/// Requires `replay_environment` to be present as a JSON object with string values,
/// matching `docs/design-system/qualification/render.py` (`verify_runtime`).
/// This helper is not yet a qualified runtime replacement and is not invoked by
/// the current `cap-qualification` CLI; `docs/design-system/qualification/render.py`
/// remains authoritative.
pub fn verify_runtime_lock(
    lock_json: &str,
    observed: &RuntimeProfile,
    source_npm_lock_sha256: &str,
    env: &BTreeMap<String, String>,
) -> Result<String, QualificationError> {
    let lock_val: Value = serde_json::from_str(lock_json)
        .map_err(|e| QualificationError(format!("invalid runtime-lock.json: {e}")))?;
    let expected_runtime_val = lock_val
        .get("runtime")
        .ok_or_else(|| QualificationError("missing runtime in runtime-lock.json".to_owned()))?;
    let expected: RuntimeProfile = serde_json::from_value(expected_runtime_val.clone())
        .map_err(|e| QualificationError(format!("invalid runtime profile schema: {e}")))?;

    if &expected != observed {
        return Err(QualificationError(
            "renderer runtime differs from runtime-lock.json; do not refresh the lock to conceal a mismatch".to_owned(),
        ));
    }
    if source_npm_lock_sha256 != expected.npm_lock_sha256 {
        return Err(QualificationError(
            "source npm lock differs from installed tools".to_owned(),
        ));
    }
    let replay_env = lock_val
        .get("replay_environment")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            QualificationError(
                "missing or invalid replay_environment in runtime-lock.json".to_owned(),
            )
        })?;
    for (key, wanted_val) in replay_env {
        let wanted = wanted_val.as_str().ok_or_else(|| {
            QualificationError(format!(
                "invalid non-string replay_environment value for {key}"
            ))
        })?;
        if env.get(key).map(String::as_str) != Some(wanted) {
            return Err(QualificationError(format!(
                "required deterministic environment setting: {key}={wanted}"
            )));
        }
    }
    let qualified_image = lock_val
        .get("qualified_image")
        .and_then(Value::as_str)
        .ok_or_else(|| QualificationError("missing qualified_image".to_owned()))?;
    Ok(qualified_image.to_owned())
}

#[must_use]
pub fn build_receipt_json(
    qualified_image_reference: &str,
    mesh: &MeshSummary,
    outputs: &BTreeMap<String, String>,
) -> Value {
    json!({
        "qualified_image_reference": qualified_image_reference,
        "mesh": mesh,
        "outputs": outputs,
    })
}
