---
name: nexus-usage-analytics
description: Integrate or interpret Nexus tool, script, skill, activity, and availability analytics, including unused supplied tools and recurring work without an official capability.
---

# Understand how agents interface with the world

Nexus records concrete capabilities and the activities they serve. The intent is
to answer what agents do, whether they use resources supplied to them, and which
repeated work suggests a missing tool or script. Keep the host tool identity,
named repository script, or standard CLI visible alongside inferred purpose.
`bash`, `python`, and a generic `script` bucket alone cannot answer those questions.

The analytics are observational and advisory. They do not enforce tool choice,
claim complete host visibility, or prove that inferred program branches executed.
The caller owns its workflow and decisions about adopting or creating tools.

## Inspect application agent traces

Use `nexus traces` or the read-only `nexus_traces` MCP tool for agents running
inside an application. Filter by application, environment, agent, time, and
tool or skill. Use `usage` for observed counts, `calls` for matching invocations,
and `get` with the returned trace and event IDs for source context. Request
captured prompts and tool content explicitly. Follow cursors on bounded reads,
and check `status` before concluding that a recent call is absent.

For producer setup, use the [application trace setup skill](../nexus-agent-traces/SKILL.md).
Measure correctness with [evaluation evidence](../nexus-eval-history/SKILL.md)
linked to the exact invocation. An execution outcome reports what the tool
returned or whether it failed.

## Use the existing capture first

`nexus setup` wires Codex and Claude lifecycle hooks. Pi observes tools and
explicit `/skill:name` activation whenever its installed extension is loaded.
Script and skill detection run beside the checkout, through the local daemon
or the stdio companion for a remote service. The stdio companion also handles
semantic enrichment. The shared server receives bounded client observations
and classification reports.
Nexus's own provider processes (reviewers, memory consolidation, analysts,
triage, classification) carry `NEXUS_INTERNAL_PROCESS=1`, so their tool use is
never counted as observed usage.

Keep reusable named scripts at their natural repository-relative paths. Nexus
conservatively resolves supported shell invocations and inventories `scripts/`,
`tools/`, and `.githooks/` before execution. It distinguishes preexisting scripts
from ones introduced during a session only when coverage supports that claim.
An arbitrary path, incomplete snapshot, or opaque command can remain unknown.
Do not rename actual host tools or move unrelated files merely to improve a chart.

For an existing script automatic inference cannot identify, the installed
fallback preserves stdio and exit behavior:

```sh
nexus exec -- python3 ./scripts/check_data.py
```

Read counts for the wrapped script, including its recorded outcomes, through
the `nexus_usage` MCP tool. For durable task timing and causal lineage, use the
wrapper options in [work history](../nexus-work-history/SKILL.md).

## Record availability separately from use

A zero-use tool is informative only when there is evidence it was offered.
Pi reports configured/active tool definitions and fingerprints. Codex/Claude
observed tool calls do not imply a complete host-wide inventory. Preserve that
unknown rather than manufacturing a denominator.

Read [host-adapter integration](references/integration.md) when implementing
custom lifecycle/inventory capture. Inventory resources with actual names,
origins, exposure, safe descriptions, and versions; update when definitions or
active tools change. Keep `declared`, `discoverable`, and `exposed` evidence
distinct. Session exposure means available at some observed point, not proven
available at every call. A project namespace is not an access-control boundary.

## Classify purpose without replacing facts

Deterministic rules recognize known CLI operations and named scripts first.
Opaque inline work can receive a bounded generic purpose and existing or new
activity category from the configured classifier. Facts remain independent of
category revisions; failed or unavailable inference stays unclassified.

Classification runs asynchronously using the analyst provider/model even when
conflict analysis is disabled by `analyst.enabled`. `[analytics]` controls
`classification_enabled`, `classification_timeout_seconds` (default 30), and
`max_classifications_per_day` (default 128). Matching patterns reuse labels;
classification is not a required extra model call for every invocation.

Analytics persistence excludes raw commands, arguments, environment values,
source, output, error text, and classifier prompts. The one deliberate document
it keeps is skill instruction text: when an agent successfully reads a `SKILL.md`
under a `skills/` directory, the companion sends that manifest (at most 64 KiB of
UTF-8) and a display path that is repository-relative or starts at the folder
owning `skills/`, never an absolute client path. Nexus keeps only the newest
version per project and skill with its SHA-256. Do not put secrets in skills. Enrichment temporarily uses
bounded, locally redacted input and may send it to the configured provider;
redaction is best effort and custom identifiers can remain. Disable semantic
classification when that provider boundary is unsuitable. Keep inventory
descriptions and persisted category/purpose labels generic and free of secrets.

## Inspect evidence and counting semantics

Open the authenticated web interface through `nexus web` or the Compose service.
Tools provides **Activities**, **Capabilities**, and **Opportunities**.
These views and the skill invocation counts in **Skills** use rolling
seven-day observations. Open a counted skill to read its latest captured
manifest. For agent reads, call `nexus_analytics` with one of these actions.

```json
{"action":"summary"}
{"action":"commands","category_id":"files.read"}
{"action":"skill","name":"code-architect"}
{"action":"catalog","offset":0,"limit":32}
{"action":"opportunities"}
{"action":"categories"}
```

`commands` breaks one category's operations down by concrete command or tool
name (for example `rg` versus `grep` within code search), each with a complete,
zero-filled grid of 28 six-hour bins over the rolling window; names beyond the
top 20 fold into a final `other` series. `skill` returns the newest captured
`SKILL.md` text in the selected scope even if it was captured before the rolling
count window. An unchanged manifest keeps its original capture time. Use this
as guidance text and the associated usage records as activation evidence. If
no text was captured, Nexus can still return an inventoried description.

Set `project_id` on a scoped read when inspecting a particular project. Omitted
scope follows the configured transport's read binding. Use `next_offset` to
page catalog and implementation examples. `nexus_usage` exposes the seven-day
tool, script, and skill counts and the service's received, recorded, and
dropped capture counters.

Report invocation counts separately from identified operations: one call may
contain multiple operations/categories, and a parent with observed child calls
does not contribute duplicate activity operations. Supplied and improvised
implementations in the same category are leads for review, not proof that one
could replace another. Missing completion is not success, unknown availability
is not zero use, and historical private arguments cannot be reconstructed.

Inspect provenance, classification model/policy, coverage, truncation, and capture
health before drawing conclusions. A useful handoff identifies concrete repeated
work, the observed supplied alternatives, and what evidence is missing. Verify
both a named script and an inline operation, inventory with a genuinely unused
tool, and unavailable capture that preserves the workload.

## Internal hooks

Use `usage.observed` to react to capability outcomes, or `analytics.call` and
`analytics.action` for observed calls and individual operations. Filter by the
outcome to count completions separately from starts.
See [nexus-hooks](../nexus-hooks/SKILL.md) for event schemas and trigger
configuration.
