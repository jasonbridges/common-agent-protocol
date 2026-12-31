# Weekly engineering portfolio report — [as-of date/time]

**Reporting interval:** [start]–[end], [timezone]
**Audience:** Engineering director and technical leads
**Scope:** [GitHub org/repo + major project selection rationale]
**Evidence:** [issue/PR/CI as-of time, limitations]

## 1. Executive dashboard

- **Overall assessment:** one sentence.
- **Status graphics:** stacked counts of Complete / In flight / Blocked / Not started (include Unknown if present) per project, with denominators and source links.
- **This week vs last:** merged, newly blocked, cleared blockers, added scope; don't invent changes when previous baseline unavailable.
- **Decisions needed:** owner, due date if real, recommendation, consequence.

## 2. Portfolio and milestone health

| Project/milestone | Complete | In flight | Blocked | Not started | Unknown | Exit gate | Evidence |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |
| [name] | # | # | # | # | # | [measured gate] | [source URL] |

## 3. Project deep dives

For each selected major project: accepted architecture versus live implementation; achievements since previous Friday; key PRs and current-head reviews/CI; milestone progress; visible bottlenecks; dependencies; recommended next actions and confidence.

## 4. System model and critical path

Use C4/DFD/sequence/state/dependency model appropriate to question. Prefer two legible focused diagrams to one overly dense view. State that diagrams are design-only if not deployed. Keep arrows orthogonal to shapes. Cite ADRs and exact source evidence.

## 5. Measured performance

Only chart measured metrics with units, samples, denominators, dates and citations. State when no matched benchmark exists.

## 6. Risk / decision register

| Priority | Risk/decision | Impact | Owner | Next action | Evidence |
| --- | --- | --- | --- | --- | --- |

## 7. Next week and exit gates

State top three outcomes to demonstrate, exact operational/security/CI gate, and what would count as done. Distinguish “source merged” from “live qualified.”

## Appendix

Source links, date, evidence assumptions, known unknowns, and optional diagram DOT/SVG source.
