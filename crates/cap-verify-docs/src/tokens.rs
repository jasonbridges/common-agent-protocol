//! Shared color token schema and WCAG relative-luminance contrast validation.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

use crate::{ValidationError, require};

pub const ROLES: &[&str] = &[
    "complete",
    "in_flight",
    "planned",
    "blocked",
    "denied",
    "candidate",
    "isolated",
    "unknown",
];

/// True iff `color` is an exact `#RRGGBB` hex color string.
pub fn is_hex_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

fn channel_linear(hex_pair: &str) -> Result<f64, ValidationError> {
    let byte = u8::from_str_radix(hex_pair, 16)
        .map_err(|_| ValidationError::msg(format!("invalid hex channel: {hex_pair:?}")))?;
    let srgb = f64::from(byte) / 255.0;
    if srgb <= 0.04045 {
        Ok(srgb / 12.92)
    } else {
        Ok(((srgb + 0.055) / 1.055).powf(2.4))
    }
}

/// Convert `#RRGGBB` into linear sRGB `(r, g, b)` components.
pub fn rgb(color: &str) -> Result<(f64, f64, f64), ValidationError> {
    require(is_hex_color(color), format!("invalid color {color:?}"))?;
    let r = channel_linear(color.get(1..3).unwrap_or(""))?;
    let g = channel_linear(color.get(3..5).unwrap_or(""))?;
    let b = channel_linear(color.get(5..7).unwrap_or(""))?;
    Ok((r, g, b))
}

/// WCAG relative contrast ratio between two `#RRGGBB` colors.
pub fn contrast(a: &str, b: &str) -> Result<f64, ValidationError> {
    let (ra, ga, ba) = rgb(a)?;
    let (rb, gb, bb) = rgb(b)?;
    let la = 0.2126 * ra + 0.7152 * ga + 0.0722 * ba;
    let lb = 0.2126 * rb + 0.7152 * gb + 0.0722 * bb;
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    Ok((hi + 0.05) / (lo + 0.05))
}

fn get_str<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &str,
    ctx: &str,
) -> Result<&'a str, ValidationError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ValidationError::msg(format!("{ctx}: missing string field {key}")))
}

/// Validate a parsed `docs/design-system/tokens.json` document.
pub fn check_tokens_str(raw: &str) -> Result<(), ValidationError> {
    let tokens: Value = serde_json::from_str(raw)
        .map_err(|e| ValidationError::msg(format!("invalid tokens JSON: {e}")))?;
    let obj = tokens
        .as_object()
        .ok_or_else(|| ValidationError::msg("tokens root must be an object"))?;
    require(
        obj.get("$schema").and_then(Value::as_str) == Some("cap-docs-colors/v1"),
        "unexpected token schema",
    )?;
    let min_c = obj
        .get("minimum_contrast")
        .and_then(Value::as_object)
        .ok_or_else(|| ValidationError::msg("contrast thresholds changed"))?;
    let min_keys: BTreeSet<&str> = min_c.keys().map(String::as_str).collect();
    let expected_min_keys: BTreeSet<&str> = ["text", "boundary"].into();
    require(
        min_keys == expected_min_keys
            && min_c.get("text").and_then(Value::as_f64) == Some(4.5)
            && min_c.get("boundary").and_then(Value::as_f64) == Some(3.0),
        "contrast thresholds changed",
    )?;
    let themes = obj
        .get("themes")
        .and_then(Value::as_object)
        .ok_or_else(|| ValidationError::msg("light and dark themes required"))?;
    let theme_keys: BTreeSet<&str> = themes.keys().map(String::as_str).collect();
    let expected_themes: BTreeSet<&str> = ["light", "dark"].into();
    require(
        theme_keys == expected_themes,
        "light and dark themes required",
    )?;

    for (name, theme_val) in themes {
        let colors = theme_val
            .as_object()
            .ok_or_else(|| ValidationError::msg(format!("{name}: theme must be an object")))?;
        let text = get_str(colors, "text", name)?;
        let canvas = get_str(colors, "canvas", name)?;
        let line = get_str(colors, "line", name)?;
        require(
            contrast(text, canvas)? >= 4.5,
            format!("{name}: canvas text contrast"),
        )?;
        require(
            contrast(line, canvas)? >= 3.0,
            format!("{name}: canvas boundary contrast"),
        )?;
        for role in ROLES {
            let role_ctx = format!("{name}/{role}");
            let fields = colors
                .get(*role)
                .and_then(Value::as_object)
                .ok_or_else(|| ValidationError::msg(format!("{role_ctx}: missing role object")))?;
            let rt = get_str(fields, "text", &role_ctx)?;
            let rb = get_str(fields, "background", &role_ctx)?;
            let rborder = get_str(fields, "border", &role_ctx)?;
            require(
                contrast(rt, rb)? >= 4.5,
                format!("{role_ctx}: text contrast"),
            )?;
            require(
                contrast(rborder, rb)? >= 3.0,
                format!("{role_ctx}: boundary contrast"),
            )?;
        }
    }
    Ok(())
}

/// Read and validate `docs/design-system/tokens.json`.
pub fn check_tokens(path: &Path) -> Result<(), ValidationError> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        ValidationError::msg(format!("failed to read tokens {}: {e}", path.display()))
    })?;
    check_tokens_str(&raw)
}
