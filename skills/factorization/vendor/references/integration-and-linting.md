# Integration, reports, and persistent checks

## Contents

1. Repository-owned deliverables
2. Command contract
3. Output and evidence records
4. Ranking profiles
5. Lints and baselines
6. CI, performance, and maintenance

## 1. Repository-owned deliverables

Choose locations matching the actual repository. A typical layout has a measurement/configuration directory, a normal tooling package, test fixtures, a concise developer document, and reports under an ignored build directory. Keep source configuration, annotation mappings, fixture expectations, and intentional baselines under version control. Do not commit volatile full-source indexes or machine-specific absolute paths by default.

Produce these logical artifacts; filenames are adaptable:

| Artifact | Required substance |
| --- | --- |
| Measurement contract | Versioned choices from `assets/configuration-contract.json`, with rationale for repository-specific deviations. |
| Tag registry | Stable feature/capability/role IDs, hierarchy, membership definitions, and accepted aliases/deprecations. |
| Annotations | Behavior-neutral inline records or resolvable sidecars for all eligible units, with inheritance and provenance. |
| Extractors | Repository-owned adapters, capabilities, explicit gaps, dependency setup, and version identification. |
| Neutral index | Stable source identities, exclusive owned mass, labels, typed edges, state resources, clone regions, and provenance. |
| Analysis package | Tested metric functions, scope selectors, allocations, rankings, report rendering, and cache invalidation. |
| Check configuration | Annotation integrity rules, chosen structural policies, native lints/type checks, baseline behavior. |
| Agent documentation | Exact commands, schema paths, interpretation, and maintenance obligations in applicable AGENTS.md files. |
| Reports | Initial complete run, coverage ledger, numerical rankings, finding evidence, and limitations. |

Use a coherent command surface. Ten tiny shell scripts that reimplement parsing independently are harder to maintain than one package exposing ten subcommands. Reuse a working analyzer when possible. Do not require a Python runtime merely because the skill's mathematical oracle is Python: port the kernels and run the portable vectors when the repository has a more appropriate native runtime.

## 2. Command contract

Use `factor` below as a logical executable name. Bind it to a real checked-in executable or native task target and document that exact invocation. A command accepting a snapshot must validate source/configuration provenance; otherwise it must refresh extraction. Never silently consume an old index.

### Inventory and extraction

`factor inventory --format json` accounts for every discovered file and eligibility decision. `factor extract --full` constructs the index; `--changed BASE` may update it incrementally if dependency and taxonomy invalidation are implemented. Add a capability/doctor view identifying missing dependencies and supported metrics per adapter.

### Integrity checks

`factor check` validates configuration, tag references, annotation resolution, stale or ambiguous symbol mappings, source ownership, resource/edge identities, and extraction/classification coverage. A path glob cannot certify coverage without comparing against independently discovered files and symbols.

### Analysis and scopes

Support equivalent forms of:

```text
factor analyze --scope repo --format json
factor analyze --scope file:src/example.ext
factor analyze --scope feature:orders.refunds --view implementation
factor analyze --scope feature:orders.refunds --view footprint --depth 2
factor analyze --scope system:billing
factor analyze --scope capability:time.parsing
```

These names are syntax examples, not mandatory tags. Implement validation and helpful errors for nonexistent scopes. Make descendant-tag matching, dependency direction/kinds, source boundary, and hierarchy level explicit options or fixed documented configuration. Supporting tests use a separate selectable view.

### Rankings

`factor rank --scope-kind feature --profile redundant-volume --limit 20` ranks comparable feature scopes. Provide corresponding file/module/system views where metrics apply. Accept the profile configuration and validated parameter overrides. Report excluded/unavailable scopes alongside the ranking, never as a zero-valued best result.

### Pair comparisons

`factor compare --left feature:orders.refunds --right feature:billing.invoices` reports the selected views, direct overlap by source identity, residual sizes, compression settings and gains, clone evidence, and explicitly defined connectivity. A pair's high similarity does not authorize a source rewrite. Record candidate limits when a bulk operation does not compare all eligible pairs.

### Diffs and explanations

`factor diff --before SNAPSHOT --after SNAPSHOT` verifies compatible units, metric versions, taxonomy, exclusions, and profiles. Show raw component and coverage deltas. If a contract changes, label that separately; permit an explicit comparison of differing contracts but do not present it as isolated code improvement. Match renamed units only under a declared identity map.

`factor explain RESULT_ID` resolves a metric, pair, or finding to its formula/version, selected input facts, parameters, denominator, contributions, and source locations. Preserve this information in serialized reports even when the UI shows only the leading contributors.

### Lints and baseline management

`factor lint` runs integrity, configured structural checks, and native quality tools or their normalized outputs. A separate explicit baseline command may establish/refresh finding fingerprints. Routine `lint`, `analyze`, and `diff` must never update policy thresholds or accept new findings automatically.

### Exit and output semantics

Define stable exit classes, for example 0 for successfully completed requested checks, 1 for policy violations, and 2 for malformed configuration/extraction/tool failure. Preserve underlying failure detail. A partial analysis can emit reports, but its top-level status must be partial and any gate requiring full coverage must fail. Treat an empty repository scope caused by an incorrect include pattern as an error, not an excellent score. An intentionally empty valid selection may have the metric-specific empty behavior.

Use distinct fields for `implementation_status`, inventory/classification coverage, and analysis/metric evidence status. A working installed analyzer may legitimately report partial evidence for inherently dynamic relationships. Do not map this to unfinished implementation, and do not map unfinished implementation to merely uncertain evidence.

Keep stdout machine-readable when JSON is requested; send progress diagnostics to stderr. Sort keys and result arrays canonically, use stable tie-breakers, and isolate timestamps/timings from the deterministic content hash.

## 3. Output and evidence records

Include the following in each run:

- Schema, analyzer, adapter, metric-registry, and profile versions.
- Source revision plus a deterministic fingerprint of eligible working files; report dirty/untracked input rather than pretending HEAD is the full input.
- Configuration, taxonomy, annotations, toolchain, and normalization hashes.
- Inventory counts by language/root/disposition and source-mass totals where measurable.
- Parse/semantic resolution coverage, annotation addressability, classification coverage, and relationship resolution statistics as distinct measures.
- Scope definitions, selected unit IDs or content-addressed membership lists, and inclusive versus allocated attribution mode.
- Metric records containing ID, value, unit, status, formula/version, parameters, numerator/denominator where relevant, and evidence IDs.
- Ranking profile, expression/ordered keys, raw components, eligibility exclusions, and contribution breakdown.
- Findings with stable rule ID, severity, source evidence, fingerprint, and baseline state.
- Explicit unsupported, partial, excluded, not-applicable, timeout, and pruned-pair records.

Avoid treating `partial` as a calibrated probability or calling graph counts lower bounds unless the extractor's soundness properties justify that claim. Static dynamic-dispatch approximations can overapproximate some relations while missing others.

For an additive ledger, retain each primitive contribution and its allocation. For set metrics, retain the union members or a verifiable summary. For ratios, retain numerator and denominator. For SCCs and clone groups, retain group membership and source evidence. This is what makes `explain` useful to a later agent.

Keep reports local by default. Do not upload repository source or extracted code to external embedding/compression services as an implicit implementation dependency.

## 4. Ranking profiles

Ship actual usable rankings without inventing a universal weighted score. Examples include descending clone excess mass, descending decision burden, descending decision density within a comparable mass group, and lexicographic architectural cycle burden then outgoing dependency burden. These are policy profiles with explicit questions, not interchangeable estimates of one latent quantity.

Implement ratio/composite profiles as a constrained expression tree over declared metric IDs, parameters, and an allowlist of arithmetic/transforms. Never use general-purpose `eval`, executable config, or arbitrary shell commands to evaluate a numeric profile. Validate units, parameter bounds, zero denominators, finite results, applicability, and required input coverage. Document unit conversions if summing differently dimensioned inputs.

Allow user-provided weights/scales and persist them. Do not fit them automatically to the current repository distribution or silently renormalize when unrelated code is added. Present rank movement caused by a profile change separately from a code change. Tie-break with stable scope identity, not filesystem traversal order.

## 5. Lints and baselines

Separate three classes:

| Class | Examples | Initial policy |
| --- | --- | --- |
| Measurement integrity | Undefined tag, duplicate identity, missing classification, stale selector, overlapping owned spans, unresolved configuration, stale cache. | Fix during rollout; make violations blocking for the supported domain. |
| Explicit structural policies | New forbidden dependency, new architecture cycle, configured maximum decision burden, new substantial clone. | Configure from actual repository requirements; baseline existing debt when necessary. |
| Informational measurements | High scattering, many consumers, pair compression similarity, tag dispersion. | Report and rank; do not automatically declare errors. |

Integrate existing language linters, format checks, type checking, and available correctness/static checks through their documented interfaces. Record tool versions and supported rules. Avoid redundant tools and major code churn just to install analysis. Do not claim new vulnerability, runtime performance, or financial-cost measurement without the corresponding evidence and scope.

Fingerprint an existing finding with its rule version, relevant source identities or normalized region evidence, and parameters. Use line numbers for navigation rather than as its sole identity. Store baseline creation metadata and reasons for exceptions. Remove resolved findings and detect stale suppressions. A baseline matches known findings; it must not be a blanket suppression for whole files or every future finding in a directory.

For numerical no-regression checks, define the allowed deltas, scope identity, contract hash, and how source additions/removals affect the comparison. Do not apply an accidental repository-size cap to a project that is expected to gain functionality. Thresholds are explicit policy, independent of the measurement function.

Permit targeted suppressions with rule, scope, rationale, and optional review/expiry information. Do not require user approval for every routine configuration choice; record the choice and preserve existing project policy. Never add a suppression or change a baseline solely to disguise an analyzer defect or test failure.

## 6. CI, performance, and maintenance

Install a fast local check and full-analysis target. Incremental analysis must include affected callers, callees, parent containers, resource users, clone families, and feature allocations when those change; a changed-files-only report cannot claim complete graph/clone correctness. If dependency-aware invalidation is not implemented, run the full affected language/module rather than silently using stale facts.

Use the existing CI system. Start with deterministic integrity and existing native gates; add baseline-aware structural rules where their definitions and runtime are suitable. Schedule full scans only when the repository's automation conventions support them; no external messaging is needed. Record tool installation/pinning and baseline-fetch behavior. Fail clearly when required tools, comparison snapshots, or adapters are missing.

Cache per source fingerprint plus parser/config/taxonomy/version dependencies. Bound memory and pair enumeration with explicit parameters. Provide an uncapped full mode or an exact exhaustive batched mode; explain practical runtime limits rather than calling a shortlist exhaustive. Report source coverage and candidate-search coverage separately.

After installation, update only the relevant AGENTS.md scope. Include real commands, where to add labels, how to add a feature/capability, how to interpret profiles and partial results, and how to run the checks after edits. Future metric/adapter changes require version changes and their conformance fixtures. Maintain the tooling as ordinary repository code, not as an opaque dependency on the installing agent.
