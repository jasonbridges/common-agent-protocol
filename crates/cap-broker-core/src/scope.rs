//! Scope ownership parsing, fnmatch glob matching, PR/issue validation, and record codecs.
//!
//! Pure linear-time port of `scope()`, `matches()`, `exceptions()`, `validate_pr()`,
//! `_validate_issue_body()`, `_encode_record()`, and `_decode_record()` from
//! `scripts/agent-command-broker.py`.

use std::collections::BTreeSet;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value};

use crate::error::BrokerError;
use crate::schema::Request;

/// Required level-2 headings in every PR body.
pub const REQUIRED_PR_SECTIONS: &[&str] = &[
    "Issue",
    "Claim",
    "Changed paths",
    "Tests",
    "Rollback",
    "SSO impact",
    "Coordination",
];

/// Required level-2 headings in every implementation issue body.
pub const REQUIRED_ISSUE_SECTIONS: &[&str] = &[
    "Summary",
    "Acceptance criteria",
    "Scope ownership",
    "Validation",
    "Rollback",
    "SSO impact",
    "Coordination",
];

/// Extract backtick-quoted tokens, or comma-separated path/glob tokens when unquoted.
fn tokens(text: &str) -> BTreeSet<String> {
    let mut quoted = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'`')
            && let Some(rel_end) = text.get(i + 1..).and_then(|s| s.find('`'))
        {
            if let Some(inner) = text.get(i + 1..i + 1 + rel_end) {
                let trimmed = inner.trim();
                if !trimmed.is_empty() {
                    quoted.insert(trimmed.to_string());
                }
            }
            i = i + 1 + rel_end + 1;
            continue;
        }
        i += 1;
    }
    if !quoted.is_empty() {
        return quoted;
    }
    text.split(',')
        .filter_map(|part| {
            let trimmed = part.trim();
            if part.contains('/') || part.contains('*') || trimmed.starts_with('.') {
                let stripped = trimmed.trim_end_matches('.');
                if !stripped.is_empty() {
                    return Some(stripped.to_string());
                }
            }
            None
        })
        .collect()
}

fn leading_hash_count(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = trimmed.get(hashes..)?;
    if after.starts_with(|c: char| c.is_whitespace()) {
        Some((hashes, after.trim_start()))
    } else {
        None
    }
}

fn is_word_boundary_start(s: &str, keyword: &str) -> bool {
    if s.len() < keyword.len() {
        return false;
    }
    let Some(head) = s.get(..keyword.len()) else {
        return false;
    };
    if !head.eq_ignore_ascii_case(keyword) {
        return false;
    }
    match s.get(keyword.len()..).and_then(|t| t.chars().next()) {
        None => true,
        Some(c) => !c.is_alphanumeric() && c != '_',
    }
}

fn scope_heading_kind(line: &str) -> Option<&'static str> {
    let (hashes, rest) = leading_hash_count(line)?;
    if hashes < 2 {
        return None;
    }
    if is_word_boundary_start(rest, "exclusive") {
        Some("exclusive")
    } else if is_word_boundary_start(rest, "shared") {
        Some("shared")
    } else {
        None
    }
}

fn parse_label(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    let mut chars = trimmed.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut colon_pos = None;
    for (count, (idx, ch)) in chars.enumerate() {
        if ch == ':' {
            colon_pos = Some(idx);
            break;
        }
        if count >= 40 || (!ch.is_ascii_alphabetic() && ch != ' ') {
            return None;
        }
    }
    let colon = colon_pos?;
    let label = trimmed.get(..colon)?;
    let rest = trimmed.get(colon + 1..)?.trim_start();
    Some((label, rest))
}

fn parse_bullet(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if let Some(first) = trimmed.chars().next()
        && matches!(first, '-' | '*' | '\u{2022}' | '\u{00b7}')
    {
        let after = trimmed.get(first.len_utf8()..)?;
        if after.starts_with(|c: char| c.is_whitespace()) {
            let item = after.trim();
            return (!item.is_empty()).then_some(item);
        }
        return None;
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && let Some(after_digits) = trimmed.get(digits..)
        && let Some(delim) = after_digits.as_bytes().first()
        && matches!(delim, b'.' | b')')
        && let Some(after_delim) = after_digits.get(1..)
        && after_delim.starts_with(|c: char| c.is_whitespace())
    {
        let item = after_delim.trim();
        return (!item.is_empty()).then_some(item);
    }
    None
}

/// Parse `## Scope ownership` into `(exclusive, shared)` pattern sets.
pub fn parse_scope(body: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut exclusive = BTreeSet::new();
    let mut shared = BTreeSet::new();
    let Some((_, after_heading)) = body.split_once("## Scope ownership") else {
        return (exclusive, shared);
    };

    // End at the next level-2 section except `## Exclusive` / `## Shared`.
    let mut section_lines = Vec::new();
    for line in after_heading.lines() {
        if let Some((hashes, rest)) = leading_hash_count(line)
            && hashes == 2
            && !is_word_boundary_start(rest, "exclusive")
            && !is_word_boundary_start(rest, "shared")
        {
            break;
        }
        section_lines.push(line);
    }

    let mut active: Option<&'static str> = None;
    for line in section_lines {
        if let Some(kind) = scope_heading_kind(line) {
            active = Some(kind);
            continue;
        }
        if leading_hash_count(line).is_some() {
            active = None;
            continue;
        }
        if let Some((label, rest)) = parse_label(line) {
            let key = label.trim().to_ascii_lowercase();
            active = match key.as_str() {
                "exclusive" => Some("exclusive"),
                "shared" => Some("shared"),
                _ => None,
            };
            if let Some(target) = active {
                let target_set = if target == "exclusive" {
                    &mut exclusive
                } else {
                    &mut shared
                };
                target_set.extend(tokens(rest));
            }
            continue;
        }
        if let Some(target) = active
            && let Some(item) = parse_bullet(line)
        {
            let target_set = if target == "exclusive" {
                &mut exclusive
            } else {
                &mut shared
            };
            target_set.extend(tokens(item));
        }
    }

    (exclusive, shared)
}

/// Linear/iterative POSIX `fnmatch`-compatible glob matcher supporting `*`, `?`, and `[...]` classes.
fn fnmatch(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if let Some(&pc) = p.get(pi) {
            if pc == '*' {
                star_pi = Some(pi);
                star_ti = ti;
                pi += 1;
                continue;
            }
            if pc == '?' || (pc != '[' && pc == *t.get(ti).unwrap_or(&'\0')) {
                ti += 1;
                pi += 1;
                continue;
            }
            if pc == '['
                && let Some((matched, next_pi)) =
                    match_char_class(&p, pi, *t.get(ti).unwrap_or(&'\0'))
            {
                if matched {
                    ti += 1;
                    pi = next_pi;
                    continue;
                }
            } else if pc == '[' && pc == *t.get(ti).unwrap_or(&'\0') {
                ti += 1;
                pi += 1;
                continue;
            }
        }
        if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while p.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi == p.len()
}

fn match_char_class(pattern: &[char], start: usize, ch: char) -> Option<(bool, usize)> {
    let mut i = start + 1;
    let mut negate = false;
    if matches!(pattern.get(i), Some('!') | Some('^')) {
        negate = true;
        i += 1;
    }
    let mut matched = false;
    let first_idx = i;
    while let Some(&c) = pattern.get(i) {
        if c == ']' && i > first_idx {
            return Some((if negate { !matched } else { matched }, i + 1));
        }
        if pattern.get(i + 1) == Some(&'-')
            && let Some(&end) = pattern.get(i + 2)
            && end != ']'
        {
            if ch >= c && ch <= end {
                matched = true;
            }
            i += 3;
        } else {
            if ch == c {
                matched = true;
            }
            i += 1;
        }
    }
    None
}

/// Match a repository path against scope patterns (`fnmatch`, `/**` prefix, and trailing `/` dir).
pub fn matches_scope(path: &str, patterns: &BTreeSet<String>) -> bool {
    for p in patterns {
        let stripped = p.trim_end_matches('/');
        if fnmatch(path, stripped) {
            return true;
        }
        if let Some(prefix) = p.strip_suffix("/**") {
            let dir = format!("{}/", prefix.trim_end_matches('/'));
            if path.starts_with(&dir) {
                return true;
            }
        }
        if p.ends_with('/') && path.starts_with(p.as_str()) {
            return true;
        }
    }
    false
}

/// Extract issue numbers listed on `Coordination-Exception:` lines.
pub fn parse_exceptions(body: &str) -> BTreeSet<u64> {
    let mut out = BTreeSet::new();
    let needle = "coordination-exception:";
    for line in body.lines() {
        let trimmed = line.trim_start();
        let Some(head) = trimmed.get(..needle.len()) else {
            continue;
        };
        if !head.eq_ignore_ascii_case(needle) {
            continue;
        }
        let Some(rest) = trimmed.get(needle.len()..) else {
            continue;
        };
        let mut rest = rest;
        while let Some(pos) = rest.find('#') {
            let Some(after) = rest.get(pos + 1..) else {
                break;
            };
            let digits_len = after.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits_len > 0
                && let Some(num_str) = after.get(..digits_len)
                && let Ok(num) = num_str.parse::<u64>()
            {
                out.insert(num);
            }
            rest = after.get(digits_len..).unwrap_or("");
        }
    }
    out
}

fn has_level2_section(body: &str, heading: &str) -> bool {
    body.lines().any(|line| {
        if let Some((hashes, rest)) = leading_hash_count(line) {
            hashes == 2 && rest.trim_end().eq_ignore_ascii_case(heading)
        } else {
            false
        }
    })
}

fn closes_issue(body: &str, issue: u64) -> bool {
    let keywords = [
        "closes", "closed", "close", "fixes", "fixed", "fix", "resolves", "resolved", "resolve",
    ];
    let target = format!("#{issue}");
    let lower = body.to_ascii_lowercase();
    for kw in keywords {
        let mut search = lower.as_str();
        while let Some(pos) = search.find(kw) {
            let offset_before = lower.len() - search.len() + pos;
            let boundary_ok = if offset_before == 0 {
                true
            } else {
                lower
                    .get(..offset_before)
                    .and_then(|s| s.chars().next_back())
                    .is_none_or(|c| !c.is_alphanumeric() && c != '_')
            };
            let after = search.get(pos + kw.len()..).unwrap_or("");
            if boundary_ok && after.starts_with(|c: char| c.is_whitespace()) {
                let ws_trimmed = after.trim_start();
                if let Some(after_target) = ws_trimmed.strip_prefix(&target)
                    && after_target
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_alphanumeric() && c != '_')
                {
                    return true;
                }
            }
            search = after;
        }
    }
    false
}

/// Validate required PR body sections, closing reference, and canonical branch name.
pub fn validate_pr_body(issue: u64, branch: &str, body: &str) -> Result<(), BrokerError> {
    let missing: Vec<&str> = REQUIRED_PR_SECTIONS
        .iter()
        .copied()
        .filter(|h| !has_level2_section(body, h))
        .collect();
    if !missing.is_empty() {
        return Err(BrokerError::msg(format!(
            "PR body missing sections: {}",
            missing.join(", ")
        )));
    }
    if !closes_issue(body, issue) {
        return Err(BrokerError::Invalid(
            "PR body does not close canonical issue",
        ));
    }
    if !body.contains(branch) {
        return Err(BrokerError::Invalid(
            "PR body does not name canonical branch",
        ));
    }
    Ok(())
}

/// Validate a parsed v1 `Request` PR body against its canonical issue and `work/issue-{N}` branch.
pub fn validate_pr(req: &Request) -> Result<(), BrokerError> {
    let branch = format!("work/issue-{}", req.issue);
    validate_pr_body(req.issue, &branch, &req.pr_body)
}

/// Validate required sections and non-empty `## Scope ownership` on an implementation issue body.
pub fn validate_issue_body(body: &str) -> Result<(), BrokerError> {
    let missing: Vec<&str> = REQUIRED_ISSUE_SECTIONS
        .iter()
        .copied()
        .filter(|h| !has_level2_section(body, h))
        .collect();
    if !missing.is_empty() {
        return Err(BrokerError::msg(format!(
            "Implementation issue body missing sections: {}",
            missing.join(", ")
        )));
    }
    let (exclusive, shared) = parse_scope(body);
    if exclusive.is_empty() && shared.is_empty() {
        return Err(BrokerError::Invalid(
            "Implementation issue body lacks usable ## Scope ownership",
        ));
    }
    Ok(())
}

fn canonical_json_string(value: &Value) -> Result<String, BrokerError> {
    let mut out = Vec::new();
    write_canonical(value, &mut out)?;
    String::from_utf8(out).map_err(|_| BrokerError::Invalid("non-UTF-8 record JSON"))
}

fn write_canonical(value: &Value, out: &mut Vec<u8>) -> Result<(), BrokerError> {
    match value {
        Value::Object(map) => {
            out.push(b'{');
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for (idx, k) in keys.iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                let encoded_key =
                    serde_json::to_vec(k).map_err(|e| BrokerError::msg(e.to_string()))?;
                out.extend_from_slice(&encoded_key);
                out.push(b':');
                if let Some(v) = map.get(*k) {
                    write_canonical(v, out)?;
                }
            }
            out.push(b'}');
            Ok(())
        }
        Value::Array(items) => {
            out.push(b'[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                write_canonical(item, out)?;
            }
            out.push(b']');
            Ok(())
        }
        other => {
            let encoded = serde_json::to_vec(other).map_err(|e| BrokerError::msg(e.to_string()))?;
            out.extend_from_slice(&encoded);
            Ok(())
        }
    }
}

/// Encode a canonical sorted-key JSON provenance record wrapped in `prefix`/`suffix`.
pub fn encode_record(
    prefix: &str,
    suffix: &str,
    payload: &Map<String, Value>,
) -> Result<String, BrokerError> {
    let canonical = canonical_json_string(&Value::Object(payload.clone()))?;
    let encoded = URL_SAFE_NO_PAD.encode(canonical.as_bytes());
    Ok(format!("{prefix}{encoded}{suffix}"))
}

/// Extract and decode the first `prefix ... suffix` base64url JSON object record from `body`.
pub fn decode_record(
    body: &str,
    prefix: &str,
    suffix: &str,
) -> Result<Option<Map<String, Value>>, BrokerError> {
    let Some(start) = body.find(prefix) else {
        return Ok(None);
    };
    let after_prefix = start + prefix.len();
    let Some(rest) = body.get(after_prefix..) else {
        return Err(BrokerError::Invalid("Malformed broker provenance record"));
    };
    let Some(rel_end) = rest.find(suffix) else {
        return Err(BrokerError::Invalid("Malformed broker provenance record"));
    };
    let encoded = rest
        .get(..rel_end)
        .ok_or(BrokerError::Invalid("Malformed broker provenance record"))?;
    if encoded.is_empty()
        || !encoded
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(BrokerError::Invalid("Malformed broker provenance encoding"));
    }
    let decoded_bytes = URL_SAFE_NO_PAD
        .decode(encoded.as_bytes())
        .map_err(|_| BrokerError::Invalid("Malformed broker provenance payload"))?;
    let value: Value = serde_json::from_slice(&decoded_bytes)
        .map_err(|_| BrokerError::Invalid("Malformed broker provenance payload"))?;
    match value {
        Value::Object(map) => Ok(Some(map)),
        _ => Err(BrokerError::Invalid("Malformed broker provenance payload")),
    }
}
