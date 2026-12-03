# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-annotation-contract: resolve repository policy and extracted unit records.
"""Resolve feature-map declarations and repository-owned factorization labels."""

from __future__ import annotations

from dataclasses import dataclass
import hashlib
from pathlib import Path
import re

from . import catalog_inventory

if __package__ == "scripts.factorization":
    from scripts import feature_map
else:
    import feature_map

inventory = catalog_inventory.inventory
NAMESPACES = ("features", "capabilities", "roles", "tests_features", "systems")
NAMESPACE_TARGETS = {"tests_features": "features"}
IDENTIFIER = re.compile(r"[a-z0-9][a-z0-9._-]*")
MARKUP_COMMENT = re.compile(r"<!--(.*?)-->", re.DOTALL)


@dataclass(frozen=True)
class Binding:
    rule: dict

    @property
    def binding_id(self) -> str:
        return self.rule["id"]

    def precedence(self, kind: str) -> tuple[int, int, int, int]:
        # Prefix defaults grow more specific along the physical path.
        selector_rank = 2 if "path" in self.rule else int("prefix" in self.rule)
        selector_length = len(self.rule.get("prefix", ""))
        symbol = self.rule.get("symbol", "")
        kind_rank = 0 if not symbol else 2 if kind == "labels" else 1
        return kind_rank, self.rule.get("priority", 0), selector_rank, selector_length + len(symbol)

    def directives(self, symbol: str) -> list[tuple[str, dict]]:
        target = self.rule.get("symbol")
        if not target:
            return [("defaults", self.rule["labels"])]
        directives = []
        if symbol == target:
            directives.append(("labels", self.rule.get("labels", {})))
        if symbol.startswith(target + "::"):
            directives.append(("defaults", self.rule.get("defaults", {})))
        return directives


def issue(path: str, reason: str) -> dict:
    return {"path": path, "reason": reason, "stage": "classification"}


def registry_for(root: Path, annotations: dict) -> tuple[dict, list[dict]]:
    features = {
        feature: path.relative_to(root).as_posix()
        for path in sorted((root / "docs" / "features").glob("*.md"))
        if (feature := feature_map.spec_feature(path))
    }
    registry = {"features": features, **annotations.get("registry", {})}
    issues = []
    for namespace, definitions in registry.items():
        if namespace not in NAMESPACES or namespace == "tests_features":
            issues.append(issue("factorization.toml", f"Invalid registry namespace {namespace!r}"))
            continue
        if not isinstance(definitions, dict):
            issues.append(issue("factorization.toml", f"Registry {namespace} requires an ID-to-definition mapping"))
            continue
        for identifier, definition in definitions.items():
            if not IDENTIFIER.fullmatch(identifier) or not isinstance(definition, str) or not definition.strip():
                issues.append(issue("factorization.toml", f"Invalid {namespace} definition for {identifier!r}"))
    return registry, issues


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def validated_labels(labels: list[str], allowed: dict) -> set[str]:
    require(isinstance(labels, list) and all(isinstance(label, str) for label in labels), "label operations require lists of IDs")
    values = set(labels)
    unknown = values - allowed.keys()
    require(not unknown, f"unknown label IDs {', '.join(sorted(unknown))}")
    require(len(labels) == len(values), "duplicate label IDs")
    return values


def apply_operation(previous: set[str], directive: dict, allowed: dict) -> set[str]:
    require(isinstance(directive, dict) and bool(directive), "a label directive requires an operation")
    operations = directive.keys()
    require(operations <= {"set", "add", "remove", "clear"}, "unknown label operation")
    if "clear" in operations:
        require(operations == {"clear"} and directive["clear"] is True, "clear must be true and its directive's sole operation")
        return set()
    if "set" in operations:
        require(operations == {"set"}, "set must be its directive's sole operation")
        return validated_labels(directive["set"], allowed)
    additions = validated_labels(directive.get("add", []), allowed)
    removals = validated_labels(directive.get("remove", []), allowed)
    require(not additions & removals, "a label cannot be in both add and remove")
    return (previous - removals) | additions


def validate_binding(rule: dict, registry: dict) -> None:
    catalog_inventory.validate_selector(rule)
    identifier = rule.get("id")
    require(
        isinstance(identifier, str) and bool(IDENTIFIER.fullmatch(identifier)) and type(rule.get("priority", 0)) is int,
        "binding requires a stable ID and an integer priority",
    )
    validate_binding_directives(rule, registry)
    evidence = rule.get("evidence")
    require(
        rule.get("origin") in {"declared", "inferred"} and isinstance(evidence, str) and bool(evidence.strip()),
        "binding requires a declared or inferred origin with evidence",
    )


def validate_binding_directives(rule: dict, registry: dict) -> None:
    if "symbol" in rule:
        require("path" in rule and isinstance(rule["symbol"], str) and bool(rule["symbol"]), "symbol selectors need an exact path and a nonempty name")
    else:
        require("defaults" not in rule, "file bindings declare their defaults as labels")
    require(bool(rule.get("labels") or rule.get("defaults")), "binding has no labels or defaults")
    for kind in ("labels", "defaults"):
        for namespace, directive in rule.get(kind, {}).items():
            require(namespace in NAMESPACES, f"unknown label namespace {namespace!r}")
            apply_operation(set(), directive, registry.get(NAMESPACE_TARGETS.get(namespace, namespace), {}))


def load_bindings(annotations: dict, registry: dict) -> tuple[list[Binding], list[dict]]:
    bindings = []
    issues = []
    seen: set[str] = set()
    for rule in annotations.get("bindings", []):
        binding_id = rule.get("id", "")
        try:
            validate_binding(rule, registry)
            if binding_id in seen:
                raise ValueError("duplicate ID")
        except ValueError as error:
            issues.append(issue(rule.get("path", "factorization.toml"), f"Binding {binding_id!r}: {error}"))
            continue
        seen.add(binding_id)
        bindings.append(Binding(rule))
    return bindings, issues


def source_features(root: Path, row: dict, registry: dict) -> tuple[set[str], list[dict]]:
    path = row["path"]
    try:
        contents = (root / path).read_bytes()
    except OSError:
        return set(), [issue(path, "Source became unavailable after inventory")]
    if hashlib.sha256(contents).hexdigest() != row["sha256"]:
        return set(), [issue(path, "Source changed since inventory")]
    source = contents.decode("utf-8")
    if row["language"] in {"html", "xml"}:
        header = "\n".join(source.splitlines()[:feature_map.HEADER_LINE_LIMIT])
        source = "\n".join(f"# {line}" for comment in MARKUP_COMMENT.findall(header) for line in comment.splitlines())
    tags = set(feature_map.annotations(source, "feature"))
    specs = set(feature_map.annotations(source, "spec"))
    tags_with_specs = {
        feature
        for feature, spec in registry.get("features", {}).items()
        if spec in specs
    }
    return tags & tags_with_specs, [
        issue(path, f"Feature {tag!r} lacks its canonical feature specification")
        for tag in sorted(tags - tags_with_specs)
    ]


def effective_roles(unit: dict, annotations: dict, registry: dict) -> set[str]:
    path = unit["path"]
    if unit["corpus"] not in {"test", "schema", "configuration"}:
        for rule in annotations.get("roles", []):
            if catalog_inventory.matches(path, rule):
                return {rule["role"]}
    role = annotations.get("corpus_roles", {}).get(unit["corpus"], unit["corpus"])
    if role not in registry.get("roles", {}) and unit["corpus"] == "production":
        role = "domain"
    return {role} if role in registry.get("roles", {}) else set()


def role_and_system_issues(annotations: dict, registry: dict) -> list[dict]:
    issues = []
    for label in ("role", "system"):
        for rule in annotations.get(label + "s", []):
            try:
                catalog_inventory.validate_selector(rule)
                if rule.get(label) not in registry.get(label + "s", {}):
                    raise ValueError(f"unregistered {label} {rule.get(label)!r}")
            except ValueError as error:
                issues.append(issue("factorization.toml", str(error)))
    for corpus, role in annotations.get("corpus_roles", {}).items():
        if corpus not in catalog_inventory.CORPORA or role not in registry.get("roles", {}):
            issues.append(issue("factorization.toml", f"Unknown corpus-role mapping {corpus!r} → {role!r}"))
    return issues


def unit_defaults(unit: dict, features: set[str], annotations: dict, registry: dict) -> dict:
    test = unit["corpus"] == "test"
    return {
        "features": set() if test else set(features),
        "capabilities": set(),
        "roles": effective_roles(unit, annotations, registry),
        "tests_features": set(features) if test else set(),
        "systems": {
            rule["system"]
            for rule in annotations.get("systems", [])
            if catalog_inventory.matches(unit["path"], rule)
        },
    }


def unit_directives(unit: dict, bindings: list[Binding]) -> list[tuple[Binding, str, dict]]:
    directives = [
        (binding, kind, labels)
        for binding in bindings
        for kind, labels in binding.directives(unit["symbol"])
        if labels
    ]
    return sorted(directives, key=lambda item: (item[0].precedence(item[1]), item[0].binding_id))


def binding_evidence(binding: Binding, kind: str, path: str) -> dict:
    rule = binding.rule
    return {
        "origin": rule["origin"] if "symbol" in rule and kind == "labels" else "inherited",
        "declaration_origin": rule["origin"],
        "directive": binding.binding_id,
        "evidence": rule["evidence"],
        "origin_unit": rule.get("symbol", rule.get("path", rule.get("prefix", path))),
    }


def resolved_directives(
    unit: dict, bindings: list[Binding],
) -> tuple[list[tuple[str, dict]], list[dict], list[dict]]:
    labels = []
    provenance = []
    issues = []
    seen: dict[tuple, str] = {}
    for binding, kind, directives in unit_directives(unit, bindings):
        provenance.append(binding_evidence(binding, kind, unit["path"]))
        for namespace, directive in sorted(directives.items()):
            precedence = binding.precedence(kind), namespace
            if previous := seen.get(precedence):
                issues.append(issue(unit["path"], f"Bindings {previous!r} and {binding.binding_id!r} conflict for {unit['symbol']} {namespace}"))
                continue
            seen[precedence] = binding.binding_id
            labels.append((namespace, directive))
    return labels, provenance, issues


def classify_unit(
    unit: dict, features: set[str], annotations: dict, registry: dict, bindings: list[Binding]
) -> list[dict]:
    labels = unit_defaults(unit, features, annotations, registry)
    directives, provenance, issues = resolved_directives(unit, bindings)
    if features:
        provenance.insert(0, {"origin": "inherited", "directive": "feature-map:file-header", "origin_unit": unit["path"]})
    for namespace, directive in directives:
        target = NAMESPACE_TARGETS.get(namespace, namespace)
        labels[namespace] = apply_operation(labels[namespace], directive, registry.get(target, {}))
    if unit["corpus"] == "test":
        labels["tests_features"].update(labels["features"])
        labels["features"].clear()
    unit.update({namespace: sorted(values) for namespace, values in labels.items()})
    classified = any(labels[namespace] for namespace in ("features", "capabilities", "tests_features"))
    unit["classification"] = "classified" if classified else "unknown"
    origin = provenance[-1]["origin"] if provenance else "unknown"
    unit["provenance"] = {
        "origin": origin,
        "declarations": provenance,
        "origin_unit": provenance[-1]["origin_unit"] if provenance else unit["path"],
    }
    if not classified:
        issues.append(issue(unit["path"], f"Unit {unit['symbol']!r} has no feature, capability, or test relationship"))
    return issues


def source_defaults(root: Path, inventory: list[dict], registry: dict) -> tuple[dict, list[dict]]:
    feature_defaults = {}
    issues = []
    for row in inventory:
        if row["disposition"] != "analyzed":
            continue
        feature_defaults[row["path"]], feature_issues = source_features(root, row, registry)
        issues.extend(feature_issues)
    return feature_defaults, issues


def audit_bindings(bindings: list[Binding], selected: dict) -> list[dict]:
    issues = []
    for binding in bindings:
        matches = selected[binding.binding_id]
        path = binding.rule.get("path", "factorization.toml")
        if not matches:
            issues.append(issue(path, f"Binding {binding.binding_id!r} matches no analyzed definition"))
        if "symbol" in binding.rule and len(matches) > 1:
            issues.append(issue(path, f"Binding {binding.binding_id!r} ambiguously matches {len(matches)} definitions"))
    return issues


def resolve_file_bindings(paths: list[str], bindings: list[Binding]) -> tuple[dict, dict]:
    file_bindings = {
        path: [binding for binding in bindings if catalog_inventory.matches(path, binding.rule)]
        for path in paths
    }
    selections = {binding.binding_id: matched_file_defaults(binding, file_bindings) for binding in bindings}
    return file_bindings, selections


def matched_file_defaults(binding: Binding, file_bindings: dict) -> set[str]:
    if "symbol" in binding.rule:
        return set()
    return {path for path, matches in file_bindings.items() if binding in matches}


def record_symbol_bindings(unit: dict, bindings: list[Binding], selected: dict) -> None:
    for binding in bindings:
        if binding.rule.get("symbol") == unit["symbol"]:
            selected[binding.binding_id].add(unit["id"])


def source_package(path: str, scopes: dict) -> str | None:
    return next(
        (rule["package"] for rule in scopes.get("packages", []) if catalog_inventory.matches(path, rule)),
        scopes.get("default_package"),
    )


def classify(root: Path, config: dict, inventory: list[dict], units: list[dict]) -> list[dict]:
    """Attach independent responsibility, role, and system labels to extracted units."""
    annotation_config = config["annotations"]
    registry, issues = registry_for(root, annotation_config)
    if issues:
        return issues
    issues = role_and_system_issues(annotation_config, registry)
    if issues:
        return issues
    bindings, issues = load_bindings(annotation_config, registry)
    feature_defaults, feature_issues = source_defaults(root, inventory, registry)
    issues.extend(feature_issues)
    file_bindings, selected = resolve_file_bindings(list(feature_defaults), bindings)
    for unit in units:
        path = unit["path"]
        unit["package"] = source_package(path, config.get("scopes", {}))
        matching = file_bindings.get(path, [])
        record_symbol_bindings(unit, matching, selected)
        issues.extend(classify_unit(unit, feature_defaults.get(path, set()), annotation_config, registry, matching))
    issues.extend(audit_bindings(bindings, selected))
    return issues
