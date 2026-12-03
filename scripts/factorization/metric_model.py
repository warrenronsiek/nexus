# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-index-records
"""Select physical units and attach a common evidence envelope to measurements."""

from __future__ import annotations

from collections import defaultdict
from collections.abc import Iterable
from dataclasses import dataclass
from functools import cached_property
from pathlib import Path
import runpy
from typing import TypedDict, Unpack


# The pinned distribution lives in this checkout and is tested against its own vectors.
KERNEL = runpy.run_path(str(Path(__file__).resolve().parents[2] /
                            "skills/factorization/vendor/scripts/metric_kernel.py"))

GRAPH_KINDS = ("calls", "imports", "type_uses", "reads", "writes", "schema_references")
SCOPE_FIELDS = {
    "unit": "id", "file": "path", "module": "module", "package": "package",
    "feature": "features", "capability": "capabilities", "system": "systems", "test": "tests_features",
}
MULTIPLE_MEMBERSHIP = {"feature", "capability", "system", "test"}
UNCERTAIN = {"possible", "unresolved", "unavailable"}
SOURCE_GAP_STAGES = {"inventory", "extraction", "ownership"}


def known_classification(unit: dict) -> bool:
    return unit.get("classification") not in {None, "unknown", "unclassified", "unavailable", "ambiguous"}


def features(unit: dict) -> list[str] | None:
    return unit.get("features", []) if known_classification(unit) else None


def unit_ref(unit: dict) -> dict:
    return {"unit_id": unit["id"], "path": unit["path"], "line": unit["line"]}


def number(unit: dict, field: str) -> int | float | None:
    value = unit.get(field)
    return value if type(value) in {int, float} else None


def belongs(unit: dict, kind: str, value: str) -> bool:
    if kind == "feature" and (unit["corpus"] == "test" or not known_classification(unit)):
        return False
    field = unit.get(SCOPE_FIELDS[kind])
    if kind in MULTIPLE_MEMBERSHIP:
        return value in (field or ())
    return value == field


def split_selector(selector: str) -> tuple[str, str]:
    kind, separator, value = selector.partition(":")
    if not separator or not value or kind not in SCOPE_FIELDS:
        raise ValueError(f"invalid scope {selector!r}; use repo or kind:value")
    return kind, value


@dataclass(frozen=True)
class Footprint:
    corpus: str | None = None
    depth: int = 0
    direction: str = "outgoing"
    kinds: tuple[str, ...] = ()

    @cached_property
    def kind_set(self) -> frozenset[str]:
        return frozenset(self.kinds or GRAPH_KINDS)

    def validate(self) -> None:
        if self.depth < 0 or self.direction not in {"outgoing", "incoming", "both"} or self.kind_set.difference(GRAPH_KINDS):
            raise ValueError("invalid dependency footprint depth, direction, or edge kind")

    def step(self, index: MetricIndex, frontier: set[str]) -> set[str]:
        outgoing, incoming = index.adjacency
        adjacency = {"outgoing": (outgoing,), "incoming": (incoming,), "both": (outgoing, incoming)}
        return {target for links in adjacency[self.direction] for source in frontier
                for target, kind in links.get(source, ()) if kind in self.kind_set and
                in_corpus(index.units[target], self.corpus)}


@dataclass(frozen=True)
class MetricIndex:
    document: dict

    @cached_property
    def units(self) -> dict[str, dict]:
        return {unit["id"]: unit for unit in self.document["units"]}

    @cached_property
    def edges(self) -> tuple[dict, ...]:
        return tuple(sorted(self.document["edges"], key=edge_order))

    @cached_property
    def adjacency(self) -> tuple[dict, dict]:
        outgoing: dict[str, list] = defaultdict(list)
        incoming: dict[str, list] = defaultdict(list)
        for edge in self.edges:
            if edge["status"] == "resolved" and edge["target"] in self.units:
                outgoing[edge["source"]].append((edge["target"], edge["kind"]))
                incoming[edge["target"]].append((edge["source"], edge["kind"]))
        return outgoing, incoming

    @cached_property
    def settings(self) -> dict:
        return self.document.get("settings", {})

    @cached_property
    def source_gaps(self) -> dict[str, dict]:
        failed = {item["path"] for item in self.document.get("issues", ()) if item.get("stage") in SOURCE_GAP_STAGES}
        return {item["path"]: item for item in self.document["inventory"] if item["path"] in failed or missing_source(item)}

    def direct(self, selector: str, corpus: str | None) -> set[str]:
        if selector == "repo":
            return {identity for identity, unit in self.units.items() if in_corpus(unit, corpus)}
        kind, value = split_selector(selector)
        matches = {identity for identity, unit in self.units.items() if belongs(unit, kind, value)}
        if not matches and not self.known_empty_scope(kind, value):
            raise ValueError(f"unknown scope {selector!r}")
        return {identity for identity in matches if in_corpus(self.units[identity], corpus)}

    def known_empty_scope(self, kind: str, value: str) -> bool:
        return kind == "file" and any(item["path"] == value for item in self.document["inventory"])

    def names(self, scope_kind: str) -> list[str]:
        if scope_kind not in SCOPE_FIELDS:
            raise ValueError(f"unsupported ranking scope kind {scope_kind!r}")
        field = SCOPE_FIELDS[scope_kind]
        candidates = set()
        for unit in self.units.values():
            values = unit.get(field, ()) if scope_kind in MULTIPLE_MEMBERSHIP else (unit.get(field),)
            candidates.update(value for value in (values or ()) if value and belongs(unit, scope_kind, value))
        return sorted(f"{scope_kind}:{value}" for value in candidates)

    def scope(self, selector: str, **arguments: object) -> Scope:
        footprint = Footprint(**arguments)
        footprint.validate()
        direct = self.direct(selector, footprint.corpus)
        members = self.footprint(direct, footprint)
        return Scope(self, selector, direct, members, footprint)

    def footprint(self, direct: set[str], footprint: Footprint) -> set[str]:
        frontier, members = direct, set(direct)
        for _ in range(footprint.depth):
            frontier = footprint.step(self, frontier) - members
            if not frontier:
                break
            members.update(frontier)
        return members


def in_corpus(unit: dict, corpus: str | None) -> bool:
    return corpus is None or unit["corpus"] == corpus


def edge_order(edge: dict) -> tuple:
    return (edge["source"], edge["target"] or "", edge["kind"], edge["status"],
            edge.get("path", ""), edge.get("line", 0))


def missing_source(item: dict) -> bool:
    return item.get("disposition") in {"unsupported", "failed", "missing"} or (
        item.get("disposition") == "analyzed" and item.get("extraction_status") in {
            "failed", "unsupported", "unavailable", "partial",
        }
    )


@dataclass(frozen=True)
class Scope:
    index: MetricIndex
    selector: str
    direct: set[str]
    members: set[str]
    footprint: Footprint

    @property
    def kinds(self) -> frozenset[str]:
        return self.footprint.kind_set

    @cached_property
    def units(self) -> list[dict]:
        return [self.index.units[identity] for identity in sorted(self.members)]

    @cached_property
    def source_gaps(self) -> list[str]:
        # Unknown source can belong to an arbitrary semantic selector. Treat
        # semantic scopes conservatively while localizing path-bound scopes.
        kind, _, value = self.selector.partition(":")
        paths = {unit["path"] for unit in self.units}
        if kind == "file":
            paths.add(value)
        return sorted(path for path, item in self.index.source_gaps.items()
                      if (self.footprint.corpus is None or item.get("corpus") in {None, self.footprint.corpus}) and
                      (kind not in {"file", "unit"} or path in paths))

    @cached_property
    def unclassified_membership(self) -> int:
        kind = self.selector.split(":", 1)[0]
        if kind not in MULTIPLE_MEMBERSHIP and kind != "pair":
            return 0
        return sum(not known_classification(unit) and in_corpus(unit, self.footprint.corpus)
                   for unit in self.index.units.values())

    def weights(self, allocation: str) -> dict[str, float]:
        if allocation == "inclusive":
            return dict.fromkeys(self.members, 1.0)
        if allocation != "allocated" or not self.selector.startswith("feature:") or self.footprint.depth:
            raise ValueError("allocated mode requires a direct feature scope")
        return {unit["id"]: 1 / len(unit["features"]) for unit in self.units}

    def descriptor(self) -> dict:
        return {
            "scope_id": self.selector, "direct_unit_ids": sorted(self.direct),
            "footprint_unit_ids": sorted(self.members - self.direct), "corpus": self.footprint.corpus,
            "depth": self.footprint.depth, "direction": self.footprint.direction, "edge_kinds": sorted(self.kinds),
        }


def coverage(scope: Scope, eligible: list[dict], measured: Iterable[dict], unresolved_references: int) -> dict:
    observed = list(measured)
    return {
        "scope_units": len(scope.units), "eligible_units": len(eligible), "measured_units": len(observed),
        "eligible_mass": sum(number(unit, "mass") or 0 for unit in eligible),
        "measured_mass": sum(number(unit, "mass") or 0 for unit in observed),
        "eligible_files_with_source_gaps": scope.source_gaps,
        "unclassified_units_with_possible_membership": scope.unclassified_membership,
        "unresolved_references": unresolved_references,
    }


def limit_status(value: object, status: str, reason: str | None, incomplete: bool,
                 measured: list[dict]) -> tuple[object, str, str | None]:
    if not incomplete or status in {"unavailable", "partial"}:
        return value, status, reason
    if status == "not_applicable" or not measured:
        return None, "unavailable", reason or "incomplete_required_evidence"
    return value, "partial", reason or "incomplete_required_evidence"


class MetricDetails(TypedDict, total=False):
    status: str
    reason: str | None
    measured: list[dict]
    eligible: list[dict]
    unresolved: int
    evidence: Iterable[dict]
    components: dict
    parameters: dict


def record(scope: Scope, metric_id: str, value: object, unit: str, **details: Unpack[MetricDetails]) -> dict:
    eligible = details.get("eligible", scope.units)
    observed = details.get("measured", eligible)
    unresolved = details.get("unresolved", 0)
    incomplete = bool(scope.source_gaps or scope.unclassified_membership or unresolved or len(observed) < len(eligible))
    value, status, reason = limit_status(value, details.get("status", "ok"), details.get("reason"), incomplete, observed)
    manifest = scope.index.document["manifest"]
    return {
        "metric_id": metric_id, "definition_version": str(scope.index.settings.get("metric_version", "1")),
        "scope_id": scope.selector, "value": value, "unit": unit, "status": status, "reason": reason,
        "coverage": coverage(scope, eligible, observed, unresolved), "evidence": list(details.get("evidence", ())),
        "components": details.get("components", {}), "parameters": details.get("parameters", {}),
        "configuration_hash": manifest.get("configuration_hash"), "snapshot_id": manifest.get("snapshot_id"),
    }
