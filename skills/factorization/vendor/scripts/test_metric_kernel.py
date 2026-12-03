"""Behavioral/invariant checks for the portable metric oracle, using stdlib unittest."""

from pathlib import Path
import math
import unittest

import metric_kernel as m


class MetricKernelTests(unittest.TestCase):
    def test_portable_vectors(self):
        path = Path(__file__).resolve().parent.parent / "assets" / "metric-vectors.json"
        self.assertGreaterEqual(m.check_vectors(path), 20)

    def test_tag_mixing_is_invariant_under_same_tag_mass_split(self):
        unsplit = [{"id":"a","mass":30,"tags":["f","g"]}, {"id":"b","mass":20,"tags":["g","h"]}]
        split = [{"id":"a1","mass":10,"tags":["f","g"]}, {"id":"a2","mass":20,"tags":["f","g"]}, unsplit[1]]
        self.assertAlmostEqual(m.tag_mixing(unsplit)["value"], m.tag_mixing(split)["value"])
        self.assertAlmostEqual(m.tag_mixing(unsplit)["value"], 0.32)

    def test_unknown_tag_data_is_never_perfect_full_coverage(self):
        result = m.tag_mixing([{"id":"a","mass":10,"tags":None}])
        self.assertIsNone(result["value"])
        self.assertEqual(result["unknown_mass"], 10)
        self.assertEqual(result["coverage_mass"], 0)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(result["reason"], "unknown_annotations")

    def test_singleton_tag_expectation_zero_distinct_pair_metric_unavailable(self):
        self.assertEqual(m.tag_mixing([{"id":"a","mass":10,"tags":["f"]}])["value"], 0)
        self.assertIsNone(m.component_disconnectedness({"a":10}, [])["value"])

    def test_zero_mass_distributions_are_not_applicable(self):
        self.assertIsNone(m.tag_mixing([{"id":"a","mass":0,"tags":["f"]}])["value"])
        self.assertIsNone(m.effective_scattering({"a":0})["value"])
        self.assertIsNone(m.component_disconnectedness({"a":0,"b":0}, [])["value"])

    def test_chain_and_clique_both_connected(self):
        masses = {"a":1,"b":2,"c":3,"d":4}
        chain = [("a","b","call"),("b","c","call"),("c","d","call")]
        clique = [(a,b,"call") for a in masses for b in masses if a != b]
        self.assertEqual(m.component_disconnectedness(masses, chain)["value"], 0)
        self.assertEqual(m.component_disconnectedness(masses, clique)["value"], 0)

    def test_weighted_components_match_counted_pair_mass(self):
        # Internal pair a,b has mass 2; crossing masses a,c and b,c sum to 9.
        result = m.component_disconnectedness({"a":1,"b":2,"c":3}, [("a","b","call")])
        self.assertAlmostEqual(result["value"], 9 / 11)

    def test_zero_mass_bridge_can_connect_positive_mass_nodes(self):
        result = m.component_disconnectedness({"a":3,"bridge":0,"b":5}, [("a","bridge","call"),("bridge","b","call")])
        self.assertEqual(result["value"], 0)

    def test_global_cycles_preserve_cross_feature_charge(self):
        result = m.cycle_source_charges(["feature-a","feature-b"], [("feature-a","feature-b","call"),("feature-b","feature-a","call")])
        self.assertEqual(result["value"], 2)
        self.assertEqual(result["source_charges"]["feature-a"], 1)
        self.assertEqual(m.cycle_source_charges(["feature-a"], [])["value"], 0)

    def test_cycle_graph_handles_deep_call_chain_without_recursion(self):
        nodes = [str(i) for i in range(1500)]
        edges = [(str(i),str(i+1),"call") for i in range(1499)]
        self.assertEqual(m.cycle_source_charges(nodes, edges)["value"], 0)

    def test_recursion_is_separate_and_duplicates_are_not_new_edges(self):
        edges = [("a","a","call"),("a","a","call")]
        self.assertEqual(m.cycle_source_charges(["a"], edges)["value"], 0)
        self.assertEqual(m.cycle_source_charges(["a"], edges, include_self_loops=True)["value"], 1)

    def test_dependency_boundary_and_total_have_different_aggregation(self):
        edges = [("a","b","call"),("b","a","call")]
        self.assertEqual(m.dependency_burden(edges)["value"], 2)
        self.assertEqual(m.boundary_dependencies(edges,["a","b"])["value"], 0)

    def test_shared_helper_is_one_definition_not_a_clone_per_caller(self):
        family = {"id":"helper","common_mass":50,"occurrences":[{"id":"only","source_id":"helper.py","start":0,"end":100}]}
        with self.assertRaises(ValueError):
            m.clone_excess([family])
        self.assertEqual(m.clone_excess([])["value"], 0)

    def test_three_clones_charge_two_bodies_not_three_pairs(self):
        family = {"id":"g","common_mass":12,"occurrences":[{"id":str(i),"source_id":f"file-{i}","start":0,"end":20} for i in range(3)]}
        result = m.clone_excess([family])
        self.assertEqual(result["value"], 24)
        self.assertAlmostEqual(sum(result["occurrence_charges"].values()), 24)

    def test_overlapping_clone_families_are_rejected(self):
        families = [{"id":"g1","common_mass":4,"occurrences":[{"id":"one","source_id":"file","start":0,"end":10},{"id":"one-copy","source_id":"other-one","start":0,"end":10}]}, {"id":"g2","common_mass":4,"occurrences":[{"id":"two","source_id":"file","start":5,"end":15},{"id":"two-copy","source_id":"other-two","start":0,"end":10}]}]
        with self.assertRaises(ValueError):
            m.clone_excess(families)

    def test_adjacent_clone_spans_are_not_overlaps(self):
        family = {"id":"g","common_mass":5,"occurrences":[{"id":"one","source_id":"file","start":0,"end":10},{"id":"two","source_id":"file","start":10,"end":20}]}
        self.assertEqual(m.clone_excess([family])["value"], 5)

    def test_allocated_features_conserve_mass_and_inclusive_overlap(self):
        units = [{"id":"a","mass":12,"features":["f","g","h"]},{"id":"b","mass":4,"features":[]},{"id":"c","mass":2,"features":None}]
        result = m.feature_allocation(units)
        self.assertEqual(sum(result["allocated"].values()), 18)
        self.assertEqual(result["allocated"]["f"], 4)
        self.assertGreater(sum(result["inclusive"].values()), 18)
        self.assertEqual(result["allocated"]["__unknown__"], 2)

    def test_explicit_feature_allocation_weights(self):
        result = m.feature_allocation([{"id":"a","mass":10,"features":["f","g"],"feature_weights":{"f":0.8,"g":0.2}}])
        self.assertEqual(result["allocated"], {"f":8,"g":2})
        with self.assertRaises(ValueError):
            m.feature_allocation([{"id":"a","mass":10,"features":["f","g"],"feature_weights":{"f":0.8,"g":0.3}}])

    def test_shared_identity_removed_but_equal_copy_preserved(self):
        body = "parse date year month day " * 100
        shared = m.residual_compression({"helper":body},{"helper":body})
        self.assertIsNone(shared["value"])
        clones = m.residual_compression({"copy-a":body},{"copy-b":body})
        self.assertEqual(clones["shared_units"], 0)
        self.assertGreater(clones["value"], 0)

    def test_shared_identity_requires_consistent_canonical_contents(self):
        with self.assertRaises(ValueError):
            m.residual_compression({"helper":"a"},{"helper":"b"})

    def test_compression_order_is_deterministic_and_pair_symmetric(self):
        a = {"z":"last text", "a":"first text"}
        b = {"other":"first text last text"}
        original = m.residual_compression(a,b)
        reordered = m.residual_compression(dict(reversed(list(a.items()))),b)
        reversed_pair = m.residual_compression(b,a)
        self.assertEqual(original, reordered)
        self.assertEqual(original["value"], reversed_pair["value"])
        self.assertEqual(original["ncd"], reversed_pair["ncd"])

    def test_source_id_strings_do_not_enter_compressed_payload(self):
        one = m.residual_compression({"path-a-feature-foo":"body"},{"path-b-feature-foo":"body"})
        two = m.residual_compression({"different":"body"},{"unrelated":"body"})
        self.assertEqual(one["value"], two["value"])
        self.assertEqual(one["ncd"], two["ncd"])

    def test_empty_payloads_cannot_generate_compression_opportunities(self):
        result = m.residual_compression({"a":""},{"b":""})
        self.assertEqual(result["status"], "not_applicable")
        self.assertEqual(result["reason"], "empty_payload")
        self.assertEqual(result["left_payload_bytes"], 0)
        self.assertIsNone(result["value"])
        nonempty = m.residual_compression({"a":"body"},{"b":"body"})
        with_empty = m.residual_compression({"a":"body","empty":""},{"b":"body"})
        self.assertEqual(nonempty["value"], with_empty["value"])

    def test_read_write_distinction_and_unknown_accesses(self):
        result = m.state_resource_counts([{"source":"a","resource":"orders","mode":"read"},{"source":"a","resource":"orders","mode":"read"},{"source":"b","resource":"orders","mode":"write"},{"source":"c","resource":"audit","mode":"unknown"}])
        self.assertEqual(result["value"], {"read":1,"write":1})
        self.assertEqual(result["status"], "partial")

    def test_unknown_container_mixing_does_not_become_zero_exposure(self):
        result = m.mixing_exposure([{"id":"a","mass":10,"container":"missing"}], {})
        self.assertIsNone(result["value"])
        self.assertEqual(result["status"], "unavailable")

    def test_exposure_rejects_ineligible_profiles_and_preserves_partial_status(self):
        for fields in ({"tags":[]}, {"tags":None}, {"eligible":False}):
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                m.mixing_exposure([{"id":"a","mass":10,"container":"c",**fields}], {"c":0.5})
        result = m.mixing_exposure(
            [{"id":"a","mass":10,"container":"c","tags":["f"]}],
            {"c":{"value":0.5,"status":"partial"}},
        )
        self.assertEqual(result["value"], 5)
        self.assertEqual(result["status"], "partial")

    def test_extreme_finite_scattering_does_not_take_log_of_underflowed_zero(self):
        self.assertEqual(m.effective_scattering({"a":1e-308,"b":1e308})["value"], 1)

    def test_integer_counts_remain_exact_and_vector_checks_do_not_round_them(self):
        self.assertEqual(m.volume([2**53, 1])["value"], 2**53 + 1)
        self.assertEqual(m.branch_burden([2**53 + 1, 2])["value"], 2**53 + 1)
        with self.assertRaises(AssertionError):
            m._check_subset(10**12 + 1, 10**12)

    def test_empty_additive_domains_are_ok_and_non_ok_results_have_reasons(self):
        for result in (m.volume([]), m.branch_burden([]),
                       m.boundary_dependencies([], []), m.cycle_source_charges([], [])):
            self.assertEqual(result["status"], "ok")
            self.assertEqual(result["value"], 0)
        for result in (m.density(0, 0), m.tag_mixing([]),
                       m.effective_scattering({}), m.component_disconnectedness({}, [])):
            self.assertIn(result["status"], {"not_applicable", "unavailable", "partial"})
            self.assertTrue(result["reason"])

    def test_density_pooled_mass_not_mean_of_means(self):
        pooled = m.density(10+0,10+90)["value"]
        unweighted_mean = (m.density(10,10)["value"]+m.density(0,90)["value"])/2
        self.assertAlmostEqual(pooled,0.1)
        self.assertNotEqual(pooled,unweighted_mean)

    def test_rank_regularizer_and_negative_gain(self):
        self.assertEqual(m.gain_connectivity_rank(-2,0,epsilon=1,connectivity_weight=2)["value"],0)
        self.assertEqual(m.gain_connectivity_rank(10,0,epsilon=2,connectivity_weight=2)["value"],5)
        with self.assertRaises(ValueError):
            m.gain_connectivity_rank(10,0,epsilon=0,connectivity_weight=2)

    def test_invalid_numbers_and_duplicate_source_ids_are_rejected(self):
        for value in (None,True,-1,float("nan"),float("inf")):
            with self.subTest(value=value), self.assertRaises(ValueError):
                m.volume([value])
        with self.assertRaises(ValueError):
            m.tag_mixing([{"id":"a","mass":1,"tags":["f"]},{"id":"a","mass":1,"tags":["f"]}])
        with self.assertRaises(ValueError):
            m.component_disconnectedness({"a":1}, [("a","missing","call")])


if __name__ == "__main__":
    unittest.main()
