# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-index-records
"""Measure disjoint source, responsibility distribution, and duplicate cores."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass
from functools import cached_property
import hashlib
import json
import math

from .metric_model import KERNEL, MetricIndex, Scope, features, known_classification, number, record, unit_ref
from .metric_settings import clone_minimum


TOKEN_UNIT = "owned_canonical_tokens"
CALLABLES = {"function", "function_item", "async_function", "method", "closure", "lambda", "callable",
             "top_level", "shell_function", "value_function", "generator_function"}
DECLARATIVE_LANGUAGES = {"yaml", "toml", "json", "dockerfile", "html", "css", "xml", "gitignore"}


def weighted_total(values: dict[str, int | float], weights: dict[str, float]) -> int | float:
    return math.fsum(value * weights[identity] for identity, value in values.items() if identity in weights)


def source_contributions(units: list[dict], field: str) -> dict[str, int | float]:
    return {unit["id"]: value for unit in units if (value := number(unit, field)) is not None}


@dataclass(frozen=True)
class SourceMetric:
    field: str
    metric_id: str
    unit: str

    def eligible(self, scope: Scope) -> list[dict]:
        return scope.units if self.field == "mass" else control_population(scope)


def control_population(scope: Scope) -> list[dict]:
    return [unit for unit in scope.units if unit["language"] not in DECLARATIVE_LANGUAGES]


def additive_source(scope: Scope, metric: SourceMetric, weights: dict[str, float], allocation: str) -> dict:
    eligible = metric.eligible(scope)
    values = source_contributions(eligible, metric.field)
    measured = [unit for unit in eligible if unit["id"] in values]
    evidence = [unit_ref(item) | {"contribution": values[item["id"]] * weights[item["id"]]}
                for item in measured if values[item["id"]]]
    applicable = bool(eligible) or metric.field == "mass"
    return record(scope, metric.metric_id, weighted_total(values, weights) if applicable else None,
                  metric.unit, measured=measured, eligible=eligible, status="ok" if applicable else "not_applicable",
                  evidence=evidence, parameters={"allocation": allocation})


def decision_density(scope: Scope, weights: dict[str, float], allocation: str) -> dict:
    eligible = control_population(scope)
    measured = [unit for unit in eligible if number(unit, "decisions") is not None and
                number(unit, "mass") is not None]
    numerator = weighted_total(source_contributions(measured, "decisions"), weights)
    denominator = weighted_total(source_contributions(measured, "mass"), weights)
    ratio = KERNEL["density"](numerator, denominator)
    return record(scope, "control.decision_density", ratio["value"], "decisions_per_owned_token",
                  status=ratio["status"], reason=ratio.get("reason"), measured=measured, eligible=eligible,
                  components={"numerator": numerator, "denominator": denominator},
                  parameters={"allocation": allocation})


def local_maximum(scope: Scope) -> dict:
    measured = [unit for unit in scope.units if unit["kind"] not in CALLABLES or number(unit, "mass") is not None]
    candidates = [unit for unit in measured if unit["kind"] in CALLABLES]
    largest = max(candidates, key=lambda unit: number(unit, "mass") or 0, default=None)
    return record(scope, "control.max_callable_mass", number(largest, "mass") if largest else None,
                  TOKEN_UNIT, status="ok" if largest else "not_applicable", measured=measured,
                  evidence=[unit_ref(largest)] if largest else [])


def maximum_nesting(scope: Scope) -> dict:
    eligible = control_population(scope)
    measured = [unit for unit in eligible if number(unit, "nesting") is not None]
    deepest = max(measured, key=lambda unit: number(unit, "nesting") or 0, default=None)
    return record(scope, "control.nesting", number(deepest, "nesting") if deepest else None,
                  "maximum_control_nesting_depth", status="ok" if deepest else "not_applicable",
                  measured=measured, eligible=eligible, evidence=[unit_ref(deepest)] if deepest else [],
                  parameters={"aggregation": "maximum", "outermost_depth": 1})


def source_metrics(scope: Scope, weights: dict[str, float], allocation: str) -> list[dict]:
    additive = (
        SourceMetric("mass", "size.mass", TOKEN_UNIT),
        SourceMetric("decisions", "control.decisions", "decision_increments"),
    )
    return [*(additive_source(scope, metric, weights, allocation) for metric in additive),
            decision_density(scope, weights, allocation), maximum_nesting(scope), local_maximum(scope)]


def canonical_bytes(unit: dict) -> bytes:
    tokens = unit.get("tokens") or []
    return json.dumps(tokens, ensure_ascii=False, separators=(",", ":")).encode("utf-8") if tokens else b""


def clone_occurrences(units: list[dict], minimum: int) -> dict[tuple[str, ...], list[dict]]:
    candidates: dict[tuple[str, ...], list[dict]] = defaultdict(list)
    for unit in units:
        tokens = unit.get("tokens") or ()
        if unit["kind"] in CALLABLES and len(tokens) >= minimum:
            identity = unit["id"]
            candidates[tuple(tokens)].append({"id": identity, "source_id": identity,
                                               "start": 0, "end": len(tokens)})
    return candidates


def clone_family(tokens: tuple[str, ...], occurrences: list[dict]) -> dict:
    core = json.dumps(tokens, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    return {"id": "clone:" + hashlib.sha256(core).hexdigest(),
            "common_mass": len(tokens), "occurrences": occurrences}


@dataclass(frozen=True)
class CloneCatalogue:
    index: MetricIndex

    @cached_property
    def minimum(self) -> int:
        return clone_minimum(self.index.settings)

    @cached_property
    def families(self) -> list[dict]:
        candidates = clone_occurrences(list(self.index.units.values()), self.minimum)
        families = [clone_family(tokens, occurrences) for tokens, occurrences in candidates.items()
                    if len(occurrences) >= 2]
        return sorted(families, key=lambda family: family["id"])

    @cached_property
    def charges(self) -> dict[str, float]:
        return KERNEL["clone_excess"](self.families)["source_charges"]

    def evidence(self, scope: Scope) -> list[dict]:
        result = []
        for family in self.families:
            owners = [occurrence["source_id"] for occurrence in family["occurrences"]]
            if scope.members.intersection(owners):
                result.append({"family_id": family["id"], "common_mass": family["common_mass"],
                               "occurrences": [unit_ref(self.index.units[owner]) for owner in sorted(owners)]})
        return result

    def metrics(self, scope: Scope, weights: dict[str, float], allocation: str) -> list[dict]:
        measured = [unit for unit in scope.units if unit.get("tokens") is not None]
        value = weighted_total(self.charges, weights)
        denominator = weighted_total(source_contributions(measured, "mass"), weights)
        ratio = KERNEL["density"](value, denominator)
        parameters = {"allocation": allocation, "minimum_core_tokens": self.minimum,
                      "representation": "entire-exclusive-callable-token-sequence/v1",
                      "overlap_policy": "disjoint_owned_tokens", "clone_search": "exhaustive_exact_cores"}
        return [
            record(scope, "clone.excess_mass", value, "canonical_core_tokens", measured=measured,
                   components={"global_family_count": len(self.families)},
                   evidence=self.evidence(scope), parameters=parameters),
            record(scope, "clone.excess_density", ratio["value"], "core_tokens_per_owned_token",
                   status=ratio["status"], reason=ratio.get("reason"), measured=measured,
                   components={"numerator": value, "denominator": denominator}, parameters=parameters),
        ]


def container_id(unit: dict, level: str) -> str:
    return unit["path"] if level == "file" else unit["module"]


def tag_entry(unit: dict, namespace: str, level: str) -> dict:
    tags = unit.get(namespace, []) if known_classification(unit) else None
    return {"id": unit["id"], "container": container_id(unit, level), "tags": tags,
            "mass": number(unit, "mass")}


def container_results(index: MetricIndex, namespace: str, level: str) -> dict[str, dict]:
    entries: dict[str, list[dict]] = defaultdict(list)
    for unit in index.units.values():
        entry = tag_entry(unit, namespace, level)
        if entry["mass"] is not None:
            entries[entry["container"]].append(entry)
    return {key: KERNEL["tag_mixing"](items) for key, items in sorted(entries.items())}


@dataclass(frozen=True)
class TagCatalogue:
    index: MetricIndex
    namespace: str
    level: str

    @cached_property
    def containers(self) -> dict:
        if self.namespace not in {"features", "capabilities"} or self.level not in {"file", "module"}:
            raise ValueError("mixing requires a feature or capability namespace and file or module containers")
        return container_results(self.index, self.namespace, self.level)

    def metrics(self, scope: Scope, weights: dict[str, float], allocation: str) -> list[dict]:
        entries = [tag_entry(unit, self.namespace, self.level) for unit in scope.units]
        eligible = [entry | {"mass": entry["mass"] * weights[entry["id"]]} for entry in entries
                    if entry["tags"] and entry["mass"]]
        measured = [self.index.units[entry["id"]] for entry in entries if entry["tags"] is not None and
                    entry["mass"] is not None]
        population = MixingPopulation(measured, eligible, self.containers)
        return mixing_records(scope, population, {"namespace": self.namespace, "container": self.level,
                                                  "allocation": allocation})


@dataclass(frozen=True)
class MixingPopulation:
    measured: list[dict]
    eligible: list[dict]
    containers: dict[str, dict]

    def selected_containers(self, scope: Scope, level: str) -> dict:
        return {name: self.containers[name] for name in sorted({container_id(unit, level) for unit in scope.units})
                if name in self.containers}


def mixing_records(scope: Scope, population: MixingPopulation, parameters: dict) -> list[dict]:
    exposure = KERNEL["mixing_exposure"](population.eligible, population.containers)
    mass = sum(entry["mass"] for entry in population.eligible)
    score = exposure["value"]
    status = exposure["status"]
    components = {"eligible_tag_mass": mass, "containers": population.selected_containers(scope, parameters["container"])}
    evidence = [{"container_id": key, "mixing": measure["value"]}
                for key, measure in components["containers"].items() if measure["value"]]
    mixing = score / mass if mass and score is not None else None
    return [
        record(scope, "tag.mixing", mixing, "expected_jaccard_distance", measured=population.measured,
               status=status if mass else "not_applicable", reason=exposure.get("reason") if mass else "no_eligible_positive_tag_mass",
               evidence=evidence, components=components, parameters=parameters),
        record(scope, "tag.mixing_exposure", score, "owned_tokens_times_jaccard_distance", measured=population.measured,
               status=status, reason=exposure.get("reason"), evidence=evidence, parameters=parameters),
    ]


def scattering(scope: Scope, weights: dict[str, float], level: str, allocation: str) -> list[dict]:
    measured = [unit for unit in scope.units if number(unit, "mass") is not None]
    masses: dict[str, float] = defaultdict(float)
    if scope.selector.startswith("feature:"):
        for unit in measured:
            masses[container_id(unit, level)] += unit["mass"] * weights[unit["id"]]
    result = KERNEL["effective_scattering"](dict(masses))
    return [record(scope, metric, result[field], unit, status=result["status"], reason=result.get("reason"),
                   measured=measured, components={"container_masses": dict(sorted(masses.items()))},
                   parameters={"container": level, "allocation": allocation})
            for metric, field, unit in (
                ("feature.scattering_entropy", "entropy", "nats"),
                ("feature.effective_containers", "value", "effective_containers"),
            )]


def feature_allocation(scope: Scope) -> dict:
    population = [unit for unit in scope.units if number(unit, "mass") is not None]
    # Tests belong to the separate tests_features relation, not direct implementation.
    inputs = [unit | {"features": [] if unit["corpus"] == "test" else features(unit)} for unit in population]
    result = KERNEL["feature_allocation"](inputs)
    return record(scope, "feature.allocated_mass", result["value"], TOKEN_UNIT, measured=population,
                  status=result["status"], reason=result.get("reason"),
                  components={key: result[key] for key in ("inclusive", "allocated", "total_mass", "unknown_units")},
                  parameters={"policy": "equal_direct_labels_with_shared_and_unknown_buckets"})
