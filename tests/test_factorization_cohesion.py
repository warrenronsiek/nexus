# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Check class cohesion against actual receiver syntax and relationships."""

from dataclasses import dataclass
import unittest

from tree_sitter import Node
from tree_sitter_language_pack import get_parser

from scripts.factorization.extract import Document
from scripts.factorization.extract_cohesion import instance_cohesion
from scripts.factorization.metrics import analyze
from tests.test_factorization_metrics import index, metrics, unit


@dataclass(frozen=True)
class Owner:
    id: str
    kind: str
    node: Node


class CohesionExtractionTests(unittest.TestCase):
    def test_rust_measures_receiver_fields_but_omits_methods_and_static_functions(self) -> None:
        content = b"""impl A {
            fn read(&self) { self.alpha; self.beta.len(); self.helper(); }
            fn typed(self: &Self) { (*self).alpha; }
            fn tuple(&self) { self.0; (&self).beta; }
            fn opaque(&self) { println!(\"{}\", self.alpha); }
            fn static_fn(other: &Self) { other.alpha; }
        }"""
        document = Document("src/a.rs", "rust", "production", content)
        node = get_parser("rust").parse(content).root_node.named_children[0]
        owner = Owner("A", "implementation", node)
        methods = node.child_by_field_name("body").named_children
        self.assertEqual([instance_cohesion(document, method, "function", owner) for method in methods], [
            ("A", ["alpha", "beta"]), ("A", ["alpha"]), ("A", ["0", "beta"]), ("A", None), (None, None),
        ])

    def test_python_first_parameter_is_the_receiver_for_instance_methods(self) -> None:
        content = b"""class A:
    def update(me, value):
        me.value = value
        return me.sibling() + me.group.total

    @staticmethod
    def read(me):
        return me.group
"""
        document = Document("src/a.py", "python", "production", content)
        node = get_parser("python").parse(content).root_node.named_children[0]
        owner = Owner("A", "type", node)
        method, decorated = node.child_by_field_name("body").named_children
        static = decorated.child_by_field_name("definition")
        self.assertEqual(instance_cohesion(document, method, "function", owner), ("A", ["group", "value"]))
        self.assertEqual(instance_cohesion(document, static, "function", owner), (None, None))


class CohesionMetricTests(unittest.TestCase):
    def test_lcom_whole_groups_respect_the_selected_corpus(self) -> None:
        source = index([
            unit("a", "first", cohesion_type="A", instance_fields=["a"]),
            unit("b", "other", cohesion_type="A", instance_fields=["a"]),
            unit("c", "other", cohesion_type="A", instance_fields=["c"], corpus="test"),
        ])
        production = metrics(analyze(source, "feature:first", corpus="production"))["cohesion.lcom_ck"]
        self.assertEqual(production["value"], 0)
        self.assertEqual(production["components"]["measured_pairs"], 1)
        self.assertEqual({item["unit_id"] for item in production["evidence"]}, {"a", "b"})
        unrestricted = metrics(analyze(source, "feature:first"))["cohesion.lcom_ck"]
        self.assertEqual(unrestricted["value"], 1)

    def test_lcom_coverage_counts_only_selected_receiver_methods_with_known_fields(self) -> None:
        source = index([
            unit("a", "first", cohesion_type="A", instance_fields=["a"]),
            unit("b", "first", cohesion_type="A", instance_fields=None),
            unit("c", "first", kind="type"),
            unit("d", "other", cohesion_type="A", instance_fields=[]),
        ])
        report = metrics(analyze(source, "feature:first"))
        for name in ("cohesion.lcom_ck", "cohesion.method_pairs"):
            self.assertEqual(report[name]["coverage"]["scope_units"], 3)
            self.assertEqual(report[name]["coverage"]["eligible_units"], 2)
            self.assertEqual(report[name]["coverage"]["measured_units"], 1)
            self.assertEqual(report[name]["components"]["measured_pairs"], 1)

    def test_lcom_counts_known_disjoint_and_shared_pairs_but_keeps_other_methods_partial(self) -> None:
        source = index([
            unit("a", "first", cohesion_type="A", instance_fields=["a"]),
            unit("b", "other", cohesion_type="A", instance_fields=["a", "b"]),
            unit("c", "other", cohesion_type="A", instance_fields=["c"]),
            unit("d", "other", cohesion_type="A", instance_fields=None),
            unit("e", "other", cohesion_type="B", instance_fields=["e"]),
            unit("f", "other", cohesion_type="B", instance_fields=["e"]),
        ])
        report = metrics(analyze(source, "feature:first"))
        lcom = report["cohesion.lcom_ck"]
        self.assertEqual(lcom["value"], 1)
        self.assertEqual(lcom["status"], "partial")
        self.assertEqual(lcom["components"]["types"]["A"]["disjoint_pairs"], 2)
        self.assertEqual(lcom["components"]["types"]["A"]["shared_pairs"], 1)
        self.assertEqual(lcom["components"]["types"]["A"]["possible_pairs"], 6)
        self.assertEqual({item["unit_id"] for item in lcom["evidence"]}, {"a", "b", "c", "d"})


if __name__ == "__main__":
    unittest.main()
