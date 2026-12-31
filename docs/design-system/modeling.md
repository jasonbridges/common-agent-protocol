# Diagram modeling and visual QA

## Choose the reader question and notation

| Reader's question | Model | Avoid |
| --- | --- | --- |
| What is in the system and who owns it? | C4 context/container/component | Embedding every request sequence in topology |
| Where does it run? | Deployment topology | Treating a shared host as a shared identity |
| Who can send, read or write data? | Data-flow model, with threat review | Implicit permissions from proximity or color |
| What calls what, and when? | UML-style sequence | Undirected graphs for ordered interactions |
| What happens on retry, timeout, revocation or fault? | State machine | Mixing lifecycle states with deployment nodes |
| What must be delivered first? | Dependency DAG | Treating planned dependency as measured timing |
| How does it fit or assemble? | Dimensioned mechanical drawing or exploded assembly | Claiming a render proves physical fit |
| How does the result compare to evidence? | Quantitative chart/table | Invented precision or denominators |

Use one semantic grammar per figure. Prefer five to seven nodes, short action-oriented labels, and one concept per box. Split a crowded figure rather than shrink its type or place paragraphs inside boxes.

## Shapes, connections and layout

- Rounded rectangle: component or actor; diamond: decision; consistent store and actor shapes.
- Solid directed arrow: permitted interaction as defined by the local contract. Dashed arrow: explicitly conditional/future interaction; label its condition. Dashed tee/bar endpoint: denied interaction; or omit the edge and state the denial in a caption.
- Dashed cluster outlines: grouping or trust zones, never proof of access. Use explicit trust and ownership labels. Label decision branches Yes/No.
- Orthogonal connectors with horizontal/vertical segments; enter and leave node faces normally, including port endpoints. Avoid diagonal stubs, crossed connectors, arrows through text, cropped labels, crowded cluster headers and visual ambiguity.
- Maintain generous padding; keep text legible at full width and approximately 800px. If a sequence or mechanical view cannot use orthogonal connectors without misleading the reader, document that notation-specific exception and verify clarity.
- Use the [shared palette](tokens.json), text labels and distinct line/shape semantics. Contrast requirements apply to actual visual text and boundaries, not just tokens.

## Figure record and reproducibility

Every migrated published figure has an ID, reader question, model/level, date, authority, qualification, description/alt text, legend, normative references, and evidence provenance. Use the [manifest contract](manifest.md) with repository-relative source and output paths, hashes, exact renderer version, pinned environment reference and documented reproduction steps.

Source-controlled DOT plus accessible SVG is preferred for ordinary graphs. For Mermaid, preserve editable source (a dedicated file or an explicitly identified fenced block in Markdown), pinned renderer and settings, and an accessible, safe SVG export. Preview in GitHub is not proof of reproducible export. For CAD, retain generator/source files and settings; pair STL or STEP with dimensioned SVG/assembly views where useful. Record model units, dimension sources, printer constraints, assembly order and revision separately from actual print/fit evidence.

Do not execute untrusted renderer configuration, arbitrary manifest commands, or external resource requests in a privileged environment. Render in an isolated job with pinned tools and declared inputs; compare resulting bytes with checked-in artifacts. For formats requiring normalization, make the normalization part of the pinned pipeline. A changed source, renderer, or normalization requires new hashes and review.

## Visual and semantic QA

Render the actual committed source using the documented pipeline. Inspect every changed figure independently at full width and approximately 800px; also inspect at intended physical/print size for CAD and PDF. Confirm labels, arrow entry/exit, decision branches, denied paths, trust boundaries, legend, text alternatives, contrast, and absence of overlap or clipping. Compare against accepted ADRs and actual evidence, not just another picture. Record reviewer, date, inspected artifacts, widths, outcome and evidence reference. Automated XML, geometry and hash tests cannot certify the truth of an authorization boundary or replace human inspection.

If a visual contradicts normative architecture, stop and resolve the authoritative document or seek a separately reviewed ADR amendment. Do not silently rewrite the decision to fit the diagram.

## Quantitative charts

Use measured or explicitly enumerated data; record units, time window, date, source, and denominator/sample size. Separate estimated, modeled, and measured data. Missing evidence is unknown, not zero. Explain changes in cohorts and scope before comparing periods. Start ordinary bar-chart axes at zero; disclose justified nonzero scales, label values, and supply the underlying values or equivalent text alternative. Do not place incomparable units or orders of magnitude on a single axis merely to save space.
