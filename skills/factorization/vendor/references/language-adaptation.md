# Language and repository adaptation

Use this reference to choose extraction and annotation mechanisms for the actual repository. Implement adapters around one neutral analysis contract. Do not require the repository to adopt object orientation or move persistent state into objects.

## Contents

- [1. Establish the repository profile](#1-establish-the-repository-profile)
- [2. Select extraction mechanisms](#2-select-extraction-mechanisms)
- [3. Adapt code units and state](#3-adapt-code-units-and-state)
- [4. Implement adapters](#4-implement-adapters)
- [5. Annotate the complete inventory](#5-annotate-the-complete-inventory)
- [6. Validate and maintain coverage](#6-validate-and-maintain-coverage)

## 1. Establish the repository profile

Read repository instructions and existing build, test, lint, and formatting configuration before changing code. Inspect version-control status and preserve unrelated work. Inventory languages, source roots, package boundaries, workspaces, build targets, runtime entrypoints, database technologies, code generators, embedded languages, and existing architecture metadata. Record the evidence in a compact repository profile that the scripts can consume.

Select the analyzer's implementation language from the existing development environment when practical. A polyglot repository may use one orchestration process with several compiler-backed extractors. Keep the resulting commands usable without the skill installation: copy or implement required scripts in the target repository, declare dependencies, pin versions through its usual mechanism, and document setup. Do not make ongoing checks call the author's private skill path or require an LLM subscription.

Identify existing quality tooling and reuse it. Wrap relevant formatters, compiler/type checks, native lints, tests, and dependency checks with a documented common command surface. Preserve their rule meanings and severities in reports; do not translate every tool's findings into an invented universal quality score. Keep optional security/license checks separate unless already part of repository policy or requested.

## 2. Select extraction mechanisms

Prefer the strongest available mechanism for each fact, rather than one parser for everything:

| Mechanism | Suitable facts | Limit that must remain visible |
| --- | --- | --- |
| Compiler/semantic frontend | Symbols, types, references, control facts, resolved call targets | Build configuration, conditional compilation, and dependency availability |
| Existing analyzer or language-server export | Symbols and references supported by its API | Workspace coverage, virtual dispatch, and completeness of the export |
| Syntax parser or tree-sitter grammar | Declarations, syntax, token ownership, lexical control patterns | Syntax alone does not resolve arbitrary calls or types |
| Structured config/schema parser | Declarative resources and explicit references | Dynamic interpolation and runtime-generated resources |
| Language-aware lexer | Normalized tokens, size, textual clone candidates | No reliable semantic dependency resolution |
| Text/regular-expression fallback | Inventory hints and explicitly named narrow patterns | Approximate evidence only; unsupported semantic metrics stay unavailable |

Record adapter capabilities per language and corpus class. Resolve sources under their real compiler flags, module paths, feature flags, preprocessor settings, and generated-input prerequisites. If multiple build variants matter, index them as named variants and deduplicate physical source mass for the physical-source view. Do not collapse variant-dependent edges into a supposedly exact single execution graph.

Choose explicit defaults for dynamic dispatch: resolved targets only, conservative possible targets, or separate reports. Keep confidence classes as data. Reflection, dependency injection, metaprogramming, `eval`, dynamic SQL, and runtime route registration can leave gaps; expose those gaps and use existing static manifests where available. Do not run application entrypoints or production migrations merely to collect facts for static analysis.

## 3. Adapt code units and state

| Repository pattern | Recommended adaptation |
| --- | --- |
| Object-oriented code | Index classes and methods; assign owned source mass without nesting duplication; extract field/state access if useful; treat CK metrics as separately named optional metrics |
| Functional code | Index functions, modules, bindings, and closures; derive data/type/call relations; annotate reusable capabilities and effects without requiring mutable fields |
| Procedural code | Index procedures and top-level executable regions; treat global state as named resources |
| Rust or similar ownership-oriented code | Resolve modules, traits/interfaces, implementations, associated items, macros, and feature configurations using available tooling; distinguish possible dispatch from exact targets |
| JavaScript/Python or dynamic code | Use syntax and available type/reference analysis; retain unresolved imports/calls and runtime registration evidence; use comments or sidecars if decorators would execute |
| SQL/ORM-backed services | Index schema objects, queries, migrations, and mapped entities; extract table/column reads and writes; preserve query resolution and transaction evidence |
| Templates, UI markup, and configuration | Parse declarative units and embedded code; define one source-ownership policy across adapters; retain route/resource references |
| Build/IaC scripts | Include first-party behavioral logic in a tooling/configuration view; use native resource parsers and lint tools where available |

Adapt terminology to the language while preserving metric definitions. A module may be the natural cohesion container where a class is absent. Select and record each metric's container/graph level; never compare a package-level cycle count against function-level recursion under one name.

For database state, extract references from source schema, migrations, ORM mappings, query builders, and static query strings. Choose table, column, entity, or logical aggregate granularity explicitly. Resolve aliases to stable resource identities. Distinguish read/read overlap, write/read interaction, and shared writes. Access through the same connection pool is an infrastructure dependency, not evidence of common domain state.

Preserve unresolved dynamic queries as evidence with unavailable or partial state metrics. Do not collect live production records to infer resource ownership. A foreign key supplies a schema relation; it does not prove every method touching one table touches another. Keep schema dependency propagation an explicit optional scope policy.

For generated code, measure authoritative generator inputs in the first-party view where feasible and keep output size separately if operationally useful. Record generation provenance. Do not annotate disposable generated output when the next build will erase it, and do not exclude hand-maintained generated-looking code without evidence.

## 4. Implement adapters

Give each adapter a deterministic interface that accepts explicit paths, configuration, and source/build variant, and emits the shared records. Support full analysis first. Add caching only with invalidation keys covering source contents, compiler settings, dependencies, adapter version, annotation/taxonomy versions, and metric-relevant configuration.

Emit diagnostics for parse failure, unresolved identity, ambiguous manifest bindings, unavailable dependencies, and incomplete graph resolution. Fail required checks when their required inputs are unavailable; retain other measurable outputs. Distinguish a legitimate empty graph from a graph extractor that never ran.

Canonicalize paths, ordering, numeric formatting, and edge deduplication. Keep human timestamps outside reproducibility hashes. Store source evidence locations for metrics and findings so future agents can inspect the measured code. Resolve renamed symbols through explicit migration maps or current source binding, not fuzzy content identity used as fact.

For clones and compression, produce deterministic normalized source streams from disjoint physical units. Strip comments and factorization annotations according to the selected representation. Preserve binding distinctions when identifier normalization matters. Treat token similarity as syntactic evidence; do not claim variable renaming or superficial token matching proves semantic equivalence.

Avoid an unbounded all-pairs pipeline on large repositories. Provide an exact requested-pair mode and a deterministic candidate-generation mode with recorded thresholds, budgets, and coverage. A candidate cap must appear in the report; do not present a sampled or truncated list as exhaustive. Cache or index clone families globally so one repeated region is not charged repeatedly for every feature pair.

## 5. Annotate the complete inventory

Infer an initial taxonomy from current entrypoints, domain operations, data flows, public APIs, modules, tests, and existing documentation. Reuse established feature names when they fit. Keep capability labels for cross-feature technical mechanisms. Do not fabricate future roadmap assumptions to justify the taxonomy.

Work in bounded source partitions with one shared registry. Resolve duplicate or conflicting labels before writing broad defaults. Read the implementation before assigning labels; directory names and identifiers may nominate a label but are not sufficient evidence alone. Persist inferred assignments and their evidence so later runs are mechanical.

Prefer module/class/file defaults when responsibilities actually agree, then explicit exceptions for mixed containers. Produce an effective-annotation index for every eligible unit regardless of how compact the handwritten directives are. A repository-wide wildcard assigning one feature to everything is not a completed responsibility analysis.

Keep unknowns explicit while investigating. Resolve them from available code and test evidence before completion where possible. If a real ambiguity cannot be settled, retain a named gap with affected mass and commands to revisit it. Do not ask the user to supply the whole taxonomy as a prerequisite, and do not make up a classification simply to make coverage green.

Add deterministic linting for annotation syntax, registry integrity, binding freshness, coverage, inheritance conflicts, disallowed exclusions, and contract version compatibility. Existing poorly factored code may remain measurable without passing every architectural threshold; separate annotation/analysis correctness from configurable quality budgets.

## 6. Validate and maintain coverage

Validate the adapter on representative repository constructs: nested units, overloads or dispatch, generated inputs, embedded languages, closures, mixed-responsibility containers, shared utilities, and database access where present. Check source ownership conservation and identity uniqueness. Select meaningful fixtures for mechanisms the repository actually uses.

Run the repository's existing checks after adding native annotations, imports, comments with tooling significance, or formatting-sensitive edits. Sidecars should still be checked for complete and unambiguous bindings. Record which checks ran, their outcomes, and genuine environment blockers.

Compare full and incremental output on a small controlled edit before enabling incremental analysis. Verify additions, deletions, renames, annotation-only changes, taxonomy changes, and configuration changes invalidate the appropriate outputs. Keep a full-scan command available for CI and diagnosing caches.

Update `AGENTS.md` with exact setup, analysis, ranking, lint, test, and baseline commands; the locations of the annotation/metric contracts; how to classify new code; and how to inspect unavailable results. Preserve unrelated instructions and use a bounded managed section. Do not promise tools or commands that were not implemented and executed.

Require subsequent changes to keep newly introduced units classified and to preserve measurement coverage. Freeze existing quality baselines only as an explicit, fingerprinted inventory of existing findings. Never use a baseline to waive failed extraction, stale bindings, invalid schemas, or missing new code. Make baseline refresh a separate deliberate command so a normal check cannot erase regressions.
