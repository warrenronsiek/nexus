# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary native-metrics-projection: reconcile language adapter units and BCA source records.
"""Project the existing Nexus complexity score onto Factorization membership."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import asdict, dataclass, field, fields
from functools import cached_property
import json
from pathlib import Path

if __package__ == "scripts.factorization":
    from scripts import complexity_analysis as legacy
else:
    import complexity_analysis as legacy


NATIVE_CALLABLE_KINDS = {"function", "method"}
INCOMPLETE_SOURCE_STAGES = {"inventory", "extraction", "integrity", "ownership"}


def native_supported(unit: dict) -> bool:
    path = unit["path"]
    return Path(path).suffix in legacy.ANALYZABLE_SUFFIXES and "\n" not in path


def unit_callable_key(unit: dict) -> tuple[str, int, int]:
    return unit["symbol"].rsplit("::", 1)[-1], unit["line"], unit["end_line"]


def legacy_callable_key(unit: legacy.UnitMetric) -> tuple[str, int, int]:
    return unit.name, unit.span.start_line, unit.span.end_line


def group_by_path(units: list[dict]) -> dict[str, list[dict]]:
    grouped = defaultdict(list)
    for unit in units:
        grouped[unit["path"]].append(unit)
    return grouped


def contained_units(units: list[dict]) -> dict[str, set[str]]:
    owners = {unit["id"]: unit["parent"] for unit in units}
    descendants = {identity: {identity} for identity in owners}
    for identity, parent in owners.items():
        seen = {identity}
        while parent in owners and parent not in seen:
            descendants[parent].add(identity)
            seen.add(parent)
            parent = owners[parent]
    return descendants


def callable_matches(units: list[dict], records: list[legacy.UnitMetric]) -> dict[str, legacy.UnitMetric]:
    source = defaultdict(list)
    for unit in units:
        if unit["kind"] in NATIVE_CALLABLE_KINDS:
            source[unit_callable_key(unit)].append(unit["id"])
    native = defaultdict(list)
    for record in records:
        if record.kind in NATIVE_CALLABLE_KINDS:
            native[legacy_callable_key(record)].append(record)
    return {
        definitions[0]: native[key][0]
        for key, definitions in source.items()
        if len(definitions) == 1 and len(native[key]) == 1
    }


@dataclass
class ProjectedMeasures:
    records: list[legacy.UnitMetric] = field(default_factory=list)
    units: set[str] = field(default_factory=set)


@dataclass(frozen=True)
class FileProjection:
    source: list[dict]
    records: list[legacy.UnitMetric]

    @cached_property
    def subtrees(self) -> list[tuple[set[str], legacy.UnitMetric]]:
        descendants = contained_units(self.source)
        matches = callable_matches(self.source, self.records)
        return [
            (descendants[identity], record)
            for identity, record in sorted(matches.items(), key=lambda item: (-len(descendants[item[0]]), item[0]))
        ]

    def select(self, members: set[str]) -> ProjectedMeasures:
        entire_source = {unit["id"] for unit in self.source}
        full_records = [record for record in self.records if record.kind == "unit"]
        if len(full_records) == 1 and entire_source <= members:
            return ProjectedMeasures(full_records, entire_source)
        projection = ProjectedMeasures()
        for definitions, record in self.subtrees:
            if definitions <= members and definitions.isdisjoint(projection.units):
                projection.records.append(record)
                projection.units.update(definitions)
        return projection


@dataclass(frozen=True)
class NativeSnapshot:
    formula: str | None = None
    weights: dict = field(default_factory=dict)
    files: dict[str, FileProjection] = field(default_factory=dict)
    unavailable: str | None = None

    def select(self, selected: dict[str, list[dict]]) -> ProjectedMeasures:
        combined = ProjectedMeasures()
        for path, units in sorted(selected.items()):
            if projection := self.files.get(path):
                evidence = projection.select({unit["id"] for unit in units})
                combined.records.extend(evidence.records)
                combined.units.update(evidence.units)
        return combined


def native_files(root: Path, source: dict[str, list[dict]], weights: legacy.RankingWeights) -> dict:
    if not source:
        return {}
    documents = legacy.run_bca_metrics(root, [root / path for path in sorted(source)])
    grouped = defaultdict(list)
    for record in legacy.collect_units(root, documents, weights):
        grouped[record.path].append(record)
    return {path: FileProjection(source[path], records) for path, records in grouped.items() if path in source}


def totals(records: list[legacy.UnitMetric], attribute: str) -> dict[str, float]:
    return {
        option.name: sum(getattr(getattr(record, attribute), option.name) for record in records)
        for option in fields(legacy.RankingSignals)
    }


def native_status(eligible: list[dict], projected: ProjectedMeasures, snapshot: NativeSnapshot) -> tuple[str, str | None]:
    if not eligible:
        return "not_applicable", "Scope has no units in a language covered by Nexus BCA"
    if snapshot.unavailable:
        return "unavailable", snapshot.unavailable
    if not projected.records:
        return "unavailable", "No BCA whole-file or mutually matched callable evidence covers the selected units"
    return "ok", None


def native_coverage(selected: list[dict], eligible: list[dict], projected: ProjectedMeasures) -> dict:
    measured = [unit for unit in selected if unit["id"] in projected.units]
    return {
        "eligible_units": len(selected), "measured_units": len(measured),
        "eligible_mass": sum(unit["mass"] for unit in selected),
        "measured_mass": sum(unit["mass"] for unit in measured),
        "native_eligible_units": len(eligible),
        "native_eligible_mass": sum(unit["mass"] for unit in eligible),
        "eligible_files": len({unit["path"] for unit in selected}),
        "measured_files": len({unit["path"] for unit in measured}),
        "missing_paths": sorted({unit["path"] for unit in selected if unit["id"] not in projected.units}),
    }


@dataclass(frozen=True)
class NativeMeasures:
    root: Path
    index: dict

    @cached_property
    def units(self) -> dict[str, dict]:
        return {unit["id"]: unit for unit in self.index["units"]}

    @cached_property
    def snapshot(self) -> NativeSnapshot:
        try:
            weights = legacy.load_policy(self.root).ranking
        except (legacy.AnalysisError, OSError, ValueError) as error:
            return NativeSnapshot(unavailable=f"Nexus complexity policy could not load: {error}")
        gaps = {item["path"] for item in self.index.get("issues", []) if item["stage"] in INCOMPLETE_SOURCE_STAGES}
        source = group_by_path([unit for unit in self.units.values() if native_supported(unit) and unit["path"] not in gaps])
        formula = legacy.ranking_formula(weights)
        try:
            return NativeSnapshot(formula, asdict(weights), native_files(self.root.resolve(), source, weights))
        except (legacy.AnalysisError, OSError, json.JSONDecodeError) as error:
            return NativeSnapshot(formula, asdict(weights), unavailable=f"Nexus BCA evidence could not load: {error}")

    def measure(self, members: set[str]) -> dict:
        selected = [self.units[identity] for identity in sorted(members)]
        eligible = [unit for unit in selected if native_supported(unit)]
        snapshot = self.snapshot if eligible else NativeSnapshot()
        projected = snapshot.select(group_by_path(eligible))
        status, reason = native_status(eligible, projected, snapshot)
        if status == "ok" and len(projected.units) < len(selected):
            status, reason = "partial", "Selected source includes units without an independently attributable Nexus complexity measurement"
        manifest = self.index.get("manifest", {})
        return {
            "metric_id": "nexus.complexity", "definition_version": "1", "unit": "weighted_nexus_complexity",
            "value": sum(record.architectural_load for record in projected.records) if projected.records else None,
            "status": status, "reason": reason, "coverage": native_coverage(selected, eligible, projected),
            "components": {
                "formula": snapshot.formula, "signals": totals(projected.records, "signals") if projected.records else {},
                "contributions": totals(projected.records, "contributions") if projected.records else {},
            },
            "evidence": [
                {"path": record.path, "symbol": record.name, "kind": record.kind,
                 **asdict(record.span), "architectural_load": record.architectural_load}
                for record in projected.records
            ],
            "parameters": {
                "ranking_weights": snapshot.weights, "attribution": "whole_file_or_disjoint_named_callables",
                "allocation": "inclusive",
            },
            "configuration_hash": manifest.get("configuration_hash"), "snapshot_id": manifest.get("snapshot_id"),
        }
