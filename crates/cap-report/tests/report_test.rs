//! Contract tests for `cap-report` validator and deterministic HTML/SVG renderer.

use cap_report::{
    ReportTheme, chart_label_lines, chart_svg, counts, differences, render_html, validate_snapshot,
    validate_snapshot_str,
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

fn raw_snapshot_with_metric(value_tok: &str, num_tok: &str, den_tok: &str) -> String {
    format!(
        r#"{{
  "schema_version": "1",
  "mode": "fixture",
  "report": {{
    "title": "Parity Fixture",
    "repository": "example/repo",
    "audience": "Engineering director",
    "as_of": "2026-11-11T10:00:00-08:00",
    "window_start": "2026-11-04",
    "window_end": "2026-11-11",
    "verdict": "Illustrative only.",
    "selection_rationale": "Fixture test"
  }},
  "projects": [{{
    "id": "project-orion",
    "name": "Project Orion",
    "milestone": "M-Example",
    "summary": "Synthetic platform design.",
    "priority": "P0",
    "decision_needed": "Test only.",
    "work_items": [{{
      "id": "design", "title": "Accepted architecture", "status": "complete",
      "stage": "design", "evidence_level": "accepted",
      "source_url": "https://example.invalid/issue/design",
      "observed_at": "2026-11-11T09:00:00-08:00",
      "evidence": "Accepted.", "next_step": "Keep separate."
    }}],
    "metrics": [{{
      "name": "Pass rate", "value": {value_tok}, "unit": "%", "sample_size": 10,
      "numerator": {num_tok}, "denominator": {den_tok},
      "source_url": "https://example.invalid/run/1",
      "observed_at": "2026-11-10T11:00:00-08:00"
    }}]
  }}]
}}"#
    )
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

#[test]
fn percentage_parity_trailing_zeros_and_exponents() {
    let cases = [
        // Trailing zeros must preserve supplied precision (1/3 = 33.333333...%).
        ("33.3", "1", "3", Ok(())),
        ("33.30", "1", "3", Err("inconsistent")),
        ("33.33", "1", "3", Ok(())),
        ("33.330", "1", "3", Err("inconsistent")),
        ("33.333333", "1", "3", Ok(())),
        // Exponent notation within [1e-9, 1e15) preserves SuppliedFloat digits.
        ("3.33e1", "1", "3", Ok(())),
        ("3.330e1", "1", "3", Err("inconsistent")),
        ("3.330E+1", "1", "3", Err("inconsistent")),
        ("5e1", "1", "2", Ok(())),
        ("5.0e1", "1", "2", Ok(())),
        ("5.00e1", "1", "2", Ok(())),
        ("1.25e1", "1", "8", Ok(())),
        ("1.250e1", "1", "8", Ok(())),
        ("1.3e1", "1", "8", Ok(())),
        ("1.2e1", "1", "8", Err("inconsistent")),
        ("1.00000000e2", "1", "1", Ok(())),
        // Zero and extreme exponent parity with Python SuppliedFloat.__str__.
        ("0.00e0", "0", "3", Ok(())),
        ("0.0000000e0", "0", "3", Ok(())),
        ("-0.0", "0", "3", Ok(())),
        ("-0", "0", "3", Ok(())),
        ("33.3", "1e20", "3e20", Ok(())),
        ("33.3", "1e-300", "3e-300", Ok(())),
        ("0", "1e-300", "1e308", Ok(())),
        ("0.1", "1e-300", "1e308", Err("inconsistent")),
    ];
    for (val, num, den, expect) in cases {
        let raw = raw_snapshot_with_metric(val, num, den);
        match expect {
            Ok(()) => {
                assert!(
                    validate_snapshot_str(&raw).is_ok(),
                    "expected PASS for value={val} ({num}/{den}), got {:?}",
                    validate_snapshot_str(&raw)
                );
            }
            Err(needle) => {
                let err = validate_snapshot_str(&raw)
                    .expect_err(&format!("expected FAIL for value={val} ({num}/{den})"));
                assert!(
                    err.0.contains(needle),
                    "expected '{needle}' for value={val} ({num}/{den}), got: {err}"
                );
            }
        }
    }
}

#[test]
fn percentage_parity_round_half_up_cases() {
    let cases = [
        // 1/8 = 12.5%
        ("13", "1", "8", true),
        ("12", "1", "8", false),
        ("12.5", "1", "8", true),
        // 1/400 = 0.25%
        ("0.3", "1", "400", true),
        ("0.2", "1", "400", false),
        ("0.25", "1", "400", true),
        // 1/16 = 6.25%
        ("6.3", "1", "16", true),
        ("6.2", "1", "16", false),
        // 3/8 = 37.5%
        ("38", "3", "8", true),
        ("37", "3", "8", false),
        // 1/200 = 0.5%
        ("1", "1", "200", true),
        ("0", "1", "200", false),
        // 5/16 = 31.25%
        ("31.3", "5", "16", true),
        ("31.2", "5", "16", false),
        // 1/4000000 = 0.000025%
        ("0.00003", "1", "4000000", true),
        ("0.00002", "1", "4000000", false),
        // High-precision non-float integers: 10^23+1 / (8*(10^23+1)) = 12.5% exact.
        (
            "13",
            "100000000000000000000001",
            "800000000000000000000008",
            true,
        ),
        (
            "12",
            "100000000000000000000001",
            "800000000000000000000008",
            false,
        ),
    ];
    for (val, num, den, should_pass) in cases {
        let raw = raw_snapshot_with_metric(val, num, den);
        let res = validate_snapshot_str(&raw);
        assert_eq!(
            res.is_ok(),
            should_pass,
            "value={val} ({num}/{den}): got {res:?}"
        );
    }
}

#[test]
fn percentage_parity_rejects_over_six_decimal_places() {
    let expected_msg =
        "projects[0].metrics[0].value: percentage precision exceeds six decimal places";
    for (val, num, den) in [
        ("33.3333333", "1", "3"),
        ("0.0000001", "0", "3"),
        ("1e-7", "0", "3"),
        ("1e-9", "0", "3"),
        ("1e-10", "0", "3"),
        ("1.000000e-1", "1", "1000"),
        ("100.0000000", "1", "1"),
        ("1.000000000e2", "1", "1"),
    ] {
        let raw = raw_snapshot_with_metric(val, num, den);
        let err = validate_snapshot_str(&raw)
            .expect_err(&format!("expected precision error for value={val}"));
        assert!(
            err.0.contains(expected_msg),
            "expected exact message '{expected_msg}' for value={val}, got: {err}"
        );
    }

    // Direct Value API also emits exact precision error message.
    let mut snap = sample_snapshot();
    snap["projects"][0]["metrics"][0]["numerator"] = json!(0);
    snap["projects"][0]["metrics"][0]["denominator"] = json!(3);
    snap["projects"][0]["metrics"][0]["value"] = json!(0.0000001);
    let err = validate_snapshot(&snap).expect_err("expected precision error via Value API");
    assert!(err.0.contains(expected_msg), "{err}");
}

#[test]
fn json_scanner_handles_escaped_duplicate_keys_and_invalid_json() {
    let escaped =
        raw_snapshot_with_metric("33.30", "1", "3").replace("\"value\"", "\"\\u0076alue\"");
    let err = validate_snapshot_str(&escaped).expect_err("escaped key trailing zero");
    assert!(err.0.contains("inconsistent"), "{err}");

    let dup_reject = raw_snapshot_with_metric("33.3, \"value\": 33.30", "1", "3");
    let err = validate_snapshot_str(&dup_reject).expect_err("last duplicate key wins");
    assert!(err.0.contains("inconsistent"), "{err}");

    let dup_accept = raw_snapshot_with_metric("33.30, \"value\": 33.3", "1", "3");
    assert!(validate_snapshot_str(&dup_accept).is_ok());

    let bad_json = validate_snapshot_str("{not json").expect_err("invalid JSON");
    assert!(bad_json.0.contains("invalid JSON"), "{bad_json}");
}

#[test]
fn multi_project_metric_token_isolation() {
    let raw = r#"{
  "schema_version": "1",
  "mode": "fixture",
  "report": {
    "title": "Multi Project",
    "repository": "example/repo",
    "audience": "Engineering director",
    "as_of": "2026-11-11T10:00:00-08:00",
    "window_start": "2026-11-04",
    "window_end": "2026-11-11",
    "verdict": "Illustrative only.",
    "selection_rationale": "Fixture test"
  },
  "projects": [
    {
      "id": "proj-a", "name": "Alpha", "milestone": "M1", "summary": "S",
      "priority": "P0", "decision_needed": "D",
      "work_items": [{
        "id": "item-a", "title": "A", "status": "complete",
        "stage": "design", "evidence_level": "accepted",
        "source_url": "https://example.invalid/a",
        "observed_at": "2026-11-11T09:00:00-08:00",
        "evidence": "E", "next_step": "N"
      }],
      "metrics": [{
        "name": "Pass A", "value": 33.3, "unit": "%", "sample_size": 3,
        "numerator": 1, "denominator": 3,
        "source_url": "https://example.invalid/m1",
        "observed_at": "2026-11-10T11:00:00-08:00"
      }]
    },
    {
      "id": "proj-b", "name": "Beta", "milestone": "M2", "summary": "S",
      "priority": "P1", "decision_needed": "D",
      "work_items": [{
        "id": "item-b", "title": "B", "status": "complete",
        "stage": "design", "evidence_level": "accepted",
        "source_url": "https://example.invalid/b",
        "observed_at": "2026-11-11T09:00:00-08:00",
        "evidence": "E", "next_step": "N"
      }],
      "metrics": [{
        "name": "Pass B", "value": 33.30, "unit": "%", "sample_size": 3,
        "numerator": 1, "denominator": 3,
        "source_url": "https://example.invalid/m2",
        "observed_at": "2026-11-10T11:00:00-08:00"
      }]
    }
  ]
}"#;
    let err = validate_snapshot_str(raw).expect_err("proj-b metric 33.30 must fail");
    assert!(err.0.contains("projects[1].metrics[0]"), "{err}");
    assert!(!err.0.contains("projects[0].metrics[0]"), "{err}");
}
