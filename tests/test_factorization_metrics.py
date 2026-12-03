# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Exercise structural metrics through their analyzer-facing interfaces."""

import unittest

from scripts.factorization.metrics import analyze, compare, rank, select


def unit(identity: str, feature: str, **overrides: object) -> dict:
    return {
        "id": identity,
        "path": f"src/{identity}.rs",
        "module": f"src/{identity}.rs",
        "language": "rust",
        "kind": "function",
        "symbol": identity,
        "line": 1,
        "end_line": 1,
        "start_byte": 0,
        "end_byte": 100,
        "tokens": ["fn", "{", "}"],
        "mass": 3,
        "decisions": 1,
        "nesting": 0,
        "corpus": "production",
        "features": [feature],
        "capabilities": [],
        "systems": ["nexus"],
        "tests_features": [],
        "classification": "classified",
        **overrides,
    }


def edge(source: str, target: str, kind: str = "calls", status: str = "resolved") -> dict:
    return {"source": source, "target": target, "kind": kind, "status": status,
            "path": f"src/{source}.rs", "line": 1}


def index(units: list[dict], edges: tuple[dict, ...] = ()) -> dict:
    return {"units": units, "edges": edges, "inventory": [], "issues": [], "resources": [],
            "manifest": {"snapshot_id": "fixture", "configuration_hash": "fixture-contract"}}


def metrics(report: dict) -> dict:
    return {record["metric_id"]: record for record in report["metrics"]}


class FactorizationMetricsTests(unittest.TestCase):
    def test_footprints_follow_confirmed_edges_and_conserve_shared_feature_mass(self) -> None:
        source = index([
            unit("a", "first", features=["first", "second"]), unit("b", "second"),
            unit("c", "third"), unit("test", "first", corpus="test", tests_features=["first"]),
        ], (edge("a", "b"), edge("a", "c", status="possible")))
        self.assertEqual(select(source, "feature:first", depth=1), {"a", "b"})
        self.assertEqual(select(source, "test:first"), {"test"})
        self.assertEqual(metrics(analyze(source, "feature:first"))["size.mass"]["value"], 3)
        allocated = analyze(source, "feature:first", allocation="allocated")
        self.assertEqual(metrics(allocated)["size.mass"]["value"], 1.5)
        self.assertEqual(metrics(allocated)["size.mass"]["snapshot_id"], "fixture")

    def test_cycle_charges_are_global_and_uncertain_edges_remain_partial(self) -> None:
        source = index([unit("a", "first"), unit("b", "second"), unit("c", "first")], (
            edge("a", "b"), edge("a", "b"), edge("b", "a"), edge("a", "a"),
            edge("a", "dynamic", status="unresolved"),
        ))
        report = metrics(analyze(source, "feature:first"))
        self.assertEqual(report["cycle.edge_burden"]["value"], 1)
        self.assertEqual(report["dependency.outgoing"]["value"], 2)
        self.assertEqual(report["dependency.outgoing"]["status"], "partial")
        self.assertEqual(report["dependency.outgoing"]["coverage"]["unresolved_references"], 1)
        self.assertEqual(report["structure.disconnectedness"]["status"], "partial")

    def test_clone_charges_and_pair_residuals_use_physical_identity(self) -> None:
        body = ["call", "(", "0", ")"] * 16
        source = index([
            unit("shared", "first", features=["first", "second"]),
            unit("a", "first", tokens=body, mass=len(body)),
            unit("b", "second", tokens=body, mass=len(body)),
        ])
        self.assertEqual(metrics(analyze(source))["clone.excess_mass"]["value"], len(body))
        self.assertEqual(metrics(analyze(source, "feature:first"))["clone.excess_mass"]["value"], len(body) / 2)
        pair = metrics(compare(source, "feature:first", "feature:second"))
        self.assertEqual(pair["shared.source_mass"]["value"], 3)
        self.assertGreater(pair["compression.residual_gain"]["value"], 0)
        self.assertEqual(pair["compression.residual_gain"]["components"]["shared_units"], 1)

    def test_pair_clone_families_report_distinct_residual_occurrences_only(self) -> None:
        body = ["call", "(", "0", ")"] * 16
        elsewhere = ["other", "(", "0", ")"] * 16
        source = index([
            unit("a", "first", tokens=body, mass=len(body)),
            unit("shared", "first", features=["first", "second"], tokens=body, mass=len(body)),
            unit("b", "second", tokens=body, mass=len(body)),
            unit("left-only", "first", tokens=elsewhere, mass=len(elsewhere)),
            unit("shared-two", "first", features=["first", "second"], tokens=elsewhere, mass=len(elsewhere)),
        ])
        pair = metrics(compare(source, "feature:first", "feature:second"))
        clone = pair["clone.shared_core_mass"]
        self.assertEqual(clone["value"], len(body))
        self.assertEqual(len(clone["evidence"]), 1)
        self.assertEqual(clone["evidence"][0]["left_occurrences"][0]["unit_id"], "a")
        self.assertEqual(clone["evidence"][0]["right_occurrences"][0]["unit_id"], "b")
        self.assertEqual(pair["clone.residual_excess_mass"]["value"], len(body))

    def test_missing_control_is_unavailable_with_a_covered_density_denominator(self) -> None:
        source = index([unit("a", "first", decisions=None), unit("b", "first", mass=8, decisions=2)])
        report = metrics(analyze(source))
        density = report["control.decision_density"]
        self.assertEqual(density["value"], 0.25)
        self.assertEqual(density["status"], "partial")
        self.assertEqual(density["components"]["denominator"], 8)
        unit_report = metrics(analyze(source, "unit:a"))
        self.assertIsNone(unit_report["control.decisions"]["value"])
        self.assertEqual(unit_report["control.decisions"]["status"], "unavailable")

    def test_feature_mixing_explains_capability_only_units(self) -> None:
        source = index([unit("a", "first", features=[], capabilities=["encoding"])])
        mixing = metrics(analyze(source))["tag.mixing"]
        self.assertIsNone(mixing["value"])
        self.assertEqual(mixing["status"], "not_applicable")
        self.assertEqual(mixing["reason"], "no_eligible_positive_tag_mass")

    def test_nesting_is_an_observed_maximum_and_extraction_failures_limit_coverage(self) -> None:
        source = index([unit("a", "first", nesting=3), unit("b", "first", nesting=2)])
        source["inventory"] = [{"path": "src/c.rs", "disposition": "analyzed", "corpus": "production"}]
        source["issues"] = [{"path": "src/c.rs", "stage": "extraction", "reason": "parse failure"}]
        report = metrics(analyze(source))
        self.assertEqual(report["control.nesting"]["value"], 3)
        self.assertEqual(report["size.mass"]["status"], "partial")
        self.assertEqual(report["size.mass"]["coverage"]["eligible_files_with_source_gaps"], ["src/c.rs"])
        self.assertEqual(metrics(analyze(source, "file:src/a.rs"))["size.mass"]["status"], "ok")

    def test_declarative_forms_are_inapplicable_for_control_and_raw_state_is_partial(self) -> None:
        source = index([
            unit("a", "first", decisions=2, mass=4),
            unit("b", "first", language="toml", kind="declaration", decisions=None, nesting=None),
        ], (edge("a", "raw query", "state_unknown", "unresolved"),))
        report = metrics(analyze(source))
        self.assertEqual(report["control.decision_density"]["status"], "ok")
        self.assertEqual(report["control.decision_density"]["value"], 0.5)
        self.assertEqual(report["control.decision_density"]["coverage"]["eligible_units"], 1)
        self.assertEqual(report["state.read_resources"]["status"], "partial")
        self.assertEqual(report["state.read_resources"]["coverage"]["unresolved_references"], 1)

    def test_pair_state_overlap_and_portfolio_rank_eligibility(self) -> None:
        source = index([unit("a", "first"), unit("b", "second"), unit("c", "third")], (
            edge("a", "db.events", "writes"), edge("a", "db.events", "reads"),
            edge("b", "db.events", "reads"), edge("b", "db.events", "writes"),
        ))
        source["resources"] = [{"id": "db.events", "path": "migrations/events.sql", "line": 1}]
        pair = metrics(compare(source, "feature:first", "feature:second"))
        self.assertEqual(pair["state.overlap.write_write"]["value"], 1)
        self.assertEqual(pair["state.overlap.write_read"]["value"], 1)
        self.assertEqual(pair["state.overlap.read_read"]["value"], 1)
        report = rank(source, "largest-implementation")
        self.assertEqual([row["scope_id"] for row in report["rows"]],
                         ["feature:first", "feature:second", "feature:third"])


if __name__ == "__main__":
    unittest.main()
