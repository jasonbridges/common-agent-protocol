//! Contract tests for `cap-report` validator and deterministic HTML/SVG renderer.

use cap_report::{
    ReportTheme, chart_label_lines, chart_svg, counts, differences, render_html, validate_snapshot,
};
use serde_json::json;

const THEME_JSON: &str = r##"{
  "schema_version": "1",
  "color": {"muted": "#475569", "surface_alt": "#F8FAFC", "line": "#CBD5E1"},
  "semantics": {"complete": "Complete", "in_flight": "In flight", "blocked": "Blocked", "not_started": "Not started", "unknown": "Unknown"}
}"##;

const TOKENS_JSON: &str = r##"{
  "$schema": "cap-docs-colors/v1",
  "themes": {
    "light": {
      "canvas": "#FFFFFF", "text": "#1C2B3C", "line": "#40546D",
      "complete": {"background": "#DDF4EA", "text": "#15523E", "border": "#1F7055"},
      "in_flight": {"background": "#E4EEFF", "text": "#193E78", "border": "#315A99"},
      "planned": {"background": "#E9EDF2", "text": "#354659", "border": "#516276"},
      "blocked": {"background": "#FFF1D2", "text": "#775000", "border": "#94620D"},
      "unknown": {"background": "#F1F5F9", "text": "#475569", "border": "#64748B"}
    }
  }
}"##;

fn sample_snapshot() -> serde_json::Value {
    json!({
        "schema_version": "1",
        "mode": "fixture",
        "report": {
            "title": "Synthetic Review <Test>",
            "repository": "example/repo",
            "audience": "Engineering director",
            "as_of": "2026-11-11T10:00:00-08:00",
            "window_start": "2026-11-04",
            "window_end": "2026-11-11",
            "verdict": "Illustrative only.",
            "selection_rationale": "Fixture test"
        },
        "projects": [{
            "id": "project-orion",
            "name": "Project Orion",
            "milestone": "M-Example",
            "summary": "Synthetic platform design.",
            "priority": "P0",
            "decision_needed": "Test only.",
            "work_items": [
                {
                    "id": "design", "title": "Accepted architecture", "status": "complete",
                    "stage": "design", "evidence_level": "accepted",
                    "source_url": "https://example.invalid/issue/design",
                    "observed_at": "2026-11-11T09:00:00-08:00",
                    "evidence": "Accepted.", "next_step": "Keep separate."
                },
                {
                    "id": "cache", "title": "Cache staging", "status": "blocked",
                    "stage": "source", "evidence_level": "source_only",
                    "source_url": "https://example.invalid/pr/cache",
                    "observed_at": "2026-11-11T09:45:00-08:00",
                    "evidence": "Review blocked.", "next_step": "Fix metadata.",
                    "blocker": "Synthetic conflict"
                }
            ],
            "metrics": [{
                "name": "Pass rate", "value": 50, "unit": "%", "sample_size": 2,
                "numerator": 1, "denominator": 2,
                "source_url": "https://example.invalid/run/1",
                "observed_at": "2026-11-10T11:00:00-08:00"
            }]
        }]
    })
}

#[test]
fn validates_snapshot_and_rejects_misclassified_live_completion() {
    let snap = sample_snapshot();
    assert!(validate_snapshot(&snap).is_ok());

    let mut bad = snap.clone();
    bad["projects"][0]["work_items"][0]["stage"] = json!("live");
    bad["projects"][0]["work_items"][0]["evidence_level"] = json!("source_only");
    let err = validate_snapshot(&bad).expect_err("live requires live_qualified");
    assert!(err.0.contains("live_qualified"), "{err}");

    let mut bad_pct = snap;
    bad_pct["projects"][0]["metrics"][0]["value"] = json!(75);
    let err2 = validate_snapshot(&bad_pct).expect_err("bad percentage");
    assert!(err2.0.contains("inconsistent"), "{err2}");
}

#[test]
fn chart_label_wrapping_and_counts() {
    assert_eq!(
        chart_label_lines("Project Orion"),
        Some(vec!["Project Orion".to_string()])
    );
    assert!(chart_label_lines("Supercalifragilisticexpialidocious").is_none());
    let c = counts(&sample_snapshot());
    assert_eq!(c["project-orion"]["complete"], 1);
    assert_eq!(c["project-orion"]["blocked"], 1);
}

#[test]
fn renders_accessible_svg_escaped_html_and_deltas() {
    let theme = ReportTheme::from_json(THEME_JSON, TOKENS_JSON).expect("theme");
    let cur = sample_snapshot();
    let svg = chart_svg(&cur, &theme);
    assert!(svg.contains("role=\"img\""));
    assert!(svg.contains("aria-labelledby=\"status-chart-title status-chart-desc\""));
    assert!(svg.contains("<title id=\"status-chart-title\">"));
    assert!(svg.contains("<desc id=\"status-chart-desc\">"));

    let mut prev = cur.clone();
    prev["projects"][0]["work_items"][1]["status"] = json!("in_flight");
    let delta = differences(&cur, Some(&prev)).expect("delta");
    assert_eq!(delta.len(), 1);
    assert_eq!(delta[0].0, "project-orion/cache");

    let html = render_html(&cur, Some(&prev), &theme);
    assert!(html.contains("Synthetic Review &lt;Test&gt;"));
    assert!(!html.contains("Synthetic Review <Test>"));
    assert!(html.contains("status transition"));
    assert!(html.contains("Synthetic conflict"));
}
