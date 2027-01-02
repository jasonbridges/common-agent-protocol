//! Strict offline engineering portfolio snapshot validator.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use thiserror::Error;
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration, OffsetDateTime};

pub const STATUSES: &[&str] = &["complete", "in_flight", "blocked", "not_started", "unknown"];
pub const STAGES: &[&str] = &["design", "source", "live"];
pub const LEVELS: &[&str] = &[
    "accepted",
    "merged",
    "source_only",
    "live_qualified",
    "unverified",
];
pub const CHART_LABEL_COLUMNS: usize = 17;
pub const MAX_STRING: usize = 1200;

/// One or more snapshot validation gate failures.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{0}")]
pub struct SnapshotError(pub String);

/// Match `^[a-z][a-z0-9-]{1,60}$`.
pub fn is_valid_slug(s: &str) -> bool {
    let bytes = s.as_bytes();
    if !(2..=61).contains(&bytes.len()) {
        return false;
    }
    let Some(&first) = bytes.first() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    bytes
        .iter()
        .skip(1)
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// Wrap a chart label at `CHART_LABEL_COLUMNS` without breaking words or hyphens; max 2 lines.
pub fn chart_label_lines(label: &str) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in label.split_whitespace() {
        if word.chars().count() > CHART_LABEL_COLUMNS {
            return None;
        }
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= CHART_LABEL_COLUMNS {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(current);
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > 2
        || lines
            .iter()
            .any(|l| l.chars().count() > CHART_LABEL_COLUMNS)
    {
        return None;
    }
    Some(lines)
}

fn parse_aware_ts(
    value: Option<&Value>,
    path: &str,
    errors: &mut Vec<String>,
) -> Option<OffsetDateTime> {
    let Some(s) = value.and_then(Value::as_str) else {
        errors.push(format!("{path}: expected timezone-aware ISO timestamp"));
        return None;
    };
    let normalized = s.replace(' ', "T");
    let has_tz = normalized.ends_with('Z')
        || normalized.ends_with('z')
        || normalized
            .rsplit_once('T')
            .is_some_and(|(_, t)| t.contains('+') || t.contains('-'));
    if !has_tz {
        errors.push(format!("{path}: missing timezone offset"));
        return None;
    }
    match OffsetDateTime::parse(&normalized, &Rfc3339) {
        Ok(dt) => Some(dt),
        Err(_) => {
            errors.push(format!("{path}: invalid ISO timestamp"));
            None
        }
    }
}

fn parse_iso_date(value: Option<&Value>) -> Option<Date> {
    let s = value.and_then(Value::as_str)?;
    if s.len() != 10 {
        return None;
    }
    let fmt = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]").ok()?;
    Date::parse(s, &fmt).ok()
}

fn check_text(obj: &Map<String, Value>, key: &str, path: &str, errors: &mut Vec<String>) -> String {
    match obj.get(key).and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => {
            if s.chars().count() > MAX_STRING {
                errors.push(format!("{path}.{key}: longer than {MAX_STRING} characters"));
            }
            s.to_string()
        }
        _ => {
            errors.push(format!("{path}.{key}: required nonempty string"));
            String::new()
        }
    }
}

fn check_url(value: Option<&Value>, path: &str, errors: &mut Vec<String>, fixture: bool) {
    let Some(s) = value.and_then(Value::as_str) else {
        errors.push(format!("{path}: URL missing"));
        return;
    };
    let Some(after_scheme) = s.strip_prefix("https://") else {
        errors.push(format!("{path}: expected a secret-free HTTPS source URL"));
        return;
    };
    let (before_frag, fragment) = match after_scheme.split_once('#') {
        Some((a, b)) => (a, b),
        None => (after_scheme, ""),
    };
    let (authority_and_path, query) = match before_frag.split_once('?') {
        Some((a, b)) => (a, b),
        None => (before_frag, ""),
    };
    let authority = authority_and_path
        .split_once('/')
        .map_or(authority_and_path, |(h, _)| h);
    if authority.is_empty()
        || authority.contains('@')
        || !query.is_empty()
        || fragment.starts_with("access_token")
    {
        errors.push(format!("{path}: expected a secret-free HTTPS source URL"));
        return;
    }
    let hostname = authority
        .split_once(':')
        .map_or(authority, |(h, _)| h)
        .to_ascii_lowercase();
    let allowed = matches!(
        hostname.as_str(),
        "github.com" | "api.github.com" | "docs.github.com"
    ) || (fixture && hostname == "example.invalid");
    if !allowed {
        errors.push(format!("{path}: unsupported evidence host {hostname}"));
    }
    let qf = format!("{query}{fragment}").to_ascii_lowercase();
    if ["token", "signature", "auth=", "key="]
        .iter()
        .any(|term| qf.contains(term))
    {
        errors.push(format!("{path}: query/fragment may contain a secret"));
    }
}

fn check_percentage_consistency(num: f64, den: f64, val: f64, val_str: &str) -> bool {
    let frac_digits = match val_str.split_once('.') {
        Some((_, frac)) => frac.len(),
        None => 0,
    };
    if frac_digits > 6 {
        return false;
    }
    let scale = 10_f64.powi(i32::try_from(frac_digits).unwrap_or(0));
    let expected = ((num * 100.0 / den) * scale + 0.5).floor() / scale;
    let rounded_val = (val * scale + 0.5).floor() / scale;
    (expected - rounded_val).abs() < 1e-9
}

/// Validate a parsed JSON snapshot, returning non-fatal warnings or all errors joined by `\n`.
pub fn validate_snapshot(data: &Value) -> Result<Vec<String>, SnapshotError> {
    let Some(root) = data.as_object() else {
        return Err(SnapshotError("root: expected JSON object".to_string()));
    };
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if root.get("schema_version").and_then(Value::as_str) != Some("1") {
        errors.push("schema_version: expected '1'".to_string());
    }
    let fixture = root.get("mode").and_then(Value::as_str) == Some("fixture");
    let Some(report) = root.get("report").and_then(Value::as_object) else {
        return Err(SnapshotError("report: required object".to_string()));
    };
    for field in [
        "title",
        "repository",
        "audience",
        "verdict",
        "selection_rationale",
    ] {
        check_text(report, field, "report", &mut errors);
    }
    let asof = parse_aware_ts(report.get("as_of"), "report.as_of", &mut errors);
    let start = parse_iso_date(report.get("window_start"));
    if start.is_none() {
        errors.push("report.window_start: expected YYYY-MM-DD".to_string());
    }
    let end = parse_iso_date(report.get("window_end"));
    if end.is_none() {
        errors.push("report.window_end: expected YYYY-MM-DD".to_string());
    }
    if let (Some(s), Some(e)) = (start, end)
        && (s > e || (e - s).whole_days() > 60)
    {
        errors.push("report.window: must be forward and bounded <= 60 days".to_string());
    }
    if let (Some(e), Some(a)) = (end, asof)
        && e > a.date()
    {
        errors.push("report.window_end: cannot exceed as_of date".to_string());
    }

    let projects: &[Value] = match root.get("projects").and_then(Value::as_array) {
        Some(arr) if (1..=6).contains(&arr.len()) => arr.as_slice(),
        _ => {
            errors.push("projects: require 1-6 major initiatives".to_string());
            &[]
        }
    };
    let mut seen_projects = BTreeSet::new();
    for (pi, p_val) in projects.iter().enumerate() {
        let p_path = format!("projects[{pi}]");
        let Some(project) = p_val.as_object() else {
            errors.push(format!("{p_path}: expected object"));
            continue;
        };
        let pid = check_text(project, "id", &p_path, &mut errors);
        if !is_valid_slug(&pid) {
            errors.push(format!("{p_path}.id: use lowercase stable slug"));
        }
        if !seen_projects.insert(pid.clone()) {
            errors.push(format!("{p_path}.id: duplicate project ID"));
        }
        for key in [
            "name",
            "milestone",
            "summary",
            "priority",
            "decision_needed",
        ] {
            check_text(project, key, &p_path, &mut errors);
        }
        let label = project
            .get("chart_label")
            .or_else(|| project.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if label.trim().is_empty() || chart_label_lines(label).is_none() {
            errors.push(format!(
                "{p_path}.chart_label: required concise chart label that fits two lines of {CHART_LABEL_COLUMNS} characters"
            ));
        }

        let items: &[Value] = match project.get("work_items").and_then(Value::as_array) {
            Some(arr) if !arr.is_empty() => arr.as_slice(),
            _ => {
                errors.push(format!("{p_path}.work_items: nonempty list required"));
                &[]
            }
        };
        if items.len() > 75 {
            errors.push(format!(
                "{p_path}.work_items: exceeds 75; split into more focused projects"
            ));
        }
        let mut local_ids = BTreeSet::new();
        for (wi, w_val) in items.iter().enumerate() {
            let ip = format!("{p_path}.work_items[{wi}]");
            let Some(item) = w_val.as_object() else {
                errors.push(format!("{ip}: expected object"));
                continue;
            };
            let iid = check_text(item, "id", &ip, &mut errors);
            if !is_valid_slug(&iid) {
                errors.push(format!("{ip}.id: use lowercase stable slug"));
            }
            if !local_ids.insert(iid) {
                errors.push(format!("{ip}.id: duplicate item ID within project"));
            }
            for key in ["title", "evidence", "next_step"] {
                check_text(item, key, &ip, &mut errors);
            }
            let status = item.get("status").and_then(Value::as_str).unwrap_or("");
            let stage = item.get("stage").and_then(Value::as_str).unwrap_or("");
            let level = item
                .get("evidence_level")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !STATUSES.contains(&status) {
                errors.push(format!("{ip}.status: unknown value"));
            }
            if !STAGES.contains(&stage) {
                errors.push(format!("{ip}.stage: unknown value"));
            }
            if !LEVELS.contains(&level) {
                errors.push(format!("{ip}.evidence_level: unknown value"));
            }
            if status == "complete" {
                let required = match stage {
                    "design" => Some("accepted"),
                    "source" => Some("merged"),
                    "live" => Some("live_qualified"),
                    _ => None,
                };
                if required != Some(level) {
                    errors.push(format!(
                        "{ip}: complete {stage} requires evidence_level={}; source-only cannot imply live qualification",
                        required.unwrap_or("None")
                    ));
                }
            }
            if status == "blocked" {
                check_text(item, "blocker", &ip, &mut errors);
            }
            check_url(
                item.get("source_url"),
                &format!("{ip}.source_url"),
                &mut errors,
                fixture,
            );
            let observed = parse_aware_ts(
                item.get("observed_at"),
                &format!("{ip}.observed_at"),
                &mut errors,
            );
            if let (Some(a), Some(o)) = (asof, observed) {
                if o > a + Duration::minutes(1) {
                    errors.push(format!(
                        "{ip}.observed_at: future observation relative to report"
                    ));
                }
                if (a - o).whole_days() > 14 {
                    warnings.push(format!(
                        "{ip}: evidence older than 14 days; mark stale/unknown if necessary"
                    ));
                }
            }
        }

        if let Some(deps) = project.get("dependencies").and_then(Value::as_array) {
            for (di, d_val) in deps.iter().enumerate() {
                let dp = format!("{p_path}.dependencies[{di}]");
                let Some(dep) = d_val.as_object() else {
                    errors.push(format!("{dp}: unknown from/to work-item ID"));
                    continue;
                };
                let from = dep.get("from").and_then(Value::as_str).unwrap_or("");
                let to = dep.get("to").and_then(Value::as_str).unwrap_or("");
                if !local_ids.contains(from) || !local_ids.contains(to) {
                    errors.push(format!("{dp}: unknown from/to work-item ID"));
                } else if from == to {
                    errors.push(format!("{dp}: self-dependency"));
                }
            }
        }

        if let Some(metrics) = project.get("metrics").and_then(Value::as_array) {
            for (mi, m_val) in metrics.iter().enumerate() {
                let mp = format!("{p_path}.metrics[{mi}]");
                let Some(metric) = m_val.as_object() else {
                    errors.push(format!("{mp}: expected object"));
                    continue;
                };
                for key in ["name", "unit"] {
                    check_text(metric, key, &mp, &mut errors);
                }
                let val_opt = metric.get("value");
                let value_f64 = val_opt
                    .filter(|v| !v.is_boolean())
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v > -1e12 && *v < 1e12);
                if value_f64.is_none() {
                    errors.push(format!("{mp}.value: numeric, bounded measurement required"));
                }
                let sample_ok = metric
                    .get("sample_size")
                    .filter(|v| !v.is_boolean())
                    .and_then(Value::as_i64)
                    .is_some_and(|n| n > 0);
                if !sample_ok {
                    errors.push(format!("{mp}.sample_size: positive integer required"));
                }
                check_url(
                    metric.get("source_url"),
                    &format!("{mp}.source_url"),
                    &mut errors,
                    fixture,
                );
                let observed = parse_aware_ts(
                    metric.get("observed_at"),
                    &format!("{mp}.observed_at"),
                    &mut errors,
                );
                if let (Some(a), Some(o)) = (asof, observed)
                    && o > a
                {
                    errors.push(format!("{mp}.observed_at: future measurement"));
                }
                let has_num = metric.contains_key("numerator");
                let has_den = metric.contains_key("denominator");
                if has_num != has_den {
                    errors.push(format!(
                        "{mp}: numerator and denominator must both be present"
                    ));
                }
                let is_pct = metric.get("unit").and_then(Value::as_str) == Some("%");
                if is_pct && !(has_num && has_den) {
                    errors.push(format!(
                        "{mp}: percentage requires numerator and denominator"
                    ));
                }
                let num = metric
                    .get("numerator")
                    .filter(|v| !v.is_boolean())
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0);
                let den = metric
                    .get("denominator")
                    .filter(|v| !v.is_boolean())
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v > 0.0);
                if has_num && num.is_none() {
                    errors.push(format!(
                        "{mp}.numerator: finite nonnegative number required"
                    ));
                }
                if has_den && den.is_none() {
                    errors.push(format!("{mp}.denominator: finite positive number required"));
                }
                if is_pct
                    && let (Some(n), Some(d), Some(v), Some(v_raw)) = (num, den, value_f64, val_opt)
                {
                    if n > d || !(0.0..=100.0).contains(&v) {
                        errors.push(format!("{mp}: percentage ratio/value out of bounds"));
                    } else if !check_percentage_consistency(n, d, v, &v_raw.to_string()) {
                        errors.push(format!(
                            "{mp}: percentage value inconsistent with numerator/denominator"
                        ));
                    }
                }
            }
        }

        if let Some(risks) = project.get("risks").and_then(Value::as_array) {
            for (ri, r_val) in risks.iter().enumerate() {
                let rp = format!("{p_path}.risks[{ri}]");
                let Some(risk) = r_val.as_object() else {
                    errors.push(format!("{rp}: expected object"));
                    continue;
                };
                for key in ["description", "mitigation"] {
                    check_text(risk, key, &rp, &mut errors);
                }
                check_url(
                    risk.get("source_url"),
                    &format!("{rp}.source_url"),
                    &mut errors,
                    fixture,
                );
            }
        }
    }

    for group in ["highlights", "decisions"] {
        let Some(entries_val) = root.get(group) else {
            continue;
        };
        let Some(entries) = entries_val.as_array() else {
            errors.push(format!("{group}: expected <= 6 entries"));
            continue;
        };
        if entries.len() > 6 {
            errors.push(format!("{group}: expected <= 6 entries"));
            continue;
        }
        for (i, obj_val) in entries.iter().enumerate() {
            let p = format!("{group}[{i}]");
            let Some(obj) = obj_val.as_object() else {
                errors.push(format!("{p}: expected object"));
                continue;
            };
            let keys: &[&str] = if group == "highlights" {
                &["title", "detail"]
            } else {
                &["question", "recommended_action", "owner"]
            };
            for key in keys {
                check_text(obj, key, &p, &mut errors);
            }
            check_url(
                obj.get("source_url"),
                &format!("{p}.source_url"),
                &mut errors,
                fixture,
            );
        }
    }

    if !errors.is_empty() {
        return Err(SnapshotError(errors.join("\n")));
    }
    Ok(warnings)
}

/// Count work items by status for each project ID.
pub fn counts(snapshot: &Value) -> BTreeMap<String, BTreeMap<String, usize>> {
    let mut out = BTreeMap::new();
    let Some(projects) = snapshot.get("projects").and_then(Value::as_array) else {
        return out;
    };
    for p in projects {
        let Some(po) = p.as_object() else {
            continue;
        };
        let Some(pid) = po.get("id").and_then(Value::as_str) else {
            continue;
        };
        let mut by_status = BTreeMap::new();
        for s in STATUSES {
            by_status.insert((*s).to_string(), 0usize);
        }
        if let Some(items) = po.get("work_items").and_then(Value::as_array) {
            for item in items {
                if let Some(st) = item.get("status").and_then(Value::as_str)
                    && let Some(slot) = by_status.get_mut(st)
                {
                    *slot += 1;
                }
            }
        }
        out.insert(pid.to_string(), by_status);
    }
    out
}
