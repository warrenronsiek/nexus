# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @entrypoint repository factorization commands
"""Run source factorization through the existing complexity analyzer."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from .reports import FactorizationError, compare_reports, explain, read_report

COMMANDS = frozenset((
    "inventory", "doctor", "extract", "check", "analyze", "rank", "compare", "diff", "lint", "explain",
))


def parser() -> argparse.ArgumentParser:
    shared = argparse.ArgumentParser(add_help=False)
    shared.add_argument("--root", type=Path, default=Path.cwd(), help="Nexus checkout to analyze")
    shared.add_argument("--format", choices=("text", "json"), default="text")
    shared.add_argument("--output", type=Path, help="Write report here instead of standard output")
    base = argparse.ArgumentParser(description=__doc__)
    commands = base.add_subparsers(dest="command", required=True)
    for name in ("inventory", "doctor", "extract", "check", "lint"):
        commands.add_parser(name, parents=[shared])
    analyze = commands.add_parser("analyze", parents=[shared])
    analyze.add_argument("--scope", default="repo")
    analyze.add_argument("--allocation", choices=("inclusive", "allocated"), default="inclusive")
    analyze.add_argument("--namespace", choices=("features", "capabilities"), default="features")
    analyze.add_argument("--container", choices=("file", "module"), default="file")
    configure_selection(analyze)
    rank = commands.add_parser("rank", parents=[shared])
    rank.add_argument("--profile", default="control-burden")
    rank.add_argument("--scope-kind", choices=("feature", "file", "module", "package", "system", "capability"),
                      default="feature")
    rank.add_argument("--limit", type=int, default=20)
    configure_selection(rank)
    compare = commands.add_parser("compare", parents=[shared])
    compare.add_argument("--left", required=True)
    compare.add_argument("--right", required=True)
    configure_selection(compare)
    diff = commands.add_parser("diff", parents=[shared])
    diff.add_argument("--before", type=Path, required=True)
    diff.add_argument("--after", type=Path, required=True)
    diff.add_argument("--allow-contract-change", action="store_true")
    explanation = commands.add_parser("explain", parents=[shared])
    explanation.add_argument("result_id")
    explanation.add_argument("--report", type=Path, required=True)
    return base


def configure_selection(command: argparse.ArgumentParser) -> None:
    command.add_argument("--corpus", choices=("production", "test", "tooling", "schema", "configuration"))
    command.add_argument("--depth", type=int, default=0, help="Follow resolved dependencies up to this depth")
    command.add_argument("--direction", choices=("incoming", "outgoing", "both"), default="outgoing")
    command.add_argument("--edge-kind", action="append", default=[], dest="kinds",
                         choices=("calls", "imports", "type_uses", "reads", "writes", "schema_references"))


def dispatch(args: argparse.Namespace) -> tuple[dict, int]:
    if args.command == "diff":
        return compare_reports(read_report(args.before), read_report(args.after),
                               args.allow_contract_change)
    if args.command == "explain":
        return explain(read_report(args.report), args.result_id), 0
    from .runner import run_source_command

    return run_source_command(args)


def main(argv: list[str]) -> int:
    args = parser().parse_args(argv)
    try:
        result, code = dispatch(args)
        if args.format == "text":
            from .text_report import render

            output = render(result)
        else:
            output = json.dumps(result, ensure_ascii=False, allow_nan=False, sort_keys=True) + "\n"
        if args.output is None:
            sys.stdout.write(output)
        else:
            args.output.write_text(output, encoding="utf-8")
    except (OSError, ValueError, ImportError) as error:
        print(f"Factorization: {error}", file=sys.stderr)
        return 2
    return code
