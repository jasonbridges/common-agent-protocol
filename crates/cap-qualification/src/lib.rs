#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Qualification utilities for CAP's design-system renderer fixtures.
//!
//! Ported from `docs/design-system/qualification/{normalize_cad,render}.py`.
//!
//! This crate is a source-only Rust parity helper and is not yet a qualified
//! runtime replacement: the current `cap-qualification` CLI does not invoke
//! [`verify_runtime_lock`], and `docs/design-system/qualification/render.py`
//! remains authoritative.

pub mod cad;
pub mod mesh;
pub mod runtime;

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{0}")]
pub struct QualificationError(pub String);

pub use cad::normalize_cad_svg;
pub use mesh::{MeshSummary, check_mesh, order_facets};
pub use runtime::{
    RuntimeProfile, build_receipt_json, sha256_bytes, sha256_file, verify_runtime_lock,
};
