# Real-renderer qualification

- **Status:** Review candidate
- **Qualification:** Actual isolated rendering, exact replay and author visual QA; independent maintainer acceptance pending
- **As of:** 2026-12-31 UTC
- **Scope:** Synthetic Graphviz report, Mermaid sequence and OpenSCAD plate; bounded adapters and a real consumer manifest check
- **Tracking:** [CAP #10](https://github.com/jasonbridges/common-agent-protocol/issues/10), [PR #11](https://github.com/jasonbridges/common-agent-protocol/pull/11)

This package qualifies the actual tools named below against the unchanged `cap-documentation/v1` [publication contract](../manifest.md). It complements the small synthetic validator tests: naming a renderer in a manifest is not evidence that the renderer ran. The [visual record](QA.md) and [consumer example](consumer-example.md) state the evidence and its limits.

| Figure | Real rendering path | Reader question and qualification |
| --- | --- | --- |
| [Delivery dependencies](exports/portfolio/project-orion-dependencies.svg) | Snapshot → [report renderer](../../../skills/engineering-portfolio-report/scripts/render_report.py) → [DOT](exports/portfolio/project-orion-dependencies.dot) → Graphviz 2.43.0 → accessible SVG | Which synthetic prerequisites join before a pilot? Five nodes, orthogonal normal ports; source completion is separate from live qualification. |
| [Delivery counts](exports/status-chart.svg) | The same report renderer's Python SVG chart | How are seven enumerated synthetic items distributed? Every row uses the same item-width scale; five exact status counts and denominators are printed and accessible. This chart is custom Python, not Graphviz. |
| [Review sequence](exports/review-sequence.svg) | [Mermaid source](fixtures/review-sequence.mmd) → Mermaid CLI 11.12.0 → Chromium → [passive normalization](normalize_mermaid.cjs) | When do source checks request review or repair? Four modeled actors and an explicit alternative branch; no production authorization claim. |
| [Mounting plate](exports/plate.svg) | [SCAD](fixtures/plate.scad) + [parameters](fixtures/plate.json) → OpenSCAD 2021.01 → [dimensioned normalization](normalize_cad.py), plus [STL](exports/plate.stl) | What geometry defines the revision-A synthetic part? Millimetres, two Ø4 holes, 40 mm pitch, 60 × 36 × 3 mm envelope; manufacturing and physical fit remain unqualified. |

The complete [HTML report](exports/portfolio.html), [Letter PDF](exports/portfolio.pdf) and [A4 landscape CAD print](exports/plate.pdf) are synthetic fixtures. Their invented work items and measurements must never be published as a real portfolio report. No report was emailed or scheduled by this qualification.

## Runtime and source closure

[Containerfile](Containerfile) uses an immutable official Node base, exact direct Debian package versions and the complete [npm lock](package-lock.json). [Runtime lock](runtime-lock.json) records the qualified local image ID, platform, reported versions, five executable hashes, installed-package inventory digest, npm lock digest, six font hashes and deterministic environment. The CLI's Graphviz version is `2.43.0`; its Debian package version is `2.42.2-7+deb12u1`. These identify different things and are both retained.

The qualified image is local and is not advertised as a published registry artifact. To prepare another machine, build the committed Containerfile with the recorded platform, record the resulting immutable image ID, and compare `render.py --probe-runtime` with the committed fingerprint. Installing tools is a separate networked preparation step. The build installs from a fixed `snapshot.debian.org` state of 2026-12-14, because the live archive drops superseded versions. A missing snapshot or a changed base image can still prevent the build or fail the fingerprint; do not substitute versions or update a pin just to make a check pass. Requalification is required for a changed runtime.

The [manifest](manifest.json) hashes all editable inputs and renderer/configuration dependencies. Generated DOT and self-contained HTML are retained as inspectable renderer intermediates. The [render receipt](render-receipt.json) records all ten output hashes, including the three intermediate formats not registered as published figures by the v1 schema. The seven supported exports are four SVGs, one STL and two PDFs. The ten replays of 2026-12-31 reproduce all ten artifacts, not only the manifest's supported export types.

## Replay

Read the renderer code before executing it. From the CAP root, create a new empty output directory outside the checkout and build the image. An image ID is local to one machine, so the runtime fingerprint decides: stop if it differs from the lock. The last command compares the hashes of all ten outputs. The parentheses keep your shell open if a step fails. `label=disable` lets the container read the checkout on an SELinux host without relabeling it. The shared checker never executes these instructions or any command contained in a manifest.

```bash
(
set -euo pipefail
cap_replay=$(mktemp -d)
cap_image=$(podman build --quiet docs/design-system/qualification)
cap_run=(podman run --rm --network=none --read-only --cap-drop=all
  --security-opt=no-new-privileges --security-opt=label=disable --userns=keep-id
  --tmpfs /tmp:rw,size=512m
  -e XDG_CACHE_HOME=/tmp/cache -e XDG_CONFIG_HOME=/tmp/config
  -e PYTHONHASHSEED=0 -e SOURCE_DATE_EPOCH=1794420000
  -v "$PWD:/work:ro" -v "$cap_replay:/output:rw" -w /work "$cap_image")

# Stop here if the runtime is not the qualified one.
"${cap_run[@]}" python3 docs/design-system/qualification/render.py \
  --probe-runtime > "$cap_replay.runtime"
python3 -c 'import json, sys
lock = json.load(open("docs/design-system/qualification/runtime-lock.json"))["runtime"]
sys.exit(json.load(open(sys.argv[1])) != lock and "runtime differs from the lock")' \
  "$cap_replay.runtime"

"${cap_run[@]}" python3 docs/design-system/qualification/render.py \
  --output-root /output
python3 scripts/verify_documentation.py --root "$PWD" \
  --manifest docs/design-system/qualification/manifest.json \
  --replay-dir "$cap_replay" --require-manual-qa
cmp "$cap_replay/render-receipt.json" docs/design-system/qualification/render-receipt.json
echo "Qualified. Replay output: $cap_replay"
)
```

Run the entire CAP test suite inside the same image with the same isolation/environment and a writable temporary directory: `python3 -m unittest discover -s tests -v`. Graphviz, Mermaid, OpenSCAD, WeasyPrint and PyMuPDF checks must execute there; skips on a host without those tools do not replace this qualification. `inspect.cjs EXPORT_DIRECTORY QA_DIRECTORY` produces separate full-width/800px screenshots and text-bound observations. Render every PDF page to an image and inspect it separately, as recorded in [QA](QA.md).

The portfolio PDF uses its snapshot's timezone-aware `as_of` value for `SOURCE_DATE_EPOCH` while subsetting fonts, then restores the caller's environment. The fixture launcher also pins that epoch for the CAD PDF and fixes Python's hash seed. This closes an observed byte mismatch caused by font-subset timestamps; there is no post-render hash exception or PDF byte stripping.

## Adapter boundaries

The Mermaid adapter is qualified for this plain-text sequence profile and its standard horizontal message arrowhead. It materializes computed presentation attributes, expands markers into explicit geometry, and adds canvas backplates under message/branch labels that would otherwise cross unrelated lifelines. Actor and message geometry and text are retained. CSS, marker references and unused definitions are absent from the published SVG. Unsupported notations, visible effects, arrow geometry, external resources and active content fail. This is not a general-purpose SVG sanitizer, a claim that every Mermaid grammar is supported, or evidence from GitHub's preview renderer.

The CAD adapter retains the actual OpenSCAD projection path, applies a uniform display scale, and adds dimensions from the same fixed parameter profile passed to the solid renderer. An unsupported extent, revision, attribute or dimension fails. OpenSCAD orders the STL triangles by memory address, so the pipeline sorts them; no vertex or normal changes. The actual STL is checked for finite triangles, a closed consistently oriented mesh, the stated bounding box and the expected polygonal-hole volume. Those assertions do not independently prove hole positions in arbitrary replacement models: the claim here rests on the pinned SCAD/JSON, exact source/export replay and visual inspection. The drawing is illustrative scale, not a 1:1 drill template, tolerance analysis, slicer result or physical fit test. Diagonal mechanical dimension leaders are a documented notation exception; dependency and sequence messages remain orthogonal.

The shared checker remains a static, deliberately narrow publication gate. It validates declared metadata, links, scopes, hashes, safe SVG syntax, shared token contrast, manual-QA declarations and optional exact replay. It does not prove prose correctness, technical authorization, arbitrary SVG geometry, external URL availability, renderer isolation, independent review or hardware behavior. See [integration](../integration.md) for consumer-owned adoption and stricter local coverage rules.
