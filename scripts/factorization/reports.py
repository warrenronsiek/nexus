# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary Reads versioned JSON snapshots and extracts typed report records.
"""Diff historical snapshots and recover evidence from local reports."""

from __future__ import annotations

import json
from collections.abc import Iterator
from pathlib import Path


class FactorizationError(ValueError):
    """A malformed request, snapshot or analysis contract."""


def read_report(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise FactorizationError("Expected a JSON report object")
    manifest = data.get("manifest")
    if not isinstance(manifest, dict) or manifest.get("schema_version") != "1":
        raise FactorizationError("Expected a factorization report with schema version 1")
    if not all(isinstance(manifest.get(key), str) for key in ("snapshot_id", "contract_hash")):
        raise FactorizationError("Report has no snapshot or contract identity")
    return data


def explain(report: dict, result_id: str) -> dict:
    matches = [entry for entry in report_entries(report) if result_id in entry_ids(entry)]
    if len(matches) != 1:
        raise FactorizationError(f"Expected one result named {result_id!r}, found {len(matches)}")
    return {"manifest": report["manifest"], "scope": report.get("scope"), "result": matches[0]}


def report_entries(report: dict) -> Iterator[dict]:
    for group in ("metrics", "findings", "rankings", "results", "rows", "entries", "pairs"):
        for entry in report.get(group, []):
            if isinstance(entry, dict):
                yield entry


def entry_ids(entry: dict) -> tuple[str | None, ...]:
    return (entry.get("metric_id"), entry.get("fingerprint"), entry.get("id"), entry.get("scope_id"))


def number_delta(before: object, after: object) -> int | float | None:
    return after - before if type(before) in (int, float) and type(after) in (int, float) else None


def numeric_deltas(before: object, after: object) -> dict | int | float | None:
    if isinstance(before, dict) and isinstance(after, dict):
        return {key: numeric_deltas(before[key], after[key]) for key in before.keys() & after.keys()}
    return number_delta(before, after)


def metric_diff(before: dict, after: dict, compatible: bool) -> list[dict]:
    earlier = {item["metric_id"]: item for item in before.get("metrics", [])}
    current = {item["metric_id"]: item for item in after.get("metrics", [])}
    return [
        compare_metric(key, earlier.get(key, {}), current.get(key, {}), compatible)
        for key in sorted(earlier.keys() | current.keys())
    ]


def compare_metric(key: str, before: dict, after: dict, compatible: bool) -> dict:
    same_definition = all(before.get(field) == after.get(field)
                          for field in ("definition_version", "unit", "parameters"))
    comparable = compatible and same_definition and before.get("status") == after.get("status") == "ok"
    return {
        "metric_id": key, "comparable": comparable,
        "delta": number_delta(before.get("value"), after.get("value")) if comparable else None,
        "before": before or None, "after": after or None,
        "components_delta": numeric_deltas(before.get("components"), after.get("components"))
        if comparable else None,
    }


def selection_contract(report: dict) -> dict:
    dynamic = {"direct_unit_ids", "footprint_unit_ids"}
    return {key: {field: value for field, value in report[key].items() if field not in dynamic}
            for key in ("scope", "left", "right") if isinstance(report.get(key), dict)}


def compare_reports(before: dict, after: dict, allow_contract_change: bool) -> tuple[dict, int]:
    old_contract = before["manifest"]["contract_hash"]
    new_contract = after["manifest"]["contract_hash"]
    same_selection = selection_contract(before) == selection_contract(after)
    compatible = old_contract == new_contract and same_selection
    if not before.get("metrics") or not after.get("metrics"):
        raise FactorizationError("Diff expects two analyze or compare reports with metric records")
    result = {
        "status": "ok" if compatible else "incompatible", "same_selection": same_selection,
        "before": before["manifest"], "after": after["manifest"],
        "coverage": {"before": before.get("coverage"), "after": after.get("coverage"),
                     "delta": numeric_deltas(before.get("coverage"), after.get("coverage"))
                     if compatible else None},
        "metrics": metric_diff(before, after, compatible),
    }
    return result, 0 if compatible or allow_contract_change else 2
