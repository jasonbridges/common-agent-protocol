# Renderer qualification and visual record

- **Status:** Author qualification complete; submitted for independent review
- **Qualification:** Real tool execution, exact byte replay, source/geometry checks and individual rendered inspection
- **As of:** 2026-12-14 UTC
- **Scope:** The four figures and ten artifacts in [this package](README.md)
- **Tracking:** [CAP #10](https://github.com/jasonbridges/common-agent-protocol/issues/10), [PR #11](https://github.com/jasonbridges/common-agent-protocol/pull/11)

Reviewer: **ChatGPT documentation engineering (author)**. This record is not a maintainer approval. The checked artifact identities are the hashes in [render-receipt.json](render-receipt.json) and [manifest.json](manifest.json). The [runtime lock](runtime-lock.json) identifies the immutable container actually used, reported tool versions, fonts and deterministic settings. A source change requires applicable regeneration, replay and renewed inspection; a manual-QA declaration alone does not prove those actions.

## Individual rendered views

The original qualification at `5e9b513f0ee48805cc05d3efe19cdeaf1cae08d2` opened and inspected every figure at both stated widths. Its report's three Letter pages and plate's one A4 landscape page were separately rasterized with PyMuPDF 1.21.1 at 1.3 × 72 dpi and inspected. For the revised exports, the fresh visual and automated PDF evidence is described in the P2 review corrections section below; the earlier manual print inspection is not attributed to changed report bytes. The CAD print used a 250 mm-wide illustration on A4 landscape; its scale is illustrative, not 1:1.

| Figure | Full width / reading width | Print view | Findings resolved and final result |
| --- | --- | --- | --- |
| Graphviz delivery DAG | 1007 px / 800 px | Figure 2 on report page 2 | Five nodes in four horizontal ranks. All graph edges are prerequisites; blocked source work remains labeled. Every path is orthogonal with normal east/west entry and exit. Larger type and short wrapped labels remain readable in print. Pass. |
| Python delivery chart | 1040 px / 800 px | Figure 1 on report page 1 | Seven enumerated items: Orion 1 complete, 1 in flight, 1 blocked, 2 not started; Atlas 1 complete and 1 blocked. Denominators 5 and 2, labeled legend and visible counts. Zero unknown means the explicit inventory has no unknown item. Pass. |
| Mermaid review sequence | 1070 px / 800 px | Not a print deliverable | Four modeled actors; five message arrows, including one leftward repair request. The pass/fail alternative is explicit. Canvas backplates prevent guard/message text from colliding with unrelated lifelines. Horizontal arrows and vertical lifelines follow sequence notation. Pass. |
| OpenSCAD plate | 1000 px / 800 px | One A4 landscape CAD page | Projection geometry is retained. Ø4 callout moved to the open left side after inspection found a collision with the height dimension. Width 60, height 36, thickness 3, two holes and 40 mm centre spacing agree with source. Revision, units and model-only state are visible. Pass. |

Chromium 156.0.8078.149 produced eight individual SVG screenshots for the post-review artifacts. [inspect.cjs](inspect.cjs) recorded 116 text-bound observations with zero clipping observations after the final repairs. Bounds checks support the visual review; they do not detect all overlap, semantics or contrast issues. Shared light/dark token contrast checks pass; these particular exports use the light theme.

The requalified report has three populated pages with 177, 202 and 226 extracted words. Metadata fields have explicit spacing, short status chips remain intact, project evidence rows remain readable, and the source-versus-live distinction is retained. The CAD PDF has one page with 44 extracted words. The PDF geometry checker found no text outside page bounds. The post-review PDF preflight found no heading-only pages, text outside page bounds or tiny-text warnings; the revised SVG screen inspection is recorded below.

## 2026-12-14 P2 review corrections

At the current post-review renderer source, all five metadata labels require
nonempty same-line values (paired bold markers or plain labels); empty,
markup-only and next-line controls fail. The portfolio chart uses one common
item-width scale for all project rows and prints all five exact status counts
per project, including zeros and narrow minorities, in its visible rows and
the standalone SVG accessible description. Dependency SVG identifiers use a
separate dependency-project namespace, even when a project has the valid
slug status-chart. Four adversarial regression families cover these cases.

The original chart/report/dependency artifacts and their source hashes were
superseded by a fresh isolated pinned-runtime render. Its PDF checker reports
three populated Letter pages (177/202/226 extracted words), no text outside
page bounds and no tiny-text warnings. The previous per-project normalization
and invisibly omitted minority values are no longer publication behavior.
The updated chart and dependency diagram were individually inspected at 800 px:
the 5-item versus 2-item bars share the same item width, all 5 statuses are
readable on each row, and the dependency connectors and labels remain clear.
The full/intrinsic screenshot sweep returned 8 views / 116 text bounds and
zero clipped text observations. PDF inspection found no tiny-text warnings.
Independent maintainer review remains pending; author inspection does not
establish independent acceptance.

## Replay and defects found

Two separate empty output directories were rendered in separate rootless containers with no network, read-only source/root filesystem, dropped capabilities and writable output/temporary mounts. All ten artifacts matched exactly: four SVGs, one STL, two PDFs, two HTML intermediates and one DOT intermediate. The v1 shared checker additionally compares the seven registered export files; the complete receipt covers the other three outputs.

The first real report run exposed a heading-only page because a whole project panel could not fit on one page. The final renderer permits safe panel breaks and starts the project section after the executive overview. PDF rendering also exposed unsupported flex-gap spacing in the pinned print engine; explicit margins fix metadata and KPI separation. The initial independent PDF replay differed only in embedded subset-font timestamps. The final pipeline fixes `SOURCE_DATE_EPOCH` to the source snapshot and reproduces the entire PDF bytes. No content, hash or replay requirement was waived.

Raw Mermaid CSS and marker definitions fail the strict publication subset. The bounded adapter expands their actual computed presentation and arrow geometry; it does not loosen the shared checker. It rejects unsupported notation, changed marker reference points, active/external resources and visible effects. OpenSCAD's public DTD and generic styling are normalized by a separate, fixed-profile adapter while its path data is retained. Unsupported CAD declarations, dimensions, extents and attributes fail.

The actual OpenSCAD STL contains **532 nondegenerate triangles**, is closed and consistently oriented, has bounds **(-30, -18, -1.5) to (30, 18, 1.5) mm**, and has volume **6404.722705 mm³**. That agrees with two 64-sided Ø4 through-holes in the source model. Bounds/manifold/volume do not independently identify every geometric feature in arbitrary replacements; the source hashes and exact replay are part of this qualification. No material, tolerance, manufacturing, slicer, mechanical load or physical-fit claim is made.

## Print inspection of the current report

On 2026-12-30 the Claude Code session that took over this pull request opened `exports/portfolio.pdf` at SHA-256 `c09e6f916cf08a409c9c3d4736255facc59110fb05567b974c1e6a533cbf5c64`. This is an inspection by the implementer, not an approval.

| Page | What was checked | Result |
| --- | --- | --- |
| 1 | Header, five totals (2, 1, 2, 2, 0 of 7), Figure 1 with 5 and 2 items on one scale | Pass. Nothing is clipped or overlaps. |
| 2 | Project Orion table with five deliverables, Figure 2 with five nodes and five arrows | Pass. Arrows enter and leave the shapes at a right angle. |
| 3 | Rest of Orion, Project Atlas table, highlights, decisions, footer | Pass. The Orion card continues from page 2 without a lost line. |

## Publication boundary

The current static checker has SHA-256 `88d8391d15fd2f656c9a54da81b7bf402092a4486ac3307d0e07f1a668f6e306`. It ignores HTML comments outside code and anchors inside inline code, and it checks the outer target of linked images. The checker of source commit `5d6a770b4d4e733e30ee3b0b981c9aec1c8126ad` had SHA-256 `0976daca9a415ae26eb364705ccddedfe0ae75c4fceab6f2a2427d071a1013a7`. The earlier checker SHA-256 `9161a5c00f2cc8cfcd5665752f9b604190eb9f5653c7d562b7897914793b1174` identifies only the historical qualification and dated consumer receipt; it is not the current checker identity. The token file remains SHA-256 `e262908ccb40f8e7cf108a150670dd49405e800e3ebe2d75cd3f38b1c1ba298e`. The actual [Periscope consumer example](consumer-example.md) separately records main-tree provenance and preserved output comparisons. It does not turn these synthetic renderer fixtures into hardware evidence or adopt this unreviewed CAP candidate.

## Regression and repository checks

**Requalification on 2026-12-31.** The locked image was rebuilt from the committed [Containerfile](Containerfile), which now installs from a fixed Debian snapshot. `render.py --probe-runtime` returns exactly the runtime fingerprint of the [runtime lock](runtime-lock.json): executables, fonts, package inventory and npm lock are the same as before. Only the local image ID is new.

- The complete suite ran in that image: **121 tests passed, none skipped**.
- Ten independent replays gave the same bytes for all ten artifacts.
- Nine artifacts are identical to the ones committed on 2026-12-14. `plate.stl` has the same 532 triangles in a new order.

**Why the STL changed.** OpenSCAD 2021.01 orders the triangles by memory address. In 60 runs of the old pipeline it wrote three different files with the same geometry, so the earlier claim of an exact replay held only for runs that happened to agree. The pipeline now writes the triangles in a fixed order.

The paragraph below describes the earlier locked run.

The complete post-review CAP suite at source commit `5d6a770b4d4e733e30ee3b0b981c9aec1c8126ad` executed inside the qualified offline image: **112 tests passed, zero skipped**. The previous 109-test result belongs to the pre-correction source at `5e9b513f0ee48805cc05d3efe19cdeaf1cae08d2`. The newly exercised boundaries include actual Graphviz segment/port geometry, version mismatch before output creation, unique IDs across multiple embedded figures, real PDF byte reproduction under different caller epochs, absence of heading-only pages, real Mermaid arrow preservation and rejection profiles, CAD projection retention and invalid-input rejection, runtime mismatch before writes, and the real four-figure package manifest. The original manifest/parser/token tests remain in the suite.

Python checks ran with explicit repository-independent configuration: `ruff check --isolated --select E4,E7,E9,F,I` and `ruff format --isolated --check` over the five changed Python implementation/test files. Both JavaScript adapters passed `node --check`; `git diff --check` passed. The all-CAP Markdown link test includes the new qualification pages. No hosted Actions run is claimed; this repository has no workflow configured for this candidate.
