# Candidate checker against a merged consumer

- **Status:** Dated compatibility qualification
- **Qualification:** Static manifest validation and exact comparison with existing independent output mirrors; no CAP adoption or new hardware run
- **As of:** 2026-12-14 UTC
- **Scope:** Four documentation packages in the exact Periscope main tree below
- **Tracking:** [CAP #10](https://github.com/jasonbridges/common-agent-protocol/issues/10), [Periscope #142](https://github.com/jasonbridges/periscope/issues/142)

The candidate shared checker was run against an archived, immutable [Periscope main tree at `7ae6fbc777d9bf9cda3deb853b6f67d019b5a90d`](https://github.com/jasonbridges/periscope/tree/7ae6fbc777d9bf9cda3deb853b6f67d019b5a90d). Its actual `.agents` gitlink is **`a16633b808faec2d33c1b41e031d716b30b0ba42`**; that exact CAP revision was materialized for local link resolution. Running the candidate checker from a separate checkout did not update that gitlink. The checker used for this historical consumer check was byte-identical to candidate `c8083724c074e59a4df6aa4cb8c3e43410673632` and is identified by SHA-256 in the [machine-readable receipt](consumer-receipt.json). The subsequent metadata-value correction changed the shared checker; this receipt does not claim a new consumer run with the corrected checker.

| Package and immutable manifest | Documents | Figures | Export comparison |
| --- | ---: | ---: | --- |
| [Architecture](https://github.com/jasonbridges/periscope/blob/7ae6fbc777d9bf9cda3deb853b6f67d019b5a90d/docs/architecture/diagrams/themed-manifest.json) | 17 | 30 | 30 SVG files matched the existing independent replay from the final architecture correction. |
| [Engineering](https://github.com/jasonbridges/periscope/blob/7ae6fbc777d9bf9cda3deb853b6f67d019b5a90d/docs/development/diagrams/themed-manifest.json) | 13 | 2 | Two unchanged SVG files matched the preserved independent portable replay. Subsequent documentation-only changes are not described as a new render. |
| [Mechanical](https://github.com/jasonbridges/periscope/blob/7ae6fbc777d9bf9cda3deb853b6f67d019b5a90d/hardware/mechanical/figure-manifest.json) | 10 | 25 | 25 SVG and 19 STL files matched the independent replay produced after the A04 dimension-label correction. |
| [Runbooks](https://github.com/jasonbridges/periscope/blob/7ae6fbc777d9bf9cda3deb853b6f67d019b5a90d/docs/runbooks/documentation-manifest.json) | 5 | 0 | Documents-only package; no output replay is claimed. |

All four manifests pass local links/anchors, their declared metadata/index scopes, input/output hashes, strict SVG syntax, shared token contrast and manual-QA declaration checks. The three figure packages also pass exact byte comparison for **57 SVG and 19 STL files**. These four scopes contain **45 unique documents**. The recorded manual QA was performed by the package owners earlier; this compatibility check did not redo it or assert an independent reviewer accepted a new head.

The consumer renderers are **custom Python SVG/CAD generators**. This check is not evidence that Periscope uses Mermaid CLI or Graphviz. Actual external-renderer qualification is separately established by the [synthetic package](README.md) and [visual record](QA.md). Its OpenSCAD example is also separate from Periscope's Python-generated meshes.

## Repeating the consumer check

Use the immutable consumer tree, its recorded submodule contents and the exact shared checker candidate. Obtain or independently regenerate the appropriate package output mirror through the consumer's reviewed, pinned renderer. The shared checker compares bytes; it does not execute the manifest's human instructions.

```bash
python3 /path/to/reviewed-cap/scripts/verify_documentation.py \
  --root /path/to/periscope-7ae6fbc \
  --manifest docs/architecture/diagrams/themed-manifest.json \
  --replay-dir /path/to/independent-architecture-replay \
  --require-manual-qa
```

Repeat with each manifest and its own replay root. Omit `--replay-dir` for the runbook package. A new consumer head, source closure or export change needs a new receipt; the date and heads in this record do not float with `main`.

## Adoption remains separate

This is a real consumer compatibility example, not a complete repository migration or CI deployment. The selected main tree still has its existing CAP gitlink. Reviewed CAP merge, the consumer's own adoption PR, complete local scope coverage, actual CI integration, final merged-tree reconciliation and any required physical qualification remain separately owned gates. CAP permits explicit subset metadata/index scopes for staged migrations; a consumer can and should add stricter full-coverage checks where its own migration contract requires them. No shared scope rule was relaxed to obtain these results.
