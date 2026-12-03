---
feature: complexity-analysis
---

# Complexity analysis

## What this feature does

Complexity analysis turns source structure into review leads at repository, feature, file, class, and function scope. Big Code Analysis (BCA) provides AST-based metrics and Rust syntax nodes. A thin Nexus wrapper selects files from the feature map, adds an explicit preference-weighted ranking, and finds functions with strongly overlapping normalized token sequences.

## Why it exists

Complexity is difficult to see across a whole feature, especially when its implementation crosses directories. Literal copy detection also misses parallel implementations whose names differ but whose flow and policy have the same shape. A single feature-aware command lets an agent locate both kinds of pressure before introducing another implementation.

Metrics are measurements rather than architectural verdicts. Nexus values immutable transformations, explicit domain types, deep methods, exhaustive dispatch, typed optional composition, and functional collection transformations. The ranking makes interfaces, state, ordinary conditionals, imperative loops, and boolean parameters more expensive than implementation lines, while leaving enumerated types and immutable bindings free of an extra declaration surcharge. A high score must not be repaired by creating shallow wrappers. Repetition is likewise a prompt to compare invariants and change pressure, not an automatic instruction to merge code.

## Data flow

```mermaid
flowchart TD
    A[Feature tag, file, or symbol] --> B[Resolve files through feature map]
    B --> C[Run BCA AST metrics]
    C --> D[Preserve per-file and per-space metrics]
    B --> E[Read Rust syntax signals with BCA]
    D --> E
    D --> F[Normalize function tokens]
    E --> G[Calculate weighted contributions and scope total]
    F --> H[Compare sequences and token shingles]
    G --> I[Render ranked review targets]
    H --> J[Render same-vibes candidates]
    B --> K{Check mode?}
    K -->|Yes| L[Run committed BCA thresholds and baseline]
    J --> M[Apply repetition failure threshold]
    L --> N[Return hook-compatible status]
    M --> N
```

## Reading the flowchart

1. **Feature tag, file, or symbol** defines the requested analysis scope.
2. **Resolve files through feature map** reuses the architecture index instead of maintaining a second ownership map.
3. **Run BCA AST metrics** invokes the installed `bca` executable and requests its maintainability-oriented metric set as JSON.
4. **Preserve per-file and per-space metrics** retains BCA's file, class or container, function, and method hierarchy.
5. **Read Rust syntax signals with BCA** identifies mutation, recognizable state containers, dynamic type syntax, ordinary conditionals, imperative loops, and direct boolean parameters without counting comments or string contents as executable code. Other languages retain BCA metrics without pretending to have equivalent Rust syntax coverage.
6. **Normalize function tokens** removes comments and literal or name differences while preserving keywords and operators.
7. **Calculate weighted contributions and scope total** applies the weights in `complexity.toml` to logical lines, named callable declarations, function arguments, branching, nesting, and Rust syntax signals. A scope total counts each selected subtree once; nested hotspot records remain available for drill-down.
8. **Compare sequences and token shingles** detects both similar ordering and large shared token regions.
9. **Render ranked review targets** shows the actual configured formula, weighted contributions, syntax counts, and raw metrics so the composite cannot conceal its causes.
10. **Render same-vibes candidates** identifies code pairs that deserve an invariant and ownership comparison.
11. **Check mode** separates read-only exploration from enforcement.
12. **Run committed BCA thresholds and baseline** uses `bca.toml` and `.bca-baseline.toml` as the shared local and CI quality gate.
13. **Apply repetition failure threshold** rejects only sufficiently large units that exceed the strict threshold in both sequence similarity and token-shingle containment, while one-signal and lower-confidence candidates remain advisory.
14. **Return hook-compatible status** makes the same command usable interactively, in Git hooks, and in CI.

## Implementation details

`scripts/complexity_analysis.py` is the project adapter; `scripts/rust_structure.py` reads Rust syntax evidence through the same BCA executable. The adapter accepts `--feature`, `--path`, and `--symbol`; without a scope it analyzes annotated authored source. `--format json` makes the enriched records available to other tools. `--check` composes BCA's threshold result with the high-confidence repetition gate.

Rust metric spaces are correlated with AST scopes in parser order and checked for matching kinds and line spans. Their UTF-8 byte columns keep same-line siblings separate in syntax evidence, repetition, and scope totals. Missing expected scopes, unrecognized output, or mismatched parser evidence is a tooling error rather than a zero-cost result. Files with no matching Rust syntax nodes can legitimately have no `find` output.

The default architectural-load objective is `LLOC + 5 × arguments + 8 × functions + 5 × branching + 2 × cognitive + 8 × mutation_sites + 12 × state_types + 16 × dynamic_types + 8 × ordinary_conditionals + 8 × imperative_loops + 8 × boolean_parameters`. It charges named callable declarations and arguments more than logical implementation lines. `complexity.toml` owns the coefficients; both text and JSON reports derive their formula from the loaded policy and preserve each contribution. The score is used for ranking and before/after comparison. BCA's individual threshold rules remain the metric gate.

Immutable `let` bindings and enumerated structs, enums, traits, and aliases do not receive the callable-declaration surcharge. Ordinary iterator closures do not introduce named callable interfaces or arguments in this objective. This avoids rewarding removal of explicit types or conversion of an idiomatic iterator into a loop just to lower interface costs.

`ordinary_conditionals` counts Rust `if` expressions that do not own a `let` pattern condition. `if let` and its let chains are pattern matching, not ordinary conditionals; `let else` and `match` receive no additional conditional surcharge. A pattern nested inside a body, closure, block, or `while let` does not exempt an unrelated outer `if`. This favors typed dispatch and `Option`/`Result` composition over manual presence checks followed by unpacking.

`imperative_loops` counts `for`, `while`, and `loop` expressions, including `while let`. Iterator transformations, folds, reductions, and recursive calls receive no loop surcharge. There is no negative bonus for writing a match, combinator, or recursive call: existing logical-line, branching, nesting, mutation, and interface costs still apply. Necessary resource loops and stack bounds remain design constraints; do not substitute a mutating closure or unsafe recursion merely to change the syntax count.

`boolean_parameters` counts named function and trait-signature parameters explicitly typed as `bool` or references to `bool`. Boolean fields, return values, closure parameters, nested collection/function types, aliases, and qualified user types are outside that direct-syntax count. It marks a likely interface-design problem rather than proving a parameter selects behavior. Prefer a named domain enum with exhaustive dispatch; moving a flag into a tuple, options bag, or alias does not establish an improvement.

Parent BCA records include descendants. A scope total therefore selects non-overlapping outer records instead of summing every hotspot. For a repository, feature, or file selection, each file contributes once. A symbol selection contributes each outermost matching subtree once. Branch and cognitive costs include nested spaces so moving a branch into a closure cannot remove it from the enclosing operation's score. Linear Rust `?` propagation remains excluded from cyclomatic cost.

The syntax signals are review proxies, not a Rust type checker or effect system. They cannot resolve every cross-file re-export, type alias, user wrapper, macro expansion, or method effect, and a recognizable state name can belong to a different user type. A marked external JSON boundary or necessary lock can be valid despite its cost. Zero syntax findings do not prove purity or a fully enumerated domain model. Interpret the counts with their owning types and adapters.

`mutation_sites` counts explicit mutable specifiers, assignments, and compound assignments. `state_types` recognizes standard-style cell, lock, and atomic type names, including common constructors. `dynamic_types` recognizes `serde_json::Value`, `toml::Value`, `std::any::Any`, and `core::any::Any`, including direct, grouped, and renamed type imports. Full-file import context is retained during symbol analysis; lexical type declarations can shadow an imported name. Rust use paths are identifiers rather than type syntax, so importing a type is not itself a dynamic-type use. Glob imports and cross-file name resolution remain outside this bounded analysis. A mutable binding followed by an assignment contributes two separate syntax sites. Repeated type uses contribute repeated sites. These are reproducible syntax counts, not distinct variables or proven runtime effects.

The objective is directional rather than a proof that arbitrary minimization produces good design. Keep behavior and measurement scope fixed; review cohesion, caller burden, runtime costs, and domain invariants alongside score movement. Do not improve the number by deleting domain types, hiding parameters in captured state, replacing parameters with opaque tuples, moving code to macros, compressing source lines, adding clones to eliminate `mut`, or merging unrelated operations. The bundled `code-architect` skill, its Rust reference, and `code-complexity-analysis` explain these design decisions and comparison rules.

The wrapper analyzes authored Rust, Python, TypeScript, and JavaScript selected through the feature map. Generated dependency and build trees are excluded.

Normalized token similarity is a vibes check. Before abstraction, a reviewer must verify shared ownership, invariants, and reasons to change. Similar implementations with different invariants should remain separate and have that distinction recorded in review findings.

Check mode evaluates only the strict near-copy predicate; normal review mode retains the complete advisory comparison report. Both use the same tokenization, source-span containment rules, sequence ratio, shingle containment, and committed thresholds. Enforcement caches token shingles and rejects a pair before sequence matching when its length-ratio upper bound or shingle containment proves it cannot reach the failure threshold. This preserves every gate violation while avoiding the expensive advisory all-pairs scan in hooks and CI. JSON reports identify `comparison` as `enforce` or `review`; omit `--check` for advisory candidates.

## Factorization

The factorization commands index all first-party source in the Git checkout
and preserve its physical identity. The legacy BCA and near-copy policy still
uses its existing invocation, rules, and baseline. Install the parser wheels
alongside the CI-pinned BCA in a Python 3.12 environment.

```sh
python3.12 -m venv /tmp/nexus-analysis
. /tmp/nexus-analysis/bin/activate
python -m pip install big-code-analysis-cli==2.2.0 -r scripts/factorization-requirements.txt
python scripts/complexity_analysis.py doctor
python scripts/complexity_analysis.py inventory --format json
python scripts/complexity_analysis.py extract --format json --output /tmp/nexus-index.json
python scripts/complexity_analysis.py check
python scripts/complexity_analysis.py lint
```

Source commands build a fresh index on every invocation. Put reports outside
the checkout so they stay out of the working-source fingerprint. The captured
index contains source tokens. Keep it in local storage.

```sh
python scripts/complexity_analysis.py analyze --scope repo --format json --output /tmp/nexus-current.json
python scripts/complexity_analysis.py analyze --scope feature:coordination
python scripts/complexity_analysis.py analyze --scope feature:coordination --depth 2 --direction outgoing
python scripts/complexity_analysis.py analyze --scope file:src/lib.rs
python scripts/complexity_analysis.py analyze --scope system:browser
python scripts/complexity_analysis.py analyze --scope package:nexus-web
python scripts/complexity_analysis.py analyze --scope test:coordination
python scripts/complexity_analysis.py analyze --scope feature:coordination --allocation allocated
python scripts/complexity_analysis.py rank --scope-kind feature --profile clone-excess
python scripts/complexity_analysis.py rank --scope-kind file --profile nexus-cohesion-review
python scripts/complexity_analysis.py rank --scope-kind file --profile nexus-lcom-review
python scripts/complexity_analysis.py rank --profile residual-similarity
python scripts/complexity_analysis.py compare --left feature:coordination --right feature:delivery-coordination
python scripts/complexity_analysis.py explain size.mass --report /tmp/nexus-current.json
python scripts/complexity_analysis.py diff --before /tmp/nexus-previous.json --after /tmp/nexus-current.json
```

### Source and relationship contract

- `factorization.toml` defines eligible formats, inventory dispositions, tag
  registries, sidecar bindings, and system selectors. The working inventory
  includes tracked files and eligible untracked files. Gitlinks, symlinks,
  build artifacts, generated files, documentation, and vendored inputs receive
  a disposition and a rule. SQL from both migration directories is indexed
  as schema. Existing checksums remain valid.
- Ownership uses disjoint non-comment grammar tokens and a physical path plus
  language-aware symbol identity. A container owns the tokens outside nested
  units. Use a single language or representation group for detailed metric
  comparisons. Expose source, test, tooling, schema, and configuration through
  the corpus filter. Retain unit and mass coverage and inspect results within
  the relevant corpus.
- Feature annotations seed direct memberships. Scope selection uses the
  classified feature set and leaves supporting tests under `test:FEATURE`.
  Shared implementations carry capability labels. Use a qualified symbol
  binding when a file default misidentifies what a declaration implements.
- The graph indexes syntax-evidenced calls, imports, type uses, schema
  references, and logical resource reads and writes where supported. Confirmed
  edges use distinct source, target, and kind identities. Record dynamic or
  ambiguous references explicitly. Dependency footprints follow resolved
  relations with an explicit depth, direction, and edge-kind selection.
  Compute cycle contributions on the whole graph before selecting a scope.
- The output distinguishes working-source extraction, classification of the
  observed units, and relationship resolution. Zero means a measured absence.
  Unresolved references can make graph and state evidence partial even when
  all eligible files and units are covered. A missing parser, source unit, or
  required label is a coverage gap.

### Metrics and policy

The `analyze` report includes the existing Nexus preference score as
`nexus.complexity` with its original weights and raw contributions. Complete
legacy file selections retain their previous score. For a selected subset of
a file, include only disjoint BCA spans that resolve to selected declarations.
Report native coverage independently, including when a factorization adapter
covers a file that has no legacy score. The native score uses inclusive
measurement even when a report requests allocated factorization metrics.

The report exposes three cohesion measurements. Tag mixing measures expected
Jaccard distance between responsibility labels in a physical container.
Structural disconnectedness measures the observed dependency and state
components in a scope. For eligible receiver methods in a physical type
implementation, `cohesion.lcom_ck` uses `max(P - Q, 0)`, where `P` counts
pairs with disjoint instance-field sets and `Q` counts pairs with a shared
instance field. The extractor uses direct receiver-field syntax. Results expose
the measured methods, their owning type, and
uncertain field accesses. A type needs at least two receiver methods.

`factorization-analysis.toml` records the metric version, clone and
compression representation, ranking configuration, and gate contract. The
`nexus-cohesion-review` and `nexus-lcom-review` profiles order eligible
scopes by the named cohesion measure and then the existing Nexus score.
Inclusive feature scopes can share source units. Allocated totals divide a
unit's additive charge equally across its direct features and retain explicitly
classified shared-capability and unknown buckets. Set-valued and ratio metrics
derive from their underlying inputs rather than summed ratios.

Exact clones group equal owned callable token sequences of at least 48 tokens.
Their excess mass is allocated to distinct physical occurrences. The existing
near-copy detector remains available through the native check. Clone mass uses
the exact callable representation. Compression removes shared physical units
from both inputs, frames residual unit tokens, and compares both concatenation
orders using the recorded zlib runtime and level. Pair ranking evaluates all
unordered feature pairs under that contract.

Built-in profiles include `largest-implementation`, `control-burden`,
`control-density`, `clone-excess`, `cycle-burden`, `mixing-exposure`, and
`residual-similarity`. Named metric profiles can set an ordered list of metric
IDs and direction in `[rankings.NAME]`. Keep rank settings fixed when
comparing revisions. Report hashes cover configuration, adapter code and
toolchain. `diff` reports incompatible contracts explicitly.

`check` exits 1 for factorization coverage or integrity findings. Command,
configuration, and dependency failures exit 2. `lint` adds the existing BCA
policy and translates its exit codes into these classes. The shared
`scripts/check.sh` runs the native gate, reference tests and vectors,
factorization tests and source-integrity check. CI uses the same command and
pinned dependencies. Keep baselines explicit and update a measurement version
and its fixtures when changing semantics.
