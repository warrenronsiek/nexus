<!-- Template: substitute actual commands/paths and remove this instruction before applying. Merge into existing instructions; do not replace the file. -->

## Factorization analysis

The measurement contract is in `<contract-path>`; the feature/capability registry and annotation mappings are in `<registry-and-mapping-paths>`. Repository-owned analysis code is in `<tool-path>`. Read these before changing tags, metric definitions, profiles, or policy thresholds.

### During code changes

- Classify new or moved eligible units using the existing feature, capability, and role semantics. Update stable mappings and evidence. A shared helper keeps its own capability; callers' features are derived consumers.
- Preserve explicit inheritance/override rules. Supporting tests use the declared test relationship. Do not copy all parent labels without checking the member's actual responsibility.
- Run `<annotation-check-command>` and `<focused-quality-command>` after relevant edits. Run `<full-analysis-command>` for cross-module changes, extractor/configuration changes, or before the repository's required integration gate.
- Inspect `<rank-command>` for numerical hotspots and `<explain-command>` for evidence. Use `<feature-analysis-command>` for direct feature implementation and `<feature-footprint-command>` for dependencies; these are different scopes.
- Keep ordinary correctness/build/tests in the change workflow. Static score improvements do not establish behavioral equivalence.

### Commands and reports

| Purpose | Command or path |
| --- | --- |
| Inventory and extraction | `<extract-command>` |
| Annotation/configuration integrity | `<check-command>` |
| Complete metrics | `<analyze-command>` |
| Ranking profiles | `<rank-command>` |
| Pairwise feature comparison | `<compare-command>` |
| Before/after analysis | `<diff-command>` |
| Lints and native quality tools | `<lint-command>` |
| Explain one result | `<explain-command>` |
| Machine-readable outputs | `<json-report-path>` |
| Readable summary and coverage | `<summary-report-path>` |

### Preserve measurement integrity

Keep the configured profile and analysis contract fixed when comparing code changes. Report component deltas with their units and coverage. Inclusive feature views overlap; allocated totals use the documented conservation rule. Unknown, unsupported, partial, and not-applicable values are not numerical zero.

Do not silently retag code, broaden exclusions, weaken thresholds, change metric weights, or regenerate baselines to make a change pass. Use `<explicit-baseline-update-command>` only for a deliberate baseline update, and explain its diff. Version legitimate taxonomy/contract changes and rebaseline them separately from claimed code improvement.

When changing an adapter or formula, run `<analyzer-test-command>`, update its version and relevant fixtures, and check full-repository coverage. Keep the analyzer runnable without an LLM or access to a personal skill installation.
