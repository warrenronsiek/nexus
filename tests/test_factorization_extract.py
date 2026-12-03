# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Regression tests for physical source ownership and relationship evidence."""

from __future__ import annotations

import hashlib
import tempfile
import unittest
from pathlib import Path

from scripts.factorization.extract import extract


def make_source(root: Path, name: str, language: str, content: str) -> dict[str, object]:
    destination = root / name
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(content, encoding="utf-8")
    return {
        "path": name,
        "language": language,
        "corpus": "schema" if language == "sql" else "production",
        "disposition": "analyzed",
        "sha256": hashlib.sha256(content.encode()).hexdigest(),
    }


class ExtractionTests(unittest.TestCase):
    def test_nested_units_own_disjoint_tokens_and_qualified_calls_resolve(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            inventory = [
                make_source(root, "src/tools.rs", "rust", "pub fn twice(x: i32) -> i32 { x * 2 }\n"),
                make_source(
                    root,
                    "src/lib.rs",
                    "rust",
                    "mod tools;\n// comment\nfn outer() { fn inner() {} inner(); crate::tools::twice(2); }\n",
                ),
            ]
            report = extract(root, inventory)

        units = {unit["symbol"]: unit for unit in report["units"]}
        outer, inner, twice = units["outer"], units["outer::inner"], units["twice"]
        self.assertEqual(inner["parent"], outer["id"])
        self.assertEqual(outer["tokens"].count("fn"), 1)
        self.assertEqual(inner["tokens"].count("fn"), 1)
        self.assertNotIn("comment", outer["tokens"])
        self.assertEqual(sum(unit["mass"] for unit in report["units"]), 43)
        calls = {
            (edge["source"], edge["target"], edge["status"])
            for edge in report["edges"]
            if edge["kind"] == "calls"
        }
        self.assertIn((outer["id"], inner["id"], "resolved"), calls)
        self.assertIn((outer["id"], twice["id"], "resolved"), calls)
        self.assertEqual(report["issues"], [])

    def test_schema_and_diesel_share_resources_with_distinct_read_write_access(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            inventory = [
                make_source(root, "migrations/V1.sql", "sql", "CREATE TABLE items (id INTEGER PRIMARY KEY AUTOINCREMENT);"),
                make_source(root, "postgres_migrations/V1.sql", "sql", "CREATE TABLE items (id BIGSERIAL PRIMARY KEY);"),
                make_source(
                    root, "src/store.rs", "rust",
                    "fn save() { diesel::insert_into(items::table).values(1); }\n"
                    "fn count() { items::table.filter(items::id.eq(1)).count(); }\n",
                ),
            ]
            report = extract(root, inventory)

        self.assertEqual([item["id"] for item in report["resources"]], ["db.items"])
        self.assertEqual(len(report["resources"][0]["locations"]), 2)
        units = {unit["symbol"]: unit["id"] for unit in report["units"]}
        state = {(edge["source"], edge["target"], edge["kind"]) for edge in report["edges"] if edge["status"] == "resolved"}
        self.assertIn((units["save"], "db.items", "writes"), state)
        self.assertIn((units["count"], "db.items", "reads"), state)
        self.assertFalse([issue for issue in report["issues"] if issue["stage"] == "extraction"])

    def test_cargo_targets_and_lexical_imports_do_not_share_exports(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            make_source(root, "Cargo.toml", "toml", '[package]\nname = "my-project"\n')
            inventory = [
                make_source(root, "src/lib.rs", "rust", "pub fn shared() {}\npub mod helpers;\n"),
                make_source(root, "src/helpers.rs", "rust", "pub fn shared() {}\n"),
                make_source(
                    root, "tests/integration.rs", "rust",
                    "fn first() { use my_project::shared as task; task(); }\n"
                    "fn second() { use my_project::helpers::shared as task; task(); }\n"
                    "fn shared() {}\nfn own() { crate::shared(); }\n",
                ),
            ]
            report = extract(root, inventory)

        calls = {(edge["source"], edge["target"], edge["status"]) for edge in report["edges"] if edge["kind"] == "calls"}
        root_id = "tests/integration.rs#file/function:"
        self.assertIn((root_id + "first", "src/lib.rs#file/function:shared", "resolved"), calls)
        self.assertIn((root_id + "second", "src/helpers.rs#file/function:shared", "resolved"), calls)
        self.assertIn((root_id + "own", root_id + "shared", "resolved"), calls)

    def test_imported_aliases_resolve_in_ecmascript_and_python(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            inventory = [
                make_source(root, "web/helper.ts", "typescript", "export function work() {}\n"),
                make_source(root, "web/runner.ts", "typescript", "import {work as run} from './helper.js';\nrun();\n"),
                make_source(root, "scripts/helper.py", "python", "def work() -> None: pass\n"),
                make_source(root, "scripts/runner.py", "python", "from .helper import work as run\nrun()\n"),
            ]
            report = extract(root, inventory)

        calls = {(edge["path"], edge["target"], edge["status"]) for edge in report["edges"] if edge["kind"] == "calls"}
        self.assertIn(("web/runner.ts", "web/helper.ts#file/function:work", "resolved"), calls)
        self.assertIn(("scripts/runner.py", "scripts/helper.py#file/function:work", "resolved"), calls)

    def test_inline_rust_tests_keep_test_corpus_and_type_references(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            inventory = [make_source(
                root, "src/lib.rs", "rust",
                "struct Model;\nfn work(_: Model) {}\n#[cfg(test)] mod tests { #[test] fn check() {} }\n",
            )]
            report = extract(root, inventory)

        units = {unit["symbol"]: unit for unit in report["units"]}
        self.assertEqual(units["tests::check"]["corpus"], "test")
        self.assertEqual(units["work"]["corpus"], "production")
        edges = {(edge["source"], edge["target"], edge["kind"], edge["status"]) for edge in report["edges"]}
        self.assertIn((units["work"]["id"], units["Model"]["id"], "type_uses", "resolved"), edges)

    def test_layout_and_import_type_grammar_repairs_preserve_real_source_spans(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            inventory = [
                make_source(root, "web/Model.elm", "elm", "f x =\n    if x && (case x of\n        A -> True\n        B -> False) then\n        a\n    else b\n\nview : a -> a\nview x = x\n"),
                make_source(root, "web/charts.ts", "typescript", "export type Data = string;\n"),
                make_source(root, "web/index.d.ts", "typescript", 'export type Rows = import("./charts").Data[];\n'),
            ]
            report = extract(root, inventory)

        units = {unit["symbol"]: unit for unit in report["units"]}
        self.assertEqual(units["view"]["line"], 9)
        self.assertIn(")", units["f"]["tokens"])
        self.assertIn('"./charts"', units["Rows"]["tokens"])
        references = {(edge["source"], edge["target"], edge["kind"]) for edge in report["edges"]}
        self.assertIn((units["Rows"]["id"], units["Data"]["id"], "type_uses"), references)
        self.assertFalse([issue for issue in report["issues"] if issue["stage"] == "extraction"])


if __name__ == "__main__":
    unittest.main()
