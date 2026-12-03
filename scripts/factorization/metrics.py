# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @entrypoint factorization scope metrics and ranking
# @boundary factorization-index-records
"""Repository-owned measurement, selection, comparison, and ranking API."""

from __future__ import annotations

from dataclasses import dataclass
from functools import cached_property
from itertools import combinations
from typing import Callable

from .metric_code import CloneCatalogue, TagCatalogue, feature_allocation, scattering, source_metrics
from .metric_cohesion import CohesionCatalogue
from .metric_graph import Cycles, GraphMeasures, StateMeasures
from .metric_model import MetricIndex, Scope
from .metric_pairs import PairMetrics
from .metric_settings import settings_table


DEFAULT_PROFILES = {
    "largest-implementation": {"question": "Which scopes have the largest included implementation?",
                               "order": ["-size.mass"]},
    "control-burden": {"question": "Which scopes contain the most control decisions?",
                       "order": ["-control.decisions", "-size.mass"]},
    "control-density": {"question": "Which scopes have the most decisions per owned token?",
                        "order": ["-control.decision_density", "-control.decisions"]},
    "clone-excess": {"question": "Which scopes carry the most globally attributed clone mass?",
                     "order": ["-clone.excess_mass", "-size.mass"]},
    "cycle-burden": {"question": "Which scopes contribute the most typed edges to whole-index cycles?",
                     "order": ["-cycle.edge_burden", "-dependency.outgoing"]},
    "mixing-exposure": {"question": "Which scopes have the most mass exposed to tag mixing?",
                        "order": ["-tag.mixing_exposure", "-size.mass"]},
    "residual-similarity": {"question": "Which feature pairs have the greatest residual compression gain?",
                            "order": ["-compression.positive_residual_gain", "-compression.residual_gain"]},
}

SCOPE_RANK_METRICS = frozenset({
    "size.mass", "control.decisions", "control.decision_density", "control.nesting", "control.max_callable_mass",
    "dependency.outgoing", "dependency.incoming", "dependency.boundary", "cycle.edge_burden",
    "structure.disconnectedness", "state.read_resources", "state.write_resources", "clone.excess_mass",
    "clone.excess_density", "tag.mixing", "tag.mixing_exposure", "feature.scattering_entropy",
    "feature.effective_containers", "cohesion.lcom_ck", "cohesion.method_pairs", "nexus.complexity",
})
PAIR_RANK_METRICS = frozenset({
    "shared.source_mass", "shared.source_fraction", "compression.residual_gain", "compression.positive_residual_gain",
    "compression.ncd", "shared.dependency_targets", "shared.residual_call_edges", "state.overlap.write_write",
    "state.overlap.write_read", "state.overlap.read_read", "clone.shared_core_mass", "clone.residual_excess_mass",
})


@dataclass(frozen=True)
class ReportOptions:
    allocation: str = "inclusive"
    namespace: str = "features"
    container: str = "file"

    @classmethod
    def consume(cls, arguments: dict) -> ReportOptions:
        return cls(**{key: arguments.pop(key) for key in ("allocation", "namespace", "container") if key in arguments})


@dataclass(frozen=True)
class Measurements:
    indexes: MetricIndex

    @cached_property
    def clones(self) -> CloneCatalogue:
        return CloneCatalogue(self.indexes)

    @cached_property
    def graph(self) -> GraphMeasures:
        return GraphMeasures(self.indexes)

    @cached_property
    def pairs(self) -> PairMetrics:
        return PairMetrics(self.graph)

    @cached_property
    def cycles(self) -> Cycles:
        return Cycles(self.graph)

    @cached_property
    def cohesion(self) -> CohesionCatalogue:
        return CohesionCatalogue(self.indexes)

    @cached_property
    def tag_catalogues(self) -> dict[tuple[str, str], TagCatalogue]:
        return {}

    def tags(self, options: ReportOptions) -> TagCatalogue:
        key = (options.namespace, options.container)
        if key not in self.tag_catalogues:
            self.tag_catalogues[key] = TagCatalogue(self.indexes, *key)
        return self.tag_catalogues[key]

    def recipes(self, scope: Scope, options: ReportOptions) -> dict:
        weights = scope.weights(options.allocation)
        return {
            ("size", "control"): lambda: source_metrics(scope, weights, options.allocation),
            ("dependency",): lambda: self.graph.dependencies(scope, weights, options.allocation),
            ("cycle",): lambda: [self.cycles.metric(scope, weights, options.allocation)],
            ("structure",): lambda: [self.graph.disconnectedness(scope)],
            ("state",): lambda: StateMeasures(self.graph).metrics(scope),
            ("clone",): lambda: self.clones.metrics(scope, weights, options.allocation),
            ("tag",): lambda: self.tags(options).metrics(scope, weights, options.allocation),
            ("feature",): lambda: [*scattering(scope, weights, options.container, options.allocation), feature_allocation(scope)],
            ("cohesion",): lambda: self.cohesion.metrics(scope),
        }

    def measures(self, scope: Scope, options: ReportOptions, prefixes: set[str] | None = None) -> list[dict]:
        return [result for keys, collect in self.recipes(scope, options).items()
                if prefixes is None or prefixes.intersection(keys) for result in collect()]

    def analyze(self, scope: Scope, options: ReportOptions) -> dict:
        return {"scope": scope.descriptor(), "metrics": self.measures(scope, options)}


def select(index: dict, selector: str, **scope_options: object) -> set[str]:
    return MetricIndex(index).scope(selector, **scope_options).members


def analyze(index: dict, selector: str = "repo", **scope_options: object) -> dict:
    metric_index = MetricIndex(index)
    options = ReportOptions.consume(scope_options)
    return Measurements(metric_index).analyze(metric_index.scope(selector, **scope_options), options)


def compare(index: dict, left: str, right: str, **options: object) -> dict:
    metric_index = MetricIndex(index)
    return PairMetrics(GraphMeasures(metric_index)).compare(metric_index.scope(left, **options),
                                                            metric_index.scope(right, **options))


def configured_profile(settings: dict, profile: str) -> dict:
    custom = settings_table(settings_table(settings, "rankings"), profile)
    chosen = dict(DEFAULT_PROFILES.get(profile, {})) | custom
    validate_profile(profile, chosen)
    return chosen | {"name": profile, "partial": chosen.get("partial", "exclude"), "tie_breaker": "scope_id_ascending"}


def validate_profile(profile: str, chosen: dict) -> None:
    order = chosen.get("order")
    if not isinstance(order, list) or not order or not all(isinstance(term, str) and len(term) > 1 and
                                                             term[0] in "+-" for term in order):
        raise ValueError(f"ranking profile {profile!r} requires a nonempty order of +/-metric identifiers")
    partial = chosen.get("partial", "exclude")
    question = chosen.get("question")
    if partial not in ("exclude", "separate") or not isinstance(question, str) or not question.strip():
        raise ValueError(f"invalid question or partial-evidence policy for ranking profile {profile!r}")
    registered = PAIR_RANK_METRICS if is_pair_profile(chosen) else SCOPE_RANK_METRICS
    invalid = {term[1:] for term in order} - registered
    if invalid:
        raise ValueError(f"ranking profile {profile!r} has unknown or incompatible metrics: {', '.join(sorted(invalid))}")


def validate_rankings(settings: dict) -> None:
    for profile in settings_table(settings, "rankings"):
        configured_profile(settings, profile)


def positive_gain(record: dict) -> dict:
    gain = record["value"]
    return record | {"metric_id": "compression.positive_residual_gain", "value": max(0, gain) if gain is not None else None}


def ranking_row(identity: str, records: list[dict], order: list[str]) -> dict:
    metrics = {record["metric_id"]: record for record in records}
    if "compression.residual_gain" in metrics:
        gain = positive_gain(metrics["compression.residual_gain"])
        metrics[gain["metric_id"]] = gain
    try:
        compared = [metrics[term[1:]] for term in order]
    except KeyError as exc:
        raise ValueError(f"ranking profile refers to unavailable metric definition {exc.args[0]!r}") from exc
    return {"scope_id": identity, "values": [record["value"] for record in compared],
            "statuses": [record["status"] for record in compared],
            "reasons": [record["reason"] for record in compared]}


def sort_key(row: dict, order: list[str]) -> tuple:
    values = [(-value if term[0] == "-" else value) for term, value in zip(order, row["values"])]
    return (*values, row["scope_id"])


def complete_rank_evidence(row: dict) -> bool:
    return all(status == "ok" for status in row["statuses"])


def rank_report(rows: list[dict], profile: dict, limit: int | None) -> dict:
    comparable = [row for row in rows if complete_rank_evidence(row)]
    comparable.sort(key=lambda row: sort_key(row, profile["order"]))
    excluded = [row for row in rows if not complete_rank_evidence(row)]
    report = {"profile": profile, "rows": comparable[:limit], "eligible_count": len(comparable),
              "considered_count": len(rows), "excluded_count": len(excluded),
              "excluded": excluded, "limit": limit}
    if profile["partial"] == "separate":
        report["partial_rows"] = [row for row in excluded if "partial" in row["statuses"]]
    return report


def is_pair_profile(profile: dict) -> bool:
    return any(term[1:].startswith("compression.") for term in profile["order"])


def rank_pairs(measurements: Measurements, candidates: list[Scope], profile: dict,
               limit: int | None) -> dict:
    rows = []
    for left, right in combinations(candidates, 2):
        comparison = measurements.pairs.compare(left, right)
        identity = f"pair:{left.selector}|{right.selector}"
        rows.append(ranking_row(identity, comparison["metrics"], profile["order"]))
    return rank_report(rows, profile, limit) | {"population": "all_distinct_feature_pairs"}


def ranking_measures(analysis: Measurements, scope: Scope, options: ReportOptions, prefixes: set[str],
                     supplemental: Callable[[set[str]], dict] | None) -> list[dict]:
    measurements = analysis.measures(scope, options, prefixes)
    if supplemental is not None:
        measurements.append(supplemental(scope.members))
    return measurements


def rank(index: dict, profile: str, scope_kind: str = "feature", limit: int | None = None, **scope_options: object) -> dict:
    if limit is not None and limit < 1:
        raise ValueError("ranking limit must be positive")
    metric_index = MetricIndex(index)
    analysis = Measurements(metric_index)
    options = ReportOptions.consume(scope_options)
    params = configured_profile(metric_index.settings, profile)
    supplement = scope_options.pop("supplemental", None)
    candidates = [metric_index.scope(selector, **scope_options) for selector in metric_index.names(scope_kind)]
    if is_pair_profile(params):
        if scope_kind != "feature":
            raise ValueError("residual similarity ranks feature pairs")
        return rank_pairs(analysis, candidates, params, limit)
    supplemental = supplement if any(term[1:] == "nexus.complexity" for term in params["order"]) else None
    prefixes = {term[1:].split(".", 1)[0] for term in params["order"]}
    rows = [ranking_row(scope.selector, ranking_measures(analysis, scope, options, prefixes, supplemental), params["order"])
            for scope in candidates]
    return rank_report(rows, params, limit) | {"population": scope_kind}
