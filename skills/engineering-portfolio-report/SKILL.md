---
name: engineering-portfolio-report
description: "Create evidence-backed weekly engineering-director portfolio reports for major projects and milestones, with complete/in-flight/blocked/not-started charts, linked GitHub proofs, readable C4/DFD/dependency diagrams, accessible PDF/HTML, QA, and conditional email delivery. Use for weekly Friday reports, executive project reviews, milestone health, and cross-project engineering delivery reporting."
---

# Engineering portfolio reporting

**Scope:** Produce a decision-ready weekly report for active major programs and milestones in the explicitly selected repository. Treat each report as a **dated snapshot** of evidence, not an architecture decision, operational approval, or claim of live qualification.

This skill has two independent parts: **report generation** and **distribution**. A successful report does not establish email delivery; verify the sending connection and send outcome separately.

## Workflow

1. **Respect repository authority.** Read the consumer's root agent instructions, pinned CAP contract, and any repository-specific operating rules. Read the current report/design-system docs and canonical tracking issue before a source edit. Use an issue-scoped bot-authored branch and exact path ownership to publish to GitHub; never directly mutate `main` or an active agent's worktree. You may create a report as a conversation artifact without publishing it to the repo.
2. **Discover scope.** Fetch current open GitHub milestones, major project/parent issues, active PRs, independently submitted reviews, and exact-head Actions. Select up to six substantial programs using documented signals: P0/P1 work, an active delivery milestone, two or more in-flight implementation components, a blocker on another team, significant CI/runtime capacity impact, or an upcoming decision. Include a small **selection rationale** and explicitly list excluded low-signal/maintenance items. Never invent milestone dates or infer owners from labels alone.
3. **Collect facts with as-of dates.** For each selected program record issue/PR URL, current state, whether a PR is Draft/merged, latest head/CI/reviews, source-vs-live boundary, open blockers, named owners if proven, and milestone exit criteria. Check recent discussion for corrected heads or owner transfers. A merged ADR is not a deployed service. A green source-unit test is not a real remote action or production speedup.
4. **Normalize source evidence.** Write a JSON snapshot following [the report schema](references/snapshot-contract.md) and [the sample](examples/synthetic-snapshot.json). The sample is synthetic **never publish it as production facts**. Every work item has one canonical status: `complete`, `in_flight`, `blocked`, `not_started`, or `unknown`, with a URL and timestamp supporting the classification. Separate evidence stage `design`, `source`, or `live` and evidence level (`accepted`, `merged`, `source_only`, `live_qualified`, `unverified`). Counts derive from the full enumerated item inventory; do not estimate percentages from issue titles.
5. **Compare with last week.** If a prior snapshot is available, compute state changes only for matching project/work-item IDs. Explain additions, removals, scope rebaselines and denominator changes. If no prior source exists, say “No comparable prior snapshot,” not “0 change.”
6. **Render.** Run `python3 scripts/validate_snapshot.py SNAPSHOT.json` and `python3 scripts/render_report.py SNAPSHOT.json --output REPORT.html [--previous PREVIOUS.json]` from this skill directory. The renderer uses the versioned [theme tokens](assets/theme-tokens.json), returns a print-friendly HTML report, and generates an accessible SVG status chart. For generated dependency figures, pass --graphviz-version with the consumer's exact pinned Graphviz version. Without a pin, dependency rendering is explicitly omitted. Edge ports are qualified with Graphviz 2.43.0 only; newer releases can ignore them with `splines=ortho`, so inspect every edge if the consumer pins another version. For additional, materially useful visuals use [the modeling guide](references/modeling.md) and source-controlled DOT/SVG with pinned Graphviz. Graphviz `splines=ortho` and port/normal checks apply to entering/leaving every shape; do not merely check that segments have right angles while entering a node diagonally.
7. **Produce the PDF and proof it.** Use an available PDF authoring capability. When WeasyPrint is installed, `python3 scripts/render_report.py SNAPSHOT.json --output REPORT.html --pdf REPORT.pdf` is supported. Render **every PDF page to images** and inspect at reading size (not just a montage), then inspect charts/diagrams at intended print size and 800px/mobile width. Run `python3 scripts/qa_pdf.py REPORT.pdf` if PyMuPDF is available. Repair overlaps, clipping, status-chip word breaks, excessive whitespace, orphaned headings, charts with tiny type, wrong arrow entry/exit and disconnected labels. Rerun checks after each repair; **do not claim all graphics passed unless actually inspected**.
8. **Review and publish.** Confirm all counts, timestamps, statuses and claims against source links immediately before publication, name the snapshot date, then deliver the PDF plus a short HTML/inline summary with the top three decisions and risks. If an exact-head status changes while preparing the report, update facts and affected charts. Use the repo's bot-first PR review/merge process for any tracked-source publication.
9. **Email only if connected and authorized.** Follow [the delivery contract](references/email-and-scheduling.md). If Gmail is connected, sender identity and destination are confirmed, and sending is authorized, send the attached PDF and brief email summary; verify success. If Gmail is absent or attachments/send are unavailable, deliver in ChatGPT and say email is **not connected/sent**, never silently assume delivery. Never store credentials or unknown recipients in a report, issue or log.

## Report structure

Use the preapproved [section template](assets/report-outline.md): a one-page visual executive overview; per-project progress and weekly delta; accepted/merged/in-flight/blocked/not-started matrix; orthogonal dependency diagrams; verified performance/throughput charts where data exists; risk/decision register; next-week priorities; explicit exit gates; source and confidence legend.

A visual is mandatory only if it adds information. Prefer **four evidence-rich graphics** to twelve decorative charts. C4 context/container for structure, DFD for authorization, UML-style sequence and state machines for behavior, and a separate dependency graph for delivery timing. Never use the same arrow to mean control flow, data flow and a planning prerequisite in one figure.

## Validation gates

- `python3 -m unittest discover -s tests -v` (stdlib contract and negative tests).
- `python3 scripts/validate_snapshot.py SNAPSHOT.json` before rendering.
- `python3 scripts/qa_pdf.py REPORT.pdf` when PDF and PyMuPDF exist (advisory geometry; visual inspection is separately mandatory).
- Re-render on each change, verify SVG source/render parity and manually inspect every page, desktop and mobile.
- Distinguish **source ready**, **merged**, **live qualified** and **not started**; never turn a review comment into an approval.
- Keep labels unbroken using `white-space:nowrap` for short chips, `overflow-wrap:normal`, `word-break:normal`, and adequate columns. Split overcrowded diagrams instead of shrinking fonts.
- Accessible contrast: at least 4.5:1 normal text and 3:1 essential boundaries; always pair colors with labels and/or shapes.

## Outputs and ownership

- Dated `REPORT.html`, `REPORT.pdf` where supported, snapshot JSON, and any DOT/SVG sources used.
- Return a clickable artifact link only after the exact file is created and verified.
- Keep the report's source-of-truth snapshot and date in the document; weekly output is not automatically merged into GitHub without an authorized issue/PR.
- Scope changes or new destinations require user consent or connected-app authorization. Do not email to addresses inferred from a GitHub username.
