#!/usr/bin/env python3
"""Normalize the qualified OpenSCAD plate projection; preserve its path geometry.

This adapter supports one reviewed projection profile, not arbitrary CAD SVG.
Dimensions come from the same parameter JSON passed to OpenSCAD, never from
unverified drawing annotations. Physical manufacturing/fit remains unqualified.
"""

from __future__ import annotations

import argparse
import json
import math
import re
from pathlib import Path
from xml.etree import ElementTree as ET

NS = "http://www.w3.org/2000/svg"
PREFIX = "{" + NS + "}"
ET.register_namespace("", NS)
PUBLIC_DTD = '<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">'


def normalize(source: Path, parameters: Path, tokens: Path, output: Path) -> None:
    if source.stat().st_size > 8 * 1024 * 1024:
        raise ValueError("CAD SVG exceeds size bound")
    text = source.read_text(encoding="utf-8")
    text = text.removeprefix('<?xml version="1.0" standalone="no"?>\n')
    text = text.replace(PUBLIC_DTD, "", 1)
    if re.search(r"<!\s*(DOCTYPE|ENTITY)\b|<\?", text, re.IGNORECASE):
        raise ValueError("unsupported CAD declaration")
    raw = ET.fromstring(text)
    if raw.tag != PREFIX + "svg" or set(raw.attrib) != {
        "width",
        "height",
        "viewBox",
        "version",
    }:
        raise ValueError("unsupported OpenSCAD SVG root")
    if [node.tag for node in raw] != [PREFIX + "title", PREFIX + "path"]:
        raise ValueError("expected one OpenSCAD projection path")
    path = raw[1]
    if set(path.attrib) != {"d", "fill", "stroke", "stroke-width"}:
        raise ValueError("unsupported OpenSCAD path attributes")
    # OpenSCAD 2021.01's polygon export uses only these commands and numbers.
    if not re.fullmatch(r"[MLZmlz\s,0-9.eE+-]+", path.get("d", "")):
        raise ValueError("unsupported OpenSCAD projection commands")
    p = json.loads(parameters.read_text(encoding="utf-8"))
    expected = {
        "revision",
        "units",
        "width",
        "height",
        "thickness",
        "hole_diameter",
        "hole_pitch",
        "facets",
    }
    if (
        not isinstance(p, dict)
        or set(p) != expected
        or p["units"] != "mm"
        or p["revision"] != "A"
    ):
        raise ValueError("unsupported plate parameter profile")
    for key in expected - {"revision", "units"}:
        if (
            isinstance(p[key], bool)
            or not isinstance(p[key], (int, float))
            or not math.isfinite(p[key])
            or p[key] <= 0
        ):
            raise ValueError(f"invalid plate dimension: {key}")
    # The annotation layout and this fixture's mesh assertions are qualified for
    # this exact part. New geometry needs reviewed layout and physical evidence.
    dimensions = (
        p["width"],
        p["height"],
        p["thickness"],
        p["hole_diameter"],
        p["hole_pitch"],
        p["facets"],
    )
    if dimensions != (60, 36, 3, 4, 40, 64):
        raise ValueError("unqualified plate dimensions")
    if (
        raw.get("viewBox") != "-30 -18 60 36"
        or raw.get("width") != "60mm"
        or raw.get("height") != "36mm"
        or raw.get("version") != "1.1"
    ):
        raise ValueError("projection extent does not match plate parameters")
    theme = json.loads(tokens.read_text(encoding="utf-8"))["themes"]["light"]
    root = ET.Element(
        PREFIX + "svg",
        {
            "width": "1000",
            "height": "650",
            "viewBox": "0 0 1000 650",
            "role": "img",
            "aria-labelledby": "plate-title plate-description",
        },
    )

    def element(tag: str, attrs: dict, content: str | None = None, parent=root):
        node = ET.SubElement(
            parent, PREFIX + tag, {k: str(v) for k, v in attrs.items()}
        )
        node.text = content
        return node

    def label(
        x: float, y: float, value: str, *, size=20, anchor="start", weight="normal"
    ):
        return element(
            "text",
            {
                "x": x,
                "y": y,
                "font-family": "DejaVu Sans",
                "font-size": size,
                "fill": theme["text"],
                "text-anchor": anchor,
                "font-weight": weight,
            },
            value,
        )

    def line(x1: float, y1: float, x2: float, y2: float):
        return element(
            "line",
            {
                "x1": x1,
                "y1": y1,
                "x2": x2,
                "y2": y2,
                "stroke": theme["line"],
                "stroke-width": 2,
            },
        )

    def dimension(x1: float, x2: float, y: float, value: str):
        line(x1, y, x2, y)
        for x in (x1, x2):
            line(x - 5, y - 6, x + 5, y + 6)
        label((x1 + x2) / 2, y - 12, value, anchor="middle")

    element(
        "title",
        {"id": "plate-title"},
        "What geometry defines the synthetic two-hole mounting plate?",
    )
    element(
        "desc",
        {"id": "plate-description"},
        "OpenSCAD revision A top projection. Plate 60 by 36 by 3 millimetres, two 4 millimetre through-holes at 40 millimetre centre spacing. Source geometry is reproduced; no printer, material, tolerance or physical fit qualification. Drawing scale is illustrative.",
    )
    element("rect", {"width": 1000, "height": 650, "fill": theme["canvas"]})
    label(40, 48, "Synthetic mounting plate · revision A", size=28, weight="bold")
    label(40, 80, "Top view · all dimensions in mm · illustrative scale", size=19)
    group = element("g", {"transform": "translate(500 320) scale(8)"})
    element(
        "path",
        {
            "d": path.get("d"),
            "fill": theme["planned"]["background"],
            "stroke": theme["planned"]["border"],
            "stroke-width": "0.25",
        },
        parent=group,
    )
    # Bounds of the exported 60 x 36 mm projection at 8 drawing units / mm.
    line(260, 176, 260, 125)
    line(740, 176, 740, 125)
    dimension(260, 740, 136, "60")
    line(740, 176, 808, 176)
    line(740, 464, 808, 464)
    line(790, 176, 790, 464)
    line(784, 171, 796, 181)
    line(784, 459, 796, 469)
    label(806, 327, "36")
    for x in (340, 660):
        line(x, 300, x, 340)
        line(x - 20, 320, x + 20, 320)
        line(x, 464, x, 520)
    dimension(340, 660, 508, "40 centre spacing")
    line(340, 320, 220, 382)
    line(220, 382, 55, 382)
    label(55, 410, "2 × Ø4 THRU", size=19)
    label(40, 562, "Thickness: 3 mm · 64-facet holes · OpenSCAD 2021.01", size=20)
    label(
        40,
        598,
        "MODEL ONLY — material, tolerances and physical fit are unqualified",
        size=18,
    )
    ET.indent(root, space="  ")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(ET.tostring(root, encoding="unicode") + "\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("parameters", type=Path)
    parser.add_argument("tokens", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        normalize(args.source, args.parameters, args.tokens, args.output)
    except (OSError, ValueError, ET.ParseError, KeyError, TypeError) as exc:
        parser.exit(1, f"CAD normalization failed: {exc}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
