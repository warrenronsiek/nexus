# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-catalog-fixtures: exercise inventory and annotation records.
from pathlib import Path
import subprocess
import tempfile
import unittest

from scripts.factorization.catalog import classify, inventory


def config() -> dict:
    return {
        "inventory": {
            "languages": {".rs": "rust", ".json": "json", ".xml": "xml", ".gitignore": "gitignore"},
            "dispositions": [
                {"id": "build", "prefix": "target/", "disposition": "generated", "reason": "Build output"},
                {"id": "state", "basename": ".env", "disposition": "private", "reason": "Local state"},
                {"id": "fixtures", "prefix": "tests/fixtures/", "disposition": "data", "corpus": "test", "reason": "Test inputs"},
            ],
            "corpora": [{"prefix": "tests/", "corpus": "test"}],
        },
        "annotations": {
            "registry": {
                "capabilities": {"time.parse": "Parse source time"},
                "roles": {"domain": "Feature logic", "library": "Shared implementation", "test": "Feature verification"},
                "systems": {"nexus-core": "Nexus library"},
            },
            "systems": [{"prefix": "src/", "system": "nexus-core"}],
            "bindings": [
                {
                    "id": "time-parse",
                    "path": "src/clock.rs",
                    "symbol": "parse_time",
                    "origin": "inferred",
                    "evidence": "A clock parser used by feature code",
                    "labels": {"features": {"clear": True}, "capabilities": {"set": ["time.parse"]}, "roles": {"set": ["library"]}},
                },
            ],
        },
    }


class FactorizationCatalogTests(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.git("init", "--quiet")
        self.write(".gitignore", "target/\n.env\nignored/\n")
        self.write("docs/features/work.md", "---\nfeature: work\n---\n")

    def git(self, *args: str) -> None:
        subprocess.run(["git", "-C", str(self.root), *args], check=True, stdout=subprocess.DEVNULL)

    def write(self, path: str, content: str) -> None:
        file = self.root / path
        file.parent.mkdir(exist_ok=True, parents=True)
        file.write_text(content, encoding="utf-8")

    def work_file(self, path: str) -> None:
        self.write(path, "// @feature work\n// @spec docs/features/work.md\n")

    def test_inventory_accounts_for_source_hidden_by_ignore_without_reading_private_files(self) -> None:
        self.work_file("src/tracked.rs")
        self.git("add", "src/tracked.rs")
        self.work_file("src/working.rs")
        self.work_file("ignored/local.rs")
        self.write("target/debug/build.rs", "generated")
        self.write(".env", "private contents")
        self.write("tests/fixtures/payload.json", "{}")
        self.write("unclassified.custom", "unrecognized authored text")
        (self.root / "external.rs").symlink_to("/dev/null")

        items = {item["path"]: item for item in inventory(self.root, config())}

        self.assertEqual(items["src/tracked.rs"]["source"], "tracked")
        self.assertEqual(items["src/working.rs"]["source"], "working")
        self.assertEqual(items["ignored/local.rs"]["disposition"], "analyzed")
        self.assertEqual(items["target/"]["disposition"], "generated")
        self.assertEqual(items[".env"]["disposition"], "private")
        self.assertIsNone(items[".env"]["sha256"])
        self.assertEqual(items["tests/fixtures/payload.json"]["corpus"], "test")
        self.assertEqual(items["tests/fixtures/payload.json"]["disposition"], "data")
        self.assertEqual(items["external.rs"]["disposition"], "symlink")
        self.assertEqual(items["unclassified.custom"]["disposition"], "unsupported")

    def test_classification_inherits_owner_but_keeps_utilities_and_test_relations_separate(self) -> None:
        self.work_file("src/clock.rs")
        candidate = config()
        units = [
            {"id": "work", "path": "src/clock.rs", "symbol": "execute", "kind": "function", "corpus": "production"},
            {"id": "parse", "path": "src/clock.rs", "symbol": "parse_time", "kind": "function", "corpus": "production"},
            {"id": "test", "path": "src/clock.rs", "symbol": "tests::verifies_work", "kind": "function", "corpus": "test"},
        ]

        self.assertEqual(classify(self.root, candidate, inventory(self.root, candidate), units), [])
        self.assertEqual(units[0]["features"], ["work"])
        self.assertEqual(units[0]["provenance"]["origin"], "inherited")
        self.assertEqual(units[1]["features"], [])
        self.assertEqual(units[1]["capabilities"], ["time.parse"])
        self.assertEqual(units[1]["systems"], ["nexus-core"])
        self.assertEqual(units[1]["provenance"]["origin"], "inferred")
        self.assertEqual(units[2]["features"], [])
        self.assertEqual(units[2]["tests_features"], ["work"])

    def test_classification_exposes_stale_bindings_unowned_files_and_invalid_operations(self) -> None:
        self.write("src/clock.rs", "fn unowned() {}\n")
        candidate = config()
        candidate["annotations"]["bindings"].append(
            {
                "id": "invalid",
                "path": "src/clock.rs",
                "labels": {"capabilities": {"add": ["time.parse"], "remove": ["time.parse"]}},
            }
        )
        units = [{"id": "unowned", "path": "src/clock.rs", "symbol": "unowned", "kind": "function", "corpus": "production"}]

        issues = classify(self.root, candidate, inventory(self.root, candidate), units)

        self.assertEqual(units[0]["classification"], "unknown")
        self.assertTrue(all(issue["stage"] == "classification" for issue in issues))
        self.assertTrue(any("time-parse" in issue["reason"] and "matches no" in issue["reason"] for issue in issues))
        self.assertTrue(any("invalid" in issue["reason"] and "both" in issue["reason"] for issue in issues))
        self.assertTrue(any("unowned" in issue["reason"] for issue in issues))

    def test_multiline_xml_comment_resolves_existing_feature_map_tags(self) -> None:
        self.write("pom.xml", "<!-- @feature work\n  @spec docs/features/work.md -->\n<project />")
        candidate = config()
        candidate["annotations"]["bindings"] = []
        units = [{"id": "project", "path": "pom.xml", "symbol": "project", "kind": "element", "corpus": "configuration"}]

        self.assertEqual(classify(self.root, candidate, inventory(self.root, candidate), units), [])
        self.assertEqual(units[0]["features"], ["work"])

    def test_unknown_disposition_cannot_silently_exclude_source(self) -> None:
        self.work_file("src/clock.rs")
        candidate = config()
        candidate["inventory"]["dispositions"].append(
            {"id": "bad-policy", "path": "src/clock.rs", "disposition": "invetory", "reason": "Typo in policy"}
        )

        with self.assertRaisesRegex(ValueError, "bad-policy"):
            inventory(self.root, candidate)

    def test_classification_rejects_source_changed_since_inventory(self) -> None:
        self.work_file("src/clock.rs")
        candidate = config()
        candidate["annotations"]["bindings"] = []
        known_files = inventory(self.root, candidate)
        self.write("src/clock.rs", "fn revised() {}\n")
        units = [{"id": "work", "path": "src/clock.rs", "symbol": "work", "kind": "function", "corpus": "production"}]

        issues = classify(self.root, candidate, known_files, units)

        self.assertTrue(any("changed since inventory" in issue["reason"] for issue in issues))

    def test_classification_indexes_package_membership_independently_of_feature_and_system(self) -> None:
        self.work_file("web/clock.rs")
        candidate = config()
        candidate["annotations"]["bindings"] = []
        candidate["scopes"] = {"default_package": "nexus", "packages": [{"prefix": "web/", "package": "nexus-web"}]}
        units = [{"id": "work", "path": "web/clock.rs", "symbol": "clock", "kind": "function", "corpus": "production"}]

        self.assertEqual(classify(self.root, candidate, inventory(self.root, candidate), units), [])
        self.assertEqual(units[0]["package"], "nexus-web")
        self.assertEqual(units[0]["features"], ["work"])
        self.assertEqual(units[0]["systems"], [])
