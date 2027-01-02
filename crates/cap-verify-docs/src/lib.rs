#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Offline documentation design-system verification ported from `scripts/verify_documentation.py`.

pub mod manifest;
pub mod markdown;
pub mod svg;
pub mod tokens;

use thiserror::Error;

/// A publication or design-system verification failure.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{0}")]
pub struct ValidationError(pub String);

impl ValidationError {
    pub fn msg(text: impl Into<String>) -> Self {
        Self(text.into())
    }
}

pub fn require(condition: bool, message: impl Into<String>) -> Result<(), ValidationError> {
    if condition {
        Ok(())
    } else {
        Err(ValidationError::msg(message))
    }
}

pub use manifest::{
    FIELDS, canonical_path, check_date, check_digest, check_documents, check_figures, digest,
    glob_files, local_file, reference_target, verify,
};
pub use markdown::{
    CodeBlocks, has_metadata_field, inline_links, markdown_anchors, markdown_targets,
    visible_markdown, without_code_spans, without_comments,
};
pub use svg::{MAX_SVG_BYTES, SVG_NS, check_svg, check_svg_str};
pub use tokens::{ROLES, check_tokens, check_tokens_str, contrast, is_hex_color, rgb};
