# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Orchestrate factorization reports and the existing native lint gate."""

from __future__ import annotations

from argparse import Namespace

import json
import shutil
import subprocess
import sys
from pathlib import Path

from .index import INCOMPLETE_STAGES, build_index, digest, parser_versions
from .reports import FactorizationError

SOURCE_COMMANDS = frozenset(("extract", "inventory", "check", "lint"))
ANALYSIS_COMMANDS = frozenset(("analyze", "rank", "compare"))


def doctor() -> tuple[dict, int]:
    adapters = parser_versions()
    bca = shutil.which("bca")
    available = all(adapters.values()) and bca is not None
    return {"command": "doctor", "status": "ok" if available else "unavailable",
            "parsers": adapters, "bca": bca}, 0 if available else 2


def lint_native(root: Path) -> tuple[dict, int]:
    entry = Path(__file__).resolve().parents[1] / "complexity_analysis.py"
    invocation = [sys.executable, str(entry), "--root", str(root), "--check", "--format", "json"]
    try:
        outcome = subprocess.run(invocation, cwd=root, capture_output=True, text=True, timeout=180, check=False)
    except subprocess.TimeoutExpired as error:
        raise FactorizationError("Nexus BCA lint timed out after 180 seconds") from error
    status = {0: "ok", 1: "unavailable", 2: "violations"}.get(outcome.returncode, "unavailable")
    document = json.loads(outcome.stdout) if outcome.stdout.strip() else {}
    return {
        "status": status, "exit_code": outcome.returncode, "diagnostics": outcome.stderr.splitlines(),
        "near_copy_violations": document.get("violations", []),
    }, outcome.returncode


def labeled_findings(index: dict) -> list[dict]:
    distinct = {digest(item): item for item in index.get("issues", [])}
    return [
        {**item, "rule_id": f"factorization.{item['stage']}",
         "severity": "error" if item["stage"] in INCOMPLETE_STAGES else "info",
         "fingerprint": fingerprint}
        for fingerprint, item in distinct.items()
    ]


def selected_options(args: Namespace) -> dict:
    if args.depth < 0 or getattr(args, "limit", 1) <= 0:
        raise FactorizationError("Depth must be nonnegative and limit must be positive")
    return {"depth": args.depth, "corpus": args.corpus, "direction": args.direction,
            "kinds": tuple(dict.fromkeys(args.kinds))}


def run_analysis(args: Namespace, index: dict) -> dict:
    from .metrics import analyze, compare, rank

    options = selected_options(args)
    if args.command == "analyze":
        report = analyze(index, args.scope, allocation=args.allocation, namespace=args.namespace,
                         container=args.container, **options)
        report["metrics"].append(native_measure(args.root.resolve(), index, report["scope"]))
        return report
    if args.command == "rank":
        return rank(index, args.profile, scope_kind=args.scope_kind, limit=args.limit,
                    **options, **native_profile_options(args, index))
    return compare(index, args.left, args.right, **options)


def native_measure(root: Path, index: dict, scope: dict) -> dict:
    from .native import NativeMeasures

    members = set(scope["direct_unit_ids"]) | set(scope["footprint_unit_ids"])
    measure = NativeMeasures(root, index).measure(members)
    return measure | {"scope_id": scope["scope_id"]}


def native_profile_options(args: Namespace, index: dict) -> dict:
    profile = index["settings"].get("rankings", {}).get(args.profile, {})
    if not any(term[1:] == "nexus.complexity" for term in profile.get("order", [])):
        return {}
    from .native import NativeMeasures

    return {"supplemental": NativeMeasures(args.root.resolve(), index).measure}


def run_source_command(args: Namespace) -> tuple[dict, int]:
    if args.command == "doctor":
        return doctor()
    root = args.root.resolve()
    index = build_index(root, inventory_only=args.command == "inventory")
    findings = labeled_findings(index)
    partial = any(item["severity"] == "error" for item in findings)
    report = {"manifest": index["manifest"], "coverage": index["coverage"],
              "implementation_status": "partial" if partial else "complete",
              "findings": findings, "command": args.command}
    if args.command in ANALYSIS_COMMANDS:
        analysis = run_analysis(args, index)
        status = "partial" if partial else analysis.get("status", metric_status(analysis))
        return {**report, **analysis, "status": status, "repository_coverage": index["coverage"]}, 0
    return source_report(args.command, root, index, report, partial)


def metric_status(analysis: dict) -> str:
    uncertain = {"partial", "unavailable"}
    partial_metrics = any(item["status"] in uncertain for item in analysis.get("metrics", []))
    partial_ranks = any(uncertain.intersection(item["statuses"])
                        for item in analysis.get("excluded", []))
    return "partial" if partial_metrics or partial_ranks else "ok"


def source_report(command: str, root: Path, index: dict, report: dict, partial: bool) -> tuple[dict, int]:
    report["status"] = "partial" if partial else "ok"
    if command == "inventory":
        report["implementation_status"] = "unassessed"
        report["inventory"] = index["inventory"]
    if command == "extract":
        report.update({key: index[key] for key in ("inventory", "units", "edges", "resources")})
    if command == "lint":
        native, code = lint_native(root)
        report["native"] = native
        if code:
            report["status"] = native["status"]
            return report, 1 if code == 2 else 2
    return report, int(partial and command in {"check", "lint"})
