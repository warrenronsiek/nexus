# Validation and acceptance

## Contents

1. Mathematical conformance
2. Annotation and extraction fixtures
3. Command and failure-path checks
4. Actual repository acceptance
5. Final evidence

## 1. Mathematical conformance

Run the bundled oracle before copying or porting it:

```text
python3 -m unittest discover -s scripts -p test_metric_kernel.py
python3 scripts/metric_kernel.py --check-vectors assets/metric-vectors.json
```

Use the actual CLI supported by the bundled script if its usage changes. The script covers mathematical kernels; it is not evidence that a language adapter, complete analysis package, or all catalogue metrics work. Implement and test the remaining functions in the target repository.

Use hand-calculated fixtures and invariants that detect errors, rather than tests that reproduce the implementation line for line. At minimum verify:

| Property | Fixture or expected behavior |
| --- | --- |
| Physical identity | One helper reached from two features is counted once in their union. Two identical definitions at different locations remain two clone occurrences. |
| Clone conservation | Three disjoint equal-size occurrences of size 12 produce excess mass 24; each occurrence receives 8. Pairwise addition is not used as the repository total. |
| Feature attribution | A unit's allocated contributions across features/accounting buckets sum to its original contribution. Inclusive views can overlap. |
| Mixing semantics | Equal mass in two disjoint nonempty tag sets gives 0.5 for the ordered/self-pair expectation. Identical profiles give zero. Splitting one member into equal-tag pieces of conserved mass leaves this metric unchanged. |
| Unknown tags | Unknown membership does not become perfect or maximally poor cohesion; observed estimates carry their actual coverage. Capability-only utilities remain classified without fabricated feature membership. |
| Structural disconnectedness | A connected chain and connected clique both give zero. Two equal groups of two among four equal units give 4/6. An isolated singleton follows the documented not-applicable convention. |
| Scattering | A feature entirely in one container has effective count 1; equal mass across four containers gives 4. Unrelated empty containers do not change it. |
| Dependency kinds | Incoming consumers, outgoing dependencies, scope-cut edges, and state accesses remain distinct. Repeated calls deduplicate only under the configured edge rule. |
| Cross-feature cycles | A cycle spanning two feature scopes remains visible when global SCC contributions are attributed to either slice. Function recursion and module cycles use separate policies. |
| Empty values | A measured empty union can be zero; an unsupported parser, unknown classification, or undefined ratio cannot silently become zero. No NaN/Infinity is serialized as a score. |
| Compression | Shared source is removed by identity; two separate equal bodies remain. Annotation strings do not create artificial similarity. Ordering is deterministic. Codec overhead can yield negative raw gain; reporting/ranking clipping is explicit. |
| Aggregation | Pool ratio numerators/denominators; union distinct targets; recompute entropy; allocate clone/cycle costs once. An average of file percentages is not the repository percentage. |
| Comparable profiles | Changing an unrelated repository extreme does not alter a fixed-scale score for unchanged input. Config/profile changes are visible rather than disguised as improvement. |

Test domain failures: negative/nonfinite masses, duplicate IDs, invalid allocation weights, missing resources, invalid graph endpoints, overlapping clone/source regions, zero denominators, invalid ranking expressions, and unsupported parameter combinations. Reject an expression attempting name access, code execution, imports, or arbitrary calls.

Do not require an invariant that a metric does not actually have. Jaccard expectation has the stated mass-splitting property; source size, dependency count, or a distinct-pair component metric may legitimately change after a real refactor. Describe these differences accurately.

## 2. Annotation and extraction fixtures

Build small representative fixtures for every implemented language/adapter, using constructs present in the actual repository. Prefer existing test infrastructure. Cover at least:

- A module/type with inherited defaults and a member that replaces them.
- Explicit addition, removal, and clearing where supported; reject mixed `clear` operations and false/nonboolean clear directives; test unresolved taxonomy IDs and ambiguous selectors.
- Multiple features on one unit, a capability-only shared parser, a test targeting a feature, and an unknown declaration.
- Nested functions/closures/types and source ownership without double-counted child bodies.
- Overloads, namespaced symbols, aliases, imports, macros/generated code, or dynamic calls where applicable.
- A resolved call, an external call, and an unresolved/possible dispatch recorded with the appropriate status.
- A static database read and write where present; distinguish two logical resources using one connection/client object.
- A feature spanning physical containers and a physical container mixing features.

Test relevant source maintenance: add a file, rename a symbol/file, remove a declaration, change a default annotation, and alter a shared callee. Verify inventory, mappings, impacted scopes, and caches respond correctly. Include untracked eligible code in working-tree tests. Confirm generated output is excluded by its actual rule and a first-party lookalike is not silently discarded.

Never use a hand-authored IR as the only extractor test. At least one fixture per supported language must start from real source and end with asserted identities, labels, edges, and metrics. Hand-authored IR remains useful for isolated mathematical fixtures.

## 3. Command and failure-path checks

Run the documented command surface end to end. Check JSON against its schema and parse it with an independent consumer. Resolve at least one `explain` record back to actual source and the formula/parameters that generated it.

Run twice without changes. Compare canonical outputs excluding declared run metadata such as timestamps and duration. Test an invalid tag, missing adapter/tool, malformed config, stale snapshot, and required-coverage failure. Confirm each appears as the correct failure/partial state and cannot produce an apparently clean report.

Test at least one configured ranking, one pair comparison, one allocated feature total, one scope dependency footprint, and one compatible snapshot diff. Verify nonexistent scopes fail helpfully. Verify a changed profile/metric version is reported as a contract change. Ensure ordinary check commands cannot silently update baselines.

For CI gates, exercise one known existing finding, a new finding, and a resolved finding using fixtures. Ensure stable fingerprints survive a harmless line shift but do not hide a substantively new violation. Native-tool failures and subprocess timeouts must preserve a visible failure, not an empty successful result.

## 4. Actual repository acceptance

Run full inventory, extraction, classification checks, analysis, and configured lints over the actual target. Record coverage for each language/root; aggregate totals must not conceal an unsupported language. Compare discovered file counts to extraction output and dispositions. Resolve unexpected gaps, broad exclusions, or anomalously perfect feature mixing.

Inspect representative annotations and top results against code, including a shared utility, mixed container, cross-boundary dependency, and clone pair if present. Correct evident classification/extraction errors rather than explaining away a misleading ranking. Keep unsupported findings separate from policy decisions.

Run the ordinary targeted build/tests needed to show that annotation and tooling edits did not change behavior. Record existing failures from the initial baseline separately. Do not require unrelated suites indefinitely once the concrete change risk has been verified.

Demonstrate that another agent/developer can run the commands from a clean checkout with documented dependencies. Do not depend on a global skill path, undocumented environment variable, absolute author-specific path, network LLM call, cached artifact, or uncommitted fixture. Prefer locked dependency versions or an explicit reproducible supported range.

Evaluate implementation completeness separately from metric evidence completeness. A fully implemented adapter may expose unresolved dynamic dispatch or SQL after scanning every source unit. Preserve partial status for the affected metrics without calling the implemented tool unfinished. Missing adapters, unimplemented metrics, skipped eligible source, and unresolved required classification remain rollout gaps; required full-evidence gates still fail where their evidence is partial.

The rollout is complete only when:

1. Every eligible file has an inventory disposition and every supported relevant unit has a resolvable annotation.
2. Classification coverage meets the documented complete-rollout requirement; justified unresolved cases are enumerated and make the rollout partial.
3. All applicable core catalogue measurements have working implementations; unsupported required inputs are explicitly partial/unavailable rather than stub results.
4. Scopes, aggregation, rankings, reports, lints, and explanation commands run on actual source.
5. Numerical/extraction/failure fixtures pass, and existing correctness checks show no introduced failures.
6. The initial report includes meaningful numerical results, evidence, coverage, exclusions, and reproducibility metadata.
7. Applicable AGENTS.md instructions and the normal CI/local commands are updated with no template substitutions left.

A partial rollout can be useful and must be preserved, but do not report it as a completed installation over the entire repository. Name the exact blocker, affected source and metric scope, implemented working parts, and next concrete step. Distinguish it from a complete installation with documented partial metric evidence. An empty output or a list of future tasks is not an analyzer.

## 5. Final evidence

Summarize the implemented mechanisms, exact commands, chosen contracts/profiles, coverage, representative initial findings, and verification. Report the actual output produced rather than an illustrative ranking. Explain any remaining dependency on native toolchain installation and any pre-existing test failures.

When the user later asks to optimize, preserve the analysis contract, apply authorized code changes, rerun relevant correctness checks and metrics, and report the component deltas. Treat revised labels, exclusions, profile settings, or graph semantics as explicit contract changes rather than free score reductions.
