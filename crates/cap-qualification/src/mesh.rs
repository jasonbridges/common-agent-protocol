//! Deterministic ASCII STL facet ordering and manifold mesh verification matching `render.py`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::QualificationError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshSummary {
    pub triangles: usize,
    pub minimum_mm: [f64; 3],
    pub maximum_mm: [f64; 3],
    pub volume_mm3: f64,
    pub physical_fit: String,
}

/// Sort ASCII STL facets lexicographically so outputs do not depend on OpenSCAD pointer order.
pub fn order_facets(content: &str) -> Result<String, QualificationError> {
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    if lines.len() < 3 {
        return Err(QualificationError(
            "unsupported ASCII STL layout".to_owned(),
        ));
    }
    let header = lines
        .first()
        .copied()
        .filter(|l| l.starts_with("solid ") && l.ends_with('\n'))
        .ok_or_else(|| QualificationError("unsupported ASCII STL layout".to_owned()))?;
    let footer = lines
        .last()
        .copied()
        .filter(|l| l.starts_with("endsolid ") && l.ends_with('\n'))
        .ok_or_else(|| QualificationError("unsupported ASCII STL layout".to_owned()))?;

    let body = lines
        .get(1..lines.len().saturating_sub(1))
        .unwrap_or_default();
    if body.is_empty() || !body.len().is_multiple_of(7) {
        return Err(QualificationError(
            "unsupported ASCII STL layout".to_owned(),
        ));
    }

    let mut facets: Vec<String> = Vec::with_capacity(body.len() / 7);
    for chunk in body.chunks_exact(7) {
        let [l0, l1, l2, l3, l4, l5, l6] = chunk else {
            return Err(QualificationError(
                "unsupported ASCII STL layout".to_owned(),
            ));
        };
        if !l0.starts_with("  facet normal ")
            || *l1 != "    outer loop\n"
            || !l2.starts_with("      vertex ")
            || !l3.starts_with("      vertex ")
            || !l4.starts_with("      vertex ")
            || *l5 != "    endloop\n"
            || *l6 != "  endfacet\n"
        {
            return Err(QualificationError(
                "unsupported ASCII STL layout".to_owned(),
            ));
        }
        let mut block = String::new();
        for line in chunk {
            block.push_str(line);
        }
        facets.push(block);
    }

    facets.sort();
    let mut out = String::with_capacity(content.len());
    out.push_str(header);
    for f in facets {
        out.push_str(&f);
    }
    out.push_str(footer);
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PointKey([u64; 3]);

impl PointKey {
    fn from_point(p: [f64; 3]) -> Self {
        let norm = |v: f64| {
            if v == 0.0 {
                0.0_f64.to_bits()
            } else {
                v.to_bits()
            }
        };
        Self([norm(p[0]), norm(p[1]), norm(p[2])])
    }
}

/// Check the OpenSCAD plate ASCII STL topology, bounding box, orientation, and signed volume.
pub fn check_mesh(content: &str) -> Result<MeshSummary, QualificationError> {
    if !content.is_ascii() {
        return Err(QualificationError("STL must be ASCII".to_owned()));
    }
    let mut points: Vec<[f64; 3]> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("vertex")
            && rest.starts_with(char::is_whitespace)
        {
            let coords: Vec<&str> = rest.split_whitespace().collect();
            let [sx, sy, sz] = coords.as_slice() else {
                return Err(QualificationError(
                    "invalid STL triangle coordinates".to_owned(),
                ));
            };
            let x = sx
                .parse::<f64>()
                .map_err(|_| QualificationError("invalid STL triangle coordinates".to_owned()))?;
            let y = sy
                .parse::<f64>()
                .map_err(|_| QualificationError("invalid STL triangle coordinates".to_owned()))?;
            let z = sz
                .parse::<f64>()
                .map_err(|_| QualificationError("invalid STL triangle coordinates".to_owned()))?;
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                return Err(QualificationError(
                    "invalid STL triangle coordinates".to_owned(),
                ));
            }
            points.push([x, y, z]);
        }
    }

    if points.is_empty() || !points.len().is_multiple_of(3) {
        return Err(QualificationError(
            "invalid STL triangle coordinates".to_owned(),
        ));
    }

    let mut min_pt = [f64::INFINITY; 3];
    let mut max_pt = [f64::NEG_INFINITY; 3];
    for p in &points {
        for (axis, (&val, (mn, mx))) in p
            .iter()
            .zip(min_pt.iter_mut().zip(max_pt.iter_mut()))
            .enumerate()
        {
            let _ = axis;
            *mn = mn.min(val);
            *mx = mx.max(val);
        }
    }
    if min_pt != [-30.0, -18.0, -1.5] || max_pt != [30.0, 18.0, 1.5] {
        return Err(QualificationError(
            "STL bounding box contradicts the plate parameters".to_owned(),
        ));
    }

    let mut edges: BTreeMap<(PointKey, PointKey), Vec<(PointKey, PointKey)>> = BTreeMap::new();
    let mut signed_volume = 0.0_f64;

    for tri in points.chunks_exact(3) {
        let [a, b, c] = tri else {
            return Err(QualificationError(
                "invalid STL triangle coordinates".to_owned(),
            ));
        };
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let area = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        if area[0] * area[0] + area[1] * area[1] + area[2] * area[2] <= 1e-15 {
            return Err(QualificationError(
                "STL contains a degenerate triangle".to_owned(),
            ));
        }
        signed_volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0;

        let ka = PointKey::from_point(*a);
        let kb = PointKey::from_point(*b);
        let kc = PointKey::from_point(*c);
        for (left, right) in [(ka, kb), (kb, kc), (kc, ka)] {
            let key = if left <= right {
                (left, right)
            } else {
                (right, left)
            };
            edges.entry(key).or_default().push((left, right));
        }
    }

    for owners in edges.values() {
        let [e0, e1] = owners.as_slice() else {
            return Err(QualificationError(
                "STL is not a closed consistently oriented manifold".to_owned(),
            ));
        };
        if e0.0 != e1.1 || e0.1 != e1.0 {
            return Err(QualificationError(
                "STL is not a closed consistently oriented manifold".to_owned(),
            ));
        }
    }

    let polygon_hole_area = 64.0 * 4.0 * (2.0 * std::f64::consts::PI / 64.0).sin() / 2.0;
    let expected_volume = (60.0 * 36.0 - 2.0 * polygon_hole_area) * 3.0;
    if (signed_volume - expected_volume).abs() > 0.05 {
        return Err(QualificationError(
            "STL volume contradicts two through-holes".to_owned(),
        ));
    }

    let volume_mm3 = (signed_volume * 1_000_000.0).round() / 1_000_000.0;
    Ok(MeshSummary {
        triangles: points.len() / 3,
        minimum_mm: min_pt,
        maximum_mm: max_pt,
        volume_mm3,
        physical_fit: "unqualified".to_owned(),
    })
}
