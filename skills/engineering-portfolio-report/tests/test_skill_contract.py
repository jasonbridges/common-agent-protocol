"""Offline positive and adversarial controls for the weekly report skill."""

from __future__ import annotations

import copy
import json
import sys
import unittest
from decimal import Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from render_report import (  # noqa: E402
    THEME,
    accessible_dependency_svg,
    chart_svg,
    differences,
    graphviz_version,
    render_dependency_diagrams,
    render_html,
)
from validate_snapshot import (  # noqa: E402
    SnapshotError,
    chart_label_lines,
    counts,
    load_snapshot,
    validate_snapshot,
)


class SkillContractTests(unittest.TestCase):
    def setUp(self) -> None:
        self.data = json.loads(
            (ROOT / "examples" / "synthetic-snapshot.json").read_text(encoding="utf-8")
        )

    def rejects(self, change, needle: str) -> None:
        bad = copy.deepcopy(self.data)
        change(bad)
        with self.assertRaises(SnapshotError) as ctx:
            validate_snapshot(bad)
        self.assertIn(needle, str(ctx.exception))

    def test_status_chip_colors_meet_wcag_aa_contrast(self) -> None:
        def luminance(h: str) -> float:
            values = [int(h[k : k + 2], 16) / 255 for k in (1, 3, 5)]
            channel = [
                v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
                for v in values
            ]
            return 0.2126 * channel[0] + 0.7152 * channel[1] + 0.0722 * channel[2]

        c = THEME["color"]
        for key in (
            "complete",
            "in_flight",
            "blocked",
            "not_started",
            "unknown",
            "denied",
            "candidate",
            "isolated",
        ):
            with self.subTest(key=key):
                fg, bg = sorted(
                    (luminance(c[key]), luminance(c[key + "_fill"])), reverse=True
                )
                self.assertGreaterEqual((fg + 0.05) / (bg + 0.05), 4.5)

    def test_long_project_name_requires_short_chart_label(self) -> None:
        self.rejects(
            lambda d: d["projects"][0].update(
                name="Very Long Engineering Program That Cannot Fit A Chart"
            ),
            "chart_label",
        )

    def test_dependency_diagram_has_source_and_normal_orthogonal_ports(self) -> None:
        import shutil
        import tempfile

        if shutil.which("dot") is None:
            self.skipTest("Graphviz unavailable in isolated environment")
        with tempfile.TemporaryDirectory() as td:
            generated = render_dependency_diagrams(
                self.data, Path(td) / "report.html", graphviz_version()
            )
            self.assertIn("project-orion", generated)
            dot = (Path(td) / "report" / "project-orion-dependencies.dot").read_text()
            svg = (Path(td) / "report" / "project-orion-dependencies.svg").read_text()
            self.assertIn("splines=ortho", dot)
            self.assertIn("tailport=e, headport=w", dot)
            self.assertIn("Gateway model", svg)
            self.assertIn("In flight", svg)
            self.assertIn('role="img"', svg)

    def test_common_item_scale_and_small_status_count(self) -> None:
        import re
        from xml.etree import ElementTree as ET

        data = copy.deepcopy(self.data)
        template = copy.deepcopy(data["projects"][0]["work_items"][0])
        cohort = data["projects"][0]
        cohort["work_items"] = []
        for i in range(75):
            item = copy.deepcopy(template)
            item["id"] = f"item-{i:03d}"
            item["status"] = "blocked" if i == 74 else "in_flight"
            cohort["work_items"].append(item)
        svg = chart_svg(data)
        root = ET.fromstring(svg)
        desc = root.find("{http://www.w3.org/2000/svg}desc").text
        self.assertIn("Blocked 1", desc)
        self.assertIn("In flight 74", desc)
        self.assertIn("Blocked: 1", svg)
        self.assertIn("Complete: 0", svg)
        rects = [
            float(v)
            for v in re.findall(r'<rect x="[0-9.]+" y="81" width="([0-9.]+)"', svg)
        ]
        self.assertEqual(len(rects), 2)
        self.assertAlmostEqual(rects[0] / rects[1], 74.0, delta=0.1)
        self.assertIn("Common count scale", desc)

    def test_reserved_slug_does_not_duplicate_svg_ids(self) -> None:
        import re
        import shutil
        import tempfile

        data = copy.deepcopy(self.data)
        data["projects"][0]["id"] = "status-chart"
        if shutil.which("dot") is None:
            self.skipTest("Graphviz unavailable")
        with tempfile.TemporaryDirectory() as work:
            diagrams = render_dependency_diagrams(
                data, Path(work) / "report.html", graphviz_version()
            )
            self.assertIn("status-chart", diagrams)
            self.assertIn(
                'id="dependency-status-chart-title"', diagrams["status-chart"]
            )
            ids = re.findall(
                r'\bid="([^"]+)"', diagrams["status-chart"] + chart_svg(data)
            )
            self.assertEqual(len(ids), len(set(ids)))

    def test_unpinned_dependency_render_is_not_executed(self) -> None:
        from unittest.mock import patch

        with patch(
            "render_report.subprocess.run",
            side_effect=AssertionError("unexpected render"),
        ):
            self.assertEqual(
                {}, render_dependency_diagrams(self.data, Path("unused.html"))
            )

    def test_graphviz_svg_accessibility_and_dtd_rejection(self) -> None:
        raw = '<svg xmlns="http://www.w3.org/2000/svg"><g/></svg>'
        result = accessible_dependency_svg(raw, "Question?", "A & B")
        self.assertIn('aria-labelledby="diagram-title diagram-description"', result)
        self.assertIn('<desc id="diagram-description">A &amp; B</desc>', result)
        with self.assertRaisesRegex(
            RuntimeError, "unsupported Graphviz SVG declaration"
        ):
            accessible_dependency_svg(
                '<!DOCTYPE svg [<!ENTITY x SYSTEM "file:///tmp/x">]>' + raw, "Q?", "A"
            )

    def test_synthetic_example_is_valid_and_counted_once(self) -> None:
        self.assertEqual([], validate_snapshot(self.data))
        by_project = counts(self.data)
        self.assertEqual(by_project["project-orion"]["complete"], 1)
        self.assertEqual(by_project["project-orion"]["in_flight"], 1)
        self.assertEqual(by_project["project-orion"]["not_started"], 1)
        self.assertEqual(by_project["project-atlas"]["blocked"], 1)
        self.assertEqual(sum(sum(c.values()) for c in by_project.values()), 5)

    def test_stage_and_qualification_are_visible_and_compared(self) -> None:
        prior = copy.deepcopy(self.data)
        current = copy.deepcopy(self.data)
        item = current["projects"][0]["work_items"][0]
        item.update(stage="live", evidence_level="live_qualified")
        self.assertEqual([], validate_snapshot(current))
        old_html = render_html(prior)
        new_html = render_html(current, prior)
        self.assertNotEqual(old_html, new_html)
        self.assertIn("Stage: live", new_html)
        self.assertIn("Evidence: live qualified", new_html)
        self.assertIn("Observed:", new_html)
        changed = differences(current, prior)
        self.assertEqual(len(changed), 1)
        self.assertIn("stage, evidence_level transition", changed[0][3])
        self.assertIn("design", changed[0][1])
        self.assertIn("live", changed[0][2])
        self.assertIn("stage, evidence level transition", new_html)

    def test_status_unchanged_but_qualification_changed_reports_delta(self) -> None:
        prior = copy.deepcopy(self.data)
        current = copy.deepcopy(prior)
        current["projects"][0]["work_items"][1]["evidence_level"] = "unverified"
        self.assertEqual([], validate_snapshot(current))
        delta = differences(current, prior)
        self.assertEqual(len(delta), 1)
        self.assertEqual(delta[0][3], "evidence_level transition")
        self.assertIn("source only", render_html(prior))
        self.assertIn("unverified", render_html(current))

    def test_add_and_remove_scope_print_qualifications(self) -> None:
        previous = copy.deepcopy(self.data)
        current = copy.deepcopy(self.data)
        current["projects"][0]["work_items"] = current["projects"][0]["work_items"][1:]
        current["projects"][1]["work_items"].append(
            current["projects"][0]["work_items"].pop()
        )
        # The moved ID is now a new project/item key and one original scope disappeared.
        delta = differences(current, previous)
        self.assertTrue(any(e[-1] == "added scope" for e in delta))
        self.assertTrue(any(e[-1] == "removed scope" for e in delta))
        self.assertTrue(any("live" in e[2] for e in delta if e[-1] == "added scope"))

    def test_percentage_requires_both_counts(self) -> None:
        def mutate(d):
            d["projects"][0]["metrics"][0].update(value=95, unit="%")

        self.rejects(mutate, "percentage requires numerator and denominator")

    def test_percentage_contradiction_rejected(self) -> None:
        def mutate(d):
            d["projects"][0]["metrics"][0].update(
                value=95, unit="%", numerator=1, denominator=10
            )

        self.rejects(mutate, "percentage value inconsistent")

    def test_percentage_rejects_invalid_numeric_provenance(self) -> None:
        for key, bad in (
            ("numerator", True),
            ("numerator", float("nan")),
            ("numerator", float("inf")),
            ("denominator", 0),
            ("denominator", float("inf")),
            ("denominator", False),
        ):
            with self.subTest(key=key, bad=bad):

                def mutate(d, key=key, bad=bad):
                    d["projects"][0]["metrics"][0].update(
                        value=50, unit="%", numerator=1, denominator=2
                    )
                    d["projects"][0]["metrics"][0][key] = bad

                self.rejects(mutate, key)

    def test_percentage_bounds_and_displayed_precision(self) -> None:
        def bad(d):
            d["projects"][0]["metrics"][0].update(
                value=120, unit="%", numerator=6, denominator=5
            )

        self.rejects(bad, "percentage ratio/value out of bounds")
        good = copy.deepcopy(self.data)
        metric = good["projects"][0]["metrics"][0]
        metric.update(value=33.3, unit="%", numerator=1, denominator=3)
        self.assertEqual([], validate_snapshot(good))
        html_report = render_html(good)
        self.assertIn("33.3 %", html_report)
        self.assertIn("ratio=1/3", html_report)
        self.assertIn("observed 2026-11-10T11:00:00-08:00", html_report)

    def test_nonpercentage_optional_ratio_must_be_finite_paired(self) -> None:
        def mutate(d):
            d["projects"][0]["metrics"][0].update(numerator=1)

        self.rejects(mutate, "numerator and denominator must both be present")

    def test_source_only_cannot_be_called_complete(self) -> None:
        self.rejects(
            lambda d: d["projects"][0]["work_items"][1].update(status="complete"),
            "source-only cannot imply live qualification",
        )

    def test_live_complete_requires_live_qualification(self) -> None:
        self.rejects(
            lambda d: d["projects"][0]["work_items"][2].update(status="complete"),
            "complete live requires evidence_level=live_qualified",
        )

    def test_blocked_requires_a_real_blocker(self) -> None:
        self.rejects(
            lambda d: d["projects"][1]["work_items"][1].pop("blocker"),
            "blocker: required",
        )

    def test_missing_source_cannot_be_published(self) -> None:
        self.rejects(
            lambda d: d["projects"][0]["work_items"][0].pop("source_url"),
            "source_url: URL missing",
        )

    def test_missing_timezone_is_rejected(self) -> None:
        self.rejects(
            lambda d: d["report"].update(as_of="2026-11-11T10:00:00"),
            "missing timezone offset",
        )

    def test_duplicate_work_item_id_is_rejected(self) -> None:
        self.rejects(
            lambda d: d["projects"][0]["work_items"][1].update(id="design"),
            "duplicate item ID",
        )

    def test_metric_without_sample_is_rejected(self) -> None:
        self.rejects(
            lambda d: d["projects"][0]["metrics"][0].pop("sample_size"),
            "sample_size: positive integer",
        )

    def test_query_token_url_is_rejected(self) -> None:
        self.rejects(
            lambda d: d["projects"][0]["work_items"][0].update(
                source_url="https://example.invalid/issue?token=xyz"
            ),
            "secret-free HTTPS",
        )

    def test_future_evidence_is_rejected(self) -> None:
        self.rejects(
            lambda d: d["projects"][0]["work_items"][0].update(
                observed_at="2026-11-12T00:00:00-08:00"
            ),
            "future observation",
        )

    def test_render_has_legible_status_chips_citations_and_accessible_svg(self) -> None:
        s = render_html(self.data)
        self.assertIn("white-space:nowrap", s)
        self.assertIn("word-break:keep-all", s)
        self.assertIn('aria-labelledby="status-chart-title status-chart-desc"', s)
        self.assertIn("of 5 tracked work items", s)
        self.assertIn("No comparable prior snapshot", s)
        self.assertIn("https://example.invalid/pr/foundation", s)
        self.assertNotIn("<script", s.lower())

    def test_source_text_is_html_escaped_not_executed(self) -> None:
        d = copy.deepcopy(self.data)
        d["projects"][0]["summary"] = "<img src=x onerror=alert(1)>"
        s = render_html(d)
        self.assertIn("&lt;img src=x onerror=alert(1)&gt;", s)
        self.assertNotIn("<img src=x", s)

    def test_portfolio_svg_has_printed_denominators(self) -> None:
        svg = chart_svg(self.data)
        self.assertIn("<title", svg)
        self.assertIn("<desc", svg)
        self.assertIn("3 items", svg)
        self.assertIn("2 items", svg)

    def test_graphviz_version_mismatch_writes_no_outputs(self) -> None:
        import tempfile
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "report.html"
            with (
                patch("render_report.graphviz_version", return_value="2.43.0"),
                self.assertRaisesRegex(RuntimeError, "version mismatch"),
            ):
                render_dependency_diagrams(self.data, output, "9.0.0")
            self.assertEqual([], list(Path(directory).iterdir()))

    def test_multiple_graphviz_figures_have_distinct_embedded_ids(self) -> None:
        import re
        import shutil
        import tempfile

        if shutil.which("dot") is None:
            self.skipTest("Graphviz unavailable in isolated environment")
        data = copy.deepcopy(self.data)
        data["projects"][1]["dependencies"] = [{"from": "foundation", "to": "cache"}]
        with tempfile.TemporaryDirectory() as directory:
            diagrams = render_dependency_diagrams(
                data, Path(directory) / "report.html", graphviz_version()
            )
            ids = re.findall(r'\bid="([^"]+)"', render_html(data, diagrams=diagrams))
            self.assertEqual(len(ids), len(set(ids)))
            self.assertIn("dependency-project-orion-title", ids)
            self.assertIn("dependency-project-atlas-title", ids)

    def test_newer_graphviz_space_attribute_is_removed(self) -> None:
        svg = accessible_dependency_svg(
            '<svg><g id="a"><text xml:space="preserve" x="1">A</text></g></svg>',
            "Q?",
            "D",
        )
        self.assertNotIn("xml:space", svg)
        self.assertIn('<text x="1">A</text>', svg)

    def test_supplied_percentage_precision_survives_both_read_paths(self) -> None:
        import subprocess
        import tempfile

        script = ROOT / "scripts" / "validate_snapshot.py"
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "snapshot.json"
            for value, numerator, denominator, accepted in (
                ("33.3", 1, 3, True),
                ("33.33", 1, 3, True),
                ("33.30", 1, 3, False),
                ("33.34", 1, 3, False),
                ("33.333333", 1, 3, True),
                ("33.3333333", 1, 3, False),
                ("12.50", 1, 8, True),
                ("12.5", 1, 8, True),
                ("12.40", 1, 8, False),
                ("50.0", 1, 2, True),
                ("50", 1, 2, True),
                ("3.330e1", 1, 3, False),
                ("3.33E+1", 1, 3, True),
                ("1.250e1", 1, 8, True),
                ("1e1", 1, 10, True),
                ("1e1", 1, 8, False),
            ):
                data = copy.deepcopy(self.data)
                data["projects"][0]["metrics"] = [
                    {
                        "name": "Share",
                        "value": "@VALUE@",
                        "unit": "%",
                        "numerator": numerator,
                        "denominator": denominator,
                        "observed_at": data["report"]["as_of"],
                        "source_url": data["projects"][0]["work_items"][0][
                            "source_url"
                        ],
                        "sample_size": denominator,
                    }
                ]
                path.write_text(json.dumps(data).replace('"@VALUE@"', value))
                with self.subTest(value=value):
                    run = subprocess.run(
                        [sys.executable, "-B", str(script), str(path)],
                        capture_output=True,
                        text=True,
                    )
                    self.assertEqual(0 if accepted else 1, run.returncode, run.stderr)
                    if accepted:
                        loaded = copy.deepcopy(load_snapshot(path))
                        shown = format(Decimal(value), "f")
                        self.assertIn(f"<b>{shown} %</b>", render_html(loaded))
                    else:
                        with self.assertRaisesRegex(SnapshotError, "percentage"):
                            load_snapshot(path)

    def test_chart_labels_wrap_inside_the_name_column(self) -> None:
        self.assertEqual(["Project Orion"], chart_label_lines("Project Orion"))
        self.assertEqual(
            ["Customer Billing", "Migration"],
            chart_label_lines("Customer Billing Migration"),
        )
        self.assertIsNone(chart_label_lines("Internationalization"))
        self.assertIsNone(chart_label_lines("one two three four " * 4))
        data = json.loads(
            (
                ROOT.parents[1]
                / "docs/design-system/qualification/fixtures/portfolio.json"
            ).read_text()
        )
        data["projects"][0]["chart_label"] = "x" * 74
        with self.assertRaisesRegex(SnapshotError, "chart_label"):
            validate_snapshot(data)
        data["projects"][0]["chart_label"] = "Customer Billing Migration"
        svg = chart_svg(data)
        self.assertIn(">Customer Billing</text>", svg)
        self.assertIn(">Migration</text>", svg)

    def test_actual_graphviz_segments_and_ports_are_normal(self) -> None:
        import re
        import shutil
        import tempfile
        from xml.etree import ElementTree as ET

        if shutil.which("dot") is None:
            self.skipTest("Graphviz unavailable in isolated environment")
        if graphviz_version() != "2.43.0":
            self.skipTest("port geometry is qualified with Graphviz 2.43.0 only")
        fixture = (
            ROOT.parents[1] / "docs/design-system/qualification/fixtures/portfolio.json"
        )
        with tempfile.TemporaryDirectory() as directory:
            diagrams = render_dependency_diagrams(
                json.loads(fixture.read_text()),
                Path(directory) / "report.html",
                graphviz_version(),
            )
            root = ET.fromstring(diagrams["project-orion"])
            edges = [node for node in root.iter() if node.get("class") == "edge"]
            self.assertEqual(5, len(edges))
            for edge in edges:
                geometry = edge.find("{http://www.w3.org/2000/svg}path").get("d")
                self.assertFalse(re.sub(r"[MC0-9.,\s-]", "", geometry), geometry)
                points = []
                for kind, body in re.findall(r"([MC])([^MC]+)", geometry):
                    values = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", body)]
                    current = list(zip(values[::2], values[1::2], strict=True))
                    if kind == "C":
                        span = [points[-1], *current]
                        self.assertTrue(
                            len({p[0] for p in span}) == 1
                            or len({p[1] for p in span}) == 1,
                            geometry,
                        )
                    points.extend(current)
                distinct = [
                    p
                    for index, p in enumerate(points)
                    if index == 0 or p != points[index - 1]
                ]
                # LR e/w ports must leave/enter horizontally, not just have
                # right-angle bends somewhere along the edge.
                self.assertEqual(distinct[0][1], distinct[1][1])
                self.assertEqual(distinct[-2][1], distinct[-1][1])

    def test_real_pdf_is_reproducible_and_has_no_heading_only_page(self) -> None:
        import importlib.util
        import os
        import shutil
        import subprocess
        import tempfile

        if (
            shutil.which("dot") is None
            or importlib.util.find_spec("weasyprint") is None
            or importlib.util.find_spec("fitz") is None
        ):
            self.skipTest("requires the locked Graphviz/WeasyPrint/PyMuPDF runtime")
        import fitz

        fixture = (
            ROOT.parents[1] / "docs/design-system/qualification/fixtures/portfolio.json"
        )
        with tempfile.TemporaryDirectory() as directory:
            rendered = []
            for index, epoch in enumerate(("0", "123456")):
                output = Path(directory) / str(index)
                output.mkdir()
                result = subprocess.run(
                    [
                        sys.executable,
                        str(ROOT / "scripts/render_report.py"),
                        str(fixture),
                        "--graphviz-version",
                        graphviz_version(),
                        "--output",
                        str(output / "report.html"),
                        "--pdf",
                        str(output / "report.pdf"),
                        "--chart-output",
                        str(output / "status.svg"),
                    ],
                    check=False,
                    capture_output=True,
                    text=True,
                    timeout=60,
                    env=os.environ
                    | {"SOURCE_DATE_EPOCH": epoch, "PYTHONHASHSEED": "0"},
                )
                self.assertEqual(0, result.returncode, result.stderr)
                rendered.append((output / "report.pdf").read_bytes())
                with fitz.open(output / "report.pdf") as document:
                    self.assertTrue(
                        all(len(page.get_text("words")) > 30 for page in document)
                    )
                self.assertIn(
                    "7 tracked work items", (output / "report.html").read_text()
                )
                self.assertIn("5 items", (output / "status.svg").read_text())
            self.assertEqual(rendered[0], rendered[1])


if __name__ == "__main__":
    unittest.main()
