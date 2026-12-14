# Modeling and visual QA

## Which model answers which question?

| Question | Model | Required information |
| --- | --- | --- |
| Who uses and owns the system? | C4 context | External actors, system boundaries, ownership |
| Which services communicate? | C4 container/component | Processes, protocols, trust and responsibilities |
| Where does state/data flow? | Data-flow diagram | Sources, stores, trust zones and sensitive transfers |
| How does a request unfold? | UML-style sequence | Initiator, synchronous/asynchronous messages, time |
| How does a lease/job change state? | State machine | Transitions, forbidden transitions, retries, terminal states |
| What must merge/qualify first? | Dependency DAG | Milestones, merge gates, qualified live gates |
| Where is it deployed? | Deployment view | Actual vs planned hosts/VMs/network placement |

Choose **one semantic grammar per figure**. Diagrams should answer a named reader question and contain preferably five to seven nodes before splitting views. Put constraints, errors and long explanation in captions and adjacent tables.

## Visual semantics

| Concept | Color role | Requires text |
| --- | --- | --- |
| Complete / accepted/merged at stated stage | Teal | e.g. `MERGED` or `DESIGN ACCEPTED` |
| In progress / ready for review | Blue | e.g. `IN FLIGHT` / `DRAFT` |
| Blocked | Amber | e.g. `BLOCKED: sandbox` |
| Not started / not qualified | Slate | e.g. `NOT QUALIFIED` |
| Denied security flow | Red | Denied/blocked tee or explicit no-arrow caption |
| Candidate/untrusted actor | Orange | `UNTRUSTED` and scope |
| Isolated trust zone or namespace | Violet | `Isolated store` and scope |

Teal in a source-level review matrix must **not** imply live service qualification. Status and trust are independent axes. Show only the allowed and denied interactions established by the consuming repository's normative architecture. Do not infer an authorization relationship from a shared host, adjacent namespace or visual grouping.

## Geometry / text quality

- Source-controlled DOT + SVG, pinned Graphviz. Every edge segment horizontal/vertical (`splines=ortho`); where connectors enter/exit shapes they must be normal to the relevant face. Use explicit ports and inspect generated SVG paths, not just the DOT intent.
- 5–7 readable nodes/view, 2–5-word labels where practical, no paragraphs in boxes, minimum text size appropriate to final printed scale.
- Avoid edge labels across arrows; put Yes/No on decision branches in adjacent small labels if spacing allows, otherwise use a concise legend.
- Padded trust-boundary clusters; avoid placing labels on crossing borders or edges. Do not draw a crossed path as if permitted. Denial may use a tee endpoint or no edge + denial caption.
- Render SVGs to PNG for visual inspection at final PDF size and 800px. Check edge termination, clipping, overlap, unexpected word wraps, font readability and legends.
- Each visual includes a figure number, title, alt text, source/provenance caption and a plain-English interpretation.

## Quantitative charts

- Label measured unit, date and denominator/sample size; cite origin. If comparing week-on-week, use the same cohort or explicitly disclose cohort changes.
- Separate charts for completed/in-flight/blocked/not-started counts and measured throughput. Never mix estimated savings with observed duration on the same scale.
- Never introduce uncertainty as a fake `0` or `success` bar. The valid display for missing evidence is `Unknown / Not yet measured`.

The [shared modeling playbook](../../../docs/design-system/modeling.md) applies to published figures; renderer and exact-head qualification are consumer-controlled.
