#!/usr/bin/env python3
"""Portable reference mathematics for the Factorization skill (Python stdlib).

This module is a mathematical oracle, not a repository parser or complete analyzer.
Callers must supply resolved, versioned facts and propagate extraction uncertainty.
Every result contains ``value`` and ``status``. ``not_applicable`` has value None;
``partial`` describes a value computed only over the stated covered population.
Invalid or missing facts raise ValueError; they must never become a zero score.
Mass units, tag namespaces, graph granularity and selected source population are
the caller's explicit configuration. No scoring weights are supplied implicitly.

Run tests: python -m unittest discover -s scripts -p test_metric_kernel.py
Run portable vectors: python scripts/metric_kernel.py --check-vectors assets/metric-vectors.json
"""

from __future__ import annotations

import argparse
from collections import defaultdict
from collections.abc import Mapping
import json
import math
from pathlib import Path
import sys
import zlib


VERSION = "1.0.0"
RESERVED_FEATURES = {"__shared__", "__unknown__"}


def _number(value, name, *, minimum=None):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{name} must be a finite number")
    try:
        result = float(value)
    except (ValueError, OverflowError) as exc:
        raise ValueError(f"{name} must be a finite number") from exc
    if not math.isfinite(result) or (minimum is not None and result < minimum):
        raise ValueError(f"{name} must be finite and >= {minimum}")
    return value if isinstance(value, int) else result


def _identifier(value, name="id"):
    if not isinstance(value, str) or not value:
        raise ValueError(f"{name} must be a nonempty string")
    return value


def _sum(values):
    values = list(values)
    if all(type(value) is int for value in values):
        return sum(values)
    try:
        result = math.fsum(values)
    except OverflowError as exc:
        raise ValueError("aggregate exceeds finite numeric range") from exc
    if not math.isfinite(result):
        raise ValueError("aggregate exceeds finite numeric range")
    return result


def _tags(values, name="tags"):
    if not isinstance(values, (list, tuple, set, frozenset)):
        raise ValueError(f"{name} must be a collection of strings, or None for unknown")
    return frozenset(_identifier(v, name) for v in values)


def _unique_units(units):
    result, seen = [], set()
    for unit in units:
        if not isinstance(unit, Mapping):
            raise ValueError("units must be objects")
        identity = _identifier(unit.get("id"))
        if identity in seen:
            raise ValueError(f"duplicate unit identity: {identity}")
        seen.add(identity)
        result.append(unit)
    return sorted(result, key=lambda unit: unit["id"])


def _edges(edges):
    """Deduplicate directed typed edges. Dicts or (source, target, kind) tuples."""
    result = set()
    for edge in edges:
        if isinstance(edge, Mapping):
            edge = (edge.get("source"), edge.get("target"), edge.get("kind"))
        if not isinstance(edge, (tuple, list)) or len(edge) != 3:
            raise ValueError("edge must contain source, target and kind")
        result.add(tuple(_identifier(v, "edge field") for v in edge))
    return sorted(result)


def volume(masses):
    """size.mass: sum disjoint owned masses, including zero for an empty scope."""
    values = [_number(v, "mass", minimum=0) for v in masses]
    return {"value": _sum(values), "status": "ok"}


def branch_burden(cyclomatic_values):
    """control.decisions: sum(max(0, CC - 1)); CC must be a known integer >= 0."""
    values = []
    for value in cyclomatic_values:
        number = _number(value, "cyclomatic complexity", minimum=0)
        if isinstance(number, float) and not number.is_integer():
            raise ValueError("cyclomatic complexity must be an integer")
        values.append(max(0, int(number) - 1))
    return {"value": _sum(values), "status": "ok"}


def dependency_burden(edges, selected_sources=None):
    """dependency.outgoing: one charge per distinct (source, target, kind)."""
    selected = None if selected_sources is None else set(
        _identifier(x, "selected source") for x in selected_sources
    )
    relevant = [e for e in _edges(edges) if selected is None or e[0] in selected]
    charges = defaultdict(int)
    for source, _, _ in relevant:
        charges[source] += 1
    if selected is not None:
        for source in selected:
            charges.setdefault(source, 0)
    return {
        "value": len(relevant), "status": "ok",
        "source_charges": dict(sorted(charges.items())),
        "distinct_targets": len({e[1] for e in relevant}),
    }


def boundary_dependencies(edges, scope):
    """dependency.boundary: directed typed edges leaving the selected unit set."""
    members = {_identifier(x, "scope id") for x in scope}
    relevant = [e for e in _edges(edges) if e[0] in members and e[1] not in members]
    return {"value": len(relevant), "status": "ok"}


def tag_mixing(units):
    """tag.mixing: E[1 - J(tags(U), tags(V))], with independent mass draws.

    Unit shape: {id, mass, tags}. None/missing tags are unknown; [] means a known
    empty namespace, e.g. capability-only code in a feature-tag view. Normalize
    over nonempty known profiles; expose all excluded mass and unit coverage.
    Include self-pairs: one tagged unit has dispersion 0, not evidence of cohesion.
    """
    units = _unique_units(units)
    profiles = defaultdict(float)
    total, unknown, empty = [], [], []
    unknown_count = empty_count = covered_count = 0
    for unit in units:
        mass = _number(unit.get("mass"), "mass", minimum=0)
        total.append(mass)
        raw = unit.get("tags")
        if raw is None:
            unknown.append(mass)
            unknown_count += 1
            continue
        tags = _tags(raw)
        if not tags:
            empty.append(mass)
            empty_count += 1
            continue
        profiles[tags] = _sum([profiles[tags], mass])
        covered_count += 1
    total_mass = _sum(total)
    covered_mass = _sum(profiles.values())
    details = {
        "total_mass": total_mass, "covered_mass": covered_mass,
        "unknown_mass": _sum(unknown), "empty_namespace_mass": _sum(empty),
        "coverage_mass": covered_mass / total_mass if total_mass else None,
        "covered_units": covered_count, "unknown_units": unknown_count,
        "empty_namespace_units": empty_count,
        "coverage_units": covered_count / len(units) if units else None,
    }
    if not covered_mass:
        unavailable = details["unknown_mass"] > 0
        return {
            "value": None,
            "status": "unavailable" if unavailable else "not_applicable",
            "reason": "unknown_annotations" if unavailable else "no_eligible_positive_mass",
            **details,
        }
    probabilities = [(tags, mass / covered_mass) for tags, mass in profiles.items()]
    terms = []
    for left, p in probabilities:
        for right, q in probabilities:
            terms.append(p * q * (1 - len(left & right) / len(left | right)))
    return {
        "value": _sum(terms), "status": "partial" if unknown_count else "ok",
        **({"reason": "unknown_annotations"} if unknown_count else {}),
        **details,
    }


def mixing_exposure(units, container_mixing, selected_ids=None):
    """tag.mixing_exposure: sum(mass[u] * mixing[container[u]]).

    Supply only units eligible for the selected tag namespace; unknown/empty
    profiles are excluded upstream, and their coverage must remain in the report.
    If supplied, tags must be nonempty and eligible must be True. Container values
    may be numbers, null, or {value,status} metric records. Preserve partial status.
    """
    selected = None if selected_ids is None else set(selected_ids)
    terms, unknown, partial = [], [], set()
    for unit in _unique_units(units):
        if selected is not None and unit["id"] not in selected:
            continue
        if unit.get("eligible", True) is not True:
            raise ValueError("mixing exposure requires prefiltered eligible units")
        if "tags" in unit and (unit["tags"] is None or not _tags(unit["tags"])):
            raise ValueError("mixing exposure cannot charge unknown or empty tag profiles")
        mass = _number(unit.get("mass"), "mass", minimum=0)
        container = _identifier(unit.get("container"), "container")
        value = container_mixing.get(container)
        if isinstance(value, Mapping):
            status = value.get("status")
            if status not in {"ok", "partial", "unavailable", "not_applicable"}:
                raise ValueError("invalid container metric status")
            if status == "partial":
                partial.add(container)
            value = value.get("value") if status in {"ok", "partial"} else None
        if value is None:
            unknown.append(unit["id"])
        else:
            dispersion = _number(value, "container mixing", minimum=0)
            if dispersion > 1:
                raise ValueError("container mixing must be <= 1")
            terms.append(mass * dispersion)
    known = _sum(terms)
    return {
        "value": None if unknown else known,
        "status": "unavailable" if unknown else ("partial" if partial else "ok"),
        **({"reason": "unavailable_container_mixing"} if unknown else
           ({"reason": "partial_container_mixing"} if partial else {})),
        "known_subtotal": known, "unavailable_units": sorted(unknown),
        "partial_containers": sorted(partial),
    }


def effective_scattering(container_masses):
    """feature.effective_containers: exp(-sum(p[c] * log(p[c])))."""
    if not isinstance(container_masses, Mapping):
        raise ValueError("container_masses must be an object")
    masses = []
    for key, value in container_masses.items():
        _identifier(key, "container id")
        masses.append(_number(value, "container mass", minimum=0))
    total = _sum(masses)
    if not total:
        return {"value": None, "status": "not_applicable", "reason": "zero_mass", "entropy": None}
    probabilities = [mass / total for mass in masses if mass]
    entropy = -_sum(p * math.log(p) for p in probabilities if p > 0)
    return {"value": math.exp(entropy), "status": "ok", "entropy": entropy}


def component_disconnectedness(masses, edges):
    """structure.disconnectedness: weighted distinct pairs in different components.

    Graph is interpreted as weak/undirected. Zero-mass nodes may connect others.
    Edges must already be restricted to this scope; unknown endpoints are errors.
    """
    weights = {_identifier(k): _number(v, "mass", minimum=0) for k, v in masses.items()}
    adjacency = {node: set() for node in weights}
    for source, target, _ in _edges(edges):
        if source not in weights or target not in weights:
            raise ValueError("component edge endpoint is outside scope")
        adjacency[source].add(target)
        adjacency[target].add(source)
    components, unseen = [], set(weights)
    while unseen:
        first = min(unseen)
        unseen.remove(first)
        pending, group = [first], []
        while pending:
            node = pending.pop()
            group.append(node)
            for neighbor in sorted(adjacency[node]):
                if neighbor in unseen:
                    unseen.remove(neighbor)
                    pending.append(neighbor)
        components.append(sorted(group))
    total = _sum(weights.values())
    if sum(value > 0 for value in weights.values()) < 2:
        return {"value": None, "status": "not_applicable", "reason": "fewer_than_two_positive_mass_units", "components": components}
    probabilities = {node: value / total for node, value in weights.items()}
    # Accumulate pair products without subtracting nearly equal squares.
    prior, denominator = 0.0, 0.0
    for node in sorted(probabilities):
        probability = probabilities[node]
        denominator += prior * probability
        prior += probability
    prior, numerator = 0.0, 0.0
    for component in components:
        probability = _sum(probabilities[node] for node in component)
        numerator += prior * probability
        prior += probability
    if not denominator:
        raise ValueError("positive mass pair products underflowed")
    value = numerator / denominator
    if value < -1e-12 or value > 1 + 1e-12:
        raise ValueError("invalid disconnectedness numerical result")
    return {"value": min(1.0, max(0.0, value)), "status": "ok", "components": components}


def cycle_source_charges(nodes, edges, include_self_loops=False):
    """cycle.edge_burden: source charges on typed edges inside nontrivial SCCs.

    Compute on the configured whole graph before selecting feature contributions.
    Collapse function facts to architectural nodes upstream. Recursion is separate
    unless include_self_loops is explicitly True. Iterative Kosaraju avoids depth
    limits on large graphs. External endpoints must be filtered by the caller.
    """
    if type(include_self_loops) is not bool:
        raise ValueError("include_self_loops must be a boolean")
    node_list = [_identifier(node) for node in nodes]
    if len(set(node_list)) != len(node_list):
        raise ValueError("duplicate graph node")
    adjacency = {node: set() for node in node_list}
    reverse = {node: set() for node in node_list}
    distinct_edges = _edges(edges)
    for source, target, _ in distinct_edges:
        if source not in adjacency or target not in adjacency:
            raise ValueError("cycle edge endpoint is outside configured graph")
        adjacency[source].add(target)
        reverse[target].add(source)
    visited, order = set(), []
    for start in sorted(node_list):
        if start in visited:
            continue
        visited.add(start)
        stack = [(start, iter(sorted(adjacency[start])))]
        while stack:
            node, children = stack[-1]
            child = next(children, None)
            if child is None:
                order.append(node)
                stack.pop()
            elif child not in visited:
                visited.add(child)
                stack.append((child, iter(sorted(adjacency[child]))))
    visited, components, membership = set(), [], {}
    for start in reversed(order):
        if start in visited:
            continue
        visited.add(start)
        stack, group = [start], []
        while stack:
            node = stack.pop()
            group.append(node)
            for neighbor in sorted(reverse[node]):
                if neighbor not in visited:
                    visited.add(neighbor)
                    stack.append(neighbor)
        index = len(components)
        components.append(sorted(group))
        for node in group:
            membership[node] = index
    charges = {node: 0 for node in sorted(node_list)}
    for source, target, _ in distinct_edges:
        index = membership[source]
        if index == membership[target] and (
            len(components[index]) > 1 or (include_self_loops and source == target)
        ):
            charges[source] += 1
    return {
        "value": sum(charges.values()), "status": "ok",
        "source_charges": charges, "components": sorted(components),
        "include_self_loops": bool(include_self_loops),
    }


def clone_excess(families):
    """clone.excess_mass: sum((k - 1) * common_mass), allocated symmetrically.

    Each accepted family has {id, common_mass, occurrences:[{id,source_id,start,end}]}.
    Coordinates are half-open offsets in ONE declared representation per run.
    Distinct occurrence identities and nonoverlapping source spans are enforced
    globally, including across families; detect/resolve competing clones upstream.
    common_mass uses the configured size unit, not necessarily the offset unit.
    """
    family_ids, occurrence_ids, spans = set(), set(), defaultdict(list)
    occurrence_charges, source_charges, family_excess = {}, defaultdict(float), {}
    for family in families:
        identity = _identifier(family.get("id"), "family id")
        if identity in family_ids:
            raise ValueError("duplicate clone family identity")
        family_ids.add(identity)
        size = _number(family.get("common_mass"), "common clone mass", minimum=0)
        occurrences = family.get("occurrences")
        if not isinstance(occurrences, list) or len(occurrences) < 2:
            raise ValueError("clone family requires at least two source occurrences")
        excess = _number((len(occurrences) - 1) * size, "clone excess", minimum=0)
        charge = excess / len(occurrences)
        family_excess[identity] = excess
        for occurrence in occurrences:
            occurrence_id = _identifier(occurrence.get("id"), "occurrence id")
            source_id = _identifier(occurrence.get("source_id"), "source id")
            if occurrence_id in occurrence_ids:
                raise ValueError("duplicate clone occurrence identity")
            occurrence_ids.add(occurrence_id)
            start, end = occurrence.get("start"), occurrence.get("end")
            if (type(start) is not int or type(end) is not int or start < 0 or end <= start):
                raise ValueError("clone source span must be integer [start,end), end > start >= 0")
            spans[source_id].append((start, end))
            occurrence_charges[occurrence_id] = charge
            source_charges[source_id] = _sum([source_charges[source_id], charge])
    for source_id, intervals in spans.items():
        previous_end = -1
        for start, end in sorted(intervals):
            if start < previous_end:
                raise ValueError(f"overlapping clone spans in {source_id}")
            previous_end = end
    return {
        "value": _sum(family_excess.values()), "status": "ok",
        "family_excess": dict(sorted(family_excess.items())),
        "occurrence_charges": dict(sorted(occurrence_charges.items())),
        "source_charges": dict(sorted(source_charges.items())),
    }


def feature_allocation(units):
    """Inclusive and conserved allocated mass over direct feature memberships.

    {id,mass,features:[...]} uses equal allocation unless feature_weights is given.
    An explicit [] maps to __shared__; absent/None features map to __unknown__.
    Caller must resolve hierarchy and annotation inheritance beforehand. Inclusion
    in a dependency footprint must not be supplied as direct feature ownership.
    """
    inclusive, allocated, masses = defaultdict(float), defaultdict(float), []
    unknown_units = []
    for unit in _unique_units(units):
        mass = _number(unit.get("mass"), "mass", minimum=0)
        masses.append(mass)
        raw = unit.get("features")
        if raw is None:
            tags = {"__unknown__"}
            unknown_units.append(unit["id"])
        else:
            tags = _tags(raw, "features")
            if tags & RESERVED_FEATURES:
                raise ValueError("reserved accounting buckets are not feature annotations")
            tags = tags or {"__shared__"}
        weights = unit.get("feature_weights")
        if weights is None:
            weights = {tag: 1 / len(tags) for tag in tags}
        else:
            if not isinstance(weights, Mapping) or set(weights) != set(tags):
                raise ValueError("feature_weights must cover exactly the effective memberships")
            weights = {key: _number(value, "allocation weight", minimum=0) for key, value in weights.items()}
            if not math.isclose(_sum(weights.values()), 1.0, rel_tol=0, abs_tol=1e-12):
                raise ValueError("allocation weights must sum to one")
        for tag in sorted(tags):
            inclusive[tag] = _sum([inclusive[tag], mass])
            allocated[tag] = _sum([allocated[tag], mass * weights[tag]])
    return {
        "value": dict(sorted(allocated.items())),
        "status": "partial" if unknown_units else "ok",
        **({"reason": "unknown_feature_classification"} if unknown_units else {}),
        "allocated": dict(sorted(allocated.items())),
        "inclusive": dict(sorted(inclusive.items())),
        "total_mass": _sum(masses), "unknown_units": sorted(unknown_units),
    }


def state_resource_counts(accesses, selected_sources=None):
    """Count distinct logical resources read/written; database clients are not resources.

    Input {source, resource, mode}, with mode read/write/read_write/unknown.
    Unknown accesses are exposed as partial coverage; known counts are lower bounds.
    Resource granularity (table/column/domain state) is fixed by the caller.
    """
    selected = None if selected_sources is None else set(selected_sources)
    reads, writes, unknown = set(), set(), set()
    for access in accesses:
        source = _identifier(access.get("source"), "state source")
        resource = _identifier(access.get("resource"), "state resource")
        mode = access.get("mode")
        if mode not in {"read", "write", "read_write", "unknown"}:
            raise ValueError("state mode must be read, write, read_write or unknown")
        if selected is not None and source not in selected:
            continue
        if mode in {"read", "read_write"}:
            reads.add(resource)
        if mode in {"write", "read_write"}:
            writes.add(resource)
        if mode == "unknown":
            unknown.add((source, resource))
    return {
        "value": {"read": len(reads), "write": len(writes)},
        "status": "partial" if unknown else "ok",
        **({"reason": "unknown_access_modes"} if unknown else {}),
        "read_resources": sorted(reads), "write_resources": sorted(writes),
        "unknown_accesses": [list(pair) for pair in sorted(unknown)],
    }


def _source_map(mapping):
    if not isinstance(mapping, Mapping):
        raise ValueError("source corpus must be a mapping from unique source identity to canonical bytes")
    result = {}
    for identity, content in mapping.items():
        _identifier(identity, "source identity")
        if isinstance(content, str):
            content = content.encode("utf-8")
        if not isinstance(content, bytes):
            raise ValueError("canonical source must be UTF-8 text or bytes")
        result[identity] = content
    return result


def _stream(source):
    # Path/tag/id strings influence sorting only: never add annotation text to data.
    return b"".join(len(source[key]).to_bytes(8, "big") + source[key]
                    for key in sorted(source) if source[key])


def residual_compression(a, b, level=9):
    """Residual gain and NCD after removing common physical source identities.

    Preserve identical contents at DIFFERENT identities. Canonical bytes must be
    constructed upstream with configured comment/tag/identifier normalization.
    Serialize sorted identities, omitting IDs from payload, with an eight-byte
    big-endian byte-length prefix per nonempty unit. Empty canonical payloads are
    omitted; a side with zero payload bytes is inapplicable. C is zlib length, including framing
    overhead. Symmetrize joint C as min(C(x+y), C(y+x)); record both orders.
    Raw gain can be negative and NCD can exceed ideal theoretical bounds; do not
    silently clamp either. positive_gain is a separate ranking convenience.
    """
    if type(level) is not int or not 0 <= level <= 9:
        raise ValueError("zlib level must be an integer in [0,9]")
    left, right = _source_map(a), _source_map(b)
    shared = set(left) & set(right)
    if any(left[key] != right[key] for key in shared):
        raise ValueError("same source identity has inconsistent canonical contents")
    left = {key: value for key, value in left.items() if key not in shared}
    right = {key: value for key, value in right.items() if key not in shared}
    metadata = {
        "shared_units": len(shared), "left_residual_units": len(left),
        "right_residual_units": len(right), "codec": "zlib", "level": level,
        "left_payload_bytes": sum(map(len, left.values())),
        "right_payload_bytes": sum(map(len, right.values())),
        "zlib_runtime": zlib.ZLIB_RUNTIME_VERSION,
        "serialization": "source-id-sort; id-omitted; empty-payload-omitted; uint64be-byte-length+payload/v1",
        "joint_rule": "min-both-concatenation-orders",
    }
    if not left or not right:
        return {
            "value": None, "status": "not_applicable", "reason": "empty_residual",
            "positive_gain": None, "ncd": None, **metadata,
        }
    if not metadata["left_payload_bytes"] or not metadata["right_payload_bytes"]:
        return {
            "value": None, "status": "not_applicable", "reason": "empty_payload",
            "positive_gain": None, "ncd": None, **metadata,
        }
    x, y = _stream(left), _stream(right)
    cx, cy = len(zlib.compress(x, level)), len(zlib.compress(y, level))
    cxy, cyx = len(zlib.compress(x + y, level)), len(zlib.compress(y + x, level))
    joint = min(cxy, cyx)
    gain = cx + cy - joint
    return {
        "value": gain, "status": "ok", "positive_gain": max(0, gain),
        "ncd": (joint - min(cx, cy)) / max(cx, cy),
        "compressed_left": cx, "compressed_right": cy,
        "compressed_left_right": cxy, "compressed_right_left": cyx,
        "compressed_joint": joint, "left_bytes": len(x), "right_bytes": len(y),
        **metadata,
    }


def density(numerator, denominator):
    """Pool numerators/denominators upstream; do not average subgroup densities."""
    numerator = _number(numerator, "numerator", minimum=0)
    denominator = _number(denominator, "denominator", minimum=0)
    if not denominator:
        return {"value": None, "status": "not_applicable", "reason": "zero_denominator"}
    return {"value": _number(numerator / denominator, "density", minimum=0), "status": "ok"}


def gain_connectivity_rank(gain, connectivity, *, epsilon, connectivity_weight):
    """max(0,gain)/(epsilon + connectivity_weight*connectivity).

    The caller must declare units and connectivity definition. Require supplied
    parameters: there are no universal weights. Null/missing inputs are errors.
    """
    gain = _number(gain, "gain")
    connectivity = _number(connectivity, "connectivity", minimum=0)
    epsilon = _number(epsilon, "epsilon", minimum=0)
    weight = _number(connectivity_weight, "connectivity weight", minimum=0)
    if not epsilon:
        raise ValueError("epsilon must be strictly positive")
    denominator = _number(epsilon + weight * connectivity, "rank denominator", minimum=0)
    return {"value": _number(max(0, gain) / denominator, "rank", minimum=0), "status": "ok"}


VECTOR_FUNCTIONS = {
    fn.__name__: fn for fn in (
        volume, branch_burden, dependency_burden, boundary_dependencies, tag_mixing,
        mixing_exposure, effective_scattering, component_disconnectedness,
        cycle_source_charges, clone_excess, feature_allocation, state_resource_counts,
        residual_compression, density, gain_connectivity_rank,
    )
}


def _check_subset(actual, expected, path="result"):
    if isinstance(expected, dict):
        if not isinstance(actual, dict):
            raise AssertionError(f"{path}: expected object, got {actual!r}")
        for key, value in expected.items():
            if key not in actual:
                raise AssertionError(f"{path}.{key}: missing")
            _check_subset(actual[key], value, f"{path}.{key}")
    elif isinstance(expected, list):
        if not isinstance(actual, list) or len(actual) != len(expected):
            raise AssertionError(f"{path}: mismatched list")
        for index, (left, right) in enumerate(zip(actual, expected)):
            _check_subset(left, right, f"{path}[{index}]")
    elif type(expected) is int:
        if type(actual) not in (int, float) or actual != expected:
            raise AssertionError(f"{path}: expected exact {expected!r}, got {actual!r}")
    elif type(expected) is float:
        if type(actual) not in (int, float) or not math.isclose(actual, expected, rel_tol=1e-10, abs_tol=1e-10):
            raise AssertionError(f"{path}: expected {expected!r}, got {actual!r}")
    elif actual != expected:
        raise AssertionError(f"{path}: expected {expected!r}, got {actual!r}")


def check_vectors(path):
    payload = json.loads(Path(path).read_text(encoding="utf-8"))
    if payload.get("version") != 1:
        raise ValueError("unsupported vector version")
    vectors = payload.get("vectors")
    if not isinstance(vectors, list) or not vectors:
        raise ValueError("vectors must be a nonempty list")
    for vector in vectors:
        name = vector["function"]
        if name not in VECTOR_FUNCTIONS:
            raise ValueError(f"unknown vector function {name}")
        actual = VECTOR_FUNCTIONS[name](*vector.get("args", []), **vector.get("kwargs", {}))
        _check_subset(actual, vector["expect"], vector["name"])
    return len(vectors)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-vectors", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        count = check_vectors(args.check_vectors)
    except (ValueError, KeyError, TypeError, AssertionError, OSError) as exc:
        print(f"metric vectors failed: {exc}", file=sys.stderr)
        return 1
    print(json.dumps({"status": "ok", "vectors_checked": count, "kernel_version": VERSION}, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
