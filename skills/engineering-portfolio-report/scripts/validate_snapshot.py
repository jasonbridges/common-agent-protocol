#!/usr/bin/env python3
"""Validate a weekly engineering report snapshot without network access.

Contract tests catch misclassified source/live completion, unsupported measurements,
missing citations, duplicated IDs, malformed dates and unsafe links. All report
renderers must call validate_snapshot before using a snapshot.
"""

from __future__ import annotations

import argparse
import json
import math
import re
import sys
import textwrap
from datetime import date, datetime, timedelta
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path
from urllib.parse import urlsplit

STATUSES = {"complete", "in_flight", "blocked", "not_started", "unknown"}
STAGES = {"design", "source", "live"}
LEVELS = {"accepted", "merged", "source_only", "live_qualified", "unverified"}
SLUG = re.compile(r"^[a-z][a-z0-9-]{1,60}$")
# The name column is 248 px wide. DejaVu Sans Bold at 19 px averages about 13 px per character.
CHART_LABEL_COLUMNS = 17
MAX_STRING = 1200


class SnapshotError(ValueError):
    """One or more snapshot quality gates failed."""


def _aware(value: object, path: str, errors: list[str]) -> datetime | None:
    if not isinstance(value, str):
        errors.append(f"{path}: expected timezone-aware ISO timestamp")
        return None
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        errors.append(f"{path}: invalid ISO timestamp")
        return None
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        errors.append(f"{path}: missing timezone offset")
        return None
    return parsed


class SuppliedFloat(float):
    """A JSON decimal that keeps its supplied digits, so 33.30 stays 33.30."""

    def __new__(cls, text: str) -> SuppliedFloat:
        number = super().__new__(cls, text)
        number.text = text
        return number

    def __getnewargs__(self) -> tuple[str]:
        return (self.text,)

    def __str__(self) -> str:
        # 3.330e1 supplies the same digits as 33.30. Leave extreme exponents alone.
        if "e" in self.text.lower() and 1e-9 <= abs(self) < 1e15:
            return format(Decimal(self.text), "f")
        return repr(self) if "e" in self.text.lower() else self.text


def read_snapshot(path: Path) -> object:
    return json.loads(path.read_text(encoding="utf-8"), parse_float=SuppliedFloat)


def chart_label_lines(label: str) -> list[str] | None:
    """Wrap a label for the chart's name column, or return None if it cannot fit."""
    lines = textwrap.wrap(
        label, CHART_LABEL_COLUMNS, break_long_words=False, break_on_hyphens=False
    )
    if len(lines) > 2 or any(len(line) > CHART_LABEL_COLUMNS for line in lines):
        return None
    return lines


def _text(
    obj: dict, key: str, path: str, errors: list[str], limit: int = MAX_STRING
) -> str:
    value = obj.get(key)
    if not isinstance(value, str) or not value.strip():
        errors.append(f"{path}.{key}: required nonempty string")
        return ""
    if len(value) > limit:
        errors.append(f"{path}.{key}: longer than {limit} characters")
    return value


def _url(value: object, path: str, errors: list[str], fixture: bool) -> None:
    if not isinstance(value, str):
        errors.append(f"{path}: URL missing")
        return
    p = urlsplit(value)
    if (
        p.scheme != "https"
        or not p.hostname
        or p.username
        or p.password
        or p.query
        or p.fragment.startswith("access_token")
    ):
        errors.append(f"{path}: expected a secret-free HTTPS source URL")
        return
    if p.hostname not in {"github.com", "api.github.com", "docs.github.com"} and not (
        fixture and p.hostname == "example.invalid"
    ):
        errors.append(f"{path}: unsupported evidence host {p.hostname}")
    if any(
        term in (p.query + p.fragment).lower()
        for term in ("token", "signature", "auth=", "key=")
    ):
        errors.append(f"{path}: query/fragment may contain a secret")


def validate_snapshot(data: object) -> list[str]:
    """Return warnings, or raise SnapshotError with all validation failures."""
    errors: list[str] = []
    warnings: list[str] = []
    if not isinstance(data, dict):
        raise SnapshotError("root: expected JSON object")
    if data.get("schema_version") != "1":
        errors.append("schema_version: expected '1'")
    fixture = data.get("mode") == "fixture"
    report = data.get("report")
    if not isinstance(report, dict):
        raise SnapshotError("report: required object")
    for field in ("title", "repository", "audience", "verdict", "selection_rationale"):
        _text(report, field, "report", errors)
    asof = _aware(report.get("as_of"), "report.as_of", errors)
    start = end = None
    for field in ("window_start", "window_end"):
        try:
            d = date.fromisoformat(report[field])
        except (KeyError, ValueError, TypeError):
            errors.append(f"report.{field}: expected YYYY-MM-DD")
            continue
        if field == "window_start":
            start = d
        else:
            end = d
    if start and end and (start > end or (end - start).days > 60):
        errors.append("report.window: must be forward and bounded <= 60 days")
    if end and asof and end > asof.date():
        errors.append("report.window_end: cannot exceed as_of date")
    projects = data.get("projects")
    if not isinstance(projects, list) or not 1 <= len(projects) <= 6:
        errors.append("projects: require 1-6 major initiatives")
        projects = []
    seen_projects: set[str] = set()
    seen_items: set[str] = set()
    for pi, project in enumerate(projects):
        path = f"projects[{pi}]"
        if not isinstance(project, dict):
            errors.append(f"{path}: expected object")
            continue
        pid = _text(project, "id", path, errors)
        if not SLUG.fullmatch(pid):
            errors.append(f"{path}.id: use lowercase stable slug")
        if pid in seen_projects:
            errors.append(f"{path}.id: duplicate project ID")
        seen_projects.add(pid)
        for key in ("name", "milestone", "summary", "priority", "decision_needed"):
            _text(project, key, path, errors)
        label = project.get("chart_label", project.get("name"))
        if (
            not isinstance(label, str)
            or not label.strip()
            or chart_label_lines(label) is None
        ):
            errors.append(
                f"{path}.chart_label: required concise chart label that fits two lines of "
                f"{CHART_LABEL_COLUMNS} characters"
            )
        items = project.get("work_items")
        if not isinstance(items, list) or not items:
            errors.append(f"{path}.work_items: nonempty list required")
            items = []
        if len(items) > 75:
            errors.append(
                f"{path}.work_items: exceeds 75; split into more focused projects"
            )
        local_ids: set[str] = set()
        for wi, item in enumerate(items):
            ip = f"{path}.work_items[{wi}]"
            if not isinstance(item, dict):
                errors.append(f"{ip}: expected object")
                continue
            iid = _text(item, "id", ip, errors)
            if not SLUG.fullmatch(iid):
                errors.append(f"{ip}.id: use lowercase stable slug")
            if iid in local_ids:
                errors.append(f"{ip}.id: duplicate item ID within project")
            local_ids.add(iid)
            seen_items.add(f"{pid}/{iid}")
            for key in ("title", "evidence", "next_step"):
                _text(item, key, ip, errors)
            status, stage, level = (
                item.get("status"),
                item.get("stage"),
                item.get("evidence_level"),
            )
            if status not in STATUSES:
                errors.append(f"{ip}.status: unknown value")
            if stage not in STAGES:
                errors.append(f"{ip}.stage: unknown value")
            if level not in LEVELS:
                errors.append(f"{ip}.evidence_level: unknown value")
            if status == "complete":
                required = {
                    "design": "accepted",
                    "source": "merged",
                    "live": "live_qualified",
                }.get(stage)
                if level != required:
                    errors.append(
                        f"{ip}: complete {stage} requires evidence_level={required}; source-only cannot imply live qualification"
                    )
            if status == "blocked":
                _text(item, "blocker", ip, errors)
            _url(item.get("source_url"), f"{ip}.source_url", errors, fixture)
            observed = _aware(item.get("observed_at"), f"{ip}.observed_at", errors)
            if asof and observed and observed > asof + timedelta(minutes=1):
                errors.append(
                    f"{ip}.observed_at: future observation relative to report"
                )
            if asof and observed and (asof - observed).days > 14:
                warnings.append(
                    f"{ip}: evidence older than 14 days; mark stale/unknown if necessary"
                )
        for di, dep in enumerate(project.get("dependencies", [])):
            dp = f"{path}.dependencies[{di}]"
            if (
                not isinstance(dep, dict)
                or dep.get("from") not in local_ids
                or dep.get("to") not in local_ids
            ):
                errors.append(f"{dp}: unknown from/to work-item ID")
            elif dep["from"] == dep["to"]:
                errors.append(f"{dp}: self-dependency")
        for mi, metric in enumerate(project.get("metrics", [])):
            mp = f"{path}.metrics[{mi}]"
            if not isinstance(metric, dict):
                errors.append(f"{mp}: expected object")
                continue
            for key in ("name", "unit"):
                _text(metric, key, mp, errors)
            value = metric.get("value")
            if (
                isinstance(value, bool)
                or not isinstance(value, (int, float))
                or not (-1e12 < value < 1e12)
            ):
                errors.append(f"{mp}.value: numeric, bounded measurement required")
            sample = metric.get("sample_size")
            if isinstance(sample, bool) or not isinstance(sample, int) or sample <= 0:
                errors.append(f"{mp}.sample_size: positive integer required")
            _url(metric.get("source_url"), f"{mp}.source_url", errors, fixture)
            observed = _aware(metric.get("observed_at"), f"{mp}.observed_at", errors)
            if asof and observed and observed > asof:
                errors.append(f"{mp}.observed_at: future measurement")
            has_num = "numerator" in metric
            has_den = "denominator" in metric
            if has_num != has_den:
                errors.append(f"{mp}: numerator and denominator must both be present")
            if metric.get("unit") == "%" and not (has_num and has_den):
                errors.append(f"{mp}: percentage requires numerator and denominator")

            def numeric(v: object) -> bool:
                if isinstance(v, bool) or not isinstance(v, (int, float)):
                    return False
                try:
                    return math.isfinite(v)
                except OverflowError:
                    return False

            if has_num and (
                not numeric(metric["numerator"]) or metric["numerator"] < 0
            ):
                errors.append(f"{mp}.numerator: finite nonnegative number required")
            if has_den and (
                not numeric(metric["denominator"]) or metric["denominator"] <= 0
            ):
                errors.append(f"{mp}.denominator: finite positive number required")
            if (
                metric.get("unit") == "%"
                and has_num
                and has_den
                and numeric(metric["numerator"])
                and numeric(metric["denominator"])
                and metric["denominator"] > 0
                and metric["numerator"] >= 0
                and numeric(value)
            ):
                if metric["numerator"] > metric["denominator"] or not 0 <= value <= 100:
                    errors.append(f"{mp}: percentage ratio/value out of bounds")
                else:
                    # Value is a percentage on [0, 100], rounded to its supplied precision.
                    # Decimal avoids binary-float drift when checking 1/3 or half-way cases.
                    precision = min(Decimal(str(value)).as_tuple().exponent, 0)
                    if precision < -6:
                        errors.append(
                            f"{mp}.value: percentage precision exceeds six decimal places"
                        )
                    else:
                        expected = (
                            Decimal(str(metric["numerator"]))
                            * 100
                            / Decimal(str(metric["denominator"]))
                        ).quantize(Decimal(1).scaleb(precision), rounding=ROUND_HALF_UP)
                        if Decimal(str(value)) != expected:
                            errors.append(
                                f"{mp}: percentage value inconsistent with numerator/denominator"
                            )
        for ri, risk in enumerate(project.get("risks", [])):
            rp = f"{path}.risks[{ri}]"
            if not isinstance(risk, dict):
                errors.append(f"{rp}: expected object")
                continue
            for key in ("description", "mitigation"):
                _text(risk, key, rp, errors)
            _url(risk.get("source_url"), f"{rp}.source_url", errors, fixture)
    for group in ("highlights", "decisions"):
        entries = data.get(group, [])
        if not isinstance(entries, list) or len(entries) > 6:
            errors.append(f"{group}: expected <= 6 entries")
            continue
        for i, obj in enumerate(entries):
            p = f"{group}[{i}]"
            if not isinstance(obj, dict):
                errors.append(f"{p}: expected object")
                continue
            keys = (
                ("title", "detail")
                if group == "highlights"
                else ("question", "recommended_action", "owner")
            )
            for key in keys:
                _text(obj, key, p, errors)
            _url(obj.get("source_url"), f"{p}.source_url", errors, fixture)
    if errors:
        raise SnapshotError("\n".join(errors))
    return warnings


def counts(snapshot: dict) -> dict[str, dict[str, int]]:
    return {
        p["id"]: {
            s: sum(item["status"] == s for item in p["work_items"])
            for s in sorted(STATUSES)
        }
        for p in snapshot["projects"]
    }


def load_snapshot(path: Path) -> dict:
    data = read_snapshot(path)
    validate_snapshot(data)
    return data


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshot", type=Path)
    args = parser.parse_args()
    try:
        data = read_snapshot(args.snapshot)
        warnings = validate_snapshot(data)
    except (OSError, json.JSONDecodeError, SnapshotError) as e:
        print(f"FAILED: {e}", file=sys.stderr)
        return 1
    print(
        f"PASS: {len(data['projects'])} projects, {sum(len(p['work_items']) for p in data['projects'])} items; evidence checked"
    )
    for w in warnings:
        print("WARNING:", w)
    return 0


if __name__ == "__main__":
    sys.exit(main())
