#!/usr/bin/env python3
"""Replay only CAP's reviewed synthetic renderer fixtures in the locked runtime.

This entrypoint does not read commands from manifests. Run it in the documented
read-only, network-free container with a new output directory. Static validation
and byte comparison are separate invocations of the shared checker.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
CAP = HERE.parents[2]
RELATIVE = HERE.relative_to(CAP)
REPORT = CAP / "skills/engineering-portfolio-report/scripts"
EXECUTABLES = (
    "/usr/bin/dot",
    "/usr/bin/openscad",
    "/usr/lib/chromium/chromium",
    "/usr/bin/python3.11",
    "/usr/local/bin/node",
)
VERSION_COMMANDS = {
    "graphviz": ["dot", "-V"],
    "openscad": ["openscad", "--version"],
    "chromium": ["chromium", "--version"],
    "mermaid_cli": ["mmdc", "--version"],
    "python": ["python3", "--version"],
    "weasyprint": ["weasyprint", "--version"],
    "node": ["node", "--version"],
}


def sha256(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def command(argv: list[str], *, timeout=60) -> str:
    result = subprocess.run(
        argv,
        cwd=CAP,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=timeout,
        check=False,
    )
    if result.returncode:
        raise RuntimeError(
            f"command failed ({result.returncode}): {argv[0]}\n{result.stdout}"
        )
    return result.stdout


def runtime_profile() -> dict:
    packages = command(["dpkg-query", "-W", "-f=${binary:Package}=${Version}\\n"])
    font_root = Path("/usr/share/fonts")
    return {
        "versions": {
            name: command(args).strip() for name, args in VERSION_COMMANDS.items()
        },
        "executables": {name: sha256(Path(name)) for name in EXECUTABLES},
        "package_inventory_sha256": hashlib.sha256(packages.encode()).hexdigest(),
        "npm_lock_sha256": sha256(Path("/opt/cap-tools/package-lock.json")),
        "fonts": {
            str(p): sha256(p) for p in sorted(font_root.rglob("*")) if p.is_file()
        },
    }


def verify_runtime() -> None:
    lock = json.loads((HERE / "runtime-lock.json").read_text(encoding="utf-8"))
    if lock["runtime"] != runtime_profile():
        raise ValueError(
            "renderer runtime differs from runtime-lock.json; do not refresh the lock to conceal a mismatch"
        )
    if sha256(HERE / "package-lock.json") != lock["runtime"]["npm_lock_sha256"]:
        raise ValueError("source npm lock differs from installed tools")
    for key, wanted in lock["replay_environment"].items():
        if os.environ.get(key) != wanted:
            raise ValueError(
                f"required deterministic environment setting: {key}={wanted}"
            )


def order_facets(content: str) -> str:
    """Write the same triangles in a fixed order.

    OpenSCAD 2021.01 orders them by memory address, so equal runs differ.
    """
    facet = (
        r"  facet normal [^\n]+\n    outer loop\n"
        r"(?:      vertex [^\n]+\n){3}    endloop\n  endfacet\n"
    )
    match = re.fullmatch(rf"(solid [^\n]*\n)((?:{facet})+)(endsolid [^\n]*\n)", content)
    if not match:
        raise ValueError("unsupported ASCII STL layout")
    return match[1] + "".join(sorted(re.findall(facet, match[2]))) + match[3]


def check_mesh(path: Path) -> dict:
    """Check the actual OpenSCAD ASCII STL's topology, extent and model volume."""
    content = path.read_text(encoding="ascii")
    points = [
        tuple(float(v) for v in match)
        for match in re.findall(
            r"vertex\s+([-+\d.eE]+)\s+([-+\d.eE]+)\s+([-+\d.eE]+)", content
        )
    ]
    if (
        not points
        or len(points) % 3
        or not all(math.isfinite(v) for p in points for v in p)
    ):
        raise ValueError("invalid STL triangle coordinates")
    minimum = [min(p[i] for p in points) for i in range(3)]
    maximum = [max(p[i] for p in points) for i in range(3)]
    if minimum != [-30, -18, -1.5] or maximum != [30, 18, 1.5]:
        raise ValueError("STL bounding box contradicts the plate parameters")
    edges = {}
    signed_volume = 0.0
    for index in range(0, len(points), 3):
        a, b, c = points[index : index + 3]
        ab = [b[i] - a[i] for i in range(3)]
        ac = [c[i] - a[i] for i in range(3)]
        area = (
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        )
        if sum(v * v for v in area) <= 1e-15:
            raise ValueError("STL contains a degenerate triangle")
        signed_volume += (
            a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
        ) / 6
        for left, right in ((a, b), (b, c), (c, a)):
            key = tuple(sorted((left, right)))
            edges.setdefault(key, []).append((left, right))
    if any(
        len(owners) != 2 or owners[0] != owners[1][::-1] for owners in edges.values()
    ):
        raise ValueError("STL is not a closed consistently oriented manifold")
    polygon_hole_area = 64 * 2**2 * math.sin(2 * math.pi / 64) / 2
    expected_volume = (60 * 36 - 2 * polygon_hole_area) * 3
    if abs(signed_volume - expected_volume) > 0.05:
        raise ValueError("STL volume contradicts two through-holes")
    return {
        "triangles": len(points) // 3,
        "minimum_mm": minimum,
        "maximum_mm": maximum,
        "volume_mm3": round(signed_volume, 6),
        "physical_fit": "unqualified",
    }


def render(output_root: Path) -> None:
    verify_runtime()
    output_root = output_root.resolve()
    if output_root == CAP or CAP in output_root.parents:
        raise ValueError("replay output must be outside the source checkout")
    output_root.mkdir(parents=True, exist_ok=True)
    if any(output_root.iterdir()):
        raise ValueError("replay output directory must be empty")
    output = output_root / RELATIVE / "exports"
    output.mkdir(parents=True)
    raw = output_root / "raw"
    raw.mkdir()
    print(
        command(
            [
                sys.executable,
                str(REPORT / "render_report.py"),
                str(HERE / "fixtures/portfolio.json"),
                "--graphviz-version",
                "2.43.0",
                "--output",
                str(output / "portfolio.html"),
                "--pdf",
                str(output / "portfolio.pdf"),
                "--chart-output",
                str(output / "status-chart.svg"),
            ]
        ),
        end="",
    )
    command(
        [
            "mmdc",
            "-q",
            "-p",
            str(HERE / "puppeteer.json"),
            "-c",
            str(HERE / "mermaid.json"),
            "-i",
            str(HERE / "fixtures/review-sequence.mmd"),
            "-o",
            str(raw / "review-sequence.svg"),
        ]
    )
    command(
        [
            "node",
            str(HERE / "normalize_mermaid.cjs"),
            str(raw / "review-sequence.svg"),
            str(output / "review-sequence.svg"),
        ]
    )
    parameters = json.loads((HERE / "fixtures/plate.json").read_text())
    defines = []
    for key, name in {
        "width": "width_mm",
        "height": "height_mm",
        "thickness": "thickness_mm",
        "hole_diameter": "hole_diameter_mm",
        "hole_pitch": "hole_pitch_mm",
        "facets": "$fn",
    }.items():
        defines += ["-D", f"{name}={parameters[key]}"]
    command(
        [
            "openscad",
            *defines,
            "-D",
            'view="projection"',
            "-o",
            str(raw / "plate.svg"),
            str(HERE / "fixtures/plate.scad"),
        ]
    )
    command(
        [
            "openscad",
            *defines,
            "--export-format",
            "asciistl",
            "-o",
            str(output / "plate.stl"),
            str(HERE / "fixtures/plate.scad"),
        ]
    )
    stl = output / "plate.stl"
    stl.write_text(order_facets(stl.read_text(encoding="ascii")), encoding="ascii")
    mesh = check_mesh(stl)
    command(
        [
            sys.executable,
            str(HERE / "normalize_cad.py"),
            str(raw / "plate.svg"),
            str(HERE / "fixtures/plate.json"),
            str(CAP / "docs/design-system/tokens.json"),
            str(output / "plate.svg"),
        ]
    )
    plate_html = '<!doctype html><html lang="en"><meta charset="utf-8"><title>Synthetic plate revision A</title><style>@page {size:A4 landscape;margin:20mm}body {margin:0}img {width:250mm;height:auto}</style><img src="plate.svg" alt="Synthetic plate revision A, dimensions in millimetres. Model only; physical fit unqualified."></html>\n'
    (output / "plate.html").write_text(plate_html, encoding="utf-8")
    command(["weasyprint", str(output / "plate.html"), str(output / "plate.pdf")])
    for pdf in ("portfolio.pdf", "plate.pdf"):
        print(
            command([sys.executable, str(REPORT / "qa_pdf.py"), str(output / pdf)]),
            end="",
        )
    # This receipt is deterministic and describes model assertions, not a live
    # qualification. Raw SVG and logs remain outside publication output globs.
    receipt = {
        "qualified_image_reference": json.loads(
            (HERE / "runtime-lock.json").read_text()
        )["qualified_image"],
        "mesh": mesh,
        "outputs": {
            str(p.relative_to(output_root)): sha256(p)
            for p in sorted(output.rglob("*"))
            if p.is_file()
        },
    }
    (output_root / "render-receipt.json").write_text(
        json.dumps(receipt, indent=2, sort_keys=True) + "\n"
    )
    print(
        f"PASS: {len(receipt['outputs'])} outputs; actual Graphviz, Mermaid CLI and OpenSCAD; static geometry only"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--probe-runtime", action="store_true")
    choice.add_argument("--output-root", type=Path)
    args = parser.parse_args()
    try:
        if args.probe_runtime:
            print(json.dumps(runtime_profile(), indent=2, sort_keys=True))
        else:
            render(args.output_root)
    except (
        OSError,
        ValueError,
        KeyError,
        RuntimeError,
        subprocess.SubprocessError,
    ) as exc:
        parser.exit(1, f"fixture replay failed: {exc}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
