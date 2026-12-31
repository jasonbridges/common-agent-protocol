"""Positive and negative controls for offline documentation verification."""

from __future__ import annotations

import copy
import importlib.util
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from itertools import product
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

    def test_nonempty_same_line_metadata_value(self):
        path = self.root / "docs/architecture.md"
        original = path.read_text()
        for style in ("bold", "plain"):
            for value in ("", " ", "**", "_"):
                with self.subTest(style=style, value=value):
                    lines = original.splitlines()
                    for field in verify.FIELDS:
                        field = field.title()
                        label = f"**{field}:**" if style == "bold" else f"{field}:"
                        lines = [
                            "- " + label + " " + value
                            if line.startswith(f"- **{field}:**")
                            else line
                            for line in lines
                        ]
                    changed = "\n".join(lines) + "\n"
                    path.write_text(changed)
                    self.rejects("missing metadata")
        # A value on the following line must not be accepted.
        path.write_text(
            original.replace("- **Status:** Accepted", "- Status:\n  Accepted")
        )
        self.rejects("missing metadata status")
        path.write_text(original)
        self.assertEqual((2, 1), self.run_check())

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

    def test_targets_of_nested_wrapped_and_later_links(self):
        for text in (
            "[![Alt](../docs/architecture.md)](missing.svg)",
            "[text [nested] text](missing.svg)",
            "[wrapped\ntext](missing.svg)",
            "```one line```\n[later](missing.svg)",
        ):
            with self.subTest(text=text):
                self.assertIn("missing.svg", verify.markdown_targets(text)[1])
        for text in (
            "\\[not a link](missing.svg)",
            "`[code](missing.svg)`",
            "<!-- [comment](missing.svg) -->",
            "[open\n\nnext](missing.svg)",
        ):
            with self.subTest(text=text):
                self.assertEqual([], verify.markdown_targets(text)[1])

    def test_comments_are_not_metadata_links_or_anchors(self):
        path = self.root / "docs/architecture.md"
        original = path.read_text()
        for field in verify.FIELDS:
            start = original.lower().index(field.lower())
            line = original[
                original.rfind("\n", 0, start) + 1 : original.index("\n", start)
            ]
            label = line[: line.index(":")] + ":" + ("**" if ":**" in line else "")
            for hidden in (f"<!--\n{line}\n-->", f"{label} <!-- TODO -->"):
                with self.subTest(field=field, hidden=hidden):
                    path.write_text(original.replace(line, hidden))
                    with self.assertRaisesRegex(
                        verify.ValidationError, "missing metadata"
                    ):
                        self.run_check()
        path.write_text(original)
        self.run_check()
        self.assertEqual(
            {"visible"},
            verify.markdown_anchors(
                '<!--\n# Hidden\n<a id="gone"></a>\n-->\n# Visible'
            ),
        )
        index = self.root / "docs/INDEX.md"
        index.write_text(
            "# Documentation\n\n<!-- [Architecture](architecture.md) -->\n"
        )
        with self.assertRaisesRegex(verify.ValidationError, "not linked"):
            self.run_check()

    def test_anchor_syntax_inside_inline_code_is_not_an_anchor(self):
        text = '# The `code` heading\n\nWrite `<a id="shown"></a>` or ``<a id="two"></a>``.\n\n<a id="real"></a> `x`\n'
        self.assertEqual({"the-code-heading", "real"}, verify.markdown_anchors(text))
        path = self.root / "docs/architecture.md"
        path.write_text(
            path.read_text() + '\nUse `<a id="shown"></a>`.\n[Jump](#shown)\n'
        )
        with self.assertRaisesRegex(verify.ValidationError, "missing heading anchor"):
            self.run_check()

    def test_code_spans_wrap_and_escapes_do_not_open_one(self):
        tag = '<a id="q"></a>'
        for text, anchors in (
            (f"x `a\nb` {tag} and `c` y", {"q"}),
            (f"x `a\n{tag} b` y", set()),
            (f"x \\`{tag}\\` y", {"q"}),
            (f"\\` {tag} `c`", {"q"}),
            (f"x \\``{tag}` y", set()),
            (f"x ``{tag}` y", {"q"}),
            (f"- `a\n- {tag} b`", {"q"}),
            (f"x `a\n\n{tag} b`", {"q"}),
        ):
            with self.subTest(text=text):
                self.assertEqual(anchors, verify.markdown_anchors(text))
                link = text.replace(tag, "[c](d.md)")
                self.assertEqual(
                    ["d.md"] if anchors else [], verify.markdown_targets(link)[1]
                )

    def test_masking_keeps_the_number_of_lines(self):
        tail = (
            "`x`",
            "``a ` b``",
            "`wrapped\nspan`",
            "<!-- gone -->",
            "<!-- open",
            "`x`\n\n",
            "```\ncode\n```",
            "",
        )
        for prefix, end, newline in product(("", "# Title\n\n"), tail, ("", "\n")):
            text = prefix + end + newline
            with self.subTest(text=text):
                self.assertEqual(
                    text.count("\n"), verify.without_code_spans(text).count("\n")
                )
                self.assertEqual(
                    {"title"} if prefix else set(), verify.markdown_anchors(text)
                )
        path = self.root / "docs/architecture.md"
        path.write_text(path.read_text().rstrip("\n") + "\n\n`last`")
        self.run_check()

    def test_blocks_end_where_github_ends_them(self):
        fence = "```"
        for hidden, text in (
            (True, f"- {fence}sh\n  [in](in.md)\n  {fence}\n"),
            (True, f"1. > {fence}\n   > [in](in.md)\n   > {fence}\n"),
            (True, f"> {fence}\n> [in](in.md)\n> {fence}\n"),
            (True, "<!-- [in](in.md)\n\nstill hidden\n-->\n"),
            (True, "a <!-- [in](in.md)\nb --> c\n"),
            (False, "a <!-- open [in](in.md)\n"),
            (False, "    <!-- open\n\n[in](in.md)\n"),
            (False, "a <!--> [in](in.md)\n"),
            (False, "a <!---> [in](in.md)\n"),
        ):
            with self.subTest(text=text):
                full = text + "\n# After\n\n[x](missing.md)\n"
                self.assertEqual({"after"}, verify.markdown_anchors(full))
                self.assertEqual(
                    ["missing.md"] if hidden else ["in.md", "missing.md"],
                    verify.markdown_targets(full)[1],
                )
        self.assertEqual([], verify.markdown_targets("<!-- open\n\n[x](a.md)")[1])

    def test_open_fence_ends_with_its_list_item_or_quote(self):
        fence = "```"
        for text in (
            f"- {fence}\n  [in](in.md)\n",
            f"- a\n  {fence}\n  [in](in.md)\n",
            f"- a\n\n  {fence}\n  [in](in.md)\n\n  # Inside\n",
            f"1. {fence}\n   [in](in.md)\n",
            "- a\n  - b\n    ~~~\n    [in](in.md)\n",
            f"> {fence}\n> [in](in.md)\n",
            f"> - {fence}\n>   [in](in.md)\n",
            f"- > {fence}\n  > [in](in.md)\n",
            f"\t- {fence}\n\t  [in](in.md)\n".lstrip("\t").replace("\t", ""),
        ):
            for between in ("", "\n"):
                with self.subTest(text=text, between=between):
                    full = text + between + "# After\n\n[x](missing.md)\n"
                    self.assertEqual({"after"}, verify.markdown_anchors(full))
                    self.assertEqual(["missing.md"], verify.markdown_targets(full)[1])
        # A new item ends the block as well. A fence outside any container stays open.
        item = f"- {fence}\n  [in](in.md)\n- [out](out.md)\n"
        self.assertEqual(["out.md"], verify.markdown_targets(item)[1])
        self.assertEqual(set(), verify.markdown_anchors(f"{fence}\n\n# Inside\n"))
        lists = f"- a\n\ntext\n\n  {fence}\n# Inside\n  {fence}\n# After\n"
        self.assertEqual({"after"}, verify.markdown_anchors(lists))

    def test_heading_slugs_and_line_ends_match_github(self):
        for heading, slug in (
            ("`<Provider store>`", "provider-store"),
            ("`<b>` tag", "b-tag"),
            ("`Map<K, V>` type", "mapk-v-type"),
            ("A <b>bold</b> word", "a-bold-word"),
        ):
            with self.subTest(heading=heading):
                self.assertEqual({slug}, verify.markdown_anchors(f"# {heading}\n"))
        for char in "\f\v\x85\u2028\u2029":
            with self.subTest(char=ascii(char)):
                self.assertEqual(set(), verify.markdown_anchors(f"a{char}# Fake\n"))
        for end in ("\n", "\r\n", "\r"):
            self.assertEqual(
                {"real"}, verify.markdown_anchors(f"a{end}{end}# Real{end}")
            )

    def test_malformed_url_names_the_document(self):
        path = self.root / "docs/architecture.md"
        path.write_text(path.read_text() + "\n[a](http://[x)\n")
        with self.assertRaisesRegex(verify.ValidationError, "docs/architecture.md"):
            self.run_check()

    def test_comment_syntax_inside_code_stays_visible(self):
        text = "`<!--` [one](a.md)\n```\n<!--\n```\n[two](b.md)\n<!-- x\ny --> [three](c.md)"
        self.assertEqual(["a.md", "b.md", "c.md"], verify.markdown_targets(text)[1])
        self.assertEqual(7, len(verify.without_comments(text).split("\n")))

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


class QualificationAdapterTests(unittest.TestCase):
    """Exercise actual adapter boundaries, not renderer-name declarations."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.package = CAP / "docs/design-system/qualification"

    def run_adapter(self, argv):
        return subprocess.run(
            argv, cwd=CAP, capture_output=True, text=True, timeout=60, check=False
        )

    def cad_source(self):
        from xml.etree import ElementTree as ET

        geometry = (
            ET.parse(self.package / "exports/plate.svg")
            .find(".//{http://www.w3.org/2000/svg}path")
            .get("d")
        )
        root = ET.Element(
            "{http://www.w3.org/2000/svg}svg",
            {
                "width": "60mm",
                "height": "36mm",
                "viewBox": "-30 -18 60 36",
                "version": "1.1",
            },
        )
        ET.SubElement(root, "{http://www.w3.org/2000/svg}title").text = "OpenSCAD Model"
        ET.SubElement(
            root,
            "{http://www.w3.org/2000/svg}path",
            {
                "d": geometry,
                "fill": "lightgray",
                "stroke": "black",
                "stroke-width": "0.5",
            },
        )
        return ET.tostring(root, encoding="unicode"), geometry

    def normalize_cad(self, source, parameters=None):
        raw = self.root / "input.svg"
        raw.write_text(source)
        params = self.root / "plate.json"
        params.write_text(
            json.dumps(
                parameters
                or json.loads((self.package / "fixtures/plate.json").read_text())
            )
        )
        result = self.run_adapter(
            [
                sys.executable,
                str(self.package / "normalize_cad.py"),
                str(raw),
                str(params),
                str(verify.TOKENS),
                str(self.root / "output.svg"),
            ]
        )
        return result

    def test_cad_preserves_actual_projection_and_accessible_preview(self):
        from xml.etree import ElementTree as ET

        raw, geometry = self.cad_source()
        result = self.normalize_cad(raw)
        self.assertEqual(0, result.returncode, result.stderr)
        output = self.root / "output.svg"
        verify.check_svg(output)
        self.assertEqual(
            geometry,
            ET.parse(output).find(".//{http://www.w3.org/2000/svg}path").get("d"),
        )
        self.assertIn("physical fit", output.read_text())

    def test_cad_rejects_unqualified_extent_and_dimension(self):
        raw, _ = self.cad_source()
        result = self.normalize_cad(raw.replace('width="60mm"', 'width="61mm"'))
        self.assertNotEqual(0, result.returncode)
        self.assertIn("projection extent", result.stderr)
        self.assertFalse((self.root / "output.svg").exists())
        params = json.loads((self.package / "fixtures/plate.json").read_text())
        params["hole_diameter"] = 6
        result = self.normalize_cad(raw, params)
        self.assertNotEqual(0, result.returncode)
        self.assertIn("unqualified plate dimensions", result.stderr)

    def test_cad_rejects_unsupported_declarations_and_attributes(self):
        raw, _ = self.cad_source()
        for changed in [
            '<!DOCTYPE svg [<!ENTITY test "fixture">]>' + raw,
            raw.replace('stroke="black"', 'stroke="black" onclick="fixture()"'),
        ]:
            with self.subTest(changed=changed[:80]):
                result = self.normalize_cad(changed)
                self.assertNotEqual(0, result.returncode)
                self.assertFalse((self.root / "output.svg").exists())

    def test_stl_triangles_have_a_fixed_order(self):
        spec = importlib.util.spec_from_file_location(
            "qualification_render", self.package / "render.py"
        )
        render = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(render)
        text = (self.package / "exports/plate.stl").read_text()
        self.assertEqual(text, render.order_facets(text))
        lines = text.splitlines(keepends=True)
        facets = ["".join(lines[i : i + 7]) for i in range(1, len(lines) - 1, 7)]
        self.assertEqual(532, len(facets))
        shuffled = lines[0] + "".join(reversed(facets)) + lines[-1]
        self.assertNotEqual(text, shuffled)
        self.assertEqual(text, render.order_facets(shuffled))
        for bad in (text.replace("endfacet", "endfacetx", 1), "solid x\n", ""):
            with self.assertRaisesRegex(ValueError, "STL layout"):
                render.order_facets(bad)

    @unittest.skipUnless(
        shutil.which("mmdc"), "requires the locked real Mermaid runtime"
    )
    def test_real_mermaid_normalization_and_rejection_profiles(self):
        from xml.etree import ElementTree as ET

        raw_path = self.root / "mermaid.svg"
        result = self.run_adapter(
            [
                "mmdc",
                "-q",
                "-p",
                str(self.package / "puppeteer.json"),
                "-c",
                str(self.package / "mermaid.json"),
                "-i",
                str(self.package / "fixtures/review-sequence.mmd"),
                "-o",
                str(raw_path),
            ]
        )
        self.assertEqual(0, result.returncode, result.stderr)
        original = raw_path.read_text()
        output = self.root / "output.svg"
        args = [
            "node",
            str(self.package / "normalize_mermaid.cjs"),
            str(raw_path),
            str(output),
        ]
        result = self.run_adapter(args)
        self.assertEqual(0, result.returncode, result.stderr)
        verify.check_svg(output)
        tree = ET.parse(output)
        # The real sequence has five messages; normalization must preserve
        # each explicit arrowhead, including the leftward repair request.
        arrows = [
            n
            for n in tree.iter()
            if n.tag.endswith("g") and "rotate(" in n.get("transform", "")
        ]
        self.assertEqual(5, len(arrows))
        self.assertEqual(1, sum("rotate(180)" in n.get("transform") for n in arrows))
        self.assertIn("Request independent review", output.read_text())
        self.assertNotIn("marker-end", output.read_text())
        self.assertNotIn("<style", output.read_text())
        for bad, needle in [
            (
                original.replace(
                    'aria-roledescription="sequence"',
                    'aria-roledescription="flowchart-v2"',
                ),
                "sequence profile",
            ),
            (original.replace('refX="7.9"', 'refX="8"', 1), "marker reference point"),
            (
                original.replace("</svg>", "<script>fixture</script></svg>"),
                "active content",
            ),
            (
                original.replace(
                    "</svg>",
                    '<style>@import "https://example.invalid/style.css";</style></svg>',
                ),
                "external CSS",
            ),
            (
                original.replace(
                    "</svg>",
                    "<style>#my-svg .messageText{filter:blur(2px)!important}</style></svg>",
                ),
                "visible effect",
            ),
        ]:
            with self.subTest(needle=needle):
                output.unlink(missing_ok=True)
                raw_path.write_text(bad)
                result = self.run_adapter(args)
                self.assertNotEqual(0, result.returncode)
                self.assertIn(needle, result.stderr)
                self.assertFalse(output.exists())

    @unittest.skipUnless(
        shutil.which("mmdc") and shutil.which("openscad"),
        "requires the locked qualification runtime",
    )
    def test_runtime_mismatch_stops_before_writing_outputs(self):
        package = self.root / "source/docs/design-system/qualification"
        package.mkdir(parents=True)
        shutil.copy(self.package / "render.py", package / "render.py")
        lock = json.loads((self.package / "runtime-lock.json").read_text())
        lock["runtime"]["versions"]["graphviz"] = "unqualified version"
        (package / "runtime-lock.json").write_text(json.dumps(lock))
        output = self.root / "replay"
        result = self.run_adapter(
            [sys.executable, str(package / "render.py"), "--output-root", str(output)]
        )
        self.assertNotEqual(0, result.returncode)
        self.assertIn("runtime differs", result.stderr)
        self.assertFalse(output.exists())

    def test_qualified_package_passes_real_checker(self):
        self.assertEqual(
            (3, 4),
            verify.verify(CAP, self.package / "manifest.json", manual_required=True),
        )


if __name__ == "__main__":
    unittest.main()
