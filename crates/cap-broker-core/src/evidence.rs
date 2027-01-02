//! Pure PR mapping, claim provenance, ref evidence, and owner-review checks.
//!
//! Ported from `scripts/agent-command-broker.py`.

use serde_json::{Map, Value};

use crate::error::BrokerError;
use crate::schema::{MAX_BODY_BYTES, Request, request_sha256};
use crate::scope::{REQUIRED_PR_SECTIONS, encode_record};
use crate::stage::{PROVENANCE_SUFFIX, branch_for_issue};

pub const PROVENANCE_PREFIX: &str = "<!-- agent-command-provenance:v1:";

/// Check whether `body` contains a closing keyword referencing `#issue` (case-insensitive word boundary).
pub fn body_closes_issue(body: &str, issue: u64) -> bool {
    let target = format!("#{issue}");
    let keywords = [
        "close", "closes", "closed", "fix", "fixes", "fixed", "resolve", "resolves", "resolved",
    ];
    for line in body.lines() {
        let lower = line.to_ascii_lowercase();
        let tokens: Vec<&str> = lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '#')
            .filter(|t| !t.is_empty())
            .collect();
        for pair in tokens.windows(2) {
            let Some(kw) = pair.first().copied() else {
                continue;
            };
            let Some(ref_tok) = pair.get(1).copied() else {
                continue;
            };
            if keywords.contains(&kw) && ref_tok == target {
                return true;
            }
        }
    }
    false
}

/// Check whether `pr` maps to `main`, `branch`, `repo`, and closes `#issue`.
pub fn pr_maps_issue(pr: &Value, repo: &str, issue: u64, branch: &str) -> bool {
    let base_ref = pr
        .get("base")
        .and_then(|b| b.get("ref"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let head_ref = pr
        .get("head")
        .and_then(|h| h.get("ref"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let head_repo = pr
        .get("head")
        .and_then(|h| h.get("repo"))
        .and_then(|r| r.get("full_name"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let body = pr.get("body").and_then(Value::as_str).unwrap_or("");
    base_ref == "main"
        && head_ref == branch
        && head_repo == repo
        && body.contains(branch)
        && body_closes_issue(body, issue)
}

/// Validate PR title/body bounds, required headings, issue closing keyword, and branch name.
pub fn validate_pr_metadata(
    issue: u64,
    branch: &str,
    title: &str,
    body: &str,
) -> Result<(), BrokerError> {
    if title.is_empty() || title.len() > 240 {
        return Err(BrokerError::Invalid("pr.title out of bounds"));
    }
    if body.is_empty() || body.len() > MAX_BODY_BYTES {
        return Err(BrokerError::Invalid("pr.body out of bounds"));
    }
    let mut missing = Vec::new();
    for heading in REQUIRED_PR_SECTIONS {
        let found = body.lines().any(|line| {
            let trimmed = line.trim_end();
            trimmed
                .strip_prefix("##")
                .is_some_and(|rest| rest.trim_start().eq_ignore_ascii_case(heading))
        });
        if !found {
            missing.push(*heading);
        }
    }
    if !missing.is_empty() {
        return Err(BrokerError::Invalid("PR body missing required sections"));
    }
    if !body_closes_issue(body, issue) {
        return Err(BrokerError::Invalid(
            "PR body does not close canonical issue",
        ));
    }
    if !body.contains(branch) {
        return Err(BrokerError::Invalid(
            "PR body does not name canonical branch",
        ));
    }
    Ok(())
}

/// Build the canonical provenance record for an atomic `work/issue-N` claim comment.
pub fn claim_provenance(req: &Request) -> Result<Map<String, Value>, BrokerError> {
    let branch = branch_for_issue(req.issue);
    let mut paths: Vec<String> = req.files.iter().map(|f| f.path.clone()).collect();
    paths.sort();
    let mut map = Map::new();
    map.insert("version".to_string(), Value::Number(1.into()));
    map.insert("issue".to_string(), Value::Number(req.issue.into()));
    map.insert("branch".to_string(), Value::String(branch));
    map.insert("base_sha".to_string(), Value::String(req.base_sha.clone()));
    map.insert(
        "source_comment_id".to_string(),
        Value::Number(req.comment_id.into()),
    );
    map.insert(
        "source_comment_sha256".to_string(),
        Value::String(req.comment_digest.clone()),
    );
    map.insert(
        "request_sha256".to_string(),
        Value::String(request_sha256(req)?),
    );
    map.insert(
        "paths".to_string(),
        Value::Array(paths.into_iter().map(Value::String).collect()),
    );
    Ok(map)
}

/// Render the `BOT CLAIM` issue comment body with embedded hidden provenance envelope.
pub fn claim_body(req: &Request, bot_name: &str) -> Result<String, BrokerError> {
    let branch = branch_for_issue(req.issue);
    let provenance = encode_record(
        PROVENANCE_PREFIX,
        PROVENANCE_SUFFIX,
        &claim_provenance(req)?,
    )?;
    let paths_md = req
        .files
        .iter()
        .map(|f| format!("  - `{}`", f.path))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(format!(
        "BOT CLAIM\n\n\
- Agent: `{bot_name}` via trusted command broker\n\
- Branch: `{branch}`\n\
- Base: `{}`\n\
- Intended paths:\n\
{paths_md}\n\
- Coordination: validated against current open PRs\n\
- Start time: this comment timestamp is authoritative\n\n\
{provenance}",
        req.base_sha
    ))
}

/// Submitted commit evidence used to verify branch read-back independently of later observations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefEvidence {
    pub parent: String,
    pub parent_tree: String,
    pub tree: String,
    pub message: String,
    pub paths: Vec<String>,
    pub issue: u64,
    pub pr_number: Option<u64>,
}

/// Verify that `owner` is either currently requested to review or has reviewed `head`.
pub fn owner_review_verified(
    owner: &str,
    head: &str,
    requested_reviewers_payload: &Value,
    reviews: &[Value],
) -> Result<bool, BrokerError> {
    let users = requested_reviewers_payload
        .get("users")
        .and_then(Value::as_array)
        .ok_or(BrokerError::Invalid("Malformed review requests"))?;
    if users
        .iter()
        .any(|u| u.get("login").and_then(Value::as_str) == Some(owner))
    {
        return Ok(true);
    }
    Ok(reviews.iter().any(|review| {
        let login = review
            .get("user")
            .and_then(|u| u.get("login"))
            .and_then(Value::as_str);
        let commit_id = review.get("commit_id").and_then(Value::as_str);
        let state = review.get("state").and_then(Value::as_str);
        login == Some(owner)
            && commit_id == Some(head)
            && matches!(state, Some("APPROVED" | "CHANGES_REQUESTED" | "COMMENTED"))
    }))
}
