#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Pure, zero-I/O protocol core for the Common Agent Protocol GitHub App command broker.
//!
//! Ported from `scripts/agent-command-broker.py` as the first Rust crate in CAP.

pub mod envelope;
pub mod error;
pub mod evidence;
pub mod schema;
pub mod scope;
pub mod stage;

pub use envelope::{
    HIDDEN_PREFIX, HIDDEN_SUFFIX, MAX_COMMENT_BYTES, MAX_DECODED_ENVELOPE_BYTES, PREFIX,
    decode_hidden_envelope, payload_from_body, without_attribution_footer,
};
pub use error::BrokerError;
pub use evidence::{
    PROVENANCE_PREFIX, RefEvidence, body_closes_issue, claim_body, claim_provenance,
    owner_review_verified, pr_maps_issue, validate_pr_metadata,
};
pub use schema::{
    Command, DEFAULT_PLANNING_ISSUE, FileEntry, MAX_BLOB_BYTES, MAX_BODY_BYTES, MAX_FILES,
    MAX_TOTAL_INLINE_BYTES, Request, V2Command, V2Operation, git_blob_sha, parse_command_body,
    request_sha256, sha256_hex, validate_path,
};
pub use scope::{
    REQUIRED_ISSUE_SECTIONS, REQUIRED_PR_SECTIONS, decode_record, encode_record, matches_scope,
    parse_exceptions, parse_scope, validate_issue_body, validate_pr, validate_pr_body,
};
pub use stage::{
    PROVENANCE_SUFFIX, STAGE_RECEIPT_PREFIX, branch_for_issue, decode_stage_receipt,
    encode_stage_receipt, managed_branch_issue, stage_count, stage_identity, stage_key,
    stage_plan_sha256,
};
