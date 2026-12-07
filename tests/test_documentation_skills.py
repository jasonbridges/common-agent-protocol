"""Verify the pinned shared skills and include their nested report tests."""

from __future__ import annotations

import importlib.util
import json
import unittest
from pathlib import Path

CAP = Path(__file__).resolve().parents[1]
REPORT = CAP / "skills/engineering-portfolio-report"
SPEC = importlib.util.spec_from_file_location(
    "verify_documentation", CAP / "scripts/verify_documentation.py"
)
verify = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(verify)


class SkillsTests(unittest.TestCase):
    def test_five_discoverable_skills(self):
        expected = {
            "technical-documentation",
            "adr-authoring",
            "engineering-diagrams",
            "operational-runbook",
            "engineering-portfolio-report",
        }
        paths = {p.parent.name: p for p in (CAP / "skills").glob("*/SKILL.md")}
        self.assertEqual(expected, paths.keys())
        index = (CAP / "skills/README.md").read_text()
        for name, path in paths.items():
            with self.subTest(name=name):
                self.assertIn(f"name: {name}\n", path.read_text())
                self.assertIn("description:", path.read_text())
                self.assertIn(f"{name}/SKILL.md", index)

    def test_all_cap_markdown_links(self):
        manifest = {
            "document_globs": [
                "*.md",
                "docs/**/*.md",
                "templates/**/*.md",
                "skills/**/*.md",
            ],
            "metadata_globs": [],
            "index_globs": [],
            "indexes": [],
        }
        self.assertGreater(verify.check_documents(CAP, manifest), 30)

    def test_template_coverage_and_shared_report_palette(self):
        template = CAP / "templates/documentation"
        for name in ("technical-document.md", "adr.md", "runbook.md", "figure-qa.md"):
            text = (template / name).read_text()
            for field in ("Status", "Qualification", "As of", "Scope", "Tracking"):
                self.assertIn(f"**{field}:**", text, f"{name}: {field}")
        theme = json.loads((REPORT / "assets/theme-tokens.json").read_text())
        for role in (
            "complete",
            "in_flight",
            "blocked",
            "not_started",
            "unknown",
            "denied",
            "candidate",
            "isolated",
        ):
            self.assertNotIn(role, theme["color"])
            self.assertNotIn(role + "_fill", theme["color"])
        verify.check_tokens()


def load_tests(loader, tests, pattern):
    # A separate loader avoids mutating the outer discovery's top-level path.
    nested = unittest.TestLoader().discover(str(REPORT / "tests"), pattern="test_*.py")
    tests.addTests(nested)
    return tests


if __name__ == "__main__":
    unittest.main()
