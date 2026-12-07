"""Positive and negative controls for offline documentation verification."""

from __future__ import annotations

import copy
import importlib.util
import json
import shutil
import tempfile
import unittest
from pathlib import Path

CAP = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "verify_documentation", CAP / "scripts/verify_documentation.py"
)
verify = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(verify)

SAFE_SVG = """<svg xmlns="http://www.w3.org/2000/svg" role="img" aria-labelledby="t d" viewBox="0 0 100 50">
<title id="t">Synthetic diagram</title><desc id="d">A node with a boundary.</desc>
<rect x="1" y="1" width="98" height="48" fill="#DDF4EA" stroke="#1F7055"/>
<text x="10" y="25" font-size="14" fill="#15523E">Node</text></svg>
"""


class DocumentationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "consumer"
        self.root.mkdir()
        self.write(
            "docs/INDEX.md",
            "# Documentation\n\n[Architecture][arch]\n\n[arch]: architecture.md#overview\n",
        )
        self.write(
            "docs/architecture.md",
            "# Architecture\n\n- **Status:** Accepted\n- **Qualification:** Source-only\n"
            "- **As of:** 2026-12-07\n- **Scope:** Synthetic fixture\n"
            "- **Tracking:** " + chr(96) + "#42" + chr(96) + "\n\n## Overview\n"
            "[Return](INDEX.md#documentation)\n",
        )
        self.write("figures/flow.dot", "digraph example { a -> b }\n")
        self.write("figures/tool.lock", "graphviz=2.42.4\n")
        self.write("figures/flow.svg", SAFE_SVG)
        self.manifest = {
            "schema": "cap-documentation/v1",
            "document_globs": ["docs/*.md"],
            "metadata_globs": ["docs/architecture.md"],
            "index_globs": ["docs/*.md"],
            "indexes": ["docs/INDEX.md"],
            "figure_globs": ["figures/*.dot", "figures/*.svg", "figures/*.lock"],
            "figures": [
                {
                    "id": "flow",
                    "model": "C4-container",
                    "level": "container",
                    "question": "What is in the system?",
                    "description": "Synthetic node and boundary; no real authorization.",
                    "legend": "Rectangle is a node.",
                    "as_of": "2026-12-07",
                    "authority": "Accepted synthetic design",
                    "qualification": "Source only",
                    "references": ["docs/architecture.md#overview"],
                    "sources": [
                        self.record("figures/flow.dot"),
                        self.record("figures/tool.lock"),
                    ],
                    "outputs": [self.record("figures/flow.svg") | {"format": "svg"}],
                    "renderer": {
                        "name": "Graphviz",
                        "version": "2.42.4",
                        "environment": "figures/tool.lock",
                        "instructions": "Run isolated renderer; never execute this field.",
                    },
                    "manual_qa": {"status": "pending"},
                }
            ],
        }

    def write(self, path, data):
        dest = self.root / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(data, encoding="utf-8")

    def record(self, path):
        return {"path": path, "sha256": verify.digest(self.root / path)}

    def run_check(self, manifest=None, replay=None, manual_required=False):
        path = self.root / "manifest.json"
        path.write_text(
            json.dumps(self.manifest if manifest is None else manifest),
            encoding="utf-8",
        )
        return verify.verify(self.root, path, replay, manual_required)

    def rejects(self, needle, manifest=None, replay=None, manual_required=False):
        with self.assertRaisesRegex(
            (verify.ValidationError, FileNotFoundError), needle
        ):
            self.run_check(manifest, replay, manual_required)

    def test_static_and_exact_independent_replay(self):
        self.assertEqual((2, 1), self.run_check())
        replay = Path(self.temp.name) / "replay"
        shutil.copytree(self.root / "figures", replay / "figures")
        self.assertEqual((2, 1), self.run_check(replay=replay))
        (replay / "figures/flow.svg").write_text("changed", encoding="utf-8")
        self.rejects("non-reproducible output", replay=replay)

    def test_source_and_output_hash_drift(self):
        self.write("figures/flow.dot", "digraph example { b -> a }\n")
        self.rejects("stale sha256")
        self.manifest["figures"][0]["sources"][0] = self.record("figures/flow.dot")
        self.write("figures/flow.svg", SAFE_SVG + "\n")
        self.rejects("stale sha256")

    def test_unmanifested_file_and_duplicate_output(self):
        self.write("figures/orphan.svg", SAFE_SVG)
        self.rejects("unmanifested figure paths")
        (self.root / "figures/orphan.svg").unlink()
        item = copy.deepcopy(self.manifest["figures"][0])
        item["id"] = "another"
        self.manifest["figures"].append(item)
        self.rejects("duplicate figure output")

    def test_missing_document_metadata(self):
        p = self.root / "docs/architecture.md"
        p.write_text(p.read_text().replace("- **Qualification:** Source-only\n", ""))
        self.rejects("missing metadata qualification")

    def test_broken_links_anchors_and_index(self):
        p = self.root / "docs/INDEX.md"
        p.write_text("# Documentation\n\n[Bad](missing.md)\n")
        self.rejects("broken local link")
        p.write_text("# Documentation\n\n[Bad](architecture.md#missing)\n")
        self.rejects("missing heading anchor")
        p.write_text("# Documentation\n\n[unused]: architecture.md\n")
        self.rejects("not linked from configured index")

    def test_fence_is_not_a_link_or_metadata(self):
        p = self.root / "docs/architecture.md"
        p.write_text(p.read_text() + "\n~~~md\n[not a real link](missing.md)\n~~~\n")
        self.assertEqual((2, 1), self.run_check())
        p.write_text(
            p.read_text().replace("- **Qualification:** Source-only\n", "")
            + "\n~~~md\nQualification: Fake\n~~~\n"
        )
        self.rejects("missing metadata qualification")

    def test_manifest_path_escape_and_symlink(self):
        outside = Path(self.temp.name) / "outside.svg"
        outside.write_text(SAFE_SVG)
        self.manifest["figures"][0]["outputs"][0]["path"] = "../outside.svg"
        self.rejects("noncanonical")
        self.manifest["figures"][0]["outputs"][0]["path"] = "figures/flow.svg"
        (self.root / "figures/flow.svg").unlink()
        (self.root / "figures/flow.svg").symlink_to(outside)
        self.rejects("escapes repository root")

    def test_renderer_version_lock_and_manual_qa(self):
        fig = self.manifest["figures"][0]
        fig["renderer"]["version"] = "latest"
        self.rejects("version must be exact")
        fig["renderer"]["version"] = "2.42.4"
        fig["renderer"]["environment"] = "other.lock"
        self.rejects("renderer lock must be a hashed source")
        fig["renderer"]["environment"] = "figures/tool.lock"
        self.rejects("manual QA not passed", manual_required=True)
        fig["manual_qa"] = {
            "status": "passed",
            "reviewer": "Synthetic fixture",
            "date": "2026-12-07",
            "widths": ["full"],
            "notes": "Synthetic only",
        }
        self.rejects("full and 800px", manual_required=True)
        fig["manual_qa"]["widths"].append("800px")
        self.assertEqual((2, 1), self.run_check(manual_required=True))

    def test_reject_active_svg_and_missing_accessibility(self):
        for text, needle in [
            (
                SAFE_SVG.replace("</svg>", "<script>bad()</script></svg>"),
                "unsupported SVG element",
            ),
            (
                SAFE_SVG.replace("<rect ", '<rect onload="bad()" '),
                "unsupported SVG attribute",
            ),
            (
                SAFE_SVG.replace("#DDF4EA", "url(&#x68;ttps://example.invalid)"),
                "unsafe or unsupported SVG paint",
            ),
            (
                "<!DOCTYPE svg [<!ENTITY e SYSTEM 'file:///tmp/x'>]>" + SAFE_SVG,
                "DTD/entities",
            ),
            (
                "<?xml-stylesheet href='https://example.invalid/a.css'?>" + SAFE_SVG,
                "processing instruction",
            ),
            (SAFE_SVG.replace('font-size="14"', 'font-size="5"'), "tiny SVG font"),
            (
                SAFE_SVG.replace(
                    'aria-labelledby="t d"', 'aria-labelledby="t missing"'
                ),
                "missing accessible desc",
            ),
        ]:
            with self.subTest(needle=needle):
                self.write("figures/flow.svg", text)
                self.manifest["figures"][0]["outputs"][0] = self.record(
                    "figures/flow.svg"
                ) | {"format": "svg"}
                self.rejects(needle)

    def test_embedded_mermaid_and_cad_with_shared_inputs(self):
        fig = self.manifest["figures"][0]
        self.write(
            "docs/architecture.md",
            (self.root / "docs/architecture.md").read_text()
            + "\n~~~mermaid\ngraph TD; A-->B\n~~~\n",
        )
        self.write("figures/model.scad", "cube(10);\n")
        self.write("figures/model.stl", "solid synthetic\nendsolid synthetic\n")
        self.write("figures/model.svg", SAFE_SVG)
        self.manifest["figure_globs"].extend(["figures/*.scad", "figures/*.stl"])
        fig["sources"].append(
            self.record("docs/architecture.md") | {"locator": "Overview Mermaid fence"}
        )
        fig["renderer"]["name"] = "Mermaid"
        fig["sources"][-1].pop("locator")
        self.rejects("embedded source locator")
        fig["sources"][-1]["locator"] = "Overview Mermaid fence"
        # A synthetic CAD fixture reuses the lock; this tests the manifest,
        # not an actual OpenSCAD export or physical dimensions.
        cad = copy.deepcopy(fig)
        cad["id"] = "cad"
        cad["sources"] = [
            self.record("figures/model.scad"),
            self.record("figures/tool.lock"),
        ]
        cad["outputs"] = [
            self.record("figures/model.svg") | {"format": "svg"},
            self.record("figures/model.stl") | {"format": "stl"},
        ]
        cad["renderer"] = {
            "name": "OpenSCAD",
            "version": "2021.01",
            "environment": "figures/tool.lock",
            "instructions": "Isolated fixture only",
        }
        self.manifest["figures"].append(cad)
        self.assertEqual((2, 2), self.run_check())
        cad["outputs"].pop(0)
        self.rejects("accessible SVG preview required")

    def test_no_empty_scope_and_token_contrast(self):
        empty = {
            "schema": "cap-documentation/v1",
            "document_globs": [],
            "metadata_globs": [],
            "index_globs": [],
            "indexes": [],
            "figure_globs": [],
            "figures": [],
        }
        self.rejects("empty documentation scope", empty)
        tokens = json.loads(verify.TOKENS.read_text())
        tokens["themes"]["dark"]["complete"]["text"] = tokens["themes"]["dark"][
            "complete"
        ]["background"]
        p = self.root / "bad-tokens.json"
        p.write_text(json.dumps(tokens))
        with self.assertRaisesRegex(verify.ValidationError, "text contrast"):
            verify.check_tokens(p)


if __name__ == "__main__":
    unittest.main()
