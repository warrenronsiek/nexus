# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary nexus-complexity-fixture: compare factorization ownership and synthetic BCA records.
"""Verify native Nexus scores respect selected physical ownership."""

from pathlib import Path
import unittest
from unittest.mock import patch

from scripts.factorization.native import NativeMeasures, legacy


def source_unit(identity: str, symbol: str, kind: str, lines: tuple[int, int], parent: str | None) -> dict:
    start, end = lines
    return {
        "id": identity, "path": "src/mixed.rs", "kind": kind, "symbol": symbol, "parent": parent,
        "line": start, "end_line": end, "start_byte": start * 10, "end_byte": end * 10,
        "mass": 5, "corpus": "test" if symbol == "checks" else "production",
    }


def native_unit(symbol: str, kind: str, lines: tuple[int, int], lines_of_code: int) -> legacy.UnitMetric:
    signals = legacy.RankingSignals(lloc=lines_of_code)
    return legacy.UnitMetric(
        "src/mixed.rs", symbol, kind, legacy.rust_structure.SourceSpan.whole_lines(*lines),
        lines_of_code, {}, signals, signals,
    )


class NativeMeasureTests(unittest.TestCase):
    def setUp(self) -> None:
        self.source = [
            source_unit("file", "src/mixed.rs", "file", (1, 20), None),
            source_unit("outer", "outer", "function", (5, 10), "file"),
            source_unit("inner", "outer::inner", "function", (7, 9), "outer"),
            source_unit("checks", "checks", "function", (12, 19), "file"),
        ]
        self.records = [
            native_unit("src/mixed.rs", "unit", (1, 20), 100),
            native_unit("outer", "function", (5, 10), 7),
            native_unit("inner", "function", (7, 9), 4),
            native_unit("checks", "function", (12, 19), 20),
        ]
        self.root = Path(__file__).resolve().parents[1]

    def measure(self) -> NativeMeasures:
        return NativeMeasures(self.root, {"units": self.source, "inventory": [], "issues": []})

    def test_projects_mixed_file_using_disjoint_callable_records_and_loads_bca_once(self) -> None:
        with (
            patch.object(legacy, "run_bca_metrics", return_value=[{}]) as run,
            patch.object(legacy, "collect_units", return_value=self.records),
        ):
            native = self.measure()
            mixed = native.measure({"file", "outer", "inner"})
            complete = native.measure({"file", "outer", "inner", "checks"})

        run.assert_called_once()
        self.assertEqual(mixed["status"], "partial")
        self.assertEqual(mixed["value"], 7)
        self.assertEqual(mixed["coverage"]["measured_units"], 2)
        self.assertEqual(mixed["coverage"]["measured_mass"], 10)
        self.assertEqual(mixed["components"]["signals"]["lloc"], 7)
        self.assertEqual(mixed["components"]["contributions"]["lloc"], 7)
        self.assertEqual(complete["status"], "ok")
        self.assertEqual(complete["value"], 100)

    def test_does_not_charge_unselected_nested_code_or_ambiguous_matches(self) -> None:
        self.records.append(native_unit("outer", "function", (5, 10), 8))
        with (
            patch.object(legacy, "run_bca_metrics", return_value=[{}]),
            patch.object(legacy, "collect_units", return_value=self.records),
        ):
            native = self.measure()
            unselected_inner = native.measure({"outer"})
            ambiguous_outer = native.measure({"outer", "inner"})

        self.assertEqual(unselected_inner["status"], "unavailable")
        self.assertIsNone(unselected_inner["value"])
        self.assertEqual(ambiguous_outer["status"], "partial")
        self.assertEqual(ambiguous_outer["value"], 4)
