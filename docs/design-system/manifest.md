# Documentation manifest contract (v1)

This contract describes an offline publication check. It is not a CI attestation or an execution policy.

A consuming repository owns a JSON manifest (for example, `docs/design-system/manifest.json`) and runs the [shared checker](../../scripts/verify_documentation.py) using its explicit root. It may adopt the checker incrementally by scoping globs to migrated paths. Legacy exclusions must be tracked and removed at closeout, not silently ignored.

See the [example template](../../templates/documentation/manifest.json). Its empty scopes are placeholders; a consumer must select real nonempty document or figure scopes. Patterns use Python pathlib glob syntax relative to the root. All file paths are canonical relative POSIX paths. External links may be cited, but local links and references must resolve within the consumer tree.

## Document coverage

- `document_globs`: Markdown scopes to validate (include component READMEs explicitly).
- `metadata_globs`: subset requiring line-oriented `Status:`, `Qualification:`, `As of:`, `Scope:`, and `Tracking:` metadata; bold Markdown labels are supported. Existing ADRs may need a migration wave before applying this gate.
- `index_globs`: subset requiring a direct link from one of `indexes`. Index paths themselves are excluded from index coverage. Links within a code fence are not navigation.
- `figure_globs`: all publishable source and output paths under managed visual scopes. Each must appear in a figure entry; no implicit generated-file exception. Embedded Mermaid sources can be named in an entry even when their Markdown file is also in the document scope.

The checker validates ordinary inline Markdown links, reference definitions, and heading fragments. It is intentionally not a full GitHub Markdown renderer; uncommon Markdown constructs need project-specific checking and manual review. It does not contact external URLs.

## Figure record

Each `figures` entry includes:

- `id`, `model`, `level`, `question`, `description`, `legend`, `as_of` (ISO date), `authority`, `qualification`, and `references` (local or HTTPS source/evidence links).
- `sources`: list of objects with `path` and `sha256`; include all declared generation inputs. A Markdown source with embedded Mermaid additionally records `locator` identifying the relevant fence.
- `outputs`: list of objects with `path`, `sha256` and `format` (svg, stl, step, pdf, png). A diagram or CAD entry includes an accessible SVG preview.
- `renderer`: object with `name`, exact `version`, `environment` (immutable digest or pinned local tool lock reference), and `instructions` (human-readable reproduction procedure or repository-relative guide). The checker never executes these instructions.
- `manual_qa`: object with `status` (`pending`, `passed`, or `failed`), `reviewer`, `date`, `widths`, and `notes`. Pending is allowed during staging; use `--require-manual-qa` for publication. A passing record is a declaration, not proof that review occurred.

Use `authority` to state the decision/source status, and `qualification` to state evidence independently. Do not invent a shared tier that conflicts with an accepted consumer ADR. CAD or hardware references require the project's units, dimension, revision and actual physical qualification adapter.

## Replay

The validator performs static hashes and safe SVG checks without invoking a renderer. For exact replay, an isolated, independently configured build job renders all declared outputs with the declared pinned tool/environment and inputs to a fresh directory mirroring repository-relative paths. Pass that directory as `--replay-dir`. The checker byte-compares all declared outputs and refuses missing or changed bytes. This establishes output equivalence only; the job must separately record actual renderer versions, source identity and isolation. Static manifest declarations alone do not prove the renderer was pinned or executed.

SVG publication uses a deliberately restricted XML subset: no active content, CSS, external resources, foreignObject, links, DTD/entities, scripts or event attributes. Renderers such as Mermaid may require a deterministic export/normalization adapter to produce this safe subset. Do not relax the checker just to accommodate active SVG. Exact replay must compare the normalized artifact from the same pinned pipeline.
