//! Manifest schema, path confinement, SHA-256 digests, globs, and full verification pipeline.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use time::Date;

use crate::markdown::{check_metadata_fields, markdown_anchors, markdown_targets};
use crate::svg::check_svg;
use crate::tokens::check_tokens;
use crate::{ValidationError, require};

pub const FIELDS: &[&str] = &["status", "qualification", "as of", "scope", "tracking"];

fn nonempty<'a>(value: Option<&'a Value>, label: &str) -> Result<&'a str, ValidationError> {
    let s = value
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ValidationError::msg(format!("{label}: nonempty string required")))?;
    Ok(s)
}

fn sequence<'a>(
    value: Option<&'a Value>,
    label: &str,
    required: bool,
) -> Result<&'a [Value], ValidationError> {
    let arr = value
        .and_then(Value::as_array)
        .ok_or_else(|| ValidationError::msg(format!("{label}: list required")))?;
    require(
        !required || !arr.is_empty(),
        format!("{label}: nonempty list required"),
    )?;
    Ok(arr)
}

fn mapping<'a>(
    value: Option<&'a Value>,
    label: &str,
) -> Result<&'a Map<String, Value>, ValidationError> {
    value
        .and_then(Value::as_object)
        .ok_or_else(|| ValidationError::msg(format!("{label}: object required")))
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Validate a canonical repository-relative POSIX path without escapes or control characters.
pub fn canonical_path(value: Option<&Value>) -> Result<String, ValidationError> {
    let s = nonempty(value, "path")?;
    require(
        !s.starts_with('/')
            && !s.contains('\\')
            && s.split('/').all(|p| !p.is_empty() && p != "." && p != ".."),
        format!("noncanonical repository-relative path: {s:?}"),
    )?;
    require(
        !s.bytes().any(|b| b < 32 || b == 127),
        format!("control character in path: {s:?}"),
    )?;
    Ok(s.to_string())
}

/// Resolve a canonical relative path under `root`, rejecting symlinks, escapes, and non-files.
pub fn local_file(root: &Path, value: Option<&Value>) -> Result<PathBuf, ValidationError> {
    let relative = canonical_path(value)?;
    let path = root.join(&relative);
    let resolved = std::fs::canonicalize(&path)
        .map_err(|e| ValidationError::msg(format!("missing path {relative}: {e}")))?;
    require(
        resolved.starts_with(root),
        format!("path escapes repository root: {relative}"),
    )?;
    require(
        path == resolved,
        format!("symlink or path alias is unsupported: {relative}"),
    )?;
    require(
        resolved.is_file(),
        format!("not a regular file: {relative}"),
    )?;
    Ok(resolved)
}

fn segment_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi = None;
    let mut star_ti = 0usize;
    while ti < t.len() {
        if let Some(&pc) = p.get(pi) {
            if pc == '*' {
                star_pi = Some(pi);
                star_ti = ti;
                pi += 1;
                continue;
            }
            if pc == '?' || pc == *t.get(ti).unwrap_or(&'\0') {
                pi += 1;
                ti += 1;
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

fn glob_matches(pattern_parts: &[&str], path_parts: &[&str]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi = None;
    let mut star_ti = 0usize;
    while ti < path_parts.len() {
        if let Some(&pp) = pattern_parts.get(pi) {
            if pp == "**" {
                star_pi = Some(pi);
                star_ti = ti;
                pi += 1;
                continue;
            }
            if segment_matches(pp, path_parts.get(ti).unwrap_or(&"")) {
                pi += 1;
                ti += 1;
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
    while pattern_parts.get(pi) == Some(&"**") {
        pi += 1;
    }
    pi == pattern_parts.len()
}

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), ValidationError> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| ValidationError::msg(format!("failed to read {}: {e}", dir.display())))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| ValidationError::msg(format!("failed to read dir entry: {e}")))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| ValidationError::msg(format!("failed to stat {}: {e}", path.display())))?;
        if file_type.is_dir() {
            walk_files(root, &path, out)?;
        } else if (file_type.is_file() || file_type.is_symlink())
            && let Ok(rel) = path.strip_prefix(root)
            && let Some(s) = rel.to_str()
        {
            out.push(s.replace('\\', "/"));
        }
    }
    Ok(())
}

/// Expand repository-relative glob patterns and reject empty matches or symlinks/escapes.
pub fn glob_files(
    root: &Path,
    patterns: Option<&Value>,
    label: &str,
) -> Result<BTreeSet<String>, ValidationError> {
    let mut all_files = Vec::new();
    walk_files(root, root, &mut all_files)?;
    let mut result = BTreeSet::new();
    for raw in sequence(patterns, label, false)? {
        let pattern = canonical_path(Some(raw))?;
        let pat_parts: Vec<&str> = pattern.split('/').collect();
        let mut matched = Vec::new();
        for file in &all_files {
            let file_parts: Vec<&str> = file.split('/').collect();
            if glob_matches(&pat_parts, &file_parts) {
                matched.push(file.clone());
            }
        }
        require(
            !matched.is_empty(),
            format!("{label}: pattern matches no files: {pattern}"),
        )?;
        for path in matched {
            let val = Value::String(path.clone());
            local_file(root, Some(&val))?;
            result.insert(path);
        }
    }
    Ok(result)
}

/// Streaming lowercase hex SHA-256 digest of a file.
pub fn digest(path: &Path) -> Result<String, ValidationError> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| ValidationError::msg(format!("failed to open {}: {e}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| ValidationError::msg(format!("failed to read {}: {e}", path.display())))?;
        if n == 0 {
            break;
        }
        if let Some(chunk) = buf.get(..n) {
            hasher.update(chunk);
        }
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Verify a `{path, sha256}` manifest entry against disk.
pub fn check_digest(
    root: &Path,
    item: &Map<String, Value>,
    label: &str,
) -> Result<(String, PathBuf), ValidationError> {
    let path_val = item.get("path");
    let path = canonical_path(path_val)?;
    let claimed = item
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|s| is_lower_hex(s, 64))
        .ok_or_else(|| ValidationError::msg(format!("{label}: invalid sha256: {path}")))?;
    let actual = local_file(root, path_val)?;
    require(
        digest(&actual)? == claimed,
        format!("{label}: stale sha256: {path}"),
    )?;
    Ok((path, actual))
}

/// Validate an exact `YYYY-MM-DD` ISO calendar date.
pub fn check_date(value: Option<&Value>, label: &str) -> Result<(), ValidationError> {
    let s = nonempty(value, label)?;
    require(s.len() == 10, format!("{label}: ISO date required"))?;
    let fmt = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]")
        .map_err(|_| ValidationError::msg("internal date format error"))?;
    Date::parse(s, &fmt)
        .map_err(|_| ValidationError::msg(format!("{label}: invalid date {s:?}")))?;
    Ok(())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'%')
            && let Some(hex_bytes) = bytes.get(i + 1..i + 3)
            && let Ok(hex_str) = std::str::from_utf8(hex_bytes)
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        if let Some(&b) = bytes.get(i) {
            out.push(b);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn split_scheme(target: &str) -> (Option<&str>, &str) {
    if let Some(colon) = target.find(':') {
        let candidate = target.get(..colon).unwrap_or("");
        let rest = target.get(colon + 1..).unwrap_or("");
        if !candidate.is_empty()
            && candidate
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic())
            && candidate
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return (Some(candidate), rest);
        }
    }
    (None, target)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolve a relative local link target; external allowlisted schemes return `Ok(None)`.
pub fn reference_target(
    root: &Path,
    owner: &str,
    target: &str,
) -> Result<Option<String>, ValidationError> {
    let (scheme_opt, _) = split_scheme(target);
    if let Some(scheme) = scheme_opt {
        let lower = scheme.to_ascii_lowercase();
        require(
            matches!(lower.as_str(), "https" | "http" | "mailto" | "tel"),
            format!("{owner}: unsupported link scheme {scheme}"),
        )?;
        return Ok(None);
    }
    require(
        !target.starts_with("//"),
        format!("{owner}: protocol-relative link is unsupported"),
    )?;
    let (before_frag, frag_raw) = match target.split_once('#') {
        Some((p, f)) => (p, f),
        None => (target, ""),
    };
    require(
        !before_frag.contains('?'),
        format!("{owner}: local query strings are unsupported"),
    )?;
    let part = percent_decode(before_frag);
    require(
        !part.starts_with('/') && !part.contains('\\') && !part.bytes().any(|b| b < 32),
        format!("{owner}: invalid relative link {target:?}"),
    )?;
    let base = root.join(owner);
    let candidate = if part.is_empty() {
        base
    } else {
        base.parent().unwrap_or(root).join(&part)
    };
    let lexical = normalize_lexical(&candidate);
    let path = std::fs::canonicalize(&lexical)
        .map_err(|_| ValidationError::msg(format!("{owner}: broken local link: {target}")))?;
    require(
        path.starts_with(root),
        format!("{owner}: link escapes repository: {target}"),
    )?;
    let frag = percent_decode(frag_raw);
    if !frag.is_empty()
        && path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
    {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| ValidationError::msg(format!("{owner}: failed to read {target}: {e}")))?;
        if let Some(after_l) = frag.strip_prefix('L')
            && let Some((a, b)) = match after_l.split_once("-L") {
                Some((x, y)) => Some((x, y)),
                None => Some((after_l, after_l)),
            }
            && !a.is_empty()
            && !b.is_empty()
            && a.bytes().all(|c| c.is_ascii_digit())
            && b.bytes().all(|c| c.is_ascii_digit())
        {
            let first = a.parse::<usize>().unwrap_or(0);
            let last = b.parse::<usize>().unwrap_or(0);
            let total = text.lines().count();
            require(
                first >= 1 && first <= last && last <= total,
                format!("{owner}: invalid line anchor: {target}"),
            )?;
        } else {
            let anchors = markdown_anchors(&text);
            require(
                anchors.contains(&frag),
                format!("{owner}: missing heading anchor: {target}"),
            )?;
        }
    }
    let rel = path
        .strip_prefix(root)
        .map_err(|_| ValidationError::msg(format!("{owner}: link escapes repository: {target}")))?;
    Ok(Some(rel.to_string_lossy().replace('\\', "/")))
}

/// Validate all documents in manifest scope (links, anchors, indexes, metadata).
pub fn check_documents(
    root: &Path,
    manifest: &Map<String, Value>,
) -> Result<usize, ValidationError> {
    let docs = glob_files(root, manifest.get("document_globs"), "document_globs")?;
    let metadata = glob_files(root, manifest.get("metadata_globs"), "metadata_globs")?;
    let indexed = glob_files(root, manifest.get("index_globs"), "index_globs")?;
    require(
        metadata.is_subset(&docs) && indexed.is_subset(&docs),
        "metadata/index scope outside document scope",
    )?;
    let mut indexes = BTreeSet::new();
    for p in sequence(manifest.get("indexes"), "indexes", false)? {
        indexes.insert(canonical_path(Some(p))?);
    }
    require(
        indexes.is_subset(&docs),
        "index path outside document scope",
    )?;
    require(
        indexed.is_empty() || !indexes.is_empty(),
        "indexed docs require at least one index",
    )?;
    let mut index_targets = BTreeSet::new();
    for path in &docs {
        let lower = path.to_ascii_lowercase();
        require(
            lower.ends_with(".md") || lower.ends_with(".markdown"),
            format!("document must be Markdown: {path}"),
        )?;
        let content =
            std::fs::read_to_string(local_file(root, Some(&Value::String(path.clone())))?)
                .map_err(|e| ValidationError::msg(format!("{path}: read failed: {e}")))?;
        let (checked, used) = markdown_targets(&content)?;
        for target in checked {
            reference_target(root, path, &target)?;
        }
        if indexes.contains(path) {
            for target in used {
                if let Some(resolved) = reference_target(root, path, &target)? {
                    index_targets.insert(resolved);
                }
            }
        }
        if metadata.contains(path) {
            check_metadata_fields(&content, FIELDS, path)?;
        }
    }
    let missing: Vec<String> = indexed
        .difference(&indexes)
        .filter(|p| !index_targets.contains(*p))
        .cloned()
        .collect();
    require(
        missing.is_empty(),
        format!("documents not linked from configured index: {missing:?}"),
    )?;
    Ok(docs.len())
}

fn is_exact_version(version: &str) -> bool {
    if is_lower_hex(version, version.len()) && (40..=64).contains(&version.len()) {
        return true;
    }
    let trimmed = version.strip_prefix('v').unwrap_or(version);
    let main = trimmed.split(['-', '+']).next().unwrap_or("");
    let nums: Vec<&str> = main.split('.').collect();
    nums.len() >= 2
        && nums
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn files_bytes_equal(left: &Path, right: &Path) -> Result<bool, ValidationError> {
    let mut lf = std::fs::File::open(left)
        .map_err(|e| ValidationError::msg(format!("failed to open {}: {e}", left.display())))?;
    let mut rf = std::fs::File::open(right)
        .map_err(|e| ValidationError::msg(format!("failed to open {}: {e}", right.display())))?;
    let mut lb = vec![0u8; 65_536];
    let mut rb = vec![0u8; 65_536];
    loop {
        let ln = lf
            .read(&mut lb)
            .map_err(|e| ValidationError::msg(e.to_string()))?;
        let rn = rf
            .read(&mut rb)
            .map_err(|e| ValidationError::msg(e.to_string()))?;
        if ln != rn || lb.get(..ln) != rb.get(..rn) {
            return Ok(false);
        }
        if ln == 0 {
            return Ok(true);
        }
    }
}

/// Validate all figure records, source/output SHA-256 digests, SVG safety, replay bytes, and QA.
pub fn check_figures(
    root: &Path,
    manifest: &Map<String, Value>,
    replay: Option<&Path>,
    manual_required: bool,
) -> Result<usize, ValidationError> {
    let scope = glob_files(root, manifest.get("figure_globs"), "figure_globs")?;
    let mut ids = BTreeSet::new();
    let mut sources_seen = BTreeSet::new();
    let mut outputs_seen = BTreeSet::new();
    let figures = sequence(manifest.get("figures"), "figures", false)?;

    for obj in figures {
        let item = mapping(Some(obj), "figure")?;
        let ident = nonempty(item.get("id"), "figure.id")?;
        require(
            ids.insert(ident.to_string()),
            format!("duplicate figure id: {ident}"),
        )?;
        for field in [
            "model",
            "level",
            "question",
            "description",
            "legend",
            "authority",
            "qualification",
        ] {
            nonempty(item.get(field), &format!("{ident}.{field}"))?;
        }
        require(
            item.get("question")
                .and_then(Value::as_str)
                .is_some_and(|q| q.trim().ends_with('?')),
            format!("{ident}: reader question required"),
        )?;
        check_date(item.get("as_of"), &format!("{ident}.as_of"))?;
        for r in sequence(item.get("references"), &format!("{ident}.references"), true)? {
            reference_target(root, "manifest-reference", nonempty(Some(r), "reference")?)?;
        }
        let mut entry_sources = BTreeSet::new();
        for source in sequence(item.get("sources"), &format!("{ident}.sources"), true)? {
            let sm = mapping(Some(source), "source")?;
            let (p, _) = check_digest(root, sm, ident)?;
            require(
                entry_sources.insert(p.clone()),
                format!("{ident}: duplicate source {p}"),
            )?;
            let pl = p.to_ascii_lowercase();
            if pl.ends_with(".md") || pl.ends_with(".markdown") {
                nonempty(
                    sm.get("locator"),
                    &format!("{ident}: embedded source locator"),
                )?;
            }
        }
        sources_seen.extend(entry_sources.iter().cloned());

        let renderer = mapping(item.get("renderer"), &format!("{ident}.renderer"))?;
        for field in ["name", "version", "environment", "instructions"] {
            nonempty(renderer.get(field), &format!("{ident}.renderer.{field}"))?;
        }
        let version = nonempty(
            renderer.get("version"),
            &format!("{ident}.renderer.version"),
        )?;
        require(
            is_exact_version(version),
            format!("{ident}: renderer version must be exact"),
        )?;
        let environment = nonempty(
            renderer.get("environment"),
            &format!("{ident}.renderer.environment"),
        )?;
        if let Some(hex_part) = environment.strip_prefix("sha256:")
            && is_lower_hex(hex_part, 64)
        {
            // Content-addressed container/environment digest.
        } else {
            let env_path = canonical_path(Some(&Value::String(environment.to_string())))?;
            require(
                entry_sources.contains(&env_path),
                format!("{ident}: renderer lock must be a hashed source"),
            )?;
        }

        let mut formats = BTreeSet::new();
        for output in sequence(item.get("outputs"), &format!("{ident}.outputs"), true)? {
            let om = mapping(Some(output), "output")?;
            let (p, file) = check_digest(root, om, ident)?;
            require(
                outputs_seen.insert(p.clone()),
                format!("duplicate figure output: {p}"),
            )?;
            require(
                scope.contains(&p),
                format!("figure output outside configured scope: {p}"),
            )?;
            let fmt = om.get("format").and_then(Value::as_str).ok_or_else(|| {
                ValidationError::msg(format!("{ident}: invalid output format/path: {p}"))
            })?;
            let ext_ok = file
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case(fmt));
            require(
                matches!(fmt, "svg" | "stl" | "step" | "pdf" | "png") && ext_ok,
                format!("{ident}: invalid output format/path: {p}"),
            )?;
            formats.insert(fmt.to_string());
            if fmt == "svg" {
                check_svg(&file)?;
            }
            if let Some(replay_root) = replay {
                let regenerated = local_file(replay_root, Some(&Value::String(p.clone())))?;
                require(
                    regenerated != file,
                    format!("replay must be independent of checked-in output: {p}"),
                )?;
                require(
                    files_bytes_equal(&file, &regenerated)?,
                    format!("non-reproducible output: {p}"),
                )?;
            }
        }
        require(
            formats.contains("svg"),
            format!("{ident}: accessible SVG preview required"),
        )?;

        let qa = mapping(item.get("manual_qa"), &format!("{ident}.manual_qa"))?;
        let status = qa
            .get("status")
            .and_then(Value::as_str)
            .ok_or_else(|| ValidationError::msg(format!("{ident}: invalid manual QA status")))?;
        require(
            matches!(status, "pending" | "passed" | "failed"),
            format!("{ident}: invalid manual QA status"),
        )?;
        require(
            !manual_required || status == "passed",
            format!("{ident}: manual QA not passed"),
        )?;
        if status == "passed" {
            nonempty(qa.get("reviewer"), &format!("{ident}.manual_qa.reviewer"))?;
            check_date(qa.get("date"), &format!("{ident}.manual_qa.date"))?;
            let widths = sequence(
                qa.get("widths"),
                &format!("{ident}.manual_qa.widths"),
                false,
            )?;
            let has_full = widths.iter().any(|v| v.as_str() == Some("full"));
            let has_800 = widths.iter().any(|v| v.as_str() == Some("800px"));
            require(
                has_full && has_800,
                format!("{ident}: full and 800px visual QA required"),
            )?;
            nonempty(qa.get("notes"), &format!("{ident}.manual_qa.notes"))?;
        }
    }

    require(
        sources_seen.is_disjoint(&outputs_seen),
        "source and output paths must be distinct",
    )?;
    let covered: BTreeSet<String> = sources_seen.union(&outputs_seen).cloned().collect();
    let unmanifested: Vec<String> = scope.difference(&covered).cloned().collect();
    require(
        unmanifested.is_empty(),
        format!("unmanifested figure paths: {unmanifested:?}"),
    )?;
    Ok(figures.len())
}

/// Full offline documentation verification entry point.
pub fn verify(
    root: &Path,
    manifest_path: &Path,
    tokens_path: &Path,
    replay: Option<&Path>,
    manual_required: bool,
) -> Result<(usize, usize), ValidationError> {
    let root = std::fs::canonicalize(root)
        .map_err(|e| ValidationError::msg(format!("invalid repository root: {e}")))?;
    require(root.is_dir(), "repository root must be a directory")?;
    let resolved_manifest = std::fs::canonicalize(manifest_path)
        .map_err(|e| ValidationError::msg(format!("invalid manifest path: {e}")))?;
    require(
        resolved_manifest.starts_with(&root),
        "manifest must be inside repository root",
    )?;
    let manifest_text = std::fs::read_to_string(&resolved_manifest)
        .map_err(|e| ValidationError::msg(format!("failed to read manifest: {e}")))?;
    let manifest_val: Value = serde_json::from_str(&manifest_text)
        .map_err(|e| ValidationError::msg(format!("invalid manifest JSON: {e}")))?;
    let manifest = mapping(Some(&manifest_val), "manifest")?;
    require(
        manifest.get("schema").and_then(Value::as_str) == Some("cap-documentation/v1"),
        "unsupported documentation manifest schema",
    )?;
    let replay_canon = match replay {
        Some(r) => {
            let c = std::fs::canonicalize(r)
                .map_err(|e| ValidationError::msg(format!("invalid replay dir: {e}")))?;
            require(
                c.is_dir() && c != root,
                "replay directory must be independent of repository root",
            )?;
            Some(c)
        }
        None => None,
    };
    check_tokens(tokens_path)?;
    let docs = check_documents(&root, manifest)?;
    let figures = check_figures(&root, manifest, replay_canon.as_deref(), manual_required)?;
    require(
        docs > 0 || figures > 0,
        "empty documentation scope is not verification",
    )?;
    Ok((docs, figures))
}
