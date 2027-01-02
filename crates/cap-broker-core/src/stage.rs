//! Pure PR-staging plan hashing, branch-naming rules, stage-receipt codecs,
//! and identity verification ported from `scripts/agent-command-broker.py`.

use crate::error::BrokerError;
use crate::schema::{V2Command, V2Operation, sha256_hex};
use crate::scope::{decode_record, encode_record};
use serde_json::{Map, Value, json};

pub const STAGE_RECEIPT_PREFIX: &str = "<!-- agent-pr-stage:v1:";
pub const PROVENANCE_SUFFIX: &str = " -->";

/// Canonical branch name for issue `N` (`work/issue-N`).
#[must_use]
pub fn branch_for_issue(issue_number: u64) -> String {
    format!("work/issue-{issue_number}")
}

/// Extracts the issue number from a canonical `work/issue-<N>` branch name.
#[must_use]
pub fn managed_branch_issue(branch: &str) -> Option<u64> {
    let rest = branch.strip_prefix("work/issue-")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) || rest.starts_with('0') {
        return None;
    }
    rest.parse::<u64>().ok().filter(|&n| n > 0)
}

fn is_full_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Binds each PR's file list to its exact `(head_repo, head_ref, head_sha, base_repo, base_ref, base_sha)`.
pub fn stage_identity(pr: &Value) -> Result<[String; 6], BrokerError> {
    let mut parts = Vec::with_capacity(6);
    for key in ["head", "base"] {
        let Some(ref_obj) = pr.get(key).and_then(Value::as_object) else {
            return Err(BrokerError::Invalid("Incomplete PR head or base"));
        };
        let repo = match ref_obj.get("repo") {
            Some(Value::Null) if key == "head" => "(deleted fork)",
            Some(r) => r.get("full_name").and_then(Value::as_str).unwrap_or(""),
            None => "",
        };
        let ref_name = ref_obj.get("ref").and_then(Value::as_str).unwrap_or("");
        let sha = ref_obj.get("sha").and_then(Value::as_str).unwrap_or("");
        if !is_full_sha(sha) || repo.is_empty() || ref_name.is_empty() {
            return Err(BrokerError::Invalid("Incomplete PR head or base"));
        }
        parts.push(repo.to_string());
        parts.push(ref_name.to_string());
        parts.push(sha.to_string());
    }
    parts
        .try_into()
        .map_err(|_| BrokerError::Invalid("Incomplete PR head or base"))
}

/// Validates a PR's `changed_files` count is an integer in `[0, 3000]`.
pub fn stage_count(pr: &Value) -> Result<u64, BrokerError> {
    let val = pr
        .get("changed_files")
        .filter(|v| !v.is_boolean())
        .and_then(Value::as_u64)
        .filter(|&c| c <= 3000)
        .ok_or(BrokerError::Invalid("Incomplete or excessive PR file list"))?;
    Ok(val)
}

/// Canonical idempotency key for a `pr.mark_ready` / `pr.mark_draft` command.
#[must_use]
pub fn stage_key(cmd: &V2Command) -> Value {
    let (pr_number, head_sha) = match &cmd.operation {
        V2Operation::PrMarkReady {
            pr_number,
            expected_head_sha,
            ..
        }
        | V2Operation::PrMarkDraft {
            pr_number,
            expected_head_sha,
            ..
        } => (json!(pr_number), json!(expected_head_sha)),
        _ => (Value::Null, Value::Null),
    };
    json!({
        "comment": cmd.comment_id,
        "digest": cmd.comment_digest,
        "head": head_sha,
        "issue": cmd.source_issue,
        "operation": cmd.operation_name,
        "pr": pr_number,
    })
}

/// Computes the deterministic SHA-256 plan hash binding command key, PR metadata,
/// and (when promoting to ready) the full scope-ownership snapshot.
pub fn stage_plan_sha256(
    cmd: &V2Command,
    issue: &Value,
    pr: &Value,
    files: Option<&[String]>,
) -> Result<String, BrokerError> {
    let mut target = Map::new();
    for field in ["node_id", "number", "draft", "title", "body"] {
        target.insert(
            field.to_string(),
            pr.get(field).cloned().unwrap_or(Value::Null),
        );
    }
    if let Some(file_list) = files {
        let identity = stage_identity(pr)?;
        target.insert("base".to_string(), json!(identity));
        target.insert(
            "changed_files".to_string(),
            pr.get("changed_files").cloned().unwrap_or(Value::Null),
        );
        target.insert(
            "commits".to_string(),
            pr.get("commits").cloned().unwrap_or(Value::Null),
        );
        target.insert(
            "issue_body".to_string(),
            issue.get("body").cloned().unwrap_or(Value::Null),
        );
        target.insert(
            "issue_milestone".to_string(),
            issue
                .get("milestone")
                .and_then(|m| m.get("number"))
                .cloned()
                .unwrap_or(Value::Null),
        );
        target.insert(
            "milestone".to_string(),
            pr.get("milestone")
                .and_then(|m| m.get("number"))
                .cloned()
                .unwrap_or(Value::Null),
        );
        target.insert("files".to_string(), json!(file_list));
    }
    let payload = json!([stage_key(cmd), Value::Object(target)]);
    Ok(sha256_hex(payload.to_string().as_bytes()))
}

/// Encodes a hidden stage receipt comment body.
pub fn encode_stage_receipt(
    cmd: &V2Command,
    plan: &str,
    state: &str,
    text: &str,
) -> Result<String, BrokerError> {
    let mut record = match stage_key(cmd) {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    record.insert("plan".to_string(), Value::String(plan.to_string()));
    record.insert("state".to_string(), Value::String(state.to_string()));
    let encoded = encode_record(STAGE_RECEIPT_PREFIX, PROVENANCE_SUFFIX, &record)?;
    Ok(format!("{encoded}\n\n{text}"))
}

/// Decodes a hidden stage receipt comment body, if present.
pub fn decode_stage_receipt(body: &str) -> Result<Option<Map<String, Value>>, BrokerError> {
    decode_record(body, STAGE_RECEIPT_PREFIX, PROVENANCE_SUFFIX)
}
