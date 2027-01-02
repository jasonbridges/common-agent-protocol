//! Strict OpenSCAD plate projection SVG normalization matching `normalize_cad.py`.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::QualificationError;

const MAX_CAD_SVG_BYTES: usize = 8 * 1024 * 1024;
const XML_DECL: &str = "<?xml version=\"1.0\" standalone=\"no\"?>\n";
const PUBLIC_DTD: &str = "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">";

fn parse_attributes(tag_body: &str) -> Result<BTreeMap<String, String>, QualificationError> {
    let mut attrs = BTreeMap::new();
    let bytes = tag_body.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while bytes
            .get(i)
            .is_some_and(|&b| b != b'=' && !b.is_ascii_whitespace())
        {
            i += 1;
        }
        let name = tag_body.get(name_start..i).unwrap_or_default().to_owned();
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        if bytes.get(i) != Some(&b'=') {
            return Err(QualificationError("malformed XML attribute".to_owned()));
        }
        i += 1;
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let Some(&quote) = bytes.get(i) else {
            return Err(QualificationError("missing XML attribute quote".to_owned()));
        };
        if quote != b'"' && quote != b'\'' {
            return Err(QualificationError("invalid XML attribute quote".to_owned()));
        }
        i += 1;
        let val_start = i;
        while bytes.get(i).is_some_and(|&b| b != quote) {
            i += 1;
        }
        if bytes.get(i) != Some(&quote) {
            return Err(QualificationError("unterminated XML attribute".to_owned()));
        }
        let value = tag_body.get(val_start..i).unwrap_or_default().to_owned();
        i += 1;
        if attrs.insert(name, value).is_some() {
            return Err(QualificationError("duplicate XML attribute".to_owned()));
        }
    }
    Ok(attrs)
}

fn contains_forbidden_decl(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("<?") {
        return true;
    }
    let bytes = lower.as_bytes();
    let mut pos = 0;
    while let Some(rel) = lower.get(pos..).and_then(|s| s.find("<!")) {
        let mut idx = pos + rel + 2;
        while bytes.get(idx).is_some_and(u8::is_ascii_whitespace) {
            idx += 1;
        }
        let rest = lower.get(idx..).unwrap_or_default();
        if let Some(after) = rest.strip_prefix("doctype")
            && after
                .bytes()
                .next()
                .is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'_')
        {
            return true;
        }
        if let Some(after) = rest.strip_prefix("entity")
            && after
                .bytes()
                .next()
                .is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'_')
        {
            return true;
        }
        pos += rel + 2;
    }
    false
}

fn is_valid_openscad_path_d(d: &str) -> bool {
    !d.is_empty()
        && d.bytes().all(|b| {
            matches!(
                b,
                b'M' | b'L' | b'Z' | b'm' | b'l' | b'z' | b',' | b'.' | b'e' | b'E' | b'+' | b'-'
            ) || b.is_ascii_digit()
                || b.is_ascii_whitespace()
        })
}

fn has_exact_keys(map: &BTreeMap<String, String>, keys: &[&str]) -> bool {
    map.len() == keys.len() && keys.iter().all(|k| map.contains_key(*k))
}

fn json_number(obj: &serde_json::Map<String, Value>, key: &str) -> Result<f64, QualificationError> {
    let Some(val) = obj.get(key) else {
        return Err(QualificationError(format!(
            "missing plate parameter: {key}"
        )));
    };
    if val.is_boolean() {
        return Err(QualificationError(format!(
            "invalid plate dimension: {key}"
        )));
    }
    let Some(n) = val.as_f64() else {
        return Err(QualificationError(format!(
            "invalid plate dimension: {key}"
        )));
    };
    if !n.is_finite() || n <= 0.0 {
        return Err(QualificationError(format!(
            "invalid plate dimension: {key}"
        )));
    }
    Ok(n)
}

fn escape_xml_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn parse_openscad_svg_path_d(source_svg: &str) -> Result<String, QualificationError> {
    if source_svg.len() > MAX_CAD_SVG_BYTES {
        return Err(QualificationError("CAD SVG exceeds size bound".to_owned()));
    }
    let without_decl = source_svg.strip_prefix(XML_DECL).unwrap_or(source_svg);
    let cleaned = without_decl.replacen(PUBLIC_DTD, "", 1);
    if contains_forbidden_decl(&cleaned) {
        return Err(QualificationError("unsupported CAD declaration".to_owned()));
    }

    let trimmed = cleaned.trim();
    let Some(svg_start) = trimmed.strip_prefix("<svg") else {
        return Err(QualificationError(
            "unsupported OpenSCAD SVG root".to_owned(),
        ));
    };
    let Some((svg_attrs_raw, after_svg_open)) = svg_start.split_once('>') else {
        return Err(QualificationError(
            "unsupported OpenSCAD SVG root".to_owned(),
        ));
    };
    let Some(inner) = after_svg_open.strip_suffix("</svg>") else {
        return Err(QualificationError(
            "unsupported OpenSCAD SVG root".to_owned(),
        ));
    };

    let mut root_attrs = parse_attributes(svg_attrs_raw)?;
    // Strip xmlns namespace attribute which Python ElementTree consumes into the tag prefix.
    root_attrs.remove("xmlns");
    if !has_exact_keys(&root_attrs, &["width", "height", "viewBox", "version"]) {
        return Err(QualificationError(
            "unsupported OpenSCAD SVG root".to_owned(),
        ));
    }
    if root_attrs.get("viewBox").map(String::as_str) != Some("-30 -18 60 36")
        || root_attrs.get("width").map(String::as_str) != Some("60mm")
        || root_attrs.get("height").map(String::as_str) != Some("36mm")
        || root_attrs.get("version").map(String::as_str) != Some("1.1")
    {
        return Err(QualificationError(
            "projection extent does not match plate parameters".to_owned(),
        ));
    }

    let body = inner.trim();
    let Some(after_title_open) = body.strip_prefix("<title>") else {
        return Err(QualificationError(
            "expected one OpenSCAD projection path".to_owned(),
        ));
    };
    let Some((_title_text, after_title)) = after_title_open.split_once("</title>") else {
        return Err(QualificationError(
            "expected one OpenSCAD projection path".to_owned(),
        ));
    };
    let path_str = after_title.trim();
    let Some(after_path_open) = path_str.strip_prefix("<path") else {
        return Err(QualificationError(
            "expected one OpenSCAD projection path".to_owned(),
        ));
    };
    let path_attrs_raw = if let Some(self_closing) = after_path_open.strip_suffix("/>") {
        self_closing
    } else if let Some((attrs, rest)) = after_path_open.split_once('>')
        && rest.trim() == "</path>"
    {
        attrs
    } else {
        return Err(QualificationError(
            "expected one OpenSCAD projection path".to_owned(),
        ));
    };

    let path_attrs = parse_attributes(path_attrs_raw)?;
    if !has_exact_keys(&path_attrs, &["d", "fill", "stroke", "stroke-width"]) {
        return Err(QualificationError(
            "unsupported OpenSCAD path attributes".to_owned(),
        ));
    }
    let d = path_attrs.get("d").cloned().unwrap_or_default();
    if !is_valid_openscad_path_d(&d) {
        return Err(QualificationError(
            "unsupported OpenSCAD projection commands".to_owned(),
        ));
    }
    Ok(d)
}

/// Normalize a qualified OpenSCAD plate projection SVG using exact plate parameters and theme tokens.
pub fn normalize_cad_svg(
    source_svg: &str,
    params_json: &str,
    tokens_json: &str,
) -> Result<String, QualificationError> {
    let p_val: Value = serde_json::from_str(params_json)
        .map_err(|e| QualificationError(format!("invalid parameters JSON: {e}")))?;
    let Some(p) = p_val.as_object() else {
        return Err(QualificationError(
            "unsupported plate parameter profile".to_owned(),
        ));
    };
    let expected = [
        "revision",
        "units",
        "width",
        "height",
        "thickness",
        "hole_diameter",
        "hole_pitch",
        "facets",
    ];
    if p.len() != expected.len()
        || !expected.iter().all(|k| p.contains_key(*k))
        || p.get("units").and_then(Value::as_str) != Some("mm")
        || p.get("revision").and_then(Value::as_str) != Some("A")
    {
        return Err(QualificationError(
            "unsupported plate parameter profile".to_owned(),
        ));
    }
    let dims = (
        json_number(p, "width")?,
        json_number(p, "height")?,
        json_number(p, "thickness")?,
        json_number(p, "hole_diameter")?,
        json_number(p, "hole_pitch")?,
        json_number(p, "facets")?,
    );
    if dims != (60.0, 36.0, 3.0, 4.0, 40.0, 64.0) {
        return Err(QualificationError(
            "unqualified plate dimensions".to_owned(),
        ));
    }

    let path_d = parse_openscad_svg_path_d(source_svg)?;

    let tokens_val: Value = serde_json::from_str(tokens_json)
        .map_err(|e| QualificationError(format!("invalid tokens JSON: {e}")))?;
    let light = tokens_val
        .pointer("/themes/light")
        .ok_or_else(|| QualificationError("missing themes.light in tokens".to_owned()))?;
    let canvas = escape_xml_attr(
        light
            .get("canvas")
            .and_then(Value::as_str)
            .ok_or_else(|| QualificationError("missing canvas token".to_owned()))?,
    );
    let text = escape_xml_attr(
        light
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| QualificationError("missing text token".to_owned()))?,
    );
    let line = escape_xml_attr(
        light
            .get("line")
            .and_then(Value::as_str)
            .ok_or_else(|| QualificationError("missing line token".to_owned()))?,
    );
    let planned_bg = escape_xml_attr(
        light
            .pointer("/planned/background")
            .and_then(Value::as_str)
            .ok_or_else(|| QualificationError("missing planned.background token".to_owned()))?,
    );
    let planned_border = escape_xml_attr(
        light
            .pointer("/planned/border")
            .and_then(Value::as_str)
            .ok_or_else(|| QualificationError("missing planned.border token".to_owned()))?,
    );

    let out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="650" viewBox="0 0 1000 650" role="img" aria-labelledby="plate-title plate-description">
  <title id="plate-title">What geometry defines the synthetic two-hole mounting plate?</title>
  <desc id="plate-description">OpenSCAD revision A top projection. Plate 60 by 36 by 3 millimetres, two 4 millimetre through-holes at 40 millimetre centre spacing. Source geometry is reproduced; no printer, material, tolerance or physical fit qualification. Drawing scale is illustrative.</desc>
  <rect width="1000" height="650" fill="{canvas}" />
  <text x="40" y="48" font-family="DejaVu Sans" font-size="28" fill="{text}" text-anchor="start" font-weight="bold">Synthetic mounting plate · revision A</text>
  <text x="40" y="80" font-family="DejaVu Sans" font-size="19" fill="{text}" text-anchor="start" font-weight="normal">Top view · all dimensions in mm · illustrative scale</text>
  <g transform="translate(500 320) scale(8)">
    <path d="{d}" fill="{planned_bg}" stroke="{planned_border}" stroke-width="0.25" />
  </g>
  <line x1="260" y1="176" x2="260" y2="125" stroke="{line}" stroke-width="2" />
  <line x1="740" y1="176" x2="740" y2="125" stroke="{line}" stroke-width="2" />
  <line x1="260" y1="136" x2="740" y2="136" stroke="{line}" stroke-width="2" />
  <line x1="255" y1="130" x2="265" y2="142" stroke="{line}" stroke-width="2" />
  <line x1="735" y1="130" x2="745" y2="142" stroke="{line}" stroke-width="2" />
  <text x="500.0" y="124" font-family="DejaVu Sans" font-size="20" fill="{text}" text-anchor="middle" font-weight="normal">60</text>
  <line x1="740" y1="176" x2="808" y2="176" stroke="{line}" stroke-width="2" />
  <line x1="740" y1="464" x2="808" y2="464" stroke="{line}" stroke-width="2" />
  <line x1="790" y1="176" x2="790" y2="464" stroke="{line}" stroke-width="2" />
  <line x1="784" y1="171" x2="796" y2="181" stroke="{line}" stroke-width="2" />
  <line x1="784" y1="459" x2="796" y2="469" stroke="{line}" stroke-width="2" />
  <text x="806" y="327" font-family="DejaVu Sans" font-size="20" fill="{text}" text-anchor="start" font-weight="normal">36</text>
  <line x1="340" y1="300" x2="340" y2="340" stroke="{line}" stroke-width="2" />
  <line x1="320" y1="320" x2="360" y2="320" stroke="{line}" stroke-width="2" />
  <line x1="340" y1="464" x2="340" y2="520" stroke="{line}" stroke-width="2" />
  <line x1="660" y1="300" x2="660" y2="340" stroke="{line}" stroke-width="2" />
  <line x1="640" y1="320" x2="680" y2="320" stroke="{line}" stroke-width="2" />
  <line x1="660" y1="464" x2="660" y2="520" stroke="{line}" stroke-width="2" />
  <line x1="340" y1="508" x2="660" y2="508" stroke="{line}" stroke-width="2" />
  <line x1="335" y1="502" x2="345" y2="514" stroke="{line}" stroke-width="2" />
  <line x1="655" y1="502" x2="665" y2="514" stroke="{line}" stroke-width="2" />
  <text x="500.0" y="496" font-family="DejaVu Sans" font-size="20" fill="{text}" text-anchor="middle" font-weight="normal">40 centre spacing</text>
  <line x1="340" y1="320" x2="220" y2="382" stroke="{line}" stroke-width="2" />
  <line x1="220" y1="382" x2="55" y2="382" stroke="{line}" stroke-width="2" />
  <text x="55" y="410" font-family="DejaVu Sans" font-size="19" fill="{text}" text-anchor="start" font-weight="normal">2 × Ø4 THRU</text>
  <text x="40" y="562" font-family="DejaVu Sans" font-size="20" fill="{text}" text-anchor="start" font-weight="normal">Thickness: 3 mm · 64-facet holes · OpenSCAD 2021.01</text>
  <text x="40" y="598" font-family="DejaVu Sans" font-size="18" fill="{text}" text-anchor="start" font-weight="normal">MODEL ONLY — material, tolerances and physical fit are unqualified</text>
</svg>
"#,
        d = escape_xml_attr(&path_d),
    );
    Ok(out)
}
