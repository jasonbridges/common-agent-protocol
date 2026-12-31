#!/usr/bin/env python3
"""Render a source-validated engineering portfolio to accessible HTML and optional PDF.

Generates a deterministic status SVG from enumerated items rather than inferred
percentages. No network access. Requires only Python stdlib for HTML/SVG; optional
WeasyPrint for PDF.
"""

from __future__ import annotations

import argparse
import datetime as dt
import html
import json
import os
import re
import shutil
import subprocess
import sys
import textwrap
from pathlib import Path

from validate_snapshot import SnapshotError, chart_label_lines, counts, load_snapshot

ROOT = Path(__file__).resolve().parents[1]
THEME = json.loads((ROOT / "assets" / "theme-tokens.json").read_text(encoding="utf-8"))
# Shared status semantics have one source of truth; this skill owns only
# report-specific layout and typography.
COMMON_THEME = json.loads(
    (ROOT.parents[1] / "docs/design-system/tokens.json").read_text(encoding="utf-8")
)["themes"]["light"]
COLOR = THEME["color"]
COLOR["ink"] = COMMON_THEME["text"]
COLOR["surface"] = COMMON_THEME["canvas"]
for _role in (
    "complete",
    "in_flight",
    "blocked",
    "not_started",
    "unknown",
    "denied",
    "candidate",
    "isolated",
):
    _shared = COMMON_THEME["planned" if _role == "not_started" else _role]
    COLOR[_role] = _shared["text"]
    COLOR[_role + "_fill"] = _shared["background"]
ORDER = ["complete", "in_flight", "blocked", "not_started", "unknown"]
LABELS = THEME["semantics"]


def E(text: object) -> str:
    return html.escape(str(text), quote=True)


def link(url: str, label: str) -> str:
    return f'<a href="{E(url)}">{E(label)}</a>'


def chip(status: str) -> str:
    return f'<span class="chip chip-{E(status)}">{E(LABELS[status])}</span>'


def chart_svg(data: dict) -> str:
    """Count-scaled SVG; each count remains visible and accessible without HTML."""
    projects = data["projects"]
    height = 125 + 110 * len(projects)
    width = 1040
    sums = counts(data)
    maximum = max(len(p["work_items"]) for p in projects)
    breakdowns = [
        p["name"]
        + ": "
        + ", ".join(f"{LABELS[status]} {sums[p['id']][status]}" for status in ORDER)
        + f"; total {len(p['work_items'])}"
        for p in projects
    ]
    svg = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="img" aria-labelledby="status-chart-title status-chart-desc">',
        '<title id="status-chart-title">Portfolio work item counts by project</title>',
        '<desc id="status-chart-desc">Common count scale, one item is the same width in every project. '
        + E("; ".join(breakdowns))
        + "</desc>",
        f'<rect width="{width}" height="{height}" fill="{COLOR["surface"]}"/>',
    ]
    for j, status in enumerate(ORDER):
        x = 260 + j * 156
        svg.append(
            f'<rect x="{x}" y="25" width="15" height="15" fill="{COLOR[status]}"/>'
        )
        svg.append(
            f'<text x="{x + 22}" y="38" font-size="17" fill="{COLOR["ink"]}" font-family="DejaVu Sans">{E(LABELS[status])}</text>'
        )
    unit_width = 660.0 / maximum
    for i, p in enumerate(projects):
        y = 88 + i * 110
        n = len(p["work_items"])
        label = p.get("chart_label", p["name"])
        for k, line in enumerate(chart_label_lines(label) or [label]):
            svg.append(
                f'<text x="12" y="{y + 12 + k * 24}" font-size="19" fill="{COLOR["ink"]}" font-weight="bold" font-family="DejaVu Sans">{E(line)}</text>'
            )
        xpos = 260.0
        for j, status in enumerate(ORDER):
            value = sums[p["id"]][status]
            w = unit_width * value
            if value:
                svg.append(
                    f'<rect x="{xpos:.2f}" y="{y - 7}" width="{w:.2f}" height="32" fill="{COLOR[status]}"/>'
                )
                if w >= 28:
                    svg.append(
                        f'<text x="{xpos + w / 2:.2f}" y="{y + 15}" text-anchor="middle" font-size="16" fill="#FFFFFF" font-weight="bold" font-family="DejaVu Sans">{value}</text>'
                    )
            xpos += w
            # Minority categories are printed even when the segment is tiny.
            svg.append(
                f'<text x="{260 + (j % 3) * 222}" y="{y + 52 + (j // 3) * 27}" font-size="19" fill="{COLOR["ink"]}" font-family="DejaVu Sans">{E(LABELS[status])}: {value}</text>'
            )
        svg.append(
            f'<text x="945" y="{y + 14}" font-size="16" fill="{COLOR["muted"]}" font-family="DejaVu Sans">{n} items</text>'
        )
    svg.append("</svg>")
    return "\n".join(svg)


def item_state(item: dict) -> str:
    """Retain delivery status, qualification stage, and evidence separately."""
    return f"{item['status']} · {item['stage']} · {item['evidence_level']}"


def differences(
    current: dict, previous: dict | None
) -> list[tuple[str, str, str, str]] | None:
    if previous is None:
        return None
    prev = {
        f"{p['id']}/{i['id']}": i for p in previous["projects"] for i in p["work_items"]
    }
    cur = {
        f"{p['id']}/{i['id']}": i for p in current["projects"] for i in p["work_items"]
    }
    out = []
    for k in sorted(set(cur) | set(prev)):
        if k not in prev:
            out.append((k, "not in prior snapshot", item_state(cur[k]), "added scope"))
        elif k not in cur:
            out.append(
                (k, item_state(prev[k]), "not in current snapshot", "removed scope")
            )
        else:
            changed = [
                field
                for field in ("status", "stage", "evidence_level")
                if cur[k][field] != prev[k][field]
            ]
            if changed:
                out.append(
                    (
                        k,
                        item_state(prev[k]),
                        item_state(cur[k]),
                        ", ".join(changed) + " transition",
                    )
                )
    return out


def render_html(
    data: dict, previous: dict | None = None, diagrams: dict[str, str] | None = None
) -> str:
    count = counts(data)
    r = data["report"]
    diagrams = diagrams or {}
    styles = f"""
@page {{ size:Letter; margin:0.57in 0.59in; @bottom-right{{content:counter(page);font:9pt DejaVu Sans;color:{COLOR["muted"]};}} }}
*{{ box-sizing:border-box; }}
html{{background:{COLOR["surface"]};color:{COLOR["ink"]};}}
body{{font:10.4pt/1.46 DejaVu Sans,Arial,sans-serif;margin:0;hyphens:none;word-break:normal;overflow-wrap:normal;}}
h1{{font-size:25pt;line-height:1.12;margin:8px 0 9px;}}
h2{{font-size:16.5pt;line-height:1.25;margin:17px 0 8px;break-after:avoid;}}
h3{{font-size:12pt;margin:13px 0 6px;break-after:avoid;}}
a{{color:#1558B0;text-decoration:none;}}
header{{background:{COLOR["surface_alt"]};border:1px solid {COLOR["line"]};border-radius:12px;padding:17px 20px;}}
.kicker{{text-transform:uppercase;letter-spacing:.10em;color:{COLOR["in_flight"]};font-weight:bold;font-size:9pt;}}
.meta{{display:block;color:{COLOR["muted"]};font-size:9pt;}}
.meta > div{{display:inline-block;margin-right:18px;margin-bottom:4px;}}
.meta b{{color:{COLOR["ink"]};}}
.evidence{{border-top:1px solid {COLOR["line"]};padding-top:8px;margin-top:9px;color:{COLOR["muted"]};font-size:9pt;}}
.panel{{border:1px solid {COLOR["line"]};border-radius:10px;padding:12px 14px;margin:10px 0;background:white;break-inside:auto;}}
.kpis{{display:flex;}}
.kpi:not(:last-child){{margin-right:8px;}}
.kpi{{flex:1;min-width:0;padding:12px;border:1px solid {COLOR["line"]};border-radius:10px;}}
.kpi .value{{font-size:24pt;font-weight:800;line-height:1.1;}}
.kpi .label{{font-size:9pt;color:{COLOR["muted"]};}}
.chip{{display:inline-block;white-space:nowrap;word-break:keep-all;overflow-wrap:normal;hyphens:none;border-radius:999px;padding:3px 9px;font-size:9pt;font-weight:bold;line-height:1.15;}}
.chip-complete{{background:{COLOR["complete_fill"]};color:{COLOR["complete"]};}}
.chip-in_flight{{background:{COLOR["in_flight_fill"]};color:{COLOR["in_flight"]};}}
.chip-blocked{{background:{COLOR["blocked_fill"]};color:{COLOR["blocked"]};}}
.chip-not_started{{background:{COLOR["not_started_fill"]};color:{COLOR["not_started"]};}}
.chip-unknown{{background:{COLOR["unknown_fill"]};color:{COLOR["unknown"]};}}
.figure{{border:1px solid {COLOR["line"]};border-radius:10px;padding:12px;margin:10px 0;break-inside:avoid;}}
.figure svg{{width:100%;height:auto;display:block;}}
.caption{{color:{COLOR["muted"]};font-size:9pt;margin-top:7px;}}
table{{width:100%;border-collapse:collapse;font-size:9.4pt;}}
th,td{{text-align:left;vertical-align:top;padding:7px 8px;border-top:1px solid {COLOR["line"]};}}
th{{color:{COLOR["muted"]};font-size:8.7pt;text-transform:uppercase;letter-spacing:.02em;}}
tr{{break-inside:avoid;}}
footer{{border-top:1px solid {COLOR["line"]};margin-top:17px;padding-top:8px;color:{COLOR["muted"]};font-size:8.5pt;}}
@media print{{.projects-heading{{break-before:page;}}}}
@media screen and (max-width:750px){{body{{padding:10px;}}.kpis{{flex-wrap:wrap;}}.kpi{{min-width:40%;}}table{{font-size:8.7pt;}}.figure{{overflow-x:auto;}}.figure svg{{min-width:610px;}}}}
"""
    totals = {s: sum(t[s] for t in count.values()) for s in ORDER}
    total = sum(totals.values())
    out = [
        '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">',
        f"<title>{E(r['title'])} - {E(r['as_of'][:10])}</title><style>{styles}</style></head><body>",
        "<header>",
        '<div class="kicker">Weekly engineering portfolio</div>',
        f"<h1>{E(r['title'])}</h1>",
        f"<p>{E(r['verdict'])}</p>",
        f'<div class="meta"><div><b>Repository:</b> {E(r["repository"])}</div><div><b>Window:</b> {E(r["window_start"])} to {E(r["window_end"])}</div><div><b>As of:</b> {E(r["as_of"])}</div><div><b>Audience:</b> {E(r["audience"])}</div></div>',
        f'<div class="evidence"><b>Scope selection:</b> {E(r["selection_rationale"])}. Source-only evidence never implies live deployment.</div></header>',
        '<h2>Executive dashboard</h2><div class="kpis">',
    ]
    for s in ORDER:
        out.append(
            f'<div class="kpi">{chip(s)}<div class="value">{totals[s]}</div><div class="label">of {total} tracked work items</div></div>'
        )
    out.append("</div>")
    out.append(
        '<div class="figure"><b>Figure 1. Project delivery status</b>'
        + chart_svg(data)
        + '<p class="caption">Raw item counts with explicit denominators; status is the stated stage, not an estimate of effort-weighted completion.</p></div>'
    )
    d = differences(data, previous)
    out.append("<h2>Weekly delta</h2>")
    if d is None:
        out.append(
            "<p>No comparable prior snapshot is available. Changes from last week cannot be calculated.</p>"
        )
    elif not d:
        out.append(
            "<p>No status or qualification transitions across stable work-item IDs. New commits/reviews might still have changed evidence.</p>"
        )
    else:
        out.append(
            "<table><thead><tr><th>Work item</th><th>Previous</th><th>Current</th><th>Change</th></tr></thead><tbody>"
        )
        for k, old, new, why in d:
            out.append(
                f"<tr><td>{E(k)}</td><td>{E(old.replace('_', ' '))}</td><td>{E(new.replace('_', ' '))}</td><td>{E(why.replace('_', ' '))}</td></tr>"
            )
        out.append("</tbody></table>")
    out.append('<h2 class="projects-heading">Major projects and milestones</h2>')
    figure_number = 2
    for p in data["projects"]:
        pc = count[p["id"]]
        out.append(
            f'<section class="panel"><h3>{E(p["name"])} · {E(p["milestone"])} · {E(p["priority"])}</h3>'
        )
        out.append(f"<p>{E(p['summary'])}</p>")
        out.append(
            "<p><b>Status:</b> "
            + ", ".join(f"{E(LABELS[s])}: <b>{pc[s]}</b>" for s in ORDER)
            + " · <b>"
            + str(len(p["work_items"]))
            + " total</b></p>"
        )
        out.append(
            "<table><thead><tr><th>Deliverable</th><th>Status / qualification</th><th>Verified evidence / next gate</th></tr></thead><tbody>"
        )
        for it in p["work_items"]:
            detail = E(it["evidence"]) + " " + E(it["next_step"])
            if it["status"] == "blocked":
                detail += " <b>Blocker:</b> " + E(it["blocker"])
            detail += f" <b>Observed:</b> {E(it['observed_at'])}"
            detail += " " + link(it["source_url"], "Source")
            qualified = (
                f'{chip(it["status"])}<div class="caption">'
                f"Stage: {E(it['stage'])} | Evidence: {E(it['evidence_level'].replace('_', ' '))}</div>"
            )
            out.append(
                f"<tr><td>{E(it['title'])}</td><td>{qualified}</td><td>{detail}</td></tr>"
            )
        out.append("</tbody></table>")
        if p["id"] in diagrams:
            out.append(
                f'<div class="figure"><b>Figure {figure_number}. Delivery dependencies — '
                + E(p["name"])
                + "</b>"
                + diagrams[p["id"]]
                + '<p class="caption">Arrows are delivery prerequisites, not authorization or proof of operational readiness. Source-controlled DOT and generated SVG accompany this report.</p></div>'
            )
            figure_number += 1
        out.append(f"<p><b>Decision requested:</b> {E(p['decision_needed'])}</p>")
        if p.get("metrics"):
            measurements = []
            for m in p["metrics"]:
                ratio = (
                    f"; ratio={E(m['numerator'])}/{E(m['denominator'])}"
                    if "numerator" in m and "denominator" in m
                    else ""
                )
                measurements.append(
                    f"{E(m['name'])}: <b>{E(m['value'])} {E(m['unit'])}</b> "
                    f"(n={E(m['sample_size'])}{ratio}; observed {E(m['observed_at'])}; "
                    f"{link(m['source_url'], 'source')})"
                )
            out.append(
                "<p><b>Observed measurements:</b> " + " · ".join(measurements) + "</p>"
            )
        if p.get("dependencies"):
            deps = ", ".join(
                f"{E(e['from'])} → {E(e['to'])}" for e in p["dependencies"]
            )
            out.append(
                "<p><b>Recorded delivery dependencies:</b> "
                + deps
                + " (not runtime authorization arrows).</p>"
            )
        if p.get("risks"):
            out.append("<ul>")
            for risk in p["risks"]:
                out.append(
                    f"<li><b>Risk:</b> {E(risk['description'])}. <b>Mitigation:</b> {E(risk['mitigation'])} ({link(risk['source_url'], 'source')})</li>"
                )
            out.append("</ul>")
        out.append("</section>")
    if data.get("highlights"):
        out.append("<h2>Evidence-backed highlights</h2><ul>")
        for h in data["highlights"]:
            out.append(
                f"<li><b>{E(h['title'])}:</b> {E(h['detail'])} ({link(h['source_url'], 'source')})</li>"
            )
        out.append("</ul>")
    if data.get("decisions"):
        out.append(
            "<h2>Director decisions and next actions</h2><table><thead><tr><th>Question</th><th>Recommendation</th><th>Owner</th><th>Reference</th></tr></thead><tbody>"
        )
        for d in data["decisions"]:
            out.append(
                f"<tr><td>{E(d['question'])}</td><td>{E(d['recommended_action'])}</td><td>{E(d['owner'])}</td><td>{link(d['source_url'], 'source')}</td></tr>"
            )
        out.append("</tbody></table>")
    out.append(
        "<footer>Point-in-time evidence. Status colors describe delivery, not access/trust. Charts count explicitly enumerated work items; no live qualification, formal reviewer approval or throughput improvement is inferred from source preparation. Figures and security-sensitive diagrams require manual rendered QA before sending.</footer></body></html>"
    )
    return "\n".join(out)


def _dot_str(value: str) -> str:
    return json.dumps(value, ensure_ascii=False)


def graphviz_version() -> str:
    """Read the exact version from the selected executable; never guess a pin."""
    if not shutil.which("dot"):
        raise RuntimeError(
            "Graphviz unavailable; cannot reproduce requested dependency figures"
        )
    observed = subprocess.run(
        ["dot", "-V"],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=True,
        timeout=30,
    ).stdout.strip()
    match = re.search(r"graphviz version ([^\s]+)", observed, re.IGNORECASE)
    if not match:
        raise RuntimeError(f"unrecognized Graphviz version: {observed}")
    return match[1]


def accessible_dependency_svg(
    svg: str, question: str, description: str, prefix: str = "diagram"
) -> str:
    """Normalize Graphviz's inert SVG and add explicit accessible metadata."""
    svg = re.sub(r"<\?xml.*?\?>", "", svg, flags=re.DOTALL)
    # Graphviz emits a public SVG DTD. Do not permit an internal entity subset.
    svg = re.sub(
        r"<!DOCTYPE\s+svg\s+PUBLIC\s+[^>\[]+>", "", svg, count=1, flags=re.DOTALL
    )
    if re.search(r"<!\s*(?:DOCTYPE|ENTITY)\b", svg, re.IGNORECASE):
        raise RuntimeError("unsupported Graphviz SVG declaration")
    if not re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_-]*", prefix):
        raise RuntimeError("invalid Graphviz SVG identifier prefix")
    # Newer Graphviz releases add this inert attribute, which the strict SVG
    # subset does not include. Release 2.43.0 does not emit it.
    svg = svg.replace(' xml:space="preserve"', "")
    # Multiple dependency diagrams can share one report DOM. Namespace every
    # Graphviz ID, including node/edge IDs, before adding accessible references.
    svg = re.sub(r'\bid="([^"]+)"', lambda m: f'id="{prefix}-{E(m[1])}"', svg)
    label = f'<title id="{prefix}-title">' + E(question) + "</title>"
    label += f'<desc id="{prefix}-description">' + E(description) + "</desc>"
    svg, count = re.subn(
        r"<svg\b",
        f'<svg role="img" aria-labelledby="{prefix}-title {prefix}-description"',
        svg,
        count=1,
    )
    if count != 1:
        raise RuntimeError("Graphviz SVG root missing")
    svg, count = re.subn(
        r"(<svg\b[^>]*>)", lambda m: m[1] + "\n" + label, svg, count=1, flags=re.DOTALL
    )
    if count != 1:
        raise RuntimeError("Graphviz SVG start tag missing")
    return svg


def render_dependency_diagrams(
    data: dict, output: Path, expected_version: str | None = None
) -> dict[str, str]:
    """Generate DOT+SVG only when a consumer explicitly pins Graphviz."""
    if expected_version is None:
        return {}
    version = graphviz_version()
    if version != expected_version:
        raise RuntimeError(
            f"Graphviz version mismatch: expected {expected_version}, found {version}"
        )
    diagram_dir = output.with_suffix("")
    diagrams = {}
    for p in data["projects"]:
        deps = p.get("dependencies", [])
        if not deps:
            continue
        local = {i["id"]: i for i in p["work_items"]}
        relevant = {d["from"] for d in deps} | {d["to"] for d in deps}
        if len(relevant) > 7:
            continue  # split into focused diagrams during manual model review
        dot = [
            f"// Renderer: {version}",
            "digraph dependencies {",
            'graph [rankdir=LR, splines=ortho, outputorder=edgesfirst, bgcolor="#FFFFFF", pad="0.3", nodesep="0.45", ranksep="0.45", fontname="DejaVu Sans", fontsize=17];',
            'node [shape=box, style="rounded,filled", fontname="DejaVu Sans", fontsize=17, margin="0.21,0.17", penwidth=1.5];',
            'edge [color="#64748B", penwidth=1.7, arrowsize=0.75];',
        ]
        for id in sorted(relevant):
            item = local[id]
            role = item["status"]
            label = "\n".join(
                textwrap.wrap(
                    item["title"],
                    width=18,
                    break_long_words=False,
                    break_on_hyphens=False,
                )
                + [LABELS[role]]
            )
            dot.append(
                f"{_dot_str(id)} [label={_dot_str(label)}, fillcolor={_dot_str(COLOR[role + '_fill'])}, color={_dot_str(COLOR[role])}, fontcolor={_dot_str(COLOR['ink'])}];"
            )
        for dep in deps:
            dot.append(
                f"{_dot_str(dep['from'])} -> {_dot_str(dep['to'])} [tailport=e, headport=w];"
            )
        dot.append("}")
        diagram_dir.mkdir(parents=True, exist_ok=True)
        dot_path = diagram_dir / f"{p['id']}-dependencies.dot"
        svg_path = diagram_dir / f"{p['id']}-dependencies.svg"
        source = "\n".join(dot) + "\n"
        dot_path.write_text(source, encoding="utf-8")
        result = subprocess.run(
            ["dot", "-Tsvg"],
            input=source,
            text=True,
            capture_output=True,
            check=True,
            timeout=30,
        )
        desc = (
            "Dependency graph for "
            + p["name"]
            + "; arrows are delivery prerequisites, not authorization"
        )
        svg = accessible_dependency_svg(
            result.stdout, "What must precede delivery?", desc, "dependency-" + p["id"]
        )
        svg_path.write_text(svg, encoding="utf-8")
        diagrams[p["id"]] = svg
    return diagrams


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("snapshot", type=Path)
    p.add_argument("--previous", type=Path)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--pdf", type=Path)
    p.add_argument(
        "--chart-output",
        type=Path,
        help="Write the accessible status SVG separately for manifest/replay checks",
    )
    p.add_argument(
        "--graphviz-version",
        help="Exact pinned Graphviz version; omit to skip dependency rendering",
    )
    a = p.parse_args()
    try:
        now = load_snapshot(a.snapshot)
        prev = load_snapshot(a.previous) if a.previous else None
        diagrams = render_dependency_diagrams(now, a.output, a.graphviz_version)
        if not a.graphviz_version:
            print("Dependency SVG rendering omitted: no Graphviz version pin supplied")
        html_txt = render_html(now, prev, diagrams)
        a.output.parent.mkdir(parents=True, exist_ok=True)
        a.output.write_text(html_txt, encoding="utf-8")
        if a.chart_output:
            a.chart_output.parent.mkdir(parents=True, exist_ok=True)
            a.chart_output.write_text(chart_svg(now) + "\n", encoding="utf-8")
        if a.pdf:
            try:
                from weasyprint import HTML
            except ImportError:
                raise RuntimeError(
                    "WeasyPrint not installed; HTML created but PDF not produced"
                )
            a.pdf.parent.mkdir(parents=True, exist_ok=True)
            # FontTools otherwise writes wall-clock timestamps into subset
            # fonts. Use this snapshot's explicit as-of date for reproducible
            # PDF bytes, then restore the caller's environment.
            previous_epoch = os.environ.get("SOURCE_DATE_EPOCH")
            os.environ["SOURCE_DATE_EPOCH"] = str(
                int(dt.datetime.fromisoformat(now["report"]["as_of"]).timestamp())
            )
            try:
                HTML(string=html_txt, base_url=str(a.output.parent)).write_pdf(
                    str(a.pdf)
                )
            finally:
                if previous_epoch is None:
                    os.environ.pop("SOURCE_DATE_EPOCH", None)
                else:
                    os.environ["SOURCE_DATE_EPOCH"] = previous_epoch
    except (
        SnapshotError,
        OSError,
        ValueError,
        RuntimeError,
        subprocess.SubprocessError,
    ) as e:
        print(f"FAILED: {e}", file=sys.stderr)
        return 1
    print("PASS: rendered", a.output, "PDF", a.pdf or "(not requested)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
