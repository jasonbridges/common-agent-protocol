//! Closed-schema validation for broker v1 initial-work requests and v2 commands.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_zlib_with_limit};
use serde_json::{Map, Value};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::envelope::payload_from_body;
use crate::error::BrokerError;

pub const MAX_BODY_BYTES: usize = 30_000;
pub const MAX_FILES: usize = 64;
pub const MAX_BLOB_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TOTAL_INLINE_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_PLANNING_ISSUE: u64 = 377;

const DENIED_PREFIXES: &[&str] = &[".github/workflows/"];
const ALLOWED_MODES: &[&str] = &["100644", "100755"];

/// Validated file entry inside a broker v1 or `work.update` command.
#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: String,
    pub sha: Option<String>,
    pub mode: String,
    /// Inline transport payload (excluded from equality and canonical request digests).
    pub inline: Option<Vec<u8>>,
}

impl PartialEq for FileEntry {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.sha == other.sha && self.mode == other.mode
    }
}

impl Eq for FileEntry {}

/// Validated broker v1 initial-work request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub issue: u64,
    pub base_sha: String,
    pub commit_message: String,
    pub files: Vec<FileEntry>,
    pub pr_title: String,
    pub pr_body: String,
    pub comment_id: u64,
    pub comment_digest: String,
}

/// Validated broker v2 command operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum V2Operation {
    PlanCreateMilestone {
        title: String,
        description: Option<String>,
        due_on: Option<String>,
    },
    PlanCreateIssue {
        title: String,
        body: String,
        implementation: bool,
        milestone: Option<u64>,
    },
    PlanUpdateIssue {
        target_issue: u64,
        expected_body_sha256: String,
        expected_title: Option<String>,
        title: Option<String>,
        body: Option<String>,
    },
    PlanAssignMilestone {
        target_issue: u64,
        milestone: u64,
    },
    PrMarkReady {
        issue: u64,
        pr_number: u64,
        expected_head_sha: String,
    },
    PrMarkDraft {
        issue: u64,
        pr_number: u64,
        expected_head_sha: String,
    },
    WorkUpdate {
        issue: u64,
        expected_head_sha: String,
        commit_message: String,
        files: Vec<FileEntry>,
        pr: Option<(String, String)>,
    },
    WorkResume {
        issue: u64,
        expected_head_sha: String,
        original_comment_id: u64,
        original_comment_sha256: String,
        request_sha256: String,
    },
}

/// Validated broker v2 command envelope with provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V2Command {
    pub operation_name: String,
    pub operation: V2Operation,
    pub source_issue: u64,
    pub comment_id: u64,
    pub comment_digest: String,
}

/// Unified parsed broker command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    V1(Request),
    V2(V2Command),
}

/// Compute Git's content-addressed blob SHA-1: `sha1("blob <len>\0" || content)`.
pub fn git_blob_sha(content: &[u8]) -> String {
    let mut hasher = Sha1::new();
    let header = format!("blob {}\0", content.len());
    hasher.update(header.as_bytes());
    hasher.update(content);
    hex::encode(hasher.finalize())
}

/// Compute lowercase SHA-256 hex digest of UTF-8 text.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn bounded_str(val: Option<&Value>, name: &str, limit: usize) -> Result<String, BrokerError> {
    let s = val
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| BrokerError::msg(format!("{name} must be a non-empty string")))?;
    if s.len() > limit {
        return Err(BrokerError::msg(format!("{name} exceeds {limit} bytes")));
    }
    Ok(s.to_owned())
}

fn positive_int(val: Option<&Value>, name: &str) -> Result<u64, BrokerError> {
    match val {
        Some(Value::Number(n)) => n
            .as_u64()
            .filter(|&v| v > 0)
            .ok_or_else(|| BrokerError::msg(format!("{name} must be a positive integer"))),
        _ => Err(BrokerError::msg(format!(
            "{name} must be a positive integer"
        ))),
    }
}

fn sha1_hex(val: Option<&Value>, name: &str) -> Result<String, BrokerError> {
    let s = val.and_then(Value::as_str).unwrap_or("");
    if !is_lower_hex(s, 40) {
        return Err(BrokerError::msg(format!(
            "{name} must be a lowercase 40-character SHA"
        )));
    }
    Ok(s.to_owned())
}

fn sha256_field(val: Option<&Value>, name: &str) -> Result<String, BrokerError> {
    let s = val.and_then(Value::as_str).unwrap_or("");
    if !is_lower_hex(s, 64) {
        return Err(BrokerError::msg(format!(
            "{name} must be a lowercase SHA-256 digest"
        )));
    }
    Ok(s.to_owned())
}

/// Validate a repository-relative path and refuse workflow modifications.
pub fn validate_path(raw: Option<&Value>) -> Result<String, BrokerError> {
    let path = bounded_str(raw, "file path", 300)?;
    if path.contains('\\')
        || path.contains('\0')
        || path.starts_with('/')
        || path.starts_with("./")
        || path.ends_with('/')
        || path.contains("//")
    {
        return Err(BrokerError::msg(format!("Unsafe path {path:?}")));
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(BrokerError::msg(format!("Unsafe path {path:?}")));
        }
    }
    if DENIED_PREFIXES.iter().any(|p| path.starts_with(p)) {
        return Err(BrokerError::msg(format!(
            "Broker v1 refuses workflow-definition change {path}"
        )));
    }
    Ok(path)
}

fn strict_fields(
    obj: &Map<String, Value>,
    required: &[&str],
    optional: &[&str],
) -> Result<(), BrokerError> {
    let req: BTreeSet<&str> = required.iter().copied().collect();
    let opt: BTreeSet<&str> = optional.iter().copied().collect();
    let keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
    let missing: Vec<&str> = req.difference(&keys).copied().collect();
    if !missing.is_empty() {
        return Err(BrokerError::msg(format!(
            "Payload missing fields: {}",
            missing.join(", ")
        )));
    }
    let unknown: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|k| !req.contains(k) && !opt.contains(k))
        .collect();
    if !unknown.is_empty() {
        return Err(BrokerError::msg(format!(
            "Payload contains unknown fields: {}",
            unknown.join(", ")
        )));
    }
    Ok(())
}

fn decode_inline_content(
    val: &Value,
    path: &str,
    declared_sha: Option<&str>,
) -> Result<Vec<u8>, BrokerError> {
    let sha = declared_sha.ok_or_else(|| {
        BrokerError::msg(format!("Deletion of {path} cannot carry inline content"))
    })?;
    let obj = val
        .as_object()
        .ok_or_else(|| BrokerError::msg(format!("Invalid inline content for {path}")))?;
    strict_fields(obj, &["encoding", "data"], &[])
        .map_err(|_| BrokerError::msg(format!("Invalid inline content for {path}")))?;
    let encoding = obj
        .get("encoding")
        .and_then(Value::as_str)
        .ok_or_else(|| BrokerError::msg(format!("Invalid inline content for {path}")))?;
    let data = obj
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| BrokerError::msg(format!("Invalid inline content for {path}")))?;
    if !data.is_ascii() {
        return Err(BrokerError::msg(format!(
            "Malformed inline content for {path}"
        )));
    }
    let raw = STANDARD
        .decode(data)
        .map_err(|_| BrokerError::msg(format!("Malformed inline content for {path}")))?;
    let content = match encoding {
        "base64" => raw,
        "zlib-base64" => {
            decompress_to_vec_zlib_with_limit(&raw, MAX_BLOB_BYTES).map_err(|err| {
                if err.status == TINFLStatus::HasMoreOutput {
                    BrokerError::msg(format!("Malformed or oversized inline content for {path}"))
                } else {
                    BrokerError::msg(format!("Malformed inline content for {path}"))
                }
            })?
        }
        _ => {
            return Err(BrokerError::msg(format!(
                "Invalid inline content for {path}"
            )));
        }
    };
    if content.len() > MAX_BLOB_BYTES {
        return Err(BrokerError::msg(format!(
            "Inline content for {path} is oversized"
        )));
    }
    if git_blob_sha(&content) != sha {
        return Err(BrokerError::msg(format!(
            "Inline content integrity failure for {path}"
        )));
    }
    Ok(content)
}

fn parse_files(val: Option<&Value>) -> Result<Vec<FileEntry>, BrokerError> {
    let rows = val
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty() && arr.len() <= MAX_FILES)
        .ok_or(BrokerError::Invalid(
            "files must be a bounded non-empty array",
        ))?;
    let mut files = Vec::with_capacity(rows.len());
    let mut seen_paths = BTreeSet::new();
    let mut inline_total: usize = 0;

    for row in rows {
        let obj = row
            .as_object()
            .ok_or(BrokerError::Invalid("Invalid files entry"))?;
        strict_fields(obj, &["path"], &["sha", "mode", "inline"])
            .map_err(|_| BrokerError::Invalid("Invalid files entry"))?;
        let path = validate_path(obj.get("path"))?;
        if !seen_paths.insert(path.clone()) {
            return Err(BrokerError::Invalid("Duplicate file path"));
        }
        let mode = match obj.get("mode") {
            None => "100644".to_owned(),
            Some(Value::String(m)) if ALLOWED_MODES.contains(&m.as_str()) => m.clone(),
            Some(other) => {
                return Err(BrokerError::msg(format!(
                    "Unsupported mode {other} for {path}"
                )));
            }
        };
        let sha = match obj.get("sha") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if is_lower_hex(s, 40) => Some(s.clone()),
            _ => {
                return Err(BrokerError::msg(format!("Invalid blob SHA for {path}")));
            }
        };
        let inline = match obj.get("inline") {
            None => None,
            Some(inline_val) => {
                let bytes = decode_inline_content(inline_val, &path, sha.as_deref())?;
                inline_total =
                    inline_total
                        .checked_add(bytes.len())
                        .ok_or(BrokerError::Invalid(
                            "Aggregate inline content exceeds limit",
                        ))?;
                if inline_total > MAX_TOTAL_INLINE_BYTES {
                    return Err(BrokerError::Invalid(
                        "Aggregate inline content exceeds limit",
                    ));
                }
                Some(bytes)
            }
        };
        files.push(FileEntry {
            path,
            sha,
            mode,
            inline,
        });
    }
    Ok(files)
}

fn parse_pr(val: Option<&Value>) -> Result<(String, String), BrokerError> {
    let obj = val.and_then(Value::as_object).ok_or(BrokerError::Invalid(
        "pr must contain exactly title and body",
    ))?;
    strict_fields(obj, &["title", "body"], &[])
        .map_err(|_| BrokerError::Invalid("pr must contain exactly title and body"))?;
    let title = bounded_str(obj.get("title"), "pr.title", 240)?;
    let body = bounded_str(obj.get("body"), "pr.body", MAX_BODY_BYTES)?;
    Ok((title, body))
}

fn validate_due_on(raw: &str) -> Result<String, BrokerError> {
    let parsed = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|_| BrokerError::Invalid("due_on must be ISO-8601"))?;
    let _ = parsed;
    Ok(raw.to_owned())
}

/// Canonical SHA-256 request digest matching Python's `request_sha256(req)`.
///
/// Serializes keys sorted lexicographically with compact separators (`,` and `:`).
pub fn request_sha256(req: &Request) -> Result<String, BrokerError> {
    let mut pr = BTreeMap::new();
    pr.insert("body", Value::String(req.pr_body.clone()));
    pr.insert("title", Value::String(req.pr_title.clone()));

    let mut files_json = Vec::with_capacity(req.files.len());
    for f in &req.files {
        let mut entry = Map::new();
        entry.insert("mode".to_owned(), Value::String(f.mode.clone()));
        entry.insert("path".to_owned(), Value::String(f.path.clone()));
        entry.insert(
            "sha".to_owned(),
            f.sha.clone().map(Value::String).unwrap_or(Value::Null),
        );
        files_json.push(Value::Object(entry));
    }

    let mut root = Map::new();
    root.insert("base_sha".to_owned(), Value::String(req.base_sha.clone()));
    root.insert(
        "commit_message".to_owned(),
        Value::String(req.commit_message.clone()),
    );
    root.insert("files".to_owned(), Value::Array(files_json));
    root.insert("issue".to_owned(), Value::Number(req.issue.into()));
    let pr_map: Map<String, Value> = pr.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    root.insert("pr".to_owned(), Value::Object(pr_map));
    root.insert("version".to_owned(), Value::Number(1_u64.into()));

    let encoded = serde_json::to_vec(&Value::Object(root))
        .map_err(|_| BrokerError::Invalid("Failed to encode canonical request"))?;
    Ok(sha256_hex(&encoded))
}

/// Parse and validate a broker command comment body for a specific issue and owner configuration.
pub fn parse_command_body(
    body: &str,
    source_issue: u64,
    comment_id: u64,
    planning_issue: Option<u64>,
) -> Result<Command, BrokerError> {
    let payload = payload_from_body(body)?;
    let obj = payload
        .as_object()
        .ok_or(BrokerError::Invalid("Command payload must be an object"))?;
    let digest = sha256_hex(body.as_bytes());
    let version = obj.get("version").and_then(Value::as_u64);

    if version == Some(1) {
        strict_fields(
            obj,
            &[
                "version",
                "issue",
                "base_sha",
                "commit_message",
                "files",
                "pr",
            ],
            &[],
        )?;
        let issue = positive_int(obj.get("issue"), "issue")?;
        if issue != source_issue {
            return Err(BrokerError::Invalid(
                "Command issue does not match comment issue",
            ));
        }
        let base_sha = sha1_hex(obj.get("base_sha"), "base_sha")?;
        let commit_message = bounded_str(obj.get("commit_message"), "commit_message", 1024)?;
        let files = parse_files(obj.get("files"))?;
        let (pr_title, pr_body) = parse_pr(obj.get("pr"))?;
        return Ok(Command::V1(Request {
            issue,
            base_sha,
            commit_message,
            files,
            pr_title,
            pr_body,
            comment_id,
            comment_digest: digest,
        }));
    }

    if version != Some(2) {
        return Err(BrokerError::Invalid("Unsupported command version"));
    }

    let op_name = obj
        .get("operation")
        .and_then(Value::as_str)
        .ok_or(BrokerError::Invalid("Unsupported broker operation"))?;

    let operation = match op_name {
        "plan.create_milestone" => {
            strict_fields(
                obj,
                &["version", "operation", "title"],
                &["description", "due_on"],
            )?;
            let title = bounded_str(obj.get("title"), "title", 200)?;
            let description = match obj.get("description") {
                None => None,
                Some(v) => Some(bounded_str(Some(v), "description", 4000)?),
            };
            let due_on = match obj.get("due_on") {
                None => None,
                Some(v) => Some(validate_due_on(&bounded_str(Some(v), "due_on", 64)?)?),
            };
            V2Operation::PlanCreateMilestone {
                title,
                description,
                due_on,
            }
        }
        "plan.create_issue" => {
            strict_fields(
                obj,
                &["version", "operation", "title", "body", "implementation"],
                &["milestone"],
            )?;
            let title = bounded_str(obj.get("title"), "title", 240)?;
            let body = bounded_str(obj.get("body"), "body", MAX_BODY_BYTES)?;
            let implementation = obj
                .get("implementation")
                .and_then(Value::as_bool)
                .ok_or(BrokerError::Invalid("implementation must be boolean"))?;
            let milestone = match obj.get("milestone") {
                None => None,
                Some(v) => Some(positive_int(Some(v), "milestone")?),
            };
            V2Operation::PlanCreateIssue {
                title,
                body,
                implementation,
                milestone,
            }
        }
        "plan.update_issue" => {
            strict_fields(
                obj,
                &[
                    "version",
                    "operation",
                    "target_issue",
                    "expected_body_sha256",
                ],
                &["expected_title", "title", "body"],
            )?;
            let target_issue = positive_int(obj.get("target_issue"), "target_issue")?;
            let expected_body_sha256 =
                sha256_field(obj.get("expected_body_sha256"), "expected_body_sha256")?;
            let has_title = obj.contains_key("title");
            let has_body = obj.contains_key("body");
            if !has_title && !has_body {
                return Err(BrokerError::Invalid(
                    "plan.update_issue requires title and/or body",
                ));
            }
            let (title, expected_title) = if has_title {
                let t = bounded_str(obj.get("title"), "title", 240)?;
                if !obj.contains_key("expected_title") {
                    return Err(BrokerError::Invalid(
                        "expected_title is required when changing title",
                    ));
                }
                let et = bounded_str(obj.get("expected_title"), "expected_title", 240)?;
                (Some(t), Some(et))
            } else {
                (None, None)
            };
            let body = if has_body {
                Some(bounded_str(obj.get("body"), "body", MAX_BODY_BYTES)?)
            } else {
                None
            };
            V2Operation::PlanUpdateIssue {
                target_issue,
                expected_body_sha256,
                expected_title,
                title,
                body,
            }
        }
        "plan.assign_milestone" => {
            strict_fields(
                obj,
                &["version", "operation", "target_issue", "milestone"],
                &[],
            )?;
            V2Operation::PlanAssignMilestone {
                target_issue: positive_int(obj.get("target_issue"), "target_issue")?,
                milestone: positive_int(obj.get("milestone"), "milestone")?,
            }
        }
        "pr.mark_ready" | "pr.mark_draft" => {
            strict_fields(
                obj,
                &[
                    "version",
                    "operation",
                    "issue",
                    "pr_number",
                    "expected_head_sha",
                ],
                &[],
            )?;
            let issue = positive_int(obj.get("issue"), "issue")?;
            let pr_number = positive_int(obj.get("pr_number"), "pr_number")?;
            let expected_head_sha = sha1_hex(obj.get("expected_head_sha"), "expected_head_sha")?;
            if planning_issue == Some(source_issue) {
                return Err(BrokerError::Invalid(
                    "Stage commands require an implementation issue",
                ));
            }
            if op_name == "pr.mark_ready" {
                V2Operation::PrMarkReady {
                    issue,
                    pr_number,
                    expected_head_sha,
                }
            } else {
                V2Operation::PrMarkDraft {
                    issue,
                    pr_number,
                    expected_head_sha,
                }
            }
        }
        "work.update" => {
            strict_fields(
                obj,
                &[
                    "version",
                    "operation",
                    "issue",
                    "expected_head_sha",
                    "commit_message",
                    "files",
                ],
                &["pr"],
            )?;
            let issue = positive_int(obj.get("issue"), "issue")?;
            let expected_head_sha = sha1_hex(obj.get("expected_head_sha"), "expected_head_sha")?;
            let commit_message = bounded_str(obj.get("commit_message"), "commit_message", 1024)?;
            let files = parse_files(obj.get("files"))?;
            let pr = match obj.get("pr") {
                None => None,
                Some(v) => Some(parse_pr(Some(v))?),
            };
            V2Operation::WorkUpdate {
                issue,
                expected_head_sha,
                commit_message,
                files,
                pr,
            }
        }
        "work.resume" => {
            strict_fields(
                obj,
                &[
                    "version",
                    "operation",
                    "issue",
                    "expected_head_sha",
                    "original_comment_id",
                    "original_comment_sha256",
                    "request_sha256",
                ],
                &[],
            )?;
            V2Operation::WorkResume {
                issue: positive_int(obj.get("issue"), "issue")?,
                expected_head_sha: sha1_hex(obj.get("expected_head_sha"), "expected_head_sha")?,
                original_comment_id: positive_int(
                    obj.get("original_comment_id"),
                    "original_comment_id",
                )?,
                original_comment_sha256: sha256_field(
                    obj.get("original_comment_sha256"),
                    "original_comment_sha256",
                )?,
                request_sha256: sha256_field(obj.get("request_sha256"), "request_sha256")?,
            }
        }
        _ => return Err(BrokerError::Invalid("Unsupported broker operation")),
    };

    if op_name.starts_with("plan.") {
        let planning_num = planning_issue.ok_or(BrokerError::Invalid(
            "Planning commands are not configured for this repository",
        ))?;
        if source_issue != planning_num {
            return Err(BrokerError::msg(format!(
                "Planning commands must originate from issue #{planning_num}"
            )));
        }
    } else {
        let cmd_issue = match &operation {
            V2Operation::PrMarkReady { issue, .. }
            | V2Operation::PrMarkDraft { issue, .. }
            | V2Operation::WorkUpdate { issue, .. }
            | V2Operation::WorkResume { issue, .. } => *issue,
            _ => 0,
        };
        if cmd_issue != source_issue {
            return Err(BrokerError::Invalid(
                "Work command issue does not match comment issue",
            ));
        }
    }

    Ok(Command::V2(V2Command {
        operation_name: op_name.to_owned(),
        operation,
        source_issue,
        comment_id,
        comment_digest: digest,
    }))
}
