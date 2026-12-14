# Engineering Portfolio Report Skill

A portable [Agent Skills](https://agentskills.io)-style instruction package for weekly director-level reporting in any explicitly selected engineering repository. The synthetic fixture is for tests; do not publish it as a real progress snapshot.

## How to use

Agents with skills support may discover `skills/engineering-portfolio-report/SKILL.md (under the pinned CAP submodule)`. Other agents and configured scheduled reporting tasks should explicitly read that file from the repository, then follow its instructions and validated contracts. The skill does not self-register as a ChatGPT plugin, send emails by itself or mutate GitHub projects.

```bash
SKILL=.agents/skills/engineering-portfolio-report
python3 "$SKILL/scripts/validate_snapshot.py" portfolio-YYYY-MM-DD.json
python3 "$SKILL/scripts/render_report.py" portfolio-YYYY-MM-DD.json \
  --previous portfolio-PREVIOUS.json \
  --output portfolio-YYYY-MM-DD.html --pdf portfolio-YYYY-MM-DD.pdf
python3 "$SKILL/scripts/qa_pdf.py" portfolio-YYYY-MM-DD.pdf
python3 -m unittest discover -s "$SKILL/tests" -v
```

`render_report.py` requires Python stdlib for HTML; the optional PDF mode needs WeasyPrint, and the PDF geometry checker needs PyMuPDF. Graphviz is optional; dependency figures are omitted unless the consumer passes an exact pinned version using --graphviz-version and the selected executable matches it. Use a pinned isolated environment, retain source/export provenance, and inspect rendered SVGs/PDF pages. Dependency diagrams do not grant runtime authority.

## Weekly task

A consuming repository may configure a recurring report at its owner's chosen local time and cadence. The report can be delivered through the selected chat or reporting surface even if email is not connected. Email delivery needs a connected Gmail account, verified recipient, permission and a successful send receipt; no automation or skill script can bypass those steps.

## Repository integration

Published report artifacts may be staged under `docs/reports/engineering/YYYY-MM-DD-...` only by a separately authorized issue-scoped writer. Live status reports are not architecture decisions. The consuming repository must claim and validate its own publication paths.

Source provenance: adapted from the homelab-infra reporting skill at [dbeb1638](https://github.com/jasonbridges/homelab-infra/tree/dbeb1638cdae2bf0b9da670480a34af4408b7683/.github/skills/engineering-portfolio-report). See the [shared design system](../../docs/design-system/README.md) for semantic colors and [modeling playbook](../../docs/design-system/modeling.md) for normative visual QA. The reporting layout and source snapshot validation remain separately tested.

## Qualified rendering example

The shared [real-renderer fixture](../../docs/design-system/qualification/README.md) records Graphviz 2.43.0, three inspected Letter report pages, accessible standalone chart/DAG exports, all-output byte replay and the print-engine/runtime pins. `--chart-output PATH.svg` exports the same chart embedded in HTML for manifest validation. During PDF generation the renderer sets the subset-font epoch from the snapshot's timezone-aware `as_of`, then restores the caller's environment; identical source/runtime inputs therefore avoid wall-clock font timestamps. This fixture does not qualify arbitrary report content: rerender and inspect each report as the skill requires.
