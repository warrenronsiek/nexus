---
name: code-complexity-analysis
description: Analyze maintainability and repeated implementation shapes with big-code-analysis at repository, feature, file, or symbol scope. Use for complexity hotspots, abstraction decisions, and before/after refactor comparisons; inspect source before treating a score as a design judgment.
---

# Code Complexity Analysis

Use measurements to locate reader and caller burden. Keep behavior and scope
fixed when comparing designs. Prefer deep, cohesive operations and explicit
domain types; use [code-architect](../code-architect/SKILL.md) for the design
preferences and its [Rust guidance](../code-architect/references/rust.md) for
language-specific choices.

## Measure the owning scope

In a Nexus source checkout, resolve the feature before searching broadly:

```sh
python3 scripts/feature_map.py --root . --list
python3 scripts/feature_map.py --root . --feature complexity-analysis
```

Use the project wrapper for feature, file, and symbol selection:

```sh
python3 scripts/complexity_analysis.py --feature coordination --format json
python3 scripts/complexity_analysis.py --path src/persistence/store.rs
python3 scripts/complexity_analysis.py --path <file> --symbol <name>
python3 scripts/complexity_analysis.py --check
```

Without a scope it analyzes annotated authored source. These commands belong to
Nexus; installing this skill does not add them to other repositories. Elsewhere,
prefer an existing project adapter or run `bca metrics --format json <paths>`.
Resolve feature tags to paths first; BCA does not own a repository's feature map.
An unavailable analyzer is a tooling failure, not a clean report.

## Measure the complete Nexus checkout

Use the factorization subcommands on the same entry point. Start with
`inventory` and `check`. Use `analyze --scope feature:coordination` for
direct implementation, `analyze --scope system:browser` for a complete
surface. The analysis includes the existing Nexus score, responsibility
mixing, structural disconnectedness, and available CK-style LCOM evidence.
Use `rank --scope-kind file --profile nexus-cohesion-review` to order
comparable files by mixing exposure and then the existing Nexus score.
Use `compare` for pair evidence and save `--format json` reports for
`diff` and `explain`. Read
[the measurement contract](../../docs/features/complexity-analysis.md#factorization)
for dependency pins, coverage and maintenance. The source checkout owns the
tools and configuration.

## Interpret the objective

`complexity.toml` owns the configurable ranking weights. Read the report's actual
formula and contribution breakdown rather than assuming default coefficients.
The score charges named callable declarations and arguments more than logical
implementation lines. Rust mutation syntax, recognizable state containers, and
dynamic type syntax add separate costs. Rust preference proxies also count
ordinary `if` expressions (excluding `if let` and its let chains),
`for`/`while`/`loop`, and explicit `bool` or borrowed `bool` parameters on named
callables, including trait signatures. They do not resolve boolean aliases or
count booleans nested in other parameter types. Existing BCA branching and
cognitive costs still apply; matching and composition receive no bonus. Prefer
typed matching, optional/result composition, and iterator transformations when
they clarify the same behavior. Immutable bindings and enumerated domain types
do not receive the expensive callable-declaration surcharge.
Closures used by ordinary iterator composition do not create a new named API.

Use the overlap-free scope total for before/after comparisons. File and container
scores include their descendants: adding every hotspot score counts the same
code repeatedly. Inspect raw BCA metrics and individual weighted contributions to
explain the movement. Compare the same files or feature and record any change to
the scoring configuration.

Direct, grouped, and renamed imports of known dynamic types carry the same cost
as qualified uses; local type declarations can shadow those imports. Static
syntax cannot prove purity, resolve cross-file re-exports or every type alias,
discover all hidden dependencies, or measure semantic cohesion. Rust-only proxies are not evidence
that another language has no state or dynamic typing. Check adapters and type
definitions before interpreting a state or dynamic-type finding. Deliberate
external JSON boundaries and necessary resource mutation can be justified.

## Review the code that moved

- Preserve deep operations that hide coherent work behind a small interface.
  Do not extract a helper merely to lower one function's branch or line count.
- Do not lower arity by moving inputs into captured mutable state, positional
  tuples, a shapeless options bag, or an object with a required call sequence.
- Keep explicit structs, enums, typed errors, and exhaustive matches when they
  remove ambiguity. Deleting types, compressing lines, expanding macros, or
  cloning data to erase `mut` does not establish an improvement.
- Do not disguise `if` as a boolean match or `for` as a closure mutating captured
  state. Prefer a named domain choice or value transformation that removes the
  underlying decision or state burden; preserve necessary resource protocols.
- Compare repeated shapes by policy, ownership, lifecycle, failure semantics,
  and reasons to change. Share a typed concept when those agree; retain separate
  implementations when their invariants differ. Token overlap is only a lead.
- Keep measured ranking separate from enforcement. Nexus `--check` runs the
  committed BCA thresholds/baseline and strict near-copy gate; the preference
  score ranks review targets. Do not raise thresholds or refresh a baseline
  merely to hide a regression. Exit 1 indicates a tool/input error; exit 2
  indicates a gate violation in the wrapper.

Report the behavioral scope, ranked targets, raw metrics and contributions,
overlap-free total before/after, and the concrete design improvement. Include
healthy deep implementations and false positives when relevant. A lower number
alone is not a finding or proof of better code.
