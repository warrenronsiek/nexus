---
name: factorization
description: Implement and maintain repository-wide factorization analysis in an existing codebase, across programming languages and paradigms. Use when asked to implement the factorization skill, annotate features and capabilities, build static complexity or structural cost metrics, rank factoring opportunities, or install the associated analysis scripts, annotation lints, quality checks, baselines, CI integration, and AGENTS.md instructions. Produces working repository tooling and complete coverage accounting, not merely an architectural review or a proposed scoring formula.
---

# Factorization

Upgrade the supplied repository into a self-contained, annotated, reproducible static-analysis system. Make its feature, file, module, system, and repository views calculable. Implement the mechanisms, run them over the entire eligible codebase, and leave instructions that another agent can execute without this skill being installed.

Treat **factorization** as a family of observable structural measurements. Preserve raw components and let named, versioned ranking profiles express preferences. Do not invent a universally correct weighted complexity score. Interpret cost as structural analysis cost units unless the user explicitly supplies a monetary or runtime cost model.

Track three independent outcomes: implementation completeness, source/classification coverage, and each metric's evidence status. A complete installation may produce partial dependency/state results when implemented adapters scan all eligible source and explicitly record inherently unresolved dynamic references. Missing adapters, unfinished required metrics, silently skipped source, or unresolved required classifications make the rollout partial. An explicitly configured gate requiring complete evidence must still fail on partial results.

## Required reading and resources

Read these references before implementing their respective stages; do not improvise replacements for their contracts:

- [Annotations and intermediate representation](references/annotations-and-ir.md): classification semantics, inheritance, physical identity, scope membership, and coverage.
- [Language adaptation](references/language-adaptation.md): discovery, extraction, polyglot integration, database state, and unsupported constructs.
- [Metric catalogue](references/metrics.md): formulas, parameters, units, aggregation, edge cases, and rankings.
- [Integration and linting](references/integration-and-linting.md): command behavior, reports, baseline policy, CI, and ongoing maintenance.
- [Validation and acceptance](references/validation-and-acceptance.md): required invariants, representative fixtures, end-to-end checks, and completion evidence.

Use [the configuration checklist](assets/configuration-contract.json) to record repository-specific choices. Adapt [the AGENTS.md section](assets/AGENTS-section.md) to actual commands and paths. Use [the metric kernels](scripts/metric_kernel.py), [their tests](scripts/test_metric_kernel.py), and [portable numerical vectors](assets/metric-vectors.json) as reference implementations and conformance examples. The kernels do not extract a repository or implement the full catalogue; build the repository integration and every applicable catalogue measurement.

Keep this workflow and its references together when transferring the skill. A solitary SKILL.md without its referenced files is incomplete.

## Operating rules

1. On an implementation request, make the repository changes. Do not stop after a plan, sample annotations, a dashboard mockup, or an unused metric library. Use the existing stack and conventions where practical.
2. Read the repository's applicable instructions first. Preserve unrelated changes and working behavior. Annotation, tooling, documentation, and check integration are within the requested implementation; broad product refactoring is a separate task unless requested.
3. Use present source, schemas, build configuration, dependencies, and persisted annotations. Do not require hypothetical future maintenance tasks, change-history availability, interviews, or prose intent statements to compute a ranking.
4. Let the agent infer the initial taxonomy and membership from code, then persist and validate those decisions. Routine analysis and CI must execute deterministically without an LLM, network service, or paid API.
5. Make every eligible code unit resolvable to an annotation record, whether inline, inherited, or in a sidecar manifest. Separately count unknown classifications and unsupported extraction. A coverage label is not evidence of semantic correctness.
6. Keep product features, reusable capabilities, and architectural roles separate. Derive consumers from dependencies. A shared date parser does not implement all of its callers' features.
7. Count physical code once when assembling scopes. Keep distinct identical source occurrences distinct for clone analysis. Keep direct implementation, supporting tests, and dependency footprint as explicitly different views.
8. Give metric definitions, adapter semantics, exclusion rules, taxonomy, ranking parameters, and report formats stable versions and content hashes. Keep raw data and denominators visible.
9. Report missing or unsupported evidence as `unavailable` or `partial`, with a reason and coverage. Use numeric zero only for an actually measured zero. Do not make a checker pass by dropping input, widening exclusions, or regenerating a baseline.
10. Choose and record routine implementation details autonomously. Ask only for a genuinely blocking repository/access/product distinction that cannot be resolved from available evidence. Complete all unblocked work first.

## Stage 1 — Inventory the repository

Inspect manifests, source roots, package boundaries, services, build tools, schema migrations, tests, scripts, configuration, generated artifacts, and existing checks. Use the version-control index plus eligible working files; include newly added source. Account for submodules, generated bindings, symlinks, vendored code, and build outputs explicitly.

Produce a machine-readable inventory with one disposition for every discovered file: analyzed, supporting artifact, generated, vendored, excluded by a precise rule, or unsupported. Record why each exclusion applies. Do not exclude a difficult first-party directory merely because it lowers analysis coverage.

Establish the baseline behavior of existing tests/build/lints before edits, using focused checks sufficient to distinguish existing failures from regressions. Reuse installed parsers, compiler APIs, linters, clone detectors, and task runners after checking their actual capabilities and versions. Select a workable toolchain for each language and record a capability matrix.

Create a short implementation checklist in the repository's normal working documentation if the task will span sessions. Track completed stages, actual blockers, and commands already run. Resume from it without discarding existing results.

## Stage 2 — Resolve the measurement contract

Create a versioned configuration and concise measurement specification. Fill every item in `assets/configuration-contract.json`; it is a checklist, not an executable configuration to copy unchanged.

Fix the following before generating baselines:

- Eligible source roots and all exclusions, with discovered denominators.
- Unit kinds and source-span ownership; language-specific mass and decision definitions.
- Annotation storage, taxonomy, inheritance, hierarchy resolution, provenance, and unknown handling.
- File/package/system boundaries and direct versus dependency scope selectors.
- Dependency kinds, edge deduplication, resolution policy, graph level, and external boundary.
- Database/resource identities, access modes, and resource resolution evidence.
- Clone normalization, minimum size, family construction, and overlap allocation.
- Compression representation, framing, codec/version/settings, ordering, and pair limits.
- Metric catalogue versions, unavailable-value policy, aggregation, and allocation.
- Named ranking expressions, units, scales, tunable parameters, and eligibility rules.
- Quality/annotation gates, existing finding baseline policy, and report provenance.

Start with interpretable single-metric and lexicographic ranking profiles. Implement configurable weighted or ratio profiles when useful, but do not select arbitrary weights and describe them as objective truth. Every shipped profile must have a stated question, formula, direction, parameters, and deterministic tie-breaker. Keep absolute burden and density separate.

If the repository already has an analyzer, extend and reconcile it. Do not create competing taxonomies, unrelated wrappers, or duplicate CI jobs without a concrete need.

## Stage 3 — Build extraction and the neutral index

Implement language adapters that produce the documented intermediate representation. Prefer semantic compiler/parser tooling. Use syntax-only or token fallback only with explicit capability/status information; do not label import-text matches as resolved function calls.

Give every unit a unique source identity, location, kind, language, physical container membership, disjoint owned source mass, and resolved classification. Retain evidence for dependencies, logical state/resource accesses, clone regions, and extraction gaps. Distinguish real source from generated/expanded representations so macros or generated methods cannot multiply counted code.

Use whole-project graph construction before scope selection where needed, particularly for architectural cycles. Make source revision, working-tree fingerprint, configuration, taxonomy, adapter versions, and completeness part of index provenance. Invalidate stale caches after relevant changes.

Implement selectors for code units, files, physical modules/packages, features, capabilities, explicit systems/services, and the repository. Support direct implementation and parameterized dependency footprints. Select by set membership; do not concatenate copies of the same unit reached through multiple paths.

## Stage 4 — Annotate the complete eligible codebase

Derive a compact taxonomy from observable product entry points, behavior, existing modules, APIs, tests, schemas, and domain terms. Give each feature/capability a stable identifier and a short membership definition with concrete examples. Do not equate the existing directory tree with the semantic taxonomy or create one feature per method just to eliminate mixing.

Apply labels across every eligible root, including internal helpers, shared libraries, tests, scripts, and schema artifacts under the configured classification policy. Prefer existing behavior-neutral annotation conventions. Use precise symbol-based sidecars where inline annotations would be noisy or change runtime behavior. Inline and sidecar forms must resolve to the same neutral model.

Use parent defaults only when the inherited claim is defensible for the actual members; add explicit overrides where responsibilities differ. Keep declarations/defaults distinct from observed descendant unions. Persist inference provenance and supporting symbol/path evidence; do not fabricate numerical confidence scores.

Run deterministic annotation checks and inspect actual outliers. Require complete addressability, valid taxonomy references, no stale/ambiguous selectors, and explicit accounting for unknown membership. Resolve inferable unknowns by reading the code. A broad `misc`, `shared`, or repository-root default is not a substitute for classification.

Measure classification coverage independently of the annotation file: compare it to the complete extracted inventory by count and mass. Make all remaining unsupported or genuinely ambiguous units visible and actionable.

## Stage 5 — Implement all applicable measurements and rankings

Implement the core metric catalogue from `references/metrics.md`:

- Owned code volume, decision burden, and supported nesting/local complexity.
- Outgoing dependency burden, incoming consumers, boundary interaction, and architectural SCC cycles.
- Logical state/resource reads and writes, configured overlap, and structural disconnectedness.
- Feature/capability tag mixing in physical containers, mixing exposure, and feature scattering.
- Clone-family excess mass and conserved source attribution.
- Residual pairwise compression gain, normalized variants, NCD, and shared-source/dependency measurements.
- Inclusive and allocated multi-feature aggregation, burden/density views, and configurable rankings.

Implement a measurement as `not_applicable` only when its domain does not exist or its explicitly defined sample precondition fails; an unimplemented extractor is `unavailable`. Do not return stub zeros for unfinished work.

Make formulas executable and separately testable. Copy/port the bundled kernels into repository-owned code if useful, with no dependency on a user's personal skill directory. Implement remaining formulas and adapter glue. Keep results from different mass definitions/languages separated or explicitly calibrated; raw AST counts from unrelated grammars are not automatically interchangeable.

Use clone/pair indexes and incremental caches when the repository is large. Preserve an exact full-analysis mode. Disclose candidate pruning, pair sampling, caps, timeouts, and their denominators. Do not claim an exhaustive ranking when only shortlisted pairs were examined.

## Stage 6 — Expose useful commands and reports

Provide a coherent local CLI or equivalent task-runner targets with the behaviors in `references/integration-and-linting.md`. Adapt executable names to the repository. Implement at least:

| Operation | Required outcome |
| --- | --- |
| `inventory` / `extract` | Refresh file accounting and the source/relationship index. |
| `check` | Validate configuration, taxonomy, annotations, stale mappings, coverage, and graph/index integrity. |
| `analyze` | Produce versioned metric records for selected scopes and the full repository. |
| `rank` | Rank comparable scopes under a named configurable profile. |
| `compare` | Compare two explicit scopes/features, including residual similarity and existing sharing. |
| `diff` | Compare compatible snapshots; disclose source and contract changes. |
| `lint` | Run annotation/structural rules and selected native quality tools with stable finding IDs. |
| `explain` | Trace a metric or finding to formulas, parameters, input evidence, locations, and contributions. |

Supply deterministic JSON plus a readable Markdown/text report; emit SARIF or the repository's established diagnostic format when practical. Include raw components, ranking explanations, count/mass coverage, all important parameters, and analysis limitations. Do not output only a scalar or a heap of unrelated CSV files.

Document example commands for a feature, a file, a system, the entire repository, and a pair of features. Execute those examples using actual available scopes.

## Stage 7 — Integrate linting and future agent instructions

Reuse and configure the repository's native quality tools. Add annotation/schema integrity checks and explicit structural policies supported by extracted facts. Keep measured hotspots distinguishable from policy violations. A high-complexity ranking is not automatically a failing lint.

Make new metadata/configuration/index-integrity failures blocking when checks can execute. Baseline existing structural/native findings by stable fingerprints where necessary, and fail on new violations or explicitly configured regressions. Do not introduce an unrequested whole-repository formatting sweep to satisfy tooling.

Add efficient local and CI entry points using the existing automation conventions. Cover changed code plus affected relations for fast checks; also provide a full scan. Specify how CI obtains the comparison baseline and how analysis configuration changes are reviewed. Never allow analysis infrastructure failures to become a green quality result.

Update the applicable `AGENTS.md` files with actual paths, commands, tag rules, maintenance steps, report interpretation, and restrictions on silent baseline/configuration changes. Preserve existing instructions. Use `assets/AGENTS-section.md` as a content guide and remove all substitutions from the installed section.

## Stage 8 — Validate and finish

Follow `references/validation-and-acceptance.md`. Test mathematics, extraction on representative language constructs, source-mass accounting, annotation semantics, failure paths, feature overlap, and command composition. Run the analyzer across the actual repository and inspect a sample of top-ranked results against source.

Repeat the same analysis without edits and compare canonical outputs. Apply an isolated small source change to a fixture and verify that the relevant inventory, coverage, dependency, and ranking results change. Re-run the supported build/tests and distinguish pre-existing failures from changes introduced by this work.

Finish only after the mechanisms are usable from a clean checkout with documented local dependencies and no personal skill files. If required implementation or source/classification coverage remains incomplete, finish all accessible work, report the exact unsupported files/metrics, and label the rollout partial. Report inherent uncertainty in implemented static extraction separately on affected metrics; do not demand impossible whole-program certainty. Do not call a scaffold, empty index, skipped language, or TODO implementation complete.

Report to the user:

- What was installed in the repository and how to run it.
- The annotation scheme and scope/metric/ranking choices actually used.
- Coverage by language/root, exclusions, and unresolved gaps.
- Initial findings with numerical evidence and source locations.
- Validation performed, pre-existing failures, and remaining limitations.
- The agent-maintenance instructions added.

Preserve the user-selected objective and profile when subsequently optimizing code. Recompute under the same contract, show component deltas, and use ordinary correctness checks for any requested refactor. Do not lower a reported score by silently changing tags, units, scope boundaries, denominators, weights, or exclusions.
