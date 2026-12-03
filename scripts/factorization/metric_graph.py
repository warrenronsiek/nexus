# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-index-records
"""Compute distinct graph, state, and scope-boundary measurements."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass
from functools import cached_property

from .metric_code import source_contributions, weighted_total
from .metric_model import KERNEL, MetricIndex, Scope, UNCERTAIN, number, record


STATE_KINDS = {"reads", "writes"}
STATE_GAP_KINDS = STATE_KINDS | {"state_unknown"}
CONFIRMED = {"resolved", "external"}


def edge_key(edge: dict) -> tuple[str, str, str]:
    return edge["source"], edge["target"], edge["kind"]


def distinct(edges: list[dict]) -> dict[tuple[str, str, str], dict]:
    result: dict[tuple[str, str, str], dict] = {}
    for edge in edges:
        result.setdefault(edge_key(edge), edge)
    return result


def edge_charges(edges: dict, endpoint: int) -> dict[str, int]:
    charges: dict[str, int] = defaultdict(int)
    for key in edges:
        charges[key[endpoint]] += 1
    return charges


@dataclass(frozen=True)
class GraphMeasures:
    index: MetricIndex

    @cached_property
    def confirmed(self) -> list[dict]:
        return [edge for edge in self.index.edges if edge["status"] in CONFIRMED]

    @cached_property
    def uncertain(self) -> list[dict]:
        return [edge for edge in self.index.edges if edge["status"] in UNCERTAIN]

    def outgoing(self, scope: Scope) -> list[dict]:
        return [edge for edge in self.confirmed if edge["source"] in scope.members and edge["kind"] in scope.kinds]

    def incoming(self, scope: Scope) -> list[dict]:
        return [edge for edge in self.confirmed if edge["target"] in scope.members and edge["kind"] in scope.kinds]

    def outgoing_gaps(self, scope: Scope, kinds: set[str] | frozenset[str]) -> list[dict]:
        return [edge for edge in self.uncertain if edge["source"] in scope.members and edge["kind"] in kinds]

    def incoming_gaps(self, scope: Scope) -> list[dict]:
        return [edge for edge in self.uncertain if edge["kind"] in scope.kinds and
                (edge["target"] in scope.members or edge["target"] not in self.index.units)]

    def dependencies(self, scope: Scope, weights: dict[str, float], allocation: str) -> list[dict]:
        outgoing = self.outgoing(scope)
        boundary = [edge for edge in outgoing if edge["target"] not in scope.members]
        out_gaps = self.outgoing_gaps(scope, scope.kinds)
        return [
            dependency_record(scope, "dependency.outgoing", DependencyFacts(outgoing, out_gaps), weights, allocation),
            dependency_record(scope, "dependency.incoming", DependencyFacts(self.incoming(scope), self.incoming_gaps(scope), 1),
                              weights, allocation),
            # Set boundaries are evaluated only against an inclusive physical scope.
            dependency_record(scope, "dependency.boundary", DependencyFacts(boundary, out_gaps),
                              scope.weights("inclusive"), "inclusive"),
        ]

    def internal(self, kinds: frozenset[str] | set[str]) -> dict:
        return distinct([edge for edge in self.confirmed if edge["kind"] in kinds and
                         edge["source"] in self.index.units and edge["target"] in self.index.units])

    def disconnectedness(self, scope: Scope) -> dict:
        measured = [unit for unit in scope.units if number(unit, "mass") is not None]
        masses = source_contributions(measured, "mass")
        edges = [key for key in self.internal({"calls"}) if key[0] in masses and key[1] in masses]
        result = KERNEL["component_disconnectedness"](masses, edges)
        return record(scope, "structure.disconnectedness", result["value"], "cross_component_weighted_pair_fraction",
                      status=result["status"], reason=result.get("reason"), measured=measured,
                      unresolved=len(self.outgoing_gaps(scope, {"calls"})),
                      components={"components": result["components"], "internal_resolved_calls": len(edges)},
                      parameters={"relation": "undirected_confirmed_calls_on_selected_units"})

@dataclass(frozen=True)
class DependencyFacts:
    edges: list[dict]
    gaps: list[dict]
    endpoint: int = 0


def dependency_record(scope: Scope, metric_id: str, facts: DependencyFacts,
                      weights: dict[str, float], allocation: str) -> dict:
    observed = distinct(facts.edges)
    charges = edge_charges(observed, facts.endpoint)
    value = weighted_total(charges, weights)
    return record(scope, metric_id, value, "distinct_typed_edges", unresolved=len(facts.gaps), evidence=observed.values(),
                  components={"distinct_targets": len({key[1] for key in observed}),
                              "reference_counts": {status: sum(edge["status"] == status for edge in facts.gaps)
                                                   for status in sorted(UNCERTAIN)}},
                  parameters={"allocation": allocation, "edge_kinds": sorted(scope.kinds),
                              "external_edges": "included", "possible_targets": "evidence_only"})


@dataclass(frozen=True)
class Cycles:
    graph: GraphMeasures

    @cached_property
    def context_by_kind(self) -> dict:
        return {}

    def context(self, kinds: frozenset[str]) -> tuple[dict, list[dict]]:
        if kinds not in self.context_by_kind:
            self.context_by_kind[kinds] = self.compute(kinds)
        return self.context_by_kind[kinds]

    def compute(self, kinds: frozenset[str]) -> tuple[dict, list[dict]]:
        edges = {key: edge for key, edge in self.graph.internal(kinds).items() if key[0] != key[1]}
        cycles = KERNEL["cycle_source_charges"](self.graph.index.units, edges)
        components = {node: part for part, nodes in enumerate(cycles["components"]) if len(nodes) > 1
                      for node in nodes}
        evidence = [edge for (source, target, _), edge in edges.items()
                    if source in components and components[source] == components.get(target)]
        return cycles, evidence

    def metric(self, scope: Scope, weights: dict[str, float], allocation: str) -> dict:
        cycles, evidence = self.context(scope.kinds)
        return record(scope, "cycle.edge_burden", weighted_total(cycles["source_charges"], weights),
                      "distinct_cyclic_typed_edges", unresolved=sum(edge["kind"] in scope.kinds for edge in self.graph.uncertain),
                      evidence=[edge for edge in evidence if edge["source"] in scope.members],
                      parameters={"allocation": allocation, "edge_kinds": sorted(scope.kinds), "graph": "whole_index_units",
                                  "self_loops": "excluded"})


@dataclass(frozen=True)
class StateAccess:
    confirmed: list[dict]
    gaps: list[dict]

    def resources(self, kind: str) -> set[str]:
        return {edge["target"] for edge in self.confirmed if edge["kind"] == kind}


@dataclass(frozen=True)
class StateMeasures:
    graph: GraphMeasures

    @cached_property
    def resource_ids(self) -> set[str]:
        return {resource["id"] for resource in self.graph.index.document["resources"]}

    def accesses(self, scope: Scope) -> StateAccess:
        edges = [edge for edge in self.graph.confirmed if edge["source"] in scope.members and edge["kind"] in STATE_KINDS]
        confirmed = [edge for edge in edges if edge["target"] in self.resource_ids]
        missing = [edge for edge in edges if edge["target"] not in self.resource_ids]
        return StateAccess(confirmed, self.graph.outgoing_gaps(scope, STATE_GAP_KINDS) + missing)

    def metrics(self, scope: Scope) -> list[dict]:
        accesses = self.accesses(scope)
        absent = not (self.resource_ids or accesses.confirmed or accesses.gaps)
        return [state_record(scope, kind, accesses, absent) for kind in ("reads", "writes")]


def state_record(scope: Scope, kind: str, accesses: StateAccess, absent: bool) -> dict:
    resources = accesses.resources(kind)
    name = {"reads": "state.read_resources", "writes": "state.write_resources"}[kind]
    return record(scope, name, None if absent else len(resources), "logical_resources",
                  status="not_applicable" if absent else "ok", reason="no_state_domain" if absent else None,
                  unresolved=len(accesses.gaps), evidence=[edge for edge in accesses.confirmed if edge["kind"] == kind],
                  components={"resources": sorted(resources)}, parameters={"accessor_depth": 0})
