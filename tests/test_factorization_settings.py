# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Exercise settings validation at the source-integrity command boundary."""

from argparse import Namespace
from pathlib import Path
import unittest
from unittest.mock import patch

from scripts.factorization.index import load_configuration, load_toml
from scripts.factorization.runner import run_source_command


ROOT = Path(__file__).resolve().parents[1]


def read_config_with_overrides(path: Path, overrides: dict) -> dict:
    config = load_toml(path)
    return config | overrides if path.name == "factorization-analysis.toml" else config


class FactorizationSettingsTests(unittest.TestCase):
    def test_checked_in_analysis_configuration_is_valid(self) -> None:
        _, settings = load_configuration(ROOT)
        self.assertEqual(settings["metric_version"], "1")

    def test_check_rejects_bad_metrics_and_profiles_before_inventory(self) -> None:
        cases = (
            ({"compression": {"level": 99}}, "compression.level"),
            ({"compression": {"minimum_payload_bytes": 0}}, "compression.minimum_payload_bytes"),
            ({"clones": {"minimum_tokens": False}}, "clones.minimum_tokens"),
            ({"rankings": {"broken": {"question": "Bad order", "order": ["size.mass"]}}}, "order of"),
            ({"rankings": {"broken": {"question": "Unknown metric", "order": ["-made.up"]}}}, "made.up"),
            ({"rankings": {"broken": {"question": "Mixed domains", "order": ["-size.mass", "-compression.ncd"]}}},
             "size.mass"),
        )
        for overrides, diagnostic in cases:
            with self.subTest(overrides=overrides):
                self.assert_invalid_before_inventory(overrides, diagnostic)

    def assert_invalid_before_inventory(self, overrides: dict, diagnostic: str) -> None:
        args = Namespace(command="check", root=ROOT)
        with patch("scripts.factorization.index.load_toml", side_effect=lambda path: read_config_with_overrides(path, overrides)):
            with patch("scripts.factorization.catalog.inventory", side_effect=AssertionError("inventory ran before validation")):
                with self.assertRaisesRegex(ValueError, diagnostic):
                    run_source_command(args)


if __name__ == "__main__":
    unittest.main()
