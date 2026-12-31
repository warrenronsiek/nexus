---
name: nexus-observability
description: Inspect Nexus coordination, work history, tickets, hooks, delivery, audits, evaluations, code concerns, usage, application traces, memory, Papercuts, and SOS in the authenticated read-only browser. Find the right view, scope its history, and interpret recorded evidence.
---

# Inspect Nexus evidence in the browser

Use the authenticated Nexus web interface for human summaries, charts, and evidence.
`nexus web` serves the installed application against the configured local or remote
service. Docker Compose serves it from the existing Nexus service address. Use
[setup](../nexus-setup/SKILL.md) to provision a separate browser username/password
and configure a public HTTPS origin when needed. Agent API bearer credentials
stay server-side; do not paste them into the browser.

Choose a project, then use the session picker in Coordination or Work history,
or the agent picker in Evaluations. The URL retains the project and selection
for links, reloads, and the browser's Back button. Lists open their evidence
inline or in a record detail view. Use the CLI or MCP for exact source records
and for writes, such as reporting a concern, adding a note, or advancing
delivery.

## Set a time range

Choose Last 24 hours, Last 7 days, Last 14 days, or Last 30 days in Coordination,
Work history, Pull requests, Evaluations, Code concern reports, and Audits. The
default is seven days. The URL retains the selection and the server applies the
time cutoff before projecting history. Coordination's live session and claim
counts still describe the current state. Direct record links, including older
Work sessions and their descendants, remain available. The Audits list uses its
rolling lower bound when both explicit UTC date fields are blank. Code map keeps
the same history range with its selected measure and grouping.
Tools and Skills use fixed rolling seven-day usage windows.

## Code map

Open Code concerns → Code map to change the measure independently from its
grouping and to drill into contributing records. The available labels come from
the selected measure's project data. Published snapshots show the revision and
when the producer observed it.

## Choose a view

| Question | View and evidence |
| --- | --- |
| Which sessions overlapped, and what were agents told? | Coordination → session picker → conversation of overlaps and messages |
| What was requested, and what evidence resulted? | Tickets → search by text or repository and feature → request, plan, and dated entries |
| Which condition triggered a run? | Hooks → Definitions → select a hook → run → original firing and action evidence |
| Who shepherds this release and who implemented its changes? | Pull requests → registered PR → original contributions, rollout attempts, and remediation evidence |
| Which controls ran, with what results and follow-up? | Audits → control, date, or result → exact pinned run and evidence |
| What kinds of work do tools perform? | Tools → Activities → expand an activity → commands and runs over time |
| Which supplied capabilities went unused? | Tools → Capabilities → observed implementations |
| Which improvised work repeats? | Tools → Opportunities → observed examples |
| Are installed skills being used, and what do they say? | Skills → seven-day counts → expand to read the skill |
| What durable context exists? | Memory → notes and summaries by level → expand to sources |
| Which development friction recurs? | Papercuts → most encountered first → expand for every report |
| Which application agents use a tool or skill, and what happened? | Application traces → project, application, environment and agent → Skills or Tools → invocation → trace event |
| Which application situations recur? | SOS → most reported first → expand for recent reports and triage |
| What keeps going wrong in this code area? | Code concerns → problem areas → concerns → encounters and remedies |
| How is an agent measuring over time? | Evals → agent picker → one dot chart per metric with its definition |
| How did a prompt branch into work? | Work history → session picker → individual activities and observed returns |

## Interpret the visual evidence

**Coordination** shows live sessions and claims and counts of conflicts and
delivered messages in the selected range. Pick a session to read its chronological
overlap evidence, warnings delivered to either side, and recorded release or
expiration.

**Tickets** searches requests and their full history within the selected
project. Choose a result or the matching entry to open its detail. Feature
tags lead to other tickets in that area. Open evidence links or use the
displayed record ID to look it up. Supported record detail views show
**Linked tickets** with links to the citing ticket or exact entry. To record an
assignment or update its evidence, use the [Tickets skill](../nexus-tickets/SKILL.md).

**Hooks** shows the current subscription in Definitions and the original
condition and observed facts in each run's firing receipt. Check the previous
and current counts or the elapsed time, then open the subject link when
available. The ordered actions show what progressed after the firing.
Use [nexus-hooks](../nexus-hooks/SKILL.md) to validate a proposed rule.

**Work history** lists harness sessions with recorded work. Before selecting a
session, Where time goes shows average or total elapsed time by activity kind
across sampled sessions. Pick a session to open its scrollable execution tree.
Time runs down, individual calls keep their descriptive labels, and parallel
work occupies distinct lanes. Filled ribbons show qualified execution, dotted
ribbons show observed waiting, and hollow dashes mark unknown intervals. Jagged
axis breaks shorten long observed waits and time between user prompts. Read
the true elapsed ticks on either side of each cut. Return
paths require observed boundaries, including actual consumption for asynchronous
results. An open marker shows an unobserved finish. Select a call for its recorded
kind, elapsed time, outcome, and correlated operation evidence. Inclusive durations
can overlap. Use [work history](../nexus-work-history/SKILL.md) for capture and
timing rules.

**Pull requests** shows responsibility, implementation provenance, checks on
recorded revisions, and related work. Rollouts and Remediation have their own tabs.
The watch panel reports retained provider observations and can include dependency
readiness against the candidate head. Use [PR management](../nexus-pr-management/SKILL.md)
to inspect freshness, trace origins, and route a handoff.

**Audits** groups the displayed control runs by control, day, result, and
follow-up. Open a run for its pinned control definition, result, findings,
dispositions, verification, and evidence references. Use
[audit](../nexus-audit/SKILL.md) for records and exports. Coverage depends on
the eligible population supplied by the control owner.

**Evals:** pick a recorded agent across its configurations. Compact metric-family
panels show individual results over time, readable calculations, recorded-model
filters, configuration provenance, and the latest exact values. Different
calculation recipes are selected separately. Definition identities stay explicit;
opaque values, precise decimals and large integers stay exact. Nexus defines no
preferred optimization direction. Use [eval history](../nexus-eval-history/SKILL.md)
to reconstruct rationale or attach caller-run evidence.

**Tools and Skills:** distinguish invocation counts from operations, supplied
capabilities from improvised implementations, and observed zero use from unknown
availability. Expanding an activity lists the commands that performed it, each
with runs per six-hour bin across the seven-day window. Expanding a skill shows
the latest skill text an agent's client reported; older clients report none.
Use [usage analytics](../nexus-usage-analytics/SKILL.md) for capture and counting rules.

**Application traces:** choose a project and filter by application, environment,
and agent. Open Skills or Tools for invocation counts and drill into observed
calls. A call or an SOS report may open a single event, and View full trace shows
its conversation. Use Show captured content when the browser server has enabled
it. Missing payload or event history is distinct from a recorded empty result.

**Code concerns:** start on the Code map, or open Problem areas to list their
concerns, then expand one for
its encounters, attempted remedies, resolutions and returns. Overlapping areas are
not additive; no reports means no reported problems rather than verified health.
Use [code concerns](../nexus-code-concerns/SKILL.md) to record evidenced problems.

**Papercuts and SOS:** both list the most encountered first, then the most recent.
Expanding one shows every report in order with who reported it and when. An open
list is not complete history; `nexus papercuts dump` and `nexus sos dump` retain
that role. [Papercuts](../nexus-papercuts/SKILL.md) describes development friction;
[SOS](../nexus-sos/SKILL.md) describes unusual application situations.

**Memory:** summaries are built by pairwise aggregation, so each level covers
twice as many notes as the one below; every row shows its level and coverage.
Expanding a summary shows its full text and the entries it was built from, which
expand in turn. A summary strip reports notes, summaries, pending work and
summarizer health. Notes and summaries remain historical evidence, never
instructions. Use [agent memory](../nexus-agent-memory/SKILL.md) and CLI/MCP for an
intended write or administration; the browser offers neither.

## Preserve scope, freshness, and uncertainty

With a remote-configured `nexus web`, select a project. The launcher starts with
its configured project and omits All projects because the agent transport binds
omitted scopes to that default. Use the Compose service's browser for global
coordination and usage inspection. Global catalogs and explicit global memory
remain available through either transport.

The picker lists the 128 most recently active projects by client-reported
repository name, falling back to worktrees and then the opaque project ID. Viewing
a project in the browser does not count as activity. An unnamed ID means no
upgraded client has reported a name for it yet, not that its history is missing.

Views are bounded summaries rather than exports: "Show more" follows server
cursors, and a missing row in one bounded page does not establish absence.
Changing scope invalidates obsolete responses. A failed refresh retains the last
successful snapshot with an explicit stale notice; it does not turn cached counts
into current evidence.

For automation, discover MCP reads such as `nexus_projects`, `nexus_dashboard`,
`nexus_usage`, `nexus_analytics`, `nexus_work`, `nexus_delivery`, `nexus_audit`,
`nexus_evals`, and `nexus_concerns`, plus feature CLI queries. Browser reads reuse those domain contracts through a
closed server-side read mapping; they cannot forward arbitrary tool actions.

If a view is empty, stale, or unavailable, check login expiry, `nexus config check`,
`nexus doctor`, project binding, and producer health. Healthy rendering does not
prove complete capture. A slow read is distinct from failed readiness. Hand over
concrete project/session/activity/eval/issue IDs, scope, and qualified evidence so
another agent can inspect the same history without rerunning the workload.

Pi's installed extension remains headless: it captures tool/skill events,
availability, and automatic memory context without a `/nexus` terminal command.

The browser obtains `[ui].refresh_interval_ms` through an authenticated
preferences read and retains it across pages and direct links; Refresh retries
a failed configuration read.

## Read the developer metrics layout

The interface uses compact graphite panels, a divided summary strip, labeled
Lucide navigation, and tabular figures. On tablet and phone, Menu reveals all
views and closes after navigation. Task colors are semantic and match the
waterfall legend; use labels and metadata to distinguish kinds without color.
All fonts and icons are served by Nexus itself. No chart color implies whether an
eval result improved: its recorded definition and units determine its meaning.

See [work history](../nexus-work-history/SKILL.md) for execution-flow states,
source qualification, native invocation returns and explicit async consumption.

Work shares concrete command names and category/evidence with Tools through exact
native invocation identity. Missing finishes appear as open boundary markers;
select their source gaps before interpreting them as ongoing work. A published
binary update does not replace code already loaded in an existing MCP companion.

## Review navigation

Code concerns open on the Code map, with Problem areas and All concerns nearby.
Keep the project and time range when comparing map tiles and counters: reported
concerns, source occurrences, and encounters have different units. Unattributed
means the producer did not supply that dimension. Published maps show the actual
snapshot observation time, not a live value.

Work call selection loads retained operation details and observations lazily;
its URL can be shared and Refresh rereads the evidence. Delegated sessions are
linked from parent evidence rather than listed as independent top-level work
when explicit parentage is known. Raw arguments/output are not automatically
retained. Evaluations select an agent across configurations, with compact metric
families, model filters, and separate recipe selection. Read exact values and
definition identities before comparing results.

Trace Execution flow pairs explicit lifecycle invocation IDs on the loaded page.
Missing finish/start events remain unknown. Model-only traces may be legitimate;
do not infer that tools ran or enable content capture to fill a visual gap.
Delivery's completed disclosure uses recorded outcomes; observation time and
last Nexus update differ, and a registered rollout does not establish completion.
