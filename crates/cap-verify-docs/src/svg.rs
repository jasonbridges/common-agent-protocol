//! Strict pure-Rust SVG XML parser and accessibility/allowlist validator.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::tokens::is_hex_color;
use crate::{ValidationError, require};

pub const SVG_NS: &str = "http://www.w3.org/2000/svg";
pub const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
pub const MAX_SVG_BYTES: u64 = 8 * 1024 * 1024;

const SVG_COMMON_ATTRS: &[&str] = &[
    "id",
    "class",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-dasharray",
    "stroke-linecap",
    "stroke-linejoin",
    "transform",
    "font-family",
    "font-size",
    "font-weight",
    "text-anchor",
    "opacity",
    "fill-opacity",
    "stroke-opacity",
    "dominant-baseline",
];

fn allowed_element_attrs(tag: &str) -> Option<&'static [&'static str]> {
    match tag {
        "svg" => Some(&["width", "height", "viewBox", "role", "aria-labelledby"]),
        "g" | "title" | "desc" => Some(&[]),
        "text" | "tspan" => Some(&["x", "y", "dx", "dy"]),
        "path" => Some(&["d"]),
        "polygon" | "polyline" => Some(&["points"]),
        "ellipse" => Some(&["cx", "cy", "rx", "ry"]),
        "circle" => Some(&["cx", "cy", "r"]),
        "rect" => Some(&["x", "y", "width", "height", "rx", "ry"]),
        "line" => Some(&["x1", "y1", "x2", "y2"]),
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct ElementInfo {
    tag: String,
    attrs: Vec<(String, String)>,
    text: String,
}

fn contains_doctype_or_entity(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'<') && bytes.get(i + 1) == Some(&b'!') {
            let after = text.get(i + 2..).unwrap_or("").trim_start();
            for kw in ["DOCTYPE", "ENTITY"] {
                if let Some(head) = after.get(..kw.len())
                    && head.eq_ignore_ascii_case(kw)
                    && after
                        .get(kw.len()..)
                        .and_then(|r| r.chars().next())
                        .is_none_or(|c| !c.is_alphanumeric() && c != '_')
                {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

fn unescape_xml(raw: &str) -> Result<String, ValidationError> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(pos) = rest.find('&') {
        out.push_str(rest.get(..pos).unwrap_or(""));
        let after = rest.get(pos + 1..).unwrap_or("");
        let Some(semi) = after.find(';') else {
            return Err(ValidationError::msg("malformed SVG: unclosed entity"));
        };
        let ent = after.get(..semi).unwrap_or("");
        match ent {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            s if s.starts_with("#x") || s.starts_with("#X") => {
                let code = u32::from_str_radix(s.get(2..).unwrap_or(""), 16)
                    .map_err(|_| ValidationError::msg("malformed SVG: bad hex entity"))?;
                let ch = char::from_u32(code)
                    .ok_or_else(|| ValidationError::msg("malformed SVG: invalid codepoint"))?;
                out.push(ch);
            }
            s if s.starts_with('#') => {
                let code = s
                    .get(1..)
                    .unwrap_or("")
                    .parse::<u32>()
                    .map_err(|_| ValidationError::msg("malformed SVG: bad numeric entity"))?;
                let ch = char::from_u32(code)
                    .ok_or_else(|| ValidationError::msg("malformed SVG: invalid codepoint"))?;
                out.push(ch);
            }
            other => {
                return Err(ValidationError::msg(format!(
                    "malformed SVG: unsupported entity &{other};"
                )));
            }
        }
        rest = after.get(semi + 1..).unwrap_or("");
    }
    out.push_str(rest);
    Ok(out)
}

fn is_valid_font_size(value: &str) -> bool {
    let trimmed = value
        .strip_suffix("px")
        .or_else(|| value.strip_suffix("pt"))
        .unwrap_or(value);
    if trimmed.is_empty() {
        return false;
    }
    let mut parts = trimmed.split('.');
    let int_part = parts.next().unwrap_or("");
    let frac_part = parts.next();
    if parts.next().is_some()
        || int_part.is_empty()
        || !int_part.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    if let Some(frac) = frac_part
        && (frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    trimmed.parse::<f64>().is_ok_and(|n| n >= 12.0)
}

fn skip_ws(text: &str, mut pos: usize) -> usize {
    let bytes = text.as_bytes();
    while let Some(&b) = bytes.get(pos) {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            pos += 1;
        } else {
            break;
        }
    }
    pos
}

fn read_name(text: &str, start: usize) -> Result<(&str, usize), ValidationError> {
    let rest = text.get(start..).unwrap_or("");
    let len = rest
        .char_indices()
        .take_while(|(i, c)| {
            if *i == 0 {
                c.is_alphabetic() || *c == '_' || *c == ':'
            } else {
                c.is_alphanumeric() || matches!(*c, '_' | '-' | '.' | ':')
            }
        })
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    if len == 0 {
        return Err(ValidationError::msg("malformed SVG: expected XML name"));
    }
    let name = text.get(start..start + len).unwrap_or("");
    Ok((name, start + len))
}

fn resolve_tag_ns(
    qname: &str,
    ns_stack: &[BTreeMap<String, String>],
) -> Result<(String, String), ValidationError> {
    let (prefix, local) = match qname.split_once(':') {
        Some((p, l)) => (p, l),
        None => ("", qname),
    };
    let mut uri = String::new();
    for frame in ns_stack.iter().rev() {
        if let Some(found) = frame.get(prefix) {
            uri = found.clone();
            break;
        }
    }
    if !prefix.is_empty() && uri.is_empty() {
        return Err(ValidationError::msg(format!(
            "malformed SVG: unbound namespace prefix {prefix:?}"
        )));
    }
    Ok((uri, local.to_string()))
}

fn parse_svg_elements(text: &str) -> Result<Vec<ElementInfo>, ValidationError> {
    let mut pos = 0usize;
    let mut stack: Vec<(usize, String, BTreeMap<String, String>)> = Vec::new();
    let mut elements: Vec<ElementInfo> = Vec::new();
    let mut seen_root = false;

    while pos < text.len() {
        let Some(rel_lt) = text.get(pos..).and_then(|s| s.find('<')) else {
            let tail = text.get(pos..).unwrap_or("");
            let decoded = unescape_xml(tail)?;
            if !stack.is_empty() {
                for (elem_idx, _, _) in &stack {
                    if let Some(el) = elements.get_mut(*elem_idx) {
                        el.text.push_str(&decoded);
                    }
                }
            } else if !decoded.trim().is_empty() {
                return Err(ValidationError::msg(
                    "malformed SVG: stray text outside root",
                ));
            }
            break;
        };
        let txt_chunk = text.get(pos..pos + rel_lt).unwrap_or("");
        if !txt_chunk.is_empty() {
            let decoded = unescape_xml(txt_chunk)?;
            if !stack.is_empty() {
                for (elem_idx, _, _) in &stack {
                    if let Some(el) = elements.get_mut(*elem_idx) {
                        el.text.push_str(&decoded);
                    }
                }
            } else if !decoded.trim().is_empty() {
                return Err(ValidationError::msg(
                    "malformed SVG: stray text outside root",
                ));
            }
        }
        pos += rel_lt;
        let rem = text.get(pos..).unwrap_or("");

        if rem.starts_with("<!--") {
            let Some(rel_end) = rem.get(4..).and_then(|s| s.find("-->")) else {
                return Err(ValidationError::msg("malformed SVG: unclosed comment"));
            };
            pos += 4 + rel_end + 3;
            continue;
        }
        if rem.starts_with("<?") {
            let Some(rel_end) = rem.get(2..).and_then(|s| s.find("?>")) else {
                return Err(ValidationError::msg(
                    "malformed SVG: unclosed processing instruction",
                ));
            };
            let pi_body = rem.get(2..2 + rel_end).unwrap_or("");
            let target = pi_body.split_whitespace().next().unwrap_or("");
            return Err(ValidationError::msg(format!(
                "SVG processing instruction rejected: {target}"
            )));
        }
        if rem.starts_with("<![CDATA[") {
            let Some(rel_end) = rem.get(9..).and_then(|s| s.find("]]>")) else {
                return Err(ValidationError::msg("malformed SVG: unclosed CDATA"));
            };
            let data = rem.get(9..9 + rel_end).unwrap_or("");
            for (elem_idx, _, _) in &stack {
                if let Some(el) = elements.get_mut(*elem_idx) {
                    el.text.push_str(data);
                }
            }
            pos += 9 + rel_end + 3;
            continue;
        }
        if rem.starts_with("</") {
            let (qname, after_name) = read_name(text, pos + 2)?;
            let after_ws = skip_ws(text, after_name);
            require(
                text.get(after_ws..after_ws + 1) == Some(">"),
                "malformed SVG: expected '>' in closing tag",
            )?;
            let Some((_, open_qname, _)) = stack.pop() else {
                return Err(ValidationError::msg(
                    "malformed SVG: unexpected closing tag",
                ));
            };
            require(
                open_qname == qname,
                format!("malformed SVG: mismatched tag </{qname}> for <{open_qname}>"),
            )?;
            pos = after_ws + 1;
            continue;
        }
        // Start tag
        require(
            !seen_root || !stack.is_empty(),
            "malformed SVG: multiple root elements",
        )?;
        seen_root = true;
        let (qname, mut cursor) = read_name(text, pos + 1)?;
        let mut raw_attrs: Vec<(String, String)> = Vec::new();
        let mut seen_attr_names = BTreeSet::new();
        let mut local_ns = BTreeMap::new();
        let self_closing;
        loop {
            cursor = skip_ws(text, cursor);
            let after = text.get(cursor..).unwrap_or("");
            if after.starts_with("/>") {
                self_closing = true;
                cursor += 2;
                break;
            }
            if after.starts_with('>') {
                self_closing = false;
                cursor += 1;
                break;
            }
            let (attr_name, after_an) = read_name(text, cursor)?;
            require(
                seen_attr_names.insert(attr_name.to_string()),
                format!("malformed SVG: duplicate attribute {attr_name}"),
            )?;
            cursor = skip_ws(text, after_an);
            require(
                text.get(cursor..cursor + 1) == Some("="),
                "malformed SVG: expected '=' after attribute name",
            )?;
            cursor = skip_ws(text, cursor + 1);
            let Some(quote) = text.get(cursor..cursor + 1) else {
                return Err(ValidationError::msg(
                    "malformed SVG: missing attribute value",
                ));
            };
            require(
                quote == "\"" || quote == "'",
                "malformed SVG: attribute value must be quoted",
            )?;
            let val_start = cursor + 1;
            let Some(rel_end) = text.get(val_start..).and_then(|s| s.find(quote)) else {
                return Err(ValidationError::msg(
                    "malformed SVG: unclosed attribute value",
                ));
            };
            let decoded_val = unescape_xml(text.get(val_start..val_start + rel_end).unwrap_or(""))?;
            cursor = val_start + rel_end + 1;
            if attr_name == "xmlns" {
                require(
                    decoded_val == SVG_NS || decoded_val == XLINK_NS,
                    format!("unsupported SVG namespace: {decoded_val}"),
                )?;
                local_ns.insert(String::new(), decoded_val);
            } else if let Some(prefix) = attr_name.strip_prefix("xmlns:") {
                require(
                    decoded_val == SVG_NS || decoded_val == XLINK_NS,
                    format!("unsupported SVG namespace: {decoded_val}"),
                )?;
                local_ns.insert(prefix.to_string(), decoded_val);
            } else {
                raw_attrs.push((attr_name.to_string(), decoded_val));
            }
        }
        let mut ns_frames: Vec<BTreeMap<String, String>> =
            stack.iter().map(|(_, _, ns)| ns.clone()).collect();
        ns_frames.push(local_ns.clone());
        let (uri, local) = resolve_tag_ns(qname, &ns_frames)?;
        require(
            uri == SVG_NS,
            format!("unsupported SVG element: {{{uri}}}{local}"),
        )?;
        let elem_idx = elements.len();
        elements.push(ElementInfo {
            tag: local,
            attrs: raw_attrs,
            text: String::new(),
        });
        if !self_closing {
            stack.push((elem_idx, qname.to_string(), local_ns));
        }
        pos = cursor;
    }

    require(stack.is_empty(), "malformed SVG: unclosed element")?;
    require(!elements.is_empty(), "not an SVG document")?;
    Ok(elements)
}

/// Validate an SVG string against CAP's allowlist and accessibility contract.
pub fn check_svg_str(text: &str) -> Result<(), ValidationError> {
    require(
        !contains_doctype_or_entity(text),
        "SVG DTD/entities are unsupported",
    )?;
    let elements = parse_svg_elements(text)?;
    let root = elements
        .first()
        .ok_or_else(|| ValidationError::msg("not an SVG document"))?;
    require(root.tag == "svg", "not an SVG document")?;

    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, el) in elements.iter().enumerate() {
        let tag_attrs = allowed_element_attrs(&el.tag)
            .ok_or_else(|| ValidationError::msg(format!("unsupported SVG element: {}", el.tag)))?;
        for (name, value) in &el.attrs {
            let allowed =
                SVG_COMMON_ATTRS.contains(&name.as_str()) || tag_attrs.contains(&name.as_str());
            require(allowed, format!("unsupported SVG attribute: {name}"))?;
            if name == "fill" || name == "stroke" {
                require(
                    is_hex_color(value) || value == "none" || value == "transparent",
                    format!("unsafe or unsupported SVG paint: {value}"),
                )?;
            }
            if name == "font-size" {
                require(
                    is_valid_font_size(value),
                    format!("unsupported or tiny SVG font: {value}"),
                )?;
            }
            if name == "id" {
                require(
                    !value.is_empty() && !ids.contains_key(value),
                    format!("empty or duplicate SVG id: {value:?}"),
                )?;
                ids.insert(value.clone(), idx);
            }
        }
    }

    let get_root_attr = |k: &str| {
        root.attrs
            .iter()
            .find(|(ak, _)| ak == k)
            .map(|(_, av)| av.as_str())
    };
    require(
        get_root_attr("role") == Some("img"),
        "SVG image role required",
    )?;
    let labels: Vec<&str> = get_root_attr("aria-labelledby")
        .unwrap_or("")
        .split_whitespace()
        .collect();
    require(
        labels.len() == 2 && labels.first() != labels.get(1),
        "SVG title and description references required",
    )?;
    for (ident, expected_tag) in labels.iter().zip(["title", "desc"]) {
        let Some(&node_idx) = ids.get(*ident) else {
            return Err(ValidationError::msg(format!(
                "SVG missing accessible {expected_tag}: {ident}"
            )));
        };
        let Some(node) = elements.get(node_idx) else {
            return Err(ValidationError::msg(format!(
                "SVG missing accessible {expected_tag}: {ident}"
            )));
        };
        require(
            node.tag == expected_tag && !node.text.trim().is_empty(),
            format!("SVG missing accessible {expected_tag}: {ident}"),
        )?;
    }
    Ok(())
}

/// Read and validate an SVG file on disk (bounded to `MAX_SVG_BYTES`).
pub fn check_svg(path: &Path) -> Result<(), ValidationError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| ValidationError::msg(format!("failed to stat SVG {}: {e}", path.display())))?;
    require(
        meta.len() <= MAX_SVG_BYTES,
        format!("SVG exceeds size bound: {}", path.display()),
    )?;
    let text = std::fs::read_to_string(path)
        .map_err(|e| ValidationError::msg(format!("failed to read SVG {}: {e}", path.display())))?;
    check_svg_str(&text)
}
