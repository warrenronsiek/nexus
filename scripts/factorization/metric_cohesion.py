# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-index-records
"""Measure class cohesion from explicit receiver-instance field evidence."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass
from functools import cached_property
from itertools import combinations
from math import comb

from .metric_model import MetricIndex, Scope, in_corpus, record, unit_ref


@dataclass(frozen=True)
class TypeCohesion:
    methods: tuple[dict, ...]

    @cached_property
    def known(self) -> tuple[set[str], ...]:
        return tuple(set(method["instance_fields"]) for method in self.methods if method.get("instance_fields") is not None)

    def components(self) -> dict:
        measured = comb(len(self.known), 2)
        shared = sum(bool(left & right) for left, right in combinations(self.known, 2))
        disjoint = measured - shared
        return {"receiver_methods": len(self.methods), "known_field_methods": len(self.known),
                "possible_pairs": comb(len(self.methods), 2), "measured_pairs": measured,
                "shared_pairs": shared, "disjoint_pairs": disjoint,
                "lcom_ck": max(disjoint - shared, 0) if measured else None}

    def represented_by(self, members: set[str]) -> bool:
        return any(method["id"] in members for method in self.methods)

    def within_corpus(self, corpus: str | None) -> TypeCohesion:
        return TypeCohesion(tuple(method for method in self.methods if in_corpus(method, corpus)))


@dataclass(frozen=True)
class CohesionCatalogue:
    index: MetricIndex

    @cached_property
    def types(self) -> dict[str, TypeCohesion]:
        grouped: dict[str, list[dict]] = defaultdict(list)
        for unit in self.index.units.values():
            if identity := unit.get("cohesion_type"):
                grouped[identity].append(unit)
        return {identity: TypeCohesion(tuple(methods)) for identity, methods in sorted(grouped.items())}

    def metrics(self, scope: Scope) -> list[dict]:
        included = {identity: group.within_corpus(scope.footprint.corpus) for identity, group in self.types.items()
                    if identity in scope.members or group.represented_by(scope.members)}
        details = {identity: group.components() for identity, group in included.items()}
        evidence = method_evidence(included)
        return cohesion_records(scope, details, evidence)


def method_evidence(groups: dict[str, TypeCohesion]) -> list[dict]:
    return [unit_ref(method) | {"type_id": identity, "instance_fields": method.get("instance_fields")}
            for identity, group in groups.items() for method in sorted(group.methods, key=lambda item: item["id"])]


def pair_status(known: int, possible: int) -> tuple[str, str | None]:
    if not possible:
        return "not_applicable", "fewer_than_two_receiver_methods_per_type"
    if not known:
        return "unavailable", "receiver_field_evidence_unavailable"
    if known < possible:
        return "partial", "some_receiver_field_evidence_unavailable"
    return "ok", None


def cohesion_records(scope: Scope, details: dict, evidence: list[dict]) -> list[dict]:
    known = sum(item["measured_pairs"] for item in details.values())
    possible = sum(item["possible_pairs"] for item in details.values())
    value = sum(item["lcom_ck"] or 0 for item in details.values()) if known else None
    status, reason = pair_status(known, possible)
    components = {"types": details, "measured_pairs": known, "possible_pairs": possible}
    parameters = {"formula": "sum_per_type(max(disjoint_pairs-shared_pairs,0))",
                  "scope_policy": "whole_physical_groups_represented_in_scope_within_selected_corpus",
                  "type_granularity": "Rust_impl_block_or_class", "evidence": "direct_receiver_field_syntax"}
    eligible = [method for method in scope.units if method.get("cohesion_type")]
    measured = [method for method in eligible if method.get("instance_fields") is not None]
    return [
        record(scope, "cohesion.lcom_ck", value, "receiver_method_pair_difference", status=status, reason=reason,
               eligible=eligible, measured=measured, evidence=evidence, components=components, parameters=parameters),
        record(scope, "cohesion.method_pairs", known if possible else None, "receiver_method_pairs",
               status="partial" if status == "unavailable" else status, reason=reason,
               eligible=eligible, measured=measured, components={"measured_pairs": known, "possible_pairs": possible}),
    ]
