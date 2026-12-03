# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Exercise the factorization commands through the existing analyzer entry point."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "scripts/complexity_analysis.py"


def run_cli(*arguments: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-B", str(CLI), *arguments],
        cwd=ROOT, capture_output=True, text=True, check=False,
    )


def snapshot(revision: str, contract: str, mass: int) -> dict:
    return {
        "manifest": {"schema_version": "1", "snapshot_id": revision, "contract_hash": contract},
        "scope": {"scope_id": "repo", "direct_unit_ids": [str(mass)]},
        "coverage": {"source": {"measured_files": mass}},
        "metrics": [
            {"metric_id": "size.mass", "definition_version": "1", "unit": "tokens",
             "value": mass, "status": "ok", "components": {"tokens": mass},
             "evidence": [{"path": "src/lib.rs", "line": 1}]},
        ],
    }


class FactorizationCliTests(unittest.TestCase):
    def test_snapshot_diff_preserves_contract_and_reports_a_delta(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            before = Path(folder) / "before.json"
            after = Path(folder) / "after.json"
            before.write_text(json.dumps(snapshot("before", "v1", 1)), encoding="utf-8")
            after.write_text(json.dumps(snapshot("after", "v1", 3)), encoding="utf-8")
            result = run_cli("diff", "--before", str(before), "--after", str(after), "--format", "json")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout)["metrics"][0]["delta"], 2)

            after.write_text(json.dumps(snapshot("after", "v2", 3)), encoding="utf-8")
            incompatible = run_cli("diff", "--before", str(before), "--after", str(after), "--format", "json")
            self.assertEqual(incompatible.returncode, 2, incompatible.stderr)
            self.assertEqual(json.loads(incompatible.stdout)["status"], "incompatible")

    def test_explain_from_report_retains_source_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            report = Path(folder) / "report.json"
            report.write_text(json.dumps(snapshot("current", "v1", 1)), encoding="utf-8")
            result = run_cli("explain", "size.mass", "--report", str(report), "--format", "json")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout)["result"]["evidence"], [{"path": "src/lib.rs", "line": 1}])


class CombinedComplexityTests(unittest.TestCase):
    def test_unified_report_preserves_native_score_and_adds_responsibility_metrics(self) -> None:
        result = run_cli("analyze", "--scope", "file:src/lib.rs", "--format", "json")
        self.assertEqual(result.returncode, 0, result.stderr)
        metrics = {item["metric_id"]: item for item in json.loads(result.stdout)["metrics"]}
        self.assertEqual(metrics["nexus.complexity"]["status"], "ok")
        legacy = run_cli("--path", "src/lib.rs", "--format", "json")
        self.assertEqual(legacy.returncode, 0, legacy.stderr)
        expected = json.loads(legacy.stdout)["total"]["architectural_load"]
        self.assertEqual(metrics["nexus.complexity"]["value"], expected)
        self.assertIn("tag.mixing", metrics)
        self.assertIn("cohesion.lcom_ck", metrics)


class ReportEvidenceTests(unittest.TestCase):
    def test_same_reason_at_distinct_locations_has_distinct_explanation_ids(self) -> None:
        from scripts.factorization.reports import explain
        from scripts.factorization.runner import labeled_findings

        first = {"stage": "resolution", "path": "src/lib.rs", "reason": "dynamic target",
                 "line": 4, "expression": "first"}
        second = {**first, "line": 6, "expression": "second"}
        findings = labeled_findings({"issues": [first, second, first]})
        self.assertEqual(len(findings), 2)
        self.assertNotEqual(findings[0]["fingerprint"], findings[1]["fingerprint"])
        report = {"manifest": {}, "findings": findings}
        self.assertEqual(explain(report, findings[1]["fingerprint"])["result"]["line"], 6)

    def test_terminal_output_identifies_missing_tools_and_partial_rankings(self) -> None:
        from scripts.factorization.text_report import render

        doctor = render({"command": "doctor", "status": "unavailable",
                         "parsers": {"tree-sitter": None}, "bca": None})
        self.assertIn("tree-sitter — missing", doctor)
        self.assertIn("BCA — missing", doctor)

        candidate = {"scope_id": "file:src/lib.rs", "statuses": ["partial"]}
        ranked = render({"profile": {"name": "nexus-cohesion-review"}, "considered_count": 1,
                         "eligible_count": 0, "excluded_count": 1, "partial_rows": [candidate]})
        self.assertIn("nexus-cohesion-review", ranked)
        self.assertIn("1 excluded", ranked)
        self.assertIn("file:src/lib.rs", ranked)

    def test_generated_inventory_changes_do_not_change_the_source_digest(self) -> None:
        from scripts.factorization.index import source_digest

        source = {"path": "src/lib.rs", "disposition": "analyzed", "sha256": "abc"}
        artifact = {"path": "web/dist/app.js", "disposition": "generated", "sha256": "def"}
        self.assertEqual(source_digest([source]), source_digest([source, artifact]))
        self.assertNotEqual(source_digest([source]), source_digest([{**source, "sha256": "edited"}]))
