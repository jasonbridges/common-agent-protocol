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

#[derive(Debug, Default, Clone, Copy)]
struct RawMetricTokens<'a> {
    value: Option<&'a str>,
    numerator: Option<&'a str>,
    denominator: Option<&'a str>,
}

struct JsonScanner<'a> {
    bytes: &'a [u8],
    src: &'a str,
    pos: usize,
}

impl<'a> JsonScanner<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            src,
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn consume_byte(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn read_string_slice(&mut self) -> Option<&'a str> {
        let start = self.pos;
        if !self.consume_byte(b'"') {
            return None;
        }
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            match b {
                b'\\' => {
                    if self.pos < self.bytes.len() {
                        self.pos += 1;
                    } else {
                        return None;
                    }
                }
                b'"' => return self.src.get(start..self.pos),
                _ => {}
            }
        }
        None
    }

    fn read_key(&mut self) -> Option<String> {
        let raw = self.read_string_slice()?;
        let inner = raw.get(1..raw.len().saturating_sub(1))?;
        if !inner.contains('\\') {
            Some(inner.to_string())
        } else {
            serde_json::from_str::<String>(raw).ok()
        }
    }

    fn read_number_token(&mut self) -> Option<&'a str> {
        let start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos > start {
            self.src.get(start..self.pos)
        } else {
            None
        }
    }

    fn skip_value(&mut self) -> Option<()> {
        self.skip_ws();
        let mut depth = 0usize;
        loop {
            self.skip_ws();
            let b = self.peek()?;
            match b {
                b'{' | b'[' => {
                    depth = depth.checked_add(1)?;
                    self.pos += 1;
                }
                b'}' | b']' => {
                    if depth == 0 {
                        return Some(());
                    }
                    depth -= 1;
                    self.pos += 1;
                }
                b'"' => {
                    self.read_string_slice()?;
                }
                b':' | b',' => {
                    self.pos += 1;
                }
                _ => {
                    while let Some(&c) = self.bytes.get(self.pos) {
                        if matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']' | b':') {
                            break;
                        }
                        self.pos += 1;
                    }
                }
            }
            if depth == 0 {
                return Some(());
            }
        }
    }

    fn extract_metrics(&mut self) -> BTreeMap<(usize, usize), RawMetricTokens<'a>> {
        let mut out = BTreeMap::new();
        self.skip_ws();
        if !self.consume_byte(b'{') {
            return out;
        }
        loop {
            self.skip_ws();
            if self.consume_byte(b'}') {
                break;
            }
            let Some(key) = self.read_key() else {
                break;
            };
            self.skip_ws();
            if !self.consume_byte(b':') {
                break;
            }
            if key == "projects" {
                out.clear();
                self.parse_projects(&mut out);
            } else if self.skip_value().is_none() {
                break;
            }
            self.skip_ws();
            if !self.consume_byte(b',') {
                let _ = self.consume_byte(b'}');
                break;
            }
        }
        out
    }

    fn parse_projects(&mut self, out: &mut BTreeMap<(usize, usize), RawMetricTokens<'a>>) {
        self.skip_ws();
        if !self.consume_byte(b'[') {
            let _ = self.skip_value();
            return;
        }
        let mut pi = 0usize;
        loop {
            self.skip_ws();
            if self.consume_byte(b']') {
                break;
            }
            self.parse_project(pi, out);
            pi += 1;
            self.skip_ws();
            if !self.consume_byte(b',') {
                let _ = self.consume_byte(b']');
                break;
            }
        }
    }

    fn parse_project(
        &mut self,
        pi: usize,
        out: &mut BTreeMap<(usize, usize), RawMetricTokens<'a>>,
    ) {
        self.skip_ws();
        if !self.consume_byte(b'{') {
            let _ = self.skip_value();
            return;
        }
        loop {
            self.skip_ws();
            if self.consume_byte(b'}') {
                break;
            }
            let Some(key) = self.read_key() else {
                break;
            };
            self.skip_ws();
            if !self.consume_byte(b':') {
                break;
            }
            if key == "metrics" {
                out.retain(|&(p, _), _| p != pi);
                self.parse_metrics(pi, out);
            } else if self.skip_value().is_none() {
                break;
            }
            self.skip_ws();
            if !self.consume_byte(b',') {
                let _ = self.consume_byte(b'}');
                break;
            }
        }
    }

    fn parse_metrics(
        &mut self,
        pi: usize,
        out: &mut BTreeMap<(usize, usize), RawMetricTokens<'a>>,
    ) {
        self.skip_ws();
        if !self.consume_byte(b'[') {
            let _ = self.skip_value();
            return;
        }
        let mut mi = 0usize;
        loop {
            self.skip_ws();
            if self.consume_byte(b']') {
                break;
            }
            self.parse_metric(pi, mi, out);
            mi += 1;
            self.skip_ws();
            if !self.consume_byte(b',') {
                let _ = self.consume_byte(b']');
                break;
            }
        }
    }

    fn parse_metric(
        &mut self,
        pi: usize,
        mi: usize,
        out: &mut BTreeMap<(usize, usize), RawMetricTokens<'a>>,
    ) {
        self.skip_ws();
        if !self.consume_byte(b'{') {
            let _ = self.skip_value();
            return;
        }
        let mut tokens = RawMetricTokens::default();
        let mut any = false;
        loop {
            self.skip_ws();
            if self.consume_byte(b'}') {
                break;
            }
            let Some(key) = self.read_key() else {
                break;
            };
            self.skip_ws();
            if !self.consume_byte(b':') {
                break;
            }
            self.skip_ws();
            match key.as_str() {
                "value" => {
                    if self.peek().is_some_and(|b| b == b'-' || b.is_ascii_digit()) {
                        tokens.value = self.read_number_token();
                        any = true;
                    } else {
                        tokens.value = None;
                        if self.skip_value().is_none() {
                            break;
                        }
                    }
                }
                "numerator" => {
                    if self.peek().is_some_and(|b| b == b'-' || b.is_ascii_digit()) {
                        tokens.numerator = self.read_number_token();
                        any = true;
                    } else {
                        tokens.numerator = None;
                        if self.skip_value().is_none() {
                            break;
                        }
                    }
                }
                "denominator" => {
                    if self.peek().is_some_and(|b| b == b'-' || b.is_ascii_digit()) {
                        tokens.denominator = self.read_number_token();
                        any = true;
                    } else {
                        tokens.denominator = None;
                        if self.skip_value().is_none() {
                            break;
                        }
                    }
                }
                _ => {
                    if self.skip_value().is_none() {
                        break;
                    }
                }
            }
            self.skip_ws();
            if !self.consume_byte(b',') {
                let _ = self.consume_byte(b'}');
                break;
            }
        }
        if any {
            out.insert((pi, mi), tokens);
        }
    }
}

fn extract_raw_metric_tokens(raw: &str) -> BTreeMap<(usize, usize), RawMetricTokens<'_>> {
    JsonScanner::new(raw).extract_metrics()
}

/// Nonnegative exact decimal represented as `digits * 10^exponent`.
/// Leading zeros are stripped from `digits` (`""` means zero); trailing zeros
/// are preserved so supplied decimal precision (`exponent.min(0)`) stays exact.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawDecimal {
    digits: String,
    exponent: i64,
}

impl RawDecimal {
    /// Parse a raw JSON number token using Python `SuppliedFloat.__str__` semantics:
    /// - If scientific notation is present and `1e-9 <= |v| < 1e15`, preserve the
    ///   exact supplied mantissa digits and exponent (matching `format(Decimal(text), "f")`).
    /// - If scientific notation is present outside that range, use the IEEE-754 float's
    ///   canonical shortest decimal string (matching `repr(float(text))`; `0.0` has
    ///   precision `-1` because `repr(0.0) == "0.0"`).
    /// - Otherwise preserve the exact supplied digits verbatim.
    fn parse_supplied_json(token: &str) -> Option<Self> {
        let trimmed = token.trim();
        let has_exp = trimmed.contains(['e', 'E']);
        if has_exp {
            let f = trimmed.parse::<f64>().ok()?;
            if !f.is_finite() {
                return None;
            }
            let abs = f.abs();
            if (1e-9..1e15).contains(&abs) {
                return Self::parse_plain_or_exp(trimmed);
            }
            if f == 0.0 {
                return Some(Self {
                    digits: String::new(),
                    exponent: -1,
                });
            }
            let mut dec = Self::parse_plain_or_exp(&f.to_string())?;
            dec.trim_trailing_zeros();
            return Some(dec);
        }
        Self::parse_plain_or_exp(trimmed)
    }

    fn parse_plain_or_exp(token: &str) -> Option<Self> {
        let unsigned = token.strip_prefix('-').unwrap_or(token);
        let (mantissa, raw_exp) = match unsigned.split_once(['e', 'E']) {
            Some((m, e)) => (m, e.parse::<i64>().ok()?),
            None => (unsigned, 0),
        };
        let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if int_part.is_empty() && frac_part.is_empty() {
            return None;
        }
        if !int_part.bytes().all(|b| b.is_ascii_digit())
            || !frac_part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let frac_len = i64::try_from(frac_part.len()).ok()?;
        let exponent = raw_exp.checked_sub(frac_len)?;
        let mut digits = String::with_capacity(int_part.len() + frac_part.len());
        digits.push_str(int_part);
        digits.push_str(frac_part);
        let trimmed_start = digits.trim_start_matches('0');
        let digits = trimmed_start.to_string();
        Some(Self { digits, exponent })
    }

    fn trim_trailing_zeros(&mut self) {
        let orig = self.digits.len();
        let trimmed = self.digits.trim_end_matches('0').len();
        if trimmed < orig {
            let removed = i64::try_from(orig - trimmed).unwrap_or(0);
            self.digits.truncate(trimmed);
            self.exponent = self.exponent.saturating_add(removed);
        }
    }

    fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    fn precision(&self) -> i64 {
        self.exponent.min(0)
    }

    /// Convert a validated percentage in `[0, 100]` with `precision >= -6` to `value * 10^dp`.
    fn scaled_u64(&self, dp: u32) -> Option<u64> {
        if self.is_zero() {
            return Some(0);
        }
        let mut out = self.digits.parse::<u64>().ok()?;
        let shift = self.exponent.checked_add(i64::from(dp))?;
        if shift >= 0 {
            let pow = u32::try_from(shift).ok()?;
            let factor = 10_u64.checked_pow(pow)?;
            out = out.checked_mul(factor)?;
        } else {
            return None;
        }
        Some(out)
    }
}

/// Arbitrary-precision unsigned integer in little-endian base `10^9` limbs.
/// Uses `u128` intermediates for carry-free decimal arithmetic with zero binary float drift.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BigUint {
    limbs: Vec<u32>,
}

const LIMB_BASE: u64 = 1_000_000_000;

impl BigUint {
    fn from_decimal_digits(digits: &str) -> Self {
        let bytes = digits.as_bytes();
        let mut limbs = Vec::with_capacity(bytes.len().div_ceil(9));
        let mut end = bytes.len();
        while end > 0 {
            let start = end.saturating_sub(9);
            let mut val = 0u32;
            if let Some(chunk) = bytes.get(start..end) {
                for &b in chunk {
                    val = val * 10 + u32::from(b.saturating_sub(b'0'));
                }
            }
            limbs.push(val);
            end = start;
        }
        let mut out = Self { limbs };
        out.normalize();
        out
    }

    fn normalize(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    fn mul_u64(&self, m: u64) -> Self {
        if m == 0 || self.limbs.is_empty() {
            return Self { limbs: Vec::new() };
        }
        let mut limbs = Vec::with_capacity(self.limbs.len() + 2);
        let mut carry = 0u128;
        let m128 = u128::from(m);
        let base128 = u128::from(LIMB_BASE);
        for &limb in &self.limbs {
            let prod = u128::from(limb) * m128 + carry;
            let rem = prod % base128;
            carry = prod / base128;
            limbs.push(u32::try_from(rem).unwrap_or(0));
        }
        while carry > 0 {
            let rem = carry % base128;
            carry /= base128;
            limbs.push(u32::try_from(rem).unwrap_or(0));
        }
        let mut out = Self { limbs };
        out.normalize();
        out
    }

    fn mul_pow10(&self, p: usize) -> Self {
        if self.limbs.is_empty() || p == 0 {
            return self.clone();
        }
        let whole_limbs = p / 9;
        let rem = p % 9;
        let scale = 10_u64.pow(u32::try_from(rem).unwrap_or(0));
        let scaled = self.mul_u64(scale);
        let mut limbs = vec![0u32; whole_limbs];
        limbs.extend(scaled.limbs);
        let mut out = Self { limbs };
        out.normalize();
        out
    }

    fn cmp_value(&self, other: &Self) -> std::cmp::Ordering {
        match self.limbs.len().cmp(&other.limbs.len()) {
            std::cmp::Ordering::Equal => {
                for (a, b) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
                    match a.cmp(b) {
                        std::cmp::Ordering::Equal => {}
                        ord => return ord,
                    }
                }
                std::cmp::Ordering::Equal
            }
            ord => ord,
        }
    }
}

enum PctCheck {
    Ok,
    PrecisionExceeded,
    Inconsistent,
}

fn check_percentage_exact(num_tok: &str, den_tok: &str, val_tok: &str) -> PctCheck {
    let (Some(mut num), Some(mut den), Some(val)) = (
        RawDecimal::parse_supplied_json(num_tok),
        RawDecimal::parse_supplied_json(den_tok),
        RawDecimal::parse_supplied_json(val_tok),
    ) else {
        return PctCheck::Inconsistent;
    };
    let precision = val.precision();
    if precision < -6 {
        return PctCheck::PrecisionExceeded;
    }
    let Ok(dp) = u32::try_from(-precision) else {
        return PctCheck::PrecisionExceeded;
    };
    let Some(k) = val.scaled_u64(dp) else {
        return PctCheck::Inconsistent;
    };
    if num.is_zero() {
        return if k == 0 {
            PctCheck::Ok
        } else {
            PctCheck::Inconsistent
        };
    }
    if den.is_zero() {
        return PctCheck::Inconsistent;
    }
    num.trim_trailing_zeros();
    den.trim_trailing_zeros();
    let Some(shift) = num
        .exponent
        .checked_add(2)
        .and_then(|s| s.checked_add(i64::from(dp)))
        .and_then(|s| s.checked_sub(den.exponent))
    else {
        return PctCheck::Inconsistent;
    };
    let num_len = i128::try_from(num.digits.len()).unwrap_or(0);
    let den_len = i128::try_from(den.digits.len()).unwrap_or(0);
    let mag = num_len + i128::from(shift) - den_len;
    if mag <= -2 {
        return if k == 0 {
            PctCheck::Ok
        } else {
            PctCheck::Inconsistent
        };
    }
    if mag >= 10 {
        return PctCheck::Inconsistent;
    }

    let n_big = BigUint::from_decimal_digits(&num.digits);
    let d_big = BigUint::from_decimal_digits(&den.digits);
    let (lhs_num, lhs_den) = if shift >= 0 {
        let Ok(p) = usize::try_from(shift) else {
            return PctCheck::Inconsistent;
        };
        (n_big.mul_pow10(p), d_big)
    } else {
        let Ok(p) = usize::try_from(-shift) else {
            return PctCheck::Inconsistent;
        };
        (n_big, d_big.mul_pow10(p))
    };

    // ROUND_HALF_UP(lhs_num / lhs_den) == k iff:
    //   (2*k - 1) * lhs_den <= 2 * lhs_num < (2*k + 1) * lhs_den
    // (lower bound is vacuous when k == 0 since lhs_num >= 0).
    let two_num = lhs_num.mul_u64(2);
    let upper = lhs_den.mul_u64(2 * k + 1);
    let lower_ok = if k == 0 {
        true
    } else {
        let lower = lhs_den.mul_u64(2 * k - 1);
        two_num.cmp_value(&lower) != std::cmp::Ordering::Less
    };
    let upper_ok = two_num.cmp_value(&upper) == std::cmp::Ordering::Less;
    if lower_ok && upper_ok {
        PctCheck::Ok
    } else {
        PctCheck::Inconsistent
    }
}

/// Validate a raw JSON snapshot string while preserving supplied numeric token precision
/// (matching Python's `SuppliedFloat` + `Decimal` `ROUND_HALF_UP` behavior).
pub fn validate_snapshot_str(raw: &str) -> Result<Vec<String>, SnapshotError> {
    let data: Value =
        serde_json::from_str(raw).map_err(|e| SnapshotError(format!("invalid JSON: {e}")))?;
    let raw_metrics = extract_raw_metric_tokens(raw);
    validate_snapshot_inner(&data, &raw_metrics)
}

/// Validate a parsed JSON snapshot, returning non-fatal warnings or all errors joined by `\n`.
pub fn validate_snapshot(data: &Value) -> Result<Vec<String>, SnapshotError> {
    validate_snapshot_inner(data, &BTreeMap::new())
}

fn validate_snapshot_inner(
    data: &Value,
    raw_metrics: &BTreeMap<(usize, usize), RawMetricTokens<'_>>,
) -> Result<Vec<String>, SnapshotError> {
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
                let num_opt = metric.get("numerator");
                let den_opt = metric.get("denominator");
                let num = num_opt
                    .filter(|v| !v.is_boolean())
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0);
                let den = den_opt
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
                    && let (Some(n), Some(d), Some(v), Some(n_val), Some(d_val), Some(v_val)) =
                        (num, den, value_f64, num_opt, den_opt, val_opt)
                {
                    if n > d || !(0.0..=100.0).contains(&v) {
                        errors.push(format!("{mp}: percentage ratio/value out of bounds"));
                    } else {
                        let raw_tok = raw_metrics.get(&(pi, mi));
                        let n_fallback = n_val.to_string();
                        let d_fallback = d_val.to_string();
                        let v_fallback = v_val.to_string();
                        let n_tok = raw_tok.and_then(|t| t.numerator).unwrap_or(&n_fallback);
                        let d_tok = raw_tok.and_then(|t| t.denominator).unwrap_or(&d_fallback);
                        let v_tok = raw_tok.and_then(|t| t.value).unwrap_or(&v_fallback);
                        match check_percentage_exact(n_tok, d_tok, v_tok) {
                            PctCheck::Ok => {}
                            PctCheck::PrecisionExceeded => {
                                errors.push(format!(
                                    "{mp}.value: percentage precision exceeds six decimal places"
                                ));
                            }
                            PctCheck::Inconsistent => {
                                errors.push(format!(
                                    "{mp}: percentage value inconsistent with numerator/denominator"
                                ));
                            }
                        }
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
