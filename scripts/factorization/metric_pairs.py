# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-index-records
"""Compare residual source representations and resolved sharing evidence."""

from __future__ import annotations

from dataclasses import dataclass
from functools import cached_property

from .metric_code import TOKEN_UNIT, CloneCatalogue, canonical_bytes
from .metric_graph import GraphMeasures, StateAccess, StateMeasures, distinct
from .metric_model import KERNEL, Scope, number, record, unit_ref
from .metric_settings import compression_settings


def combined(left: Scope, right: Scope) -> Scope:
    return Scope(left.index, f"pair:{left.selector}|{right.selector}",
                 left.direct | right.direct, left.members | right.members, left.footprint)


@dataclass(frozen=True)
class PairMetrics:
    graph: GraphMeasures

    @cached_property
    def clones(self) -> CloneCatalogue:
        return CloneCatalogue(self.graph.index)

    @cached_property
    def payloads(self) -> dict[str, bytes]:
        return {identity: canonical_bytes(unit) for identity, unit in self.graph.index.units.items()
                if unit.get("tokens") is not None}

    def source(self, scope: Scope) -> dict[str, bytes]:
        return {identity: self.payloads[identity] for identity in sorted(scope.members & self.payloads.keys())}

    def compression(self, left: Scope, right: Scope, scope: Scope) -> list[dict]:
        level, minimum = compression_settings(scope.index.settings)
        result = KERNEL["residual_compression"](self.source(left), self.source(right), level=level)
        measured = [unit for unit in scope.units if unit["id"] in self.payloads]
        return compression_records(scope, result, measured, level, minimum)

    def state_overlap(self, left: Scope, right: Scope, scope: Scope) -> list[dict]:
        state = StateMeasures(self.graph)
        left_accesses, right_accesses = state.accesses(left), state.accesses(right)
        accesses = StateAccess(left_accesses.confirmed + right_accesses.confirmed, left_accesses.gaps + right_accesses.gaps)
        reads_left, writes_left = left_accesses.resources("reads"), left_accesses.resources("writes")
        reads_right, writes_right = right_accesses.resources("reads"), right_accesses.resources("writes")
        return [overlap_record(scope, name, overlap, domain, accesses)
                for name, overlap, domain in (
                    ("write_write", writes_left & writes_right, writes_left | writes_right),
                    ("write_read", (writes_left & reads_right) | (reads_left & writes_right),
                     writes_left | reads_right | reads_left | writes_right),
                    ("read_read", reads_left & reads_right, reads_left | reads_right),
                )]

    def dependencies(self, left: Scope, right: Scope, scope: Scope) -> list[dict]:
        outgoing_left, outgoing_right = self.graph.outgoing(left), self.graph.outgoing(right)
        targets = {edge["target"] for edge in outgoing_left} & {edge["target"] for edge in outgoing_right}
        evidence = [edge for edge in outgoing_left + outgoing_right if edge["target"] in targets]
        crossing = residual_calls(left, right, outgoing_left, outgoing_right)
        return [
            record(scope, "shared.dependency_targets", len(targets), "distinct_dependency_targets",
                   unresolved=len(self.graph.outgoing_gaps(scope, scope.kinds)),
                   evidence=distinct(evidence).values(), components={"targets": sorted(targets)}),
            record(scope, "shared.residual_call_edges", len(crossing), "distinct_call_edges",
                   unresolved=len(self.graph.outgoing_gaps(scope, {"calls"})),
                   evidence=crossing.values(), parameters={"direction": "either", "shared_source": "removed"}),
        ]

    def compare(self, left: Scope, right: Scope) -> dict:
        scope = combined(left, right)
        return {"left": left.descriptor(), "right": right.descriptor(), "metrics": [
            *shared_source(left, right, scope), *self.compression(left, right, scope),
            *self.dependencies(left, right, scope), *self.state_overlap(left, right, scope),
            *cross_residual_clones(self.clones, left, right, scope),
        ]}


def compression_records(scope: Scope, result: dict, measured: list[dict], level: int, minimum: int) -> list[dict]:
    threshold = min(result["left_payload_bytes"], result["right_payload_bytes"]) < minimum
    status = "not_applicable" if threshold else result["status"]
    reason = result.get("reason") or ("below_minimum_residual_payload" if threshold else None)
    components = {key: value for key, value in result.items() if key not in {"value", "status", "reason"}}
    components["raw_gain_bytes"] = result["value"]
    fields = (("compression.residual_gain", "value", "compressed_bytes_saved"),
              ("compression.ncd", "ncd", "normalized_compression_distance"))
    return [record(scope, metric, result.get(field) if status == "ok" else None, unit, measured=measured,
                   status=status, reason=reason, components=components,
                   parameters={"minimum_payload_bytes": minimum, "level": level})
            for metric, field, unit in fields]


def shared_source(left: Scope, right: Scope, scope: Scope) -> list[dict]:
    shared = left.members & right.members
    measured = [unit for unit in scope.units if number(unit, "mass") is not None]
    evidence = [unit_ref(unit) | {"mass": unit["mass"]} for unit in measured if unit["id"] in shared]
    mass = sum(item["mass"] for item in evidence)
    union = sum(unit["mass"] for unit in measured)
    ratio = KERNEL["density"](mass, union)
    return [
        record(scope, "shared.source_mass", mass, TOKEN_UNIT,
               measured=measured, evidence=evidence, components={"shared_units": len(shared)}),
        record(scope, "shared.source_fraction", ratio["value"], "union_mass_fraction", measured=measured,
               status=ratio["status"], reason=ratio.get("reason"), components={"numerator": mass, "denominator": union}),
    ]


def overlap_record(scope: Scope, name: str, overlap: set[str], domain: set[str],
                   accesses: StateAccess) -> dict:
    evidence = [edge for edge in accesses.confirmed if edge["target"] in overlap]
    return record(scope, f"state.overlap.{name}", len(overlap) if domain else None, "logical_resources",
                  status="ok" if domain else "not_applicable", reason=None if domain else "empty_access_domain",
                  unresolved=len(accesses.gaps), evidence=distinct(evidence).values(), components={"resources": sorted(overlap)})


def residual_clone_family(catalogue: CloneCatalogue, family: dict, left: set[str], right: set[str]) -> dict | None:
    owners = {item["source_id"] for item in family["occurrences"]}
    left_ids, right_ids = owners & left, owners & right
    if not (left_ids and right_ids):
        return None
    common_mass = family["common_mass"]
    return {"family_id": family["id"], "common_mass": common_mass,
            "residual_excess_mass": (len(left_ids) + len(right_ids) - 1) * common_mass,
            "left_occurrences": [unit_ref(catalogue.index.units[identity]) for identity in sorted(left_ids)],
            "right_occurrences": [unit_ref(catalogue.index.units[identity]) for identity in sorted(right_ids)]}


def cross_residual_clones(catalogue: CloneCatalogue, left: Scope, right: Scope, scope: Scope) -> list[dict]:
    left_ids, right_ids = left.members - right.members, right.members - left.members
    families = [pair for family in catalogue.families if (pair := residual_clone_family(catalogue, family, left_ids, right_ids))]
    measured = [unit for unit in scope.units if unit.get("tokens") is not None]
    parameters = {"minimum_core_tokens": catalogue.minimum,
                  "policy": "global_families_present_in_both_residual_scopes"}
    return [record(scope, name, sum(item[field] for item in families), "canonical_core_tokens",
                   measured=measured, evidence=families, components={"shared_clone_families": len(families)},
                   parameters=parameters)
            for name, field in (("clone.shared_core_mass", "common_mass"),
                                ("clone.residual_excess_mass", "residual_excess_mass"))]


def residual_calls(left: Scope, right: Scope, outgoing_left: list[dict], outgoing_right: list[dict]) -> dict:
    left_residual = left.members - right.members
    right_residual = right.members - left.members
    edges = [edge for outbound, origins, destinations in (
        (outgoing_left, left_residual, right_residual), (outgoing_right, right_residual, left_residual),
    ) for edge in outbound if edge["kind"] == "calls" and edge["status"] == "resolved" and
        edge["source"] in origins and edge["target"] in destinations]
    return distinct(edges)
