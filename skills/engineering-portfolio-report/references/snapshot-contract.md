# Snapshot contract (version 1)

## Inputs

- `schema_version`: string `"1"`.
- `report`: title, timezone-aware `as_of`, date-only `window_start` and `window_end`, `repository` (e.g. `example/repository`), `audience`, `verdict`, `selection_rationale`.
- `projects`: one to six substantial projects. Each has stable lowercase slug `id`, `name`, `milestone`, `summary`, `priority`, `decision_needed`, optional `metrics`, a nonempty `work_items` list, optional `risks`, and optional `dependencies`.
- Each work item: `id`, `title`, `status` (`complete`, `in_flight`, `blocked`, `not_started`, `unknown`), `stage` (`design`, `source`, `live`), `evidence_level` (`accepted`, `merged`, `source_only`, `live_qualified`, `unverified`), `source_url` (actual immutable/canonical reference), `observed_at` (timezone aware), `evidence` (one sentence), `next_step` (one sentence) and `blocker` when blocked.
- `highlights`: up to six source-linked developments, each with `title`, `detail`, `source_url`.
- `decisions`: up to six explicit decisions with `question`, `recommended_action`, `owner` or `unknown`, `source_url`.

The renderer derives project totals and portfolio totals from work items. Do not supply hand-calculated status totals as authoritative inputs. A complete **design** item can have accepted ADR evidence but is not an operationally complete **live** item. Only `live_qualified` evidence can mark a live-stage item `complete`. For source-stage completion require `merged`. For design-stage completion require `accepted`.

Review/CI are separate axes and should be retained in item `evidence` or optional fields, not collapsed into `complete` status. The report must not suggest a Draft PR is merged, or that an accepted design is deployed.

## Metrics and charts

Metrics must include exact `name`, numeric `value`, `unit`, date/time `observed_at`, citation `source_url`, and positive integer `sample_size`. A percentage (`unit` = `%`) is a percentage value on [0, 100], not a fraction on [0, 1]. It **requires** both `numerator` and `denominator` as finite, non-boolean numbers with `0 <= numerator <= denominator` and `denominator > 0`. The value must equal `100 * numerator / denominator` rounded to the decimal precision explicitly supplied by `value` (half up, at most six decimal places). For non-percentage metrics, an optional ratio must include both numbers and must be finite, nonnegative over a positive denominator. Each rendered metric must display its observation time and the ratio when supplied. Do not plot estimated performance as measured data. If a metric is unavailable, explicitly say so and omit its bar rather than display zero.

A milestone's exit gate must be tied to verified evidence. Partial source tests do not close a live gate.

## Weekly comparisons

Track project/work-item IDs persistently. Compare delivery status, qualification stage and evidence level when an identical ID exists in both current and previous snapshots. Record added, removed and reclassified items separately; a change in total count is not automatic progress. If earlier data is unavailable, give an explicit baseline-not-available statement.

## Data safety

Use source links without secrets, tokens, presigned URLs or embedded credentials. Do not embed raw issue comments, environment variables, secrets, email addresses or private network topology in a recipient-facing report without a clear authorization and need.
