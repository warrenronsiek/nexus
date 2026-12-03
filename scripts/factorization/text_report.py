# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Render concise terminal reports from the deterministic records."""

from __future__ import annotations

import json
from collections.abc import Iterator


def render(report: dict) -> str:
    prefix = report.get("command", "factorization")
    lines = [f"{prefix} — {report.get('status', 'ok')}"]
    if manifest := report.get("manifest"):
        lines.append(f"Snapshot {manifest['snapshot_id']}")
    lines.extend(coverage_lines(report.get("repository_coverage", report.get("coverage", {})) or {}))
    lines.extend(metric_lines(report.get("metrics", [])))
    lines.extend(toolchain_lines(report))
    lines.extend(ranking_lines(report))
    for finding in report.get("findings", []):
        if finding.get("severity") != "info":
            lines.append(f"{finding['stage']} {finding['path']}: {finding['reason']}")
    if "result" in report:
        lines.append(json.dumps(report["result"], ensure_ascii=False, indent=2, sort_keys=True))
    if report.get("native"):
        lines.append(f"Native lint — {report['native']['status']}")
        lines.extend(report["native"]["diagnostics"])
        lines.extend(json.dumps(item, ensure_ascii=False, sort_keys=True)
                     for item in report["native"]["near_copy_violations"])
    return "\n".join(lines) + "\n"


def coverage_lines(coverage: dict) -> Iterator[str]:
    if source := coverage.get("source"):
        yield f"Source files: {source['measured_files']} / {source['eligible_files']} extracted"
    if classification := coverage.get("classification"):
        yield (f"Classification: {classification['classified_units']} / "
               f"{classification['eligible_units']} units")
    if dispositions := coverage.get("file_dispositions"):
        yield "Inventory: " + ", ".join(f"{count} {name}" for name, count in dispositions.items())
    if relationships := coverage.get("relationships"):
        yield "Relationships: " + ", ".join(f"{count} {name}" for name, count in relationships.items())


def metric_lines(metrics: list[dict]) -> Iterator[str]:
    for item in metrics:
        if "delta" in item:
            yield f"{item['metric_id']}  delta={item['delta']}"
        else:
            yield f"{item['metric_id']}  {item.get('value')} {item.get('unit', '')}  [{item['status']}]"


def toolchain_lines(report: dict) -> Iterator[str]:
    if "parsers" not in report:
        return
    for name, version in report["parsers"].items():
        yield f"{name} — {version or 'missing'}"
    yield f"BCA — {report['bca'] or 'missing'}"


def ranking_lines(report: dict) -> Iterator[str]:
    if profile := report.get("profile"):
        yield (f"Profile {profile['name']} — {report['eligible_count']} eligible, "
               f"{report['excluded_count']} excluded, {report['considered_count']} considered")
    for key in ("rankings", "results", "rows", "entries", "pairs", "partial_rows"):
        for item in report.get(key, []):
            yield json.dumps(item, ensure_ascii=False, sort_keys=True)
