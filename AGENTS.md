# Nexus agent guide

Nexus is organized and explored by feature. Before changing code, resolve the relevant feature instead of starting with a repository-wide text search:

```sh
python3 scripts/feature_map.py --root . --list
python3 scripts/feature_map.py --root . --feature coordination
```

Read the returned specification and entry-point files before editing. The current feature catalog is:

- `delivery-coordination`: contribution provenance, PR and rollout shepherds, provider watching, and remediation handoffs.
- `coordination`: session observation, claims, classification, advisories, and reconciliation.
- `persistence`: Diesel models, migrations, events, and projections.
- `runtime`: CLI, daemon protocol, MCP adapter, and host hook generation.
- `analyst`: explicit Codex or Claude conflict analysis.
- `configuration`: layered configuration, validation, and provenance hashing.
- `execution`: runner-local policy, approvals, durable jobs, and isolated command execution.
- `hooks`: declarative trigger manifests, action previews, manual submission, and committed papercut thresholds.
- `remote-connectivity`: runner enrollment, project-scoped machine identities, certificate admission, and revocation.
- `architecture-tooling`: feature annotations, exploration, architectural lint, and repository validation.
- `complexity-analysis`: feature-scoped structural metrics, repetition analysis, and regression gates.
- `audit-registry`: immutable control versions, recorded runs, findings, follow-up, and evidence export.
- `commit-review`: parallel cross-model architecture and deletion review for staged commits.
- `installation`: one-command machine setup and repository onboarding.
- `observability-ui`: authenticated read-only Elm/D3 browser coordination, analytics, memory, eval, and work visualization.
- `agent-traces`: application agent event capture, invocation analytics, transcript inspection, and SOS references.
- `usage-analytics`: observed tool, skill, and script usage capture and seven-day reporting.
- `agent-memory`: explicit durable notes, bounded hierarchical context, search, expansion, and Nexus-managed consolidation.
- `papercuts`: timestamped development-friction reports, upvotes, duplicate review, consolidation, resolution, and complete registry export.
- `sos`: unusual situations reported by agents inside running applications, repeated-report aggregation, lifecycle tracking, and triage history.
- `code-map`: grouped code concerns and producer-defined numeric snapshots, with source drill-down.
- `code-concerns`: attributable code problems, area recurrence, attempted remedies, Git locations, and historical review evidence.
- `evals`: Git-backed evaluation definitions, motivations, caller-owned results, grading history, artifacts, comparisons, and browser retrieval.
- `work-history`: durable work sessions, nested activity timing, deterministic capture, caller-owned delivery evidence, and browser waterfalls.
- `tickets`: agent assignments, versioned plans, chronological notes, and searchable links to Nexus evidence.

The bundled [Nexus skill](skills/nexus/SKILL.md) maps every feature to focused
usage and integration guidance. `nexus setup` installs it and the linked skills
for Codex and Claude. Load the relevant guide when integrating Nexus into other
work; use `nexus-development` for changes to Nexus itself.

At the start of a new assignment, create a [Nexus ticket](skills/nexus-tickets/SKILL.md)
and retain its ID for follow-ups and delegated work on the same request. Record a
plan once drafted, and attach observed outcomes and related evidence as the work
progresses. If recording is unavailable, continue the assignment and retry the
original keyed submission.

## Factorization

Use the versions pinned in `scripts/factorization-requirements.txt` with the
Python 3.12 development environment. The existing analyzer exposes the source
ledger and the acceptance check.

```sh
python3 scripts/complexity_analysis.py inventory
python3 scripts/complexity_analysis.py analyze --scope feature:coordination
python3 scripts/complexity_analysis.py check
```

Classify authored code and test support with the existing `@feature` headers
and the precise per-file or per-symbol bindings in `factorization.toml`.
Record genuinely shared responsibilities as capabilities and derive consumers
from relationships. Fix missing or stale mappings when changing code. Compare
rankings under the same contract, and trace high costs to source before
proposing a refactor. Keep existing native gates and baselines intact. See the
[measurement contract](docs/features/complexity-analysis.md#factorization)
for dependency setup, scope selection, evidence and maintenance.

Every code file must declare at least one `@feature` and matching `@spec` in its leading comment block. Symbols inherit those file annotations. Declare the small number of useful starting points with `@entrypoint`. Files that intentionally decode open-ended external values must also declare an explanatory `@boundary`.

When two implementations have the same vibes—similar flow, lifecycle, state changes, policy, errors, or caller ceremony—look for the broader shared concept before adding another path. Prefer a unified typed implementation with explicit variation points. Keep implementations separate only when their invariants or reasons to change genuinely differ.

The complete local validation is one command, shared by developer runs, the tracked pre-commit hook, and CI:

```sh
./scripts/check.sh
```

Enable the tracked hooks for this checkout once with:

```sh
./scripts/install-hooks.sh
```

Update the feature annotation, specification, and relevant bundled skill in the same change as implementation behavior. Add new features to the Nexus skill's routing table. Application database access must continue to use Diesel's typed query DSL; SQL strings belong only in migrations. Lifecycle hooks must remain advisory and fail open.

## Control evidence during development

For a task that changes code, reviews a change, or validates delivery, load the
installed `nexus-audit` skill and follow [control evidence](docs/control-evidence.md).
At task start identify applicable control versions, exact subjects and evidence
sources. Reuse automatic run IDs; record standalone reviews and validation under
their defined procedures. Before completion reconcile the expected runs against
project-bound Audit readbacks and report missing or stale evidence separately.
Work history and memory do not substitute for Audit runs. Preserve advisory,
fail-open hooks and the existing deterministic/CI gates.

## Browser interface design

For browser design or styling, load
[the Nexus interface design skill](.agents/skills/nexus-interface-design/SKILL.md),
which applies the pinned [Leonxlnx taste-skill](vendor/taste-skill/SKILL.md).
The direction is a developer observability console (Grafana/SigNoz), with
consistent Lucide icons and the evidence rules in [web/DESIGN.md](web/DESIGN.md).
