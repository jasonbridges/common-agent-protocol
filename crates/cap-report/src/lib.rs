#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Portfolio report snapshot validation and deterministic HTML/SVG rendering.
//!
//! Ported from `skills/engineering-portfolio-report/scripts/validate_snapshot.py`
//! and `render_report.py`.

pub mod render;
pub mod validate;

pub use render::{ORDER, ReportTheme, chart_svg, differences, escape_html, render_html};
pub use validate::{
    CHART_LABEL_COLUMNS, LEVELS, MAX_STRING, STAGES, STATUSES, SnapshotError, chart_label_lines,
    counts, is_valid_slug, validate_snapshot, validate_snapshot_str,
};
