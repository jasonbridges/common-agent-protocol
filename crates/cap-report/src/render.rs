//! Deterministic count-scaled SVG chart and accessible HTML portfolio renderer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::validate::{SnapshotError, chart_label_lines, counts};

pub const ORDER: &[&str] = &["complete", "in_flight", "blocked", "not_started", "unknown"];

/// Combined light-theme report palette loaded from `theme-tokens.json` + `docs/design-system/tokens.json`.
#[derive(Debug, Clone)]
pub struct ReportTheme {
    pub muted: String,
    pub surface_alt: String,
    pub line: String,
    pub ink: String,
    pub surface: String,
    pub status_text: BTreeMap<String, String>,
    pub status_fill: BTreeMap<String, String>,
    pub labels: BTreeMap<String, String>,
}

impl ReportTheme {
    /// Load combined palette from the report theme JSON and CAP shared design-system tokens JSON.
    pub fn load(theme_path: &Path, common_tokens_path: &Path) -> Result<Self, SnapshotError> {
        let theme_raw = std::fs::read_to_string(theme_path).map_err(|e| {
            SnapshotError(format!(
                "failed to read theme {}: {e}",
                theme_path.display()
            ))
        })?;
        let common_raw = std::fs::read_to_string(common_tokens_path).map_err(|e| {
            SnapshotError(format!(
                "failed to read common tokens {}: {e}",
                common_tokens_path.display()
            ))
        })?;
        Self::from_json(&theme_raw, &common_raw)
    }

    /// Construct from JSON strings.
    pub fn from_json(theme_raw: &str, common_raw: &str) -> Result<Self, SnapshotError> {
        let theme: Value = serde_json::from_str(theme_raw)
            .map_err(|e| SnapshotError(format!("invalid theme JSON: {e}")))?;
        let common: Value = serde_json::from_str(common_raw)
            .map_err(|e| SnapshotError(format!("invalid common tokens JSON: {e}")))?;
        let light = common
            .get("themes")
            .and_then(|v| v.get("light"))
            .and_then(Value::as_object)
            .ok_or_else(|| SnapshotError("missing light theme in common tokens".to_string()))?;
        let color = theme
            .get("color")
            .and_then(Value::as_object)
            .ok_or_else(|| SnapshotError("missing color object in theme".to_string()))?;
        let semantics = theme
            .get("semantics")
            .and_then(Value::as_object)
            .ok_or_else(|| SnapshotError("missing semantics object in theme".to_string()))?;

        let get = |m: &serde_json::Map<String, Value>, k: &str| {
            m.get(k).and_then(Value::as_str).unwrap_or("").to_string()
        };
        let mut status_text = BTreeMap::new();
        let mut status_fill = BTreeMap::new();
        let mut labels = BTreeMap::new();
        for role in ORDER {
            let shared_key = if *role == "not_started" {
                "planned"
            } else {
                role
            };
            if let Some(shared) = light.get(shared_key).and_then(Value::as_object) {
                status_text.insert((*role).to_string(), get(shared, "text"));
                status_fill.insert((*role).to_string(), get(shared, "background"));
            }
            labels.insert((*role).to_string(), get(semantics, role));
        }
        Ok(Self {
            muted: get(color, "muted"),
            surface_alt: get(color, "surface_alt"),
            line: get(color, "line"),
            ink: get(light, "text"),
            surface: get(light, "canvas"),
            status_text,
            status_fill,
            labels,
        })
    }

    fn status_color(&self, status: &str) -> &str {
        self.status_text
            .get(status)
            .map(String::as_str)
            .unwrap_or("#1C2B3C")
    }

    fn status_bg(&self, status: &str) -> &str {
        self.status_fill
            .get(status)
            .map(String::as_str)
            .unwrap_or("#F1F5F9")
    }

    fn label<'a>(&'a self, status: &'a str) -> &'a str {
        self.labels
            .get(status)
            .map(String::as_str)
            .unwrap_or(status)
    }
}

/// HTML/XML attribute-safe escaping (`&`, `<`, `>`, `"`, `'`).
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            other => out.push(other),
        }
    }
    out
}

fn chip(theme: &ReportTheme, status: &str) -> String {
    format!(
        "<span class=\"chip chip-{}\">{}</span>",
        escape_html(status),
        escape_html(theme.label(status))
    )
}

fn link(url: &str, label: &str) -> String {
    format!(
        "<a href=\"{}\">{}</a>",
        escape_html(url),
        escape_html(label)
    )
}

fn field<'a>(val: &'a Value, key: &str) -> &'a str {
    val.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Render the deterministic count-scaled accessible SVG status chart.
pub fn chart_svg(data: &Value, theme: &ReportTheme) -> String {
    let projects = data
        .get("projects")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let height = 125 + 110 * projects.len();
    let width = 1040usize;
    let sums = counts(data);
    let maximum = projects
        .iter()
        .map(|p| {
            p.get("work_items")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .max()
        .unwrap_or(1)
        .max(1);

    let breakdowns: Vec<String> = projects
        .iter()
        .map(|p| {
            let pid = field(p, "id");
            let total = p
                .get("work_items")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let parts: Vec<String> = ORDER
                .iter()
                .map(|s| {
                    let v = sums.get(pid).and_then(|m| m.get(*s)).copied().unwrap_or(0);
                    format!("{} {v}", theme.label(s))
                })
                .collect();
            format!("{}: {}; total {total}", field(p, "name"), parts.join(", "))
        })
        .collect();

    let mut svg = vec![
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" role=\"img\" aria-labelledby=\"status-chart-title status-chart-desc\">"
        ),
        "<title id=\"status-chart-title\">Portfolio work item counts by project</title>"
            .to_string(),
        format!(
            "<desc id=\"status-chart-desc\">Common count scale, one item is the same width in every project. {}</desc>",
            escape_html(&breakdowns.join("; "))
        ),
        format!(
            "<rect width=\"{width}\" height=\"{height}\" fill=\"{}\"/>",
            theme.surface
        ),
    ];

    for (j, status) in ORDER.iter().enumerate() {
        let x = 260 + j * 156;
        svg.push(format!(
            "<rect x=\"{x}\" y=\"25\" width=\"15\" height=\"15\" fill=\"{}\"/>",
            theme.status_color(status)
        ));
        svg.push(format!(
            "<text x=\"{}\" y=\"38\" font-size=\"17\" fill=\"{}\" font-family=\"DejaVu Sans\">{}</text>",
            x + 22,
            theme.ink,
            escape_html(theme.label(status))
        ));
    }

    let unit_width = 660.0 / (maximum as f64);
    for (i, p) in projects.iter().enumerate() {
        let pid = field(p, "id");
        let y = 88 + i * 110;
        let n = p
            .get("work_items")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let label = p
            .get("chart_label")
            .and_then(Value::as_str)
            .unwrap_or_else(|| field(p, "name"));
        let lines = chart_label_lines(label).unwrap_or_else(|| vec![label.to_string()]);
        for (k, line) in lines.iter().enumerate() {
            svg.push(format!(
                "<text x=\"12\" y=\"{}\" font-size=\"19\" fill=\"{}\" font-weight=\"bold\" font-family=\"DejaVu Sans\">{}</text>",
                y + 12 + k * 24,
                theme.ink,
                escape_html(line)
            ));
        }
        let mut xpos = 260.0_f64;
        for (j, status) in ORDER.iter().enumerate() {
            let value = sums
                .get(pid)
                .and_then(|m| m.get(*status))
                .copied()
                .unwrap_or(0);
            let w = unit_width * (value as f64);
            if value > 0 {
                svg.push(format!(
                    "<rect x=\"{xpos:.2}\" y=\"{}\" width=\"{w:.2}\" height=\"32\" fill=\"{}\"/>",
                    y - 7,
                    theme.status_color(status)
                ));
                if w >= 28.0 {
                    svg.push(format!(
                        "<text x=\"{:.2}\" y=\"{}\" text-anchor=\"middle\" font-size=\"16\" fill=\"#FFFFFF\" font-weight=\"bold\" font-family=\"DejaVu Sans\">{value}</text>",
                        xpos + w / 2.0,
                        y + 15
                    ));
                }
            }
            xpos += w;
            svg.push(format!(
                "<text x=\"{}\" y=\"{}\" font-size=\"19\" fill=\"{}\" font-family=\"DejaVu Sans\">{}: {value}</text>",
                260 + (j % 3) * 222,
                y + 52 + (j / 3) * 27,
                theme.ink,
                escape_html(theme.label(status))
            ));
        }
        svg.push(format!(
            "<text x=\"945\" y=\"{}\" font-size=\"16\" fill=\"{}\" font-family=\"DejaVu Sans\">{n} items</text>",
            y + 14,
            theme.muted
        ));
    }
    svg.push("</svg>".to_string());
    svg.join("\n")
}

fn item_state(item: &Value) -> String {
    format!(
        "{} \u{00b7} {} \u{00b7} {}",
        field(item, "status"),
        field(item, "stage"),
        field(item, "evidence_level")
    )
}

fn index_items(snapshot: &Value) -> BTreeMap<String, &Value> {
    let mut map = BTreeMap::new();
    if let Some(projects) = snapshot.get("projects").and_then(Value::as_array) {
        for p in projects {
            let pid = field(p, "id");
            if let Some(items) = p.get("work_items").and_then(Value::as_array) {
                for it in items {
                    let iid = field(it, "id");
                    map.insert(format!("{pid}/{iid}"), it);
                }
            }
        }
    }
    map
}

/// Compute status/stage/evidence transitions across two snapshots keyed by `project/item`.
pub fn differences(
    current: &Value,
    previous: Option<&Value>,
) -> Option<Vec<(String, String, String, String)>> {
    let prev_snap = previous?;
    let prev = index_items(prev_snap);
    let cur = index_items(current);
    let keys: BTreeSet<String> = prev.keys().chain(cur.keys()).cloned().collect();
    let mut out = Vec::new();
    for k in keys {
        match (prev.get(&k), cur.get(&k)) {
            (None, Some(c)) => out.push((
                k,
                "not in prior snapshot".to_string(),
                item_state(c),
                "added scope".to_string(),
            )),
            (Some(p), None) => out.push((
                k,
                item_state(p),
                "not in current snapshot".to_string(),
                "removed scope".to_string(),
            )),
            (Some(p), Some(c)) => {
                let changed: Vec<&str> = ["status", "stage", "evidence_level"]
                    .into_iter()
                    .filter(|f| field(c, f) != field(p, f))
                    .collect();
                if !changed.is_empty() {
                    out.push((
                        k,
                        item_state(p),
                        item_state(c),
                        format!("{} transition", changed.join(", ")),
                    ));
                }
            }
            (None, None) => {}
        }
    }
    Some(out)
}

/// Render a full accessible HTML portfolio report from a validated snapshot.
pub fn render_html(data: &Value, previous: Option<&Value>, theme: &ReportTheme) -> String {
    let count = counts(data);
    let r = data.get("report").unwrap_or(&Value::Null);
    let as_of_full = field(r, "as_of");
    let as_of_date = as_of_full.get(..10).unwrap_or(as_of_full);

    let mut totals: BTreeMap<&str, usize> = BTreeMap::new();
    let mut total = 0usize;
    for s in ORDER {
        let sum: usize = count
            .values()
            .map(|m| m.get(*s).copied().unwrap_or(0))
            .sum();
        totals.insert(s, sum);
        total += sum;
    }

    let styles = format!(
        "\n@page {{ size:Letter; margin:0.57in 0.59in; }}\n\
         *{{ box-sizing:border-box; }}\n\
         html{{background:{};color:{};}}\n\
         body{{font:10.4pt/1.46 DejaVu Sans,Arial,sans-serif;margin:0;}}\n\
         header{{background:{};border:1px solid {};border-radius:12px;padding:17px 20px;}}\n\
         .kpis{{display:flex;}}.kpi{{flex:1;min-width:0;padding:12px;border:1px solid {};border-radius:10px;}}\n\
         .chip{{display:inline-block;border-radius:999px;padding:3px 9px;font-size:9pt;font-weight:bold;}}\n\
         .chip-complete{{background:{};color:{};}}\n\
         .chip-in_flight{{background:{};color:{};}}\n\
         .chip-blocked{{background:{};color:{};}}\n\
         .chip-not_started{{background:{};color:{};}}\n\
         .chip-unknown{{background:{};color:{};}}\n\
         .panel{{border:1px solid {};border-radius:10px;padding:12px 14px;margin:10px 0;background:white;}}\n\
         .figure{{border:1px solid {};border-radius:10px;padding:12px;margin:10px 0;}}\n\
         table{{width:100%;border-collapse:collapse;font-size:9.4pt;}}\n\
         th,td{{text-align:left;vertical-align:top;padding:7px 8px;border-top:1px solid {};}}\n",
        theme.surface,
        theme.ink,
        theme.surface_alt,
        theme.line,
        theme.line,
        theme.status_bg("complete"),
        theme.status_color("complete"),
        theme.status_bg("in_flight"),
        theme.status_color("in_flight"),
        theme.status_bg("blocked"),
        theme.status_color("blocked"),
        theme.status_bg("not_started"),
        theme.status_color("not_started"),
        theme.status_bg("unknown"),
        theme.status_color("unknown"),
        theme.line,
        theme.line,
        theme.line,
    );

    let mut out = vec![
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">".to_string(),
        format!(
            "<title>{} - {}</title><style>{styles}</style></head><body>",
            escape_html(field(r, "title")),
            escape_html(as_of_date)
        ),
        "<header>".to_string(),
        "<div class=\"kicker\">Weekly engineering portfolio</div>".to_string(),
        format!("<h1>{}</h1>", escape_html(field(r, "title"))),
        format!("<p>{}</p>", escape_html(field(r, "verdict"))),
        format!(
            "<div class=\"meta\"><div><b>Repository:</b> {}</div><div><b>Window:</b> {} to {}</div><div><b>As of:</b> {}</div><div><b>Audience:</b> {}</div></div>",
            escape_html(field(r, "repository")),
            escape_html(field(r, "window_start")),
            escape_html(field(r, "window_end")),
            escape_html(as_of_full),
            escape_html(field(r, "audience")),
        ),
        format!(
            "<div class=\"evidence\"><b>Scope selection:</b> {}. Source-only evidence never implies live deployment.</div></header>",
            escape_html(field(r, "selection_rationale"))
        ),
        "<h2>Executive dashboard</h2><div class=\"kpis\">".to_string(),
    ];

    for s in ORDER {
        let v = totals.get(s).copied().unwrap_or(0);
        out.push(format!(
            "<div class=\"kpi\">{}<div class=\"value\">{v}</div><div class=\"label\">of {total} tracked work items</div></div>",
            chip(theme, s)
        ));
    }
    out.push("</div>".to_string());
    out.push(format!(
        "<div class=\"figure\"><b>Figure 1. Project delivery status</b>{}<p class=\"caption\">Raw item counts with explicit denominators; status is the stated stage, not an estimate of effort-weighted completion.</p></div>",
        chart_svg(data, theme)
    ));

    out.push("<h2>Weekly delta</h2>".to_string());
    match differences(data, previous) {
        None => out.push(
            "<p>No comparable prior snapshot is available. Changes from last week cannot be calculated.</p>"
                .to_string(),
        ),
        Some(rows) if rows.is_empty() => out.push(
            "<p>No status or qualification transitions across stable work-item IDs. New commits/reviews might still have changed evidence.</p>"
                .to_string(),
        ),
        Some(rows) => {
            out.push("<table><thead><tr><th>Work item</th><th>Previous</th><th>Current</th><th>Change</th></tr></thead><tbody>".to_string());
            for (k, old, new, why) in rows {
                out.push(format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    escape_html(&k),
                    escape_html(&old.replace('_', " ")),
                    escape_html(&new.replace('_', " ")),
                    escape_html(&why.replace('_', " ")),
                ));
            }
            out.push("</tbody></table>".to_string());
        }
    }

    out.push("<h2 class=\"projects-heading\">Major projects and milestones</h2>".to_string());
    if let Some(projects) = data.get("projects").and_then(Value::as_array) {
        for p in projects {
            let pid = field(p, "id");
            let items = p
                .get("work_items")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            out.push(format!(
                "<section class=\"panel\"><h3>{} \u{00b7} {} \u{00b7} {}</h3>",
                escape_html(field(p, "name")),
                escape_html(field(p, "milestone")),
                escape_html(field(p, "priority")),
            ));
            out.push(format!("<p>{}</p>", escape_html(field(p, "summary"))));
            let status_summary: Vec<String> = ORDER
                .iter()
                .map(|s| {
                    let v = count.get(pid).and_then(|m| m.get(*s)).copied().unwrap_or(0);
                    format!("{}: <b>{v}</b>", escape_html(theme.label(s)))
                })
                .collect();
            out.push(format!(
                "<p><b>Status:</b> {} \u{00b7} <b>{} total</b></p>",
                status_summary.join(", "),
                items.len()
            ));
            out.push("<table><thead><tr><th>Deliverable</th><th>Status / qualification</th><th>Verified evidence / next gate</th></tr></thead><tbody>".to_string());
            for it in items {
                let mut detail = format!(
                    "{} {}",
                    escape_html(field(it, "evidence")),
                    escape_html(field(it, "next_step"))
                );
                if field(it, "status") == "blocked" {
                    detail.push_str(&format!(
                        " <b>Blocker:</b> {}",
                        escape_html(field(it, "blocker"))
                    ));
                }
                detail.push_str(&format!(
                    " <b>Observed:</b> {} {}",
                    escape_html(field(it, "observed_at")),
                    link(field(it, "source_url"), "Source")
                ));
                let qualified = format!(
                    "{}<div class=\"caption\">Stage: {} | Evidence: {}</div>",
                    chip(theme, field(it, "status")),
                    escape_html(field(it, "stage")),
                    escape_html(&field(it, "evidence_level").replace('_', " "))
                );
                out.push(format!(
                    "<tr><td>{}</td><td>{qualified}</td><td>{detail}</td></tr>",
                    escape_html(field(it, "title"))
                ));
            }
            out.push("</tbody></table>".to_string());
            out.push(format!(
                "<p><b>Decision requested:</b> {}</p></section>",
                escape_html(field(p, "decision_needed"))
            ));
        }
    }

    if let Some(highlights) = data.get("highlights").and_then(Value::as_array)
        && !highlights.is_empty()
    {
        out.push("<h2>Evidence-backed highlights</h2><ul>".to_string());
        for h in highlights {
            out.push(format!(
                "<li><b>{}:</b> {} ({})</li>",
                escape_html(field(h, "title")),
                escape_html(field(h, "detail")),
                link(field(h, "source_url"), "source")
            ));
        }
        out.push("</ul>".to_string());
    }

    if let Some(decisions) = data.get("decisions").and_then(Value::as_array)
        && !decisions.is_empty()
    {
        out.push("<h2>Director decisions and next actions</h2><table><thead><tr><th>Question</th><th>Recommendation</th><th>Owner</th><th>Reference</th></tr></thead><tbody>".to_string());
        for d in decisions {
            out.push(format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape_html(field(d, "question")),
                escape_html(field(d, "recommended_action")),
                escape_html(field(d, "owner")),
                link(field(d, "source_url"), "source")
            ));
        }
        out.push("</tbody></table>".to_string());
    }

    out.push("<footer>Point-in-time evidence. Status colors describe delivery, not access/trust. Charts count explicitly enumerated work items; no live qualification, formal reviewer approval or throughput improvement is inferred from source preparation. Figures and security-sensitive diagrams require manual rendered QA before sending.</footer></body></html>".to_string());
    out.join("\n")
}
