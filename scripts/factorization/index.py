# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary Loads versioned TOML policy and adapts Git and parser evidence into the source index.
"""Build and verify a fresh, content-addressed factorization index."""

from __future__ import annotations

import hashlib
import json
import shutil
import subprocess
import tomllib
import zlib
from collections import Counter, defaultdict
from collections.abc import Callable, Iterable, Iterator
from importlib.metadata import PackageNotFoundError, version
from pathlib import Path

from .metric_settings import clone_minimum, compression_settings
from .metrics import validate_rankings
from .reports import FactorizationError

SCHEMA_VERSION = "1"
PARSER_PACKAGES = ("tree-sitter", "tree-sitter-language-pack", "tree-sitter-c-sharp",
                   "tree-sitter-embedded-template", "tree-sitter-yaml")
CONTRACT_SECTIONS = {"inventory", "annotations", "adapters", "scopes"}
POLICY_FILES = ("bca.toml", ".bcaignore", ".bca-baseline.toml", "complexity.toml",
                "scripts/factorization-requirements.txt")
COMPONENT_FILES = ("scripts/feature_map.py", "scripts/complexity_analysis.py", "scripts/rust_structure.py",
                   "skills/factorization/vendor/scripts/metric_kernel.py")
INCOMPLETE_STAGES = {"inventory", "extraction", "classification", "integrity"}


def digest(value: object) -> str:
    payload = json.dumps(value, sort_keys=True, ensure_ascii=False, allow_nan=False)
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()


def file_hash(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load_configuration(root: Path) -> tuple[dict, dict]:
    catalog = load_toml(root / "factorization.toml")
    settings = load_toml(root / "factorization-analysis.toml")
    if missing := CONTRACT_SECTIONS - catalog.keys():
        raise FactorizationError(f"Missing factorization contract sections: {', '.join(sorted(missing))}")
    if settings.get("metric_version") != "1":
        raise FactorizationError("Expected factorization-analysis.toml metric_version = '1'")
    clone_minimum(settings)
    compression_settings(settings)
    validate_rankings(settings)
    return catalog, settings


def load_toml(path: Path) -> dict:
    with path.open("rb") as handle:
        return tomllib.load(handle)


def parser_versions() -> dict:
    versions = {}
    for package in PARSER_PACKAGES:
        try:
            versions[package] = version(package)
        except PackageNotFoundError:
            versions[package] = None
    return versions


def bca_version() -> str | None:
    executable = shutil.which("bca")
    if executable is None:
        return None
    try:
        outcome = subprocess.run([executable, "--version"], capture_output=True, text=True,
                                 timeout=5, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if outcome.returncode == 0 and outcome.stdout:
        return outcome.stdout.splitlines()[0]
    return None


def git_revision(root: Path) -> str:
    answer = subprocess.run(["git", "-C", str(root), "rev-parse", "HEAD"],
                            capture_output=True, text=True, check=False)
    if answer.returncode:
        raise FactorizationError(answer.stderr.strip() or "Expected a Git checkout with a HEAD")
    return answer.stdout.strip()


def inventory_entries(files: Iterable[dict]) -> Iterator[tuple[str, str | None, str]]:
    for item in files:
        yield item["path"], item.get("sha256"), item["disposition"]


def source_digest(files: list[dict]) -> str:
    source = (item for item in files if item["disposition"] in {"analyzed", "unsupported"})
    return digest(sorted(inventory_entries(source)))


def analyzer_checksums() -> dict:
    location = Path(__file__).resolve()
    repository = location.parents[2]
    components = {name: file_hash(repository / name) for name in COMPONENT_FILES}
    package = {path.name: file_hash(path) for path in location.parent.glob("*.py")}
    return {"components": components, "package": package}


def manifest(root: Path, config: dict, settings: dict, files: list[dict]) -> dict:
    from .catalog import registry_for

    versions = parser_versions()
    versions.update(bca=bca_version(), zlib=zlib.ZLIB_RUNTIME_VERSION)
    policy = {name: file_hash(root / name) for name in POLICY_FILES if (root / name).is_file()}
    taxonomy, _ = registry_for(root, config["annotations"])
    taxonomy_hash = digest(taxonomy)
    config_hash = digest({"catalog": config, "analysis": settings, "policy": policy})
    contract_hash = digest({"config": config_hash, "schema": SCHEMA_VERSION, "taxonomy": taxonomy_hash,
                            "toolchain": versions, "analyzer": analyzer_checksums()})
    revision = git_revision(root)
    source = source_digest(files)
    ledger = digest(sorted(inventory_entries(files)))
    return {
        "schema_version": SCHEMA_VERSION, "analyzer_version": "1", "metric_version": settings["metric_version"],
        "revision": revision, "source_digest": source, "inventory_digest": ledger,
        "configuration_hash": config_hash,
        "annotation_hash": digest(config["annotations"]), "adapter_hash": digest(config["adapters"]),
        "taxonomy_hash": taxonomy_hash,
        "toolchain": versions, "contract_hash": contract_hash,
        "snapshot_id": digest([revision, source, contract_hash]),
        "untracked_inputs": [item["path"] for item in files
                             if item.get("source") == "working" and item["disposition"] == "analyzed"],
    }


def collect_coverage(files: list[dict], index: dict) -> dict:
    eligible = [item for item in files if item["disposition"] in {"analyzed", "unsupported"}]
    units = index.get("units", [])
    extracted_paths = {unit["path"] for unit in units}
    parsed = extracted_paths - {item["path"] for item in index.get("issues", [])
                                if item["stage"] == "extraction"}
    return {
        "source": coverage_counts(eligible, parsed),
        "file_dispositions": counts(item["disposition"] for item in files),
        "by_language": grouped_coverage(eligible, parsed, lambda item: item.get("language") or "unknown"),
        "by_root": grouped_coverage(eligible, parsed, lambda item: top_level(item["path"])),
        "classification": classification_counts(units),
        "relationships": counts(edge["status"] for edge in index.get("edges", [])),
    }


def classification_counts(units: list[dict]) -> dict:
    classified = [item for item in units if item.get("classification") == "classified"]
    return {
        "eligible_units": len(units), "classified_units": len(classified),
        "observed_mass": sum(item["mass"] for item in units),
        "classified_mass": sum(item["mass"] for item in classified),
        "feature_tagged_mass": sum(item["mass"] for item in classified if item["features"]),
        "provenance_mass": provenance_mass(classified),
    }


def provenance_mass(units: list[dict]) -> dict:
    totals = Counter()
    for item in units:
        provenance = item["provenance"]
        totals[provenance["origin"]] += item["mass"]
    return dict(sorted(totals.items()))


def coverage_counts(files: list[dict], parsed: set[str]) -> dict:
    measured = [item for item in files if item["path"] in parsed]
    return {
        "eligible_files": len(files), "measured_files": len(measured),
        "eligible_bytes": sum(item.get("bytes") or 0 for item in files),
        "measured_bytes": sum(item.get("bytes") or 0 for item in measured),
    }


def counts(values: Iterable[str]) -> dict:
    return dict(sorted(Counter(values).items()))


def top_level(path: str) -> str:
    return path.split("/", 1)[0] if "/" in path else "."


def grouped_coverage(files: list[dict], parsed: set[str], key: Callable[[dict], str]) -> dict:
    groups = defaultdict(list)
    for item in files:
        groups[key(item)].append(item)
    return {group: coverage_counts(items, parsed) for group, items in sorted(groups.items())}


def finding(path: str, reason: str, stage: str = "integrity") -> dict:
    return {"path": path, "reason": reason, "stage": stage}


def validate_index(index: dict) -> list[dict]:
    inventory = {item["path"]: item for item in index["inventory"]}
    units = {item["id"]: item for item in index["units"]}
    resources = {item["id"] for item in index["resources"]}
    if len(units) != len(index["units"]) or len(inventory) != len(index["inventory"]):
        return [finding(".", "Duplicate physical unit or inventory identity")]
    if len(resources) != len(index["resources"]):
        return [finding(".", "Duplicate logical resource identity")]
    return [
        *validate_ownership(inventory, units, index["issues"]),
        *invalid_relationships(units, resources, index["edges"]),
    ]


def validate_ownership(inventory: dict, units: dict, issues: list[dict]) -> list[dict]:
    spans = defaultdict(list)
    errors = []
    for unit in units.values():
        errors.extend(unit_findings(unit, inventory, units))
        spans[unit["path"]].extend(unit["owned_spans"])
    missing = {item["path"] for item in inventory.values() if item["disposition"] == "analyzed"}
    missing -= spans.keys() | {item["path"] for item in issues if item["stage"] == "extraction"}
    errors.extend(finding(path, "Eligible file has no extraction evidence") for path in sorted(missing))
    errors.extend(finding(path, "Token ownership overlaps") for path, entries in spans.items()
                  if has_overlap(entries))
    return errors


def unit_findings(unit: dict, inventory: dict, units: dict) -> Iterator[dict]:
    path = unit["path"]
    if path not in inventory or inventory[path]["disposition"] != "analyzed":
        yield finding(path, "Unit falls outside eligible inventory")
    parent = units.get(unit["parent"]) if unit["parent"] is not None else None
    if unit["parent"] is not None and (parent is None or parent["path"] != path):
        yield finding(path, f"Invalid parent of {unit['id']}")
    if not len(unit["tokens"]) == len(unit["owned_spans"]) == unit["mass"]:
        yield finding(path, f"Token and ownership totals disagree for {unit['id']}")
    if any(not unit["start_byte"] <= start < end <= unit["end_byte"]
           for start, end in unit["owned_spans"]):
        yield finding(path, f"Token falls outside {unit['id']}")


def has_overlap(entries: Iterable[tuple[int, int]]) -> bool:
    ordered = sorted(entries)
    return any(left[1] > right[0] for left, right in zip(ordered, ordered[1:]))


def invalid_relationships(units: dict, resources: set, edges: list[dict]) -> Iterator[dict]:
    known_targets = units.keys() | resources
    for edge in edges:
        if edge["source"] not in units:
            yield finding(edge["path"], f"Relationship source does not resolve: {edge['source']}")
        if edge["status"] == "resolved" and edge["target"] not in known_targets:
            yield finding(edge["path"], f"Relationship target does not resolve: {edge['target']}")


def unsupported_files(files: list[dict]) -> list[dict]:
    return [finding(item["path"], item.get("reason", "Unsupported authored format"), "inventory")
            for item in files if item["disposition"] == "unsupported"]


def build_index(root: Path, *, inventory_only: bool = False) -> dict:
    from .catalog import classify, inventory

    config, settings = load_configuration(root)
    files = sorted(inventory(root, config), key=lambda item: item["path"])
    if not any(item["disposition"] == "analyzed" for item in files):
        raise FactorizationError("No eligible authored source found")
    result = {"manifest": manifest(root, config, settings, files), "inventory": files,
              "settings": settings}
    inventory_issues = unsupported_files(files)
    if inventory_only:
        return {**result, "issues": inventory_issues, "coverage": collect_coverage(files, result)}
    missing = [key for key, value in parser_versions().items() if value is None]
    if missing:
        raise FactorizationError(f"Missing {', '.join(missing)}. Install scripts/factorization-requirements.txt")
    from .extract import extract

    result.update(extract(root, files))
    result["issues"].extend(classify(root, config, files, result["units"]))
    result["issues"].extend(inventory_issues)
    result["issues"].extend(validate_index(result))
    result["issues"].sort(key=lambda item: (item["stage"], item["path"], item["reason"]))
    result["coverage"] = collect_coverage(files, result)
    return result
