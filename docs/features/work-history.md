---
feature: work-history
---

# Work history

Tool-operation enrichment correlates exact project/session/invocation identities
through indexed analytics lookups (schema V24). A small dashboard projection must
not rescan unrelated calls and actions for every visible host session.

Nexus records caller-owned work sessions and nested activity attempts through
immutable observations. A logical work session spans prompts, host sessions,
repositories, PRs, and delivery environments. The caller owns execution and
completion criteria. No recording action runs a command or promotes a release.

## Why

Host sessions, tool counts, and final CI conclusions do not explain which tests,
reviews, retries, and descendants contributed to delivery or where elapsed time
went. Durable parentage and source boundaries let callers reconstruct that
history without assigning invented durations to missing observations.

## Data flow

```mermaid
flowchart TD
    C[Caller or deterministic hook] --> V[Typed validation and bound provenance]
    V --> O[Append immutable observations]
    O --> D[(SQLite or PostgreSQL)]
    D --> P[Derive hierarchy and disclose conflicts or gaps]
    P --> Q[Bounded queries and portable export]
    Q --> U[CLI, MCP and read-only web waterfall]
```

`src/work_history` defines the closed typed event, relationship, query, and
response contracts. `Store::work_command` publishes bounded atomic batches and
serves list, detail, child timeline, events, and reference-preserving export.
Nexus binds project and submitter provenance, distinguishes occurrence and receipt
times, and accepts out-of-order events and unresolved references. Identical event
IDs replay with the original receipt; changed immutable content is rejected.

The hierarchy has one structural parent, with separate membership/dependency,
retry, delegation, evidence, Git revision, and external links. Descendants inherit
work-session membership without adopting the host session's lifetime. Shared
executions retain one activity identity and can join multiple work sessions.
Internal links resolve within the bound Nexus project. A caller can record a
`linked` observation with an `evidence` relationship and a target
`{"kind":"execution_run","id":"RUN_UUID"}`. The Hooks run detail displays
project-scoped work subjects that have recorded that link. Repositories configured
with the same project can share the tree; distinct Nexus projects retain external
references until a caller explicitly imports evidence into the chosen scope.
Conflicting parents, timing reports, and correction branches stay explicit.
Corrections must retain subject and event family and have acyclic ancestry.
Missing boundaries, late links, and history limits never imply a finish.
The default list contains work-session roots. The separate `activities` query
provides a secondary flat search with kind, environment, repository, host-session, and
outcome filters on the same invocation, retaining parent and work-session links
for drill-back. A root list rejects activity-kind filters rather than presenting
a misleading empty result. Other root filters match recorded root attributes;
they do not claim to search descendant metadata.

Timing preserves exact decimal nanosecond text plus measurement method and clock
identity. UTC source timestamps and server receipt timestamps remain distinct.
Nexus does not subtract unrelated process clocks, clamp negative wall-clock
durations, infer unobserved work, or sum nested activity durations as total effort.
An optional typed source clock can establish a shared OS monotonic clock domain
across native hook processes while each producer retains its own identity.
When an exact reported duration is absent, matching producer identities can
provide a qualified `wall_clock` interval. Different producer identities retain
unknown elapsed time with a clock-domain gap. Original UTC boundaries remain
available regardless of whether a numeric duration can be derived.

SQLite and PostgreSQL V13 migrations retain authoritative observations plus
rebuildable subject/link indexes using Diesel's typed DSL. Portable format five
adds observations; versions two through four remain readable. Import rebuilds and
validates indexes from the original observations. Work-only imports preserve the
original source receipt and bind a new importer receipt separately.
Imported source reports retain previously accepted late graph conflicts rather
than rejecting history because all endpoints now arrive in one batch. Input and
receipt validation, immutable identity conflicts, and conflicted projections
remain in force; source provenance is a reported assertion, not impersonation of
the current authenticated submitter.

Ordinary pages have at most 64 items and retain a receipt-time cutoff that
excludes newly observed subjects. Session/activity metadata, derived hierarchy,
and filter results are live projections: later reports and corrections to an
existing subject can change subsequent pages. Raw event/export pages freeze the
immutable event population at their receipt cutoff. Time-window filters use the
currently known source start, or the first received observation's source time
when no start is known. Missing host-session context is attributed to the active
declaration's submitter, never an arbitrary later reporting actor.
Imports use that declaration's retained original source actor for this fallback,
while keeping the current importing actor separately in the receipt. Individual
observations have a 16 KiB bound; atomic submissions contain at most 64 records.
Detail exposes bounded original observations with explicit truncation. Projection
limits are disclosed as gaps rather than selecting an outcome from partial data.
Names, arbitrary environment labels, and bounded metadata describe observed work;
automatic capture does not retain raw arguments, prompts, outputs, or environment
values. Intentional evidence links use the existing Git-first eval artifact policy.

See [design and acceptance criteria](../design/workflow-history.md) for delivery,
instrumentation, and web inspection behavior.

## Automatic capture and caller integration

`nexus setup` installs the `nexus-work-history` skill and integration reference
for Codex and Claude. They explain this feature's intent and caller-owned
execution boundary, identity/lineage, direct versus automatic recording,
script/Git-hook wiring, provider import, and inspection of gaps. Setup packages
the canonical shell and GitHub helpers with that skill, so an integrating repo
does not need a Nexus source checkout. See
[the skill source](../../skills/nexus-work-history/SKILL.md).

The companion records prompt, pre/post-tool, and session-end callbacks beside the
caller. Native command adapters additionally capture supported request/turn,
stop/interruption/error, and child-agent boundaries. Source methods identify
callback observation rather than exact model execution. Tool IDs and parent IDs
retain host identity. A dispatch response is distinct from child execution;
polling an asynchronous execution does not start another attempt. Session end
closes an automatically host-owned root with unknown task success; explicitly
shared logical roots and descendants retain their own lifecycles. The installed
[host adapter reference](../../skills/nexus-work-history/references/host-adapters.md)
defines supported fields, explicit context handoff, verification, and remaining
source gaps. Script classification does not manufacture execution intervals.

`runtime::work_capture` owns metadata-only delivery and `nexus exec` reuses the
existing process wrapper. `exec --kind NAME --name LABEL --work-session ID
--parent ID -- COMMAND` records a named interval, preserves child stdio/status,
and measures elapsed time before attempting telemetry delivery. It propagates
work/parent/host/agent/model context to child processes. Optional
`NEXUS_WORK_ENVIRONMENT` is an explicit caller environment label.

Context construction decodes a supplied handoff once and resolves precedence as
returned values. Explicit work/parent values win over inherited values. Native
hook context retains its supplied host, agent, turn, and model; command context
can fill missing identity from the handoff. Active-host defaults preserve bound
host and executor identity and fill only absent work, parent, turn, and model
fields. A missing handoff preserves ordinary defaults; a malformed one preserves
those defaults and marks `invalid_context_handoff` rather than guessing identity.

The local outbox lives beside the configured SQLite database; remote clients use
an endpoint/project-keyed directory under the user's local data directory.
`NEXUS_WORK_OUTBOX_DIR` can explicitly select another directory. Directories and
files use owner-only permissions. Pending, rejected, and recent acknowledged
metadata share a 256-entry/8 MiB payload cap; individual entries are at most
64 KiB. Producers within one process share a writer ownership lane so a slow
durable file sync cannot make sibling producers exhaust the external lock
deadline. Flush and health observers return busy instead of waiting for that
lane; filesystem lock acquisition against another process remains bounded at
50 ms. The host callback still returns within its foreground capture budget.
Capture admission uses a bounded process worker instead of silently skipping
concurrent callbacks. The foreground wait is bounded; receipts distinguish
durable enqueue, pending persistence, rejection, and loss. Hook permission remains
independent of capture receipt. Offered/queued/duplicate/lost boundaries, rejection
reasons, source identity, and latest capture/delivery timestamps have a separate
bounded metadata ledger; process fallback counters disclose failures to persist
that ledger. Invalid adapter transport increments a separate metadata-only
rejection counter; it is not an accepted observation or a retained quarantined
record. Recent acknowledged boundaries are evicted first, followed by the oldest
quarantined entries; pending observations are never evicted. Retained quarantine
entries keep owner-only permissions. The recent acknowledgment journal
allows duplicate host callbacks without inventing new occurrence timestamps;
transport retries always reuse the exact original bytes. A very late duplicate
outside that journal is reconciled with an exact project-scoped observation
lookup. A pending reconciliation phase survives companion restarts, allowing
slow services to perform the conflict response and lookup in separate bounded
flush attempts. Body-identical automatic callbacks reuse accepted evidence; changed
terminal outcomes remain conflicts, including while the original local receipt
is still cached. Outbox keys include the canonical Nexus project binding;
different projects can retain the same host observation ID without colliding.
Existing pending payloads remain deliverable without filename migration.
Explicit historical `host_source_boundary` timestamps remain authoritative:
after receipt eviction, replay the original canonical observations rather than
regenerating an earlier container from a later source event.
Corrupt/permanently invalid/conflicting entries are quarantined, while
retryable service failures remain pending. The workload always continues.

`work health` exposes queued/rejected/recent counts, byte size, oldest queued
observation, known capacity losses, and the persistent cumulative
`rejected_evicted` count. Eviction limits local rejection retention; it does not
change accepted historical facts or retry an executed workload. `work flush`
attempts a bounded batch; active clients retry every 30 seconds and cancel that retry worker on client
close. No background client means no automatic delivery. These health facts
cannot prove that every external host event reached the companion.
Short-lived `exec`, `review-commit`, and Git-hook producers wait up to 1.5 seconds for their
admitted local capture jobs before final delivery and exit. This prevents normal
pending jobs from being killed by immediate process teardown. The wait occurs
after the measured workload finishes, preserves its status/output, and does not
extend the generic lifecycle callback budget; a timed-out wait still makes no
durability promise.
The `nexus_capture_health` MCP tool exposes this local companion's capture health
even when the history service is remote. A direct service MCP connection reports
local capture as unavailable. These local counters are distinct from the
selected project's accounting; one producer's health cannot prove global coverage.

Repository validation has named check intervals and concurrent review workers
retain their review-group parent. A wrapped `git commit` passes a generated
operation ID through `NEXUS_COMMIT_OPERATION_ID`; pre-commit records candidate
Git metadata and post-commit attaches the resulting full revision to that exact
attempt. A bare Git invocation does not provide this enclosing ID, so its hook
intervals remain observable without fabricating the commit association. Hook
failures never convert an otherwise successful workload to a telemetry failure.
Invoke the Git-hook command synchronously so its bounded persistence drain runs
before the hook process exits; backgrounding it provides no capture guarantee.

The local GitHub snapshot adapter preserves exact run/attempt/job/step identity
and source timing, with status observations where exact boundaries are absent.
Canonical activity declarations retain provider identity; separate membership
links attach shared CI work to multiple work sessions. Names, URLs, status, and
other metadata observed later remain timestamped metadata milestones instead of
conflicting declarations. Missing source boundaries use an explicitly labeled
metadata observation time and never manufacture a start or finish. Completion
reports remain stable when a start arrives later; exact source UTC boundaries
allow Nexus to derive a qualified wall-clock duration. The workflow head SHA is
labeled as provider-reported metadata, not proof of the checked-out revision.
Snapshots exceeding 64 observations use `--output-directory` to write complete
record files bounded to 64 observations and 768 KiB each. Default stdout mode
fails clearly when more than one file is needed; it never silently drops work.
It does not poll providers or control CI. See the
[caller integration examples](../../examples/work-history/README.md) for scripts,
Git handoff, arbitrary environments, and later source reconciliation.

## Internal hooks

Enabled [internal hooks](hooks.md) receive facts from newly committed Work
observations. Exact retries, historical imports and index rebuilds publish no
new facts. The subject is the work ID and the record is the observation ID.
`work.observed` exposes the subject scope and event family, such as
`activity.queued` or `session.finished`. `work.finished` carries the observed
outcome, including `unknown`. These facts omit names, prompts, arguments,
output, free-form labels and assessments.

`work.activity_started` requires an activity declaration and an unambiguous
`started` observation. A late declaration retains the start observation's ID
and occurrence time. The state is the normalized activity kind, with `shell`
for known shell tools including Bash and `exec_command`, explicit shell
activities, and command or script declarations with recognized shell names or
file extensions. Explicit wait and container roles take precedence.

An elapsed hook rechecks the original start, activity kind and completion
evidence in the same project before queueing work. A finish, a conflicting
boundary, or a finished declared work session suppresses the deadline. A
native tool invocation also checks its host session activity. An absent finish
is a reason to investigate. It does not establish process liveness or prove
that an asynchronously launched child is still running.

## Recording and retrieval

Delivery coordination reuses work actor/session identities and revision
references, while owning its durable contribution lineage, PR responsibility,
watch health and remediation state. Existing `produced`/`deployed` work links
remain caller evidence. A commit operation producing a revision identifies the
integration operation; it does not establish authorship of every staged hunk.
Delivery watches poll independently of lifecycle hooks and retain their own
refresh health. See [delivery coordination](delivery-coordination.md).

`nexus work open`, `start`, `finish`, `milestone`, and `link` record caller facts;
`record FILE` accepts `{format_version:1,observations:[...]}` with `-` for stdin.
`list`, `activities`, `show`, `timeline`, and `events` retrieve bounded history.
`export FILE` and `import FILE` exchange checksummed work-only JSONL bundles;
these differ from the database-wide portable format-five stream. `schema` prints
the `WorkAction` contract used by the `nexus_work` MCP tool. CLI `show` maps to
MCP `get`; recording conveniences submit the corresponding typed observations.

The authenticated Work history view starts with average or total elapsed time
by activity kind for sampled harness sessions. Pick a session to open a
scrollable execution tree of its retained descendants. Time runs down from
the earliest retained source boundary, and individual activities branch
right at observed admission or start. Parallel work has distinct lanes.
Filled ribbons show qualified execution, dotted ribbons show observed waiting,
and hollow dashes show unknown intervals. An open boundary marks an execution
whose finish was unobserved.

Use Fit, zoom, or pan to inspect the tree. Select an activity for its label,
kind, recorded elapsed time, outcome, and operation evidence. Exact source
times, executor, parentage, and capture gaps remain available in source
reads. The legend distinguishes kind families independently of titles.
Use the paginated CLI and MCP source reads for additional filters, hierarchy,
links, and immutable observations. See [web observability](observability-ui.md)
for the read-only inspection and authentication boundary.

## Visual duration reads

The `dashboard` action of `nexus_work` reads project history without treating the
first ordinary 64-item page as the population. It returns duration statistics,
daily session statistics, daily activity-kind statistics, selectable session
summaries, and optional `work_session_id` descendants. Means divide by
`known_count`, with all sampled records separately counted. Conflicted or
unavailable durations do not become zero. Valid reported durations retain their
source method/clock in the accompanying summaries; derived intervals use the
shared qualified source-clock or same-producer timing rules.

Session interval sums and activity inclusive interval sums have different
meanings. Nested and parallel activity intervals overlap; their sum is neither
effort nor a reconstructed prompt-to-production duration. Shared activities are
counted once per identity within the selected scope. Source dates use UTC start,
or first source occurrence when no start is known. Repository/environment and
other list filters remain available through CLI and MCP source reads.

Project scans select up to 4096 recent roots and at most 8 MiB of projected
summary payloads. The all-origin overview samples up to 4096 activities
independently, so it can count unlinked work. With `occurred_after`, the
candidate window filters and orders by source occurrence time. Otherwise
the query orders by receipt time.

A harness root has recorded work only when its membership index contains an
activity whose kind is not a host container (`host.session`, `request`,
`host.turn`; captured with `nexus.accounting.role=container`). Harness roots
without such an activity, typically provider processes that only produced a
session, prompt and response envelope, are omitted from `sessions`, session
duration statistics, daily session statistics, and activity statistics in both
origins. `hidden_session_count` reports how many scanned roots were omitted. The
rule is a read-time view over the rebuildable membership index (including
membership a later correction moved away); no observation is deleted, and an
explicitly selected hidden root still returns its detail and waterfall.
Caller-owned roots are never hidden by this rule.

The harness overview samples activities by membership in the visible roots,
whole roots at a time and newest root first, until their combined distinct
members would exceed 4096. If the newest root alone exceeds the budget, its most
recently received 4096 members are used. `activity_session_count` is the number
of distinct roots whose members feed the activity statistics, so a reader can see
that "where time goes" describes those sessions rather than every scanned root.
Other roots' newer operations cannot displace older harness work, and partial
session coverage is disclosed with `activity_session_limit`. Each activity-kind row
carries `accounting_role`: the shared `nexus.accounting.role` of its activities,
or `mixed`. Container kinds envelope other work: for Claude and Codex native hooks
`request` and `host.turn` share the prompt-submission and response boundaries, so
their intervals are identical by construction rather than duplicate records.

Session duration is the qualified host-session interval, from host start to an
observed end, and includes idle time between prompts; a host left open for days
reports days. Each `sessions` row therefore also reports `request_count`,
`timed_request_count`, and `active_seconds`, the sum of its qualified `request`
intervals (human prompt submission to the host's response boundary). Active time
is known only when every request in the root is timed and conflict-free;
otherwise it is unknown rather than a partial sum. `active_duration` and the daily
`active_known_count`, `active_total_seconds`, and `active_average_seconds` apply
the same rule per visible root and UTC session date. Request lookup covers at
most 4096 requests of visible roots, disclosed with `request_limit`. Requests are
not separate from or additional to session duration; they are the measured
subset of it in which the host was responding. Selecting a session separately traverses its
resolved descendants with the same count/byte bounds and at most 64 candidate
pages of 64 rows (including stale/corrected links), so unrelated newer work
does not hide an older session's tasks. Existing 1024-observation/lineage projection
limits still apply and remain visible as gaps. Display lists cap at 512 sessions
(512 KiB) and 512 activity summaries (128 KiB). The separate compact waterfall
retains up to 4096 interval nodes within 512 KiB. It prioritizes each operation's
most recent known queue/start/finish time, retaining its recorded ancestors before
the operation so display bounds preserve available parent context. Missing times
remain unknown and cycles remain source conflicts; retention does not infer
causality or change accounting totals. Daily/session-kind charts have separate
encoded-byte bounds. `truncated` and notices disclose source versus display
limits, and aggregate counts retain the scanned population when rows are
omitted for display. A final serialized response bound protects the remote 1 MiB
transport limit. No bounded read claims complete capture of external work.

Read operations reuse project-scoped lineage links within one operation, bounded
to 4096 cached subjects and 8 MiB of encoded links and diagnostics. Cache capacity
falls back to ordinary reads without changing projection coverage. The cache
never spans writes or requests. Summary reads avoid bounding and encoding detail
evidence that the caller did not request.

Dashboard and timeline reads prefetch at most 1025 observation rows for a
64-subject page, retaining at most 8 MiB of encoded complete groups. A group cut
by that row limit, or excluded by the cache byte limit, uses the ordinary bounded
subject read. The lineage cache also reuses up to 4096 subject-existence checks
inside its existing 8 MiB budget. These are read optimizations, not new source
coverage limits; unknown finishes and projection gaps remain explicit.

The same page reads child-presence flags with one project-scoped distinct-target
query, bounded to 129 scope/identity pairs for at most 64 requested subjects.
Session membership and activity parent edges retain their distinct meanings.


Selected-session accounting comes from the shared MCP and browser dashboard projection. `occupied_wall` is the clipped union of qualified queue intervals
and intervals explicitly labeled `nexus.accounting.role=execution` or `wait`; containers and unknown roles
cannot make work look fully attributed. `unobserved` is the remaining qualified
session interval, with exact UTC gap boundaries. It is not inferred idle, model
response, reasoning, or CPU time. `inclusive_execution` retains exact decimal
nanoseconds across all timed activity identities, including nested containers.
`worker_occupancy` unions intervals per explicitly declared executor and then
sums workers, preserving parallel occupancy and background work beyond the root.
`queue_wait` sums qualified queue-to-start durations separately; parallel queues
can overlap, so this sum is neither occupied wall time nor worker occupancy.
Summaries retain `queued_at` and qualified `queue_elapsed`, and coverage counts
queued and timed queues separately. These measures have separate definitions
and cannot substitute for one another.
Missing starts/finishes, clock/graph conflicts, unknown roles/executors, unresolved
parentage, source/display limits, and unavailable capability inventory qualify
the results. Missing inventory never becomes a claim of complete capture.

Session-title milestones preserve the host's actual display name and rename
history in source-time order. Automatically owned roots follow that host name;
shared logical work titles remain caller-owned. Coordination session rows resolve
the same exact project, host agent, and full session ID. Codex title reads use
metadata-only `thread/read` without resuming; Claude title reads use bounded
exact-session title metadata. When no host name is available, projection reads a
harness root whose title is still the generated `<host> session <id>` placeholder
(or the legacy `Observed agent work`) as `<host> · <worktree directory>`, for
example `claude · ui-review-11-2`. The host session ID remains in
`context.host_session_id` and every row keeps `started_at` and, once observed,
`finished_at`. Without a known worktree the explicit host/ID label remains.
Stored observations and the indexed title are unchanged.

Nexus's own provider processes (commit reviewers, memory consolidation, analysts,
triage, classification, and Codex title reads) carry `NEXUS_INTERNAL_PROCESS=1`.
Their host-event, session-end, and MCP lifecycle callbacks record no work capture,
coordination, or analytics and still exit successfully, so they never become
harness roots. Roots captured before this guard remain stored and are hidden by
the recorded-work rule above.

Private health and outbox metadata reads open without blocking and reject
nonregular files before decoding, so a named pipe cannot stall capture or its
health inspection. The health ledger shares private bounded reads and atomic
publication with the other runtime metadata. Its independent lock name remains
distinct from the outbox writer lock so accounting can run while that writer is
held.

Optional model hints can be missing or empty in native host templates. Empty and
whitespace-only hints decode as unknown at lifecycle, native event, explicit
handoff and work-context boundaries. Nexus preserves nonempty model names and
does not choose a replacement. Retained handoffs with an empty model preserve
their exact session, parent and request identities when read.

Invalid automatic captures remain quarantined by default. After fixing the
rejection reason, `nexus work retry-invalid --dry-run` previews the configured
outbox, and `nexus work retry-invalid --limit 128` explicitly requeues a bounded
selection. The limit is between 1 and 256. Payload bytes, observation identities,
timestamps and provenance remain unchanged. Other project outboxes, conflicting
observations and corrupt inputs are not selected. `nexus work flush` then attempts
normal authenticated delivery; receiver validation and idempotency still apply.
This recovers retained evidence without rerunning an agent workload. It cannot
reconstruct evidence that was never captured or was already evicted.

Empty optional child-agent hints in tool callbacks mean that no child executor
was supplied. Those callbacks retain their ordinary turn parent and known host
executor; they never create an identity for an empty child. Historical work
records decode blank optional executor hints as unknown, preserving source IDs,
timestamps and parent references. Required record and parent identities remain
strict. Explicit recovery can therefore accept retained declarations without
inventing executor evidence or repairing historical parentage by inference.

Before producer exit, admitted capture gets at most 1.5 seconds to persist, and
delivery shares a bounded shutdown window. Ordinary producers use a two-second
window; session-stop delivery uses the remaining lifecycle response budget.
Slow acknowledgments can therefore drain retained and final records without
repeated 250 ms cancellations. An unavailable service or an excessive backlog
can still leave durable records queued; shutdown does not claim their delivery
or infer missing timing. Validate completed activities in every visited project
namespace when checking cross-checkout capture.

When coordination routes a tool callback into a different project's namespace,
its exact turn parent can remain in the origin project's history. The target
view retains an unresolved-link qualification rather than copying or guessing
that parent across project boundaries. The tool's own start, finish and elapsed
evidence remain independently recorded.

Delivery batches adjacent cached observations only when their complete caller
contexts match, using the existing transactional work-record API. A batch stays
within the bounded pending page and 64 KiB of source envelopes. Original cache
bytes, observation identities, clocks, timestamps and producer provenance stay
unchanged. Paired host-activity and logical-session finishes can therefore arrive
together within one RPC deadline. Rejected batches fall back to the existing
individual validation and callback-reconciliation path, preserving valid
neighbors and quarantining invalid evidence. Uncertain batch delivery retains
the original entries for idempotent retry.

The dashboard query accepts `session_origin: "host"` to select automatic harness
roots by their recorded `nexus.capture.host` adapter metadata. Omitting the field
keeps all caller-owned work sessions available. The browser requests harness
roots by default. CLI and MCP source reads retain standalone commands, shared
logical work, and unlinked activities. The overview samples roots independently
from operations. A known session ID opens the session and its retained
descendants even when its root falls outside the overview window.

Outbox inventory visits the complete retained directory before reporting health
or choosing delivery candidates. Delivery retains only the oldest sixteen pending
boundaries in memory per page; settled eviction and invalid retry also use bounded
windows. Hidden control files and context directories cannot conceal pending
records or defeat admission limits. Legacy oversized queues remain visible and
drain without deleting pending evidence; new admission stays bounded while the
retained pending population exceeds capacity.

Claude `SessionStart` command capture appends only `NEXUS_AGENT` and the exact
`NEXUS_HOST_SESSION_ID` to the host-provided `CLAUDE_ENV_FILE`. Later commands can
resolve current parent context through the exact bridge rather than retaining a
stale startup turn. Export preserves existing file contents, quotes identity
values literally, and refuses symlinks, nonregular files, other owners, or shared
write access. Missing export support leaves explicit handoff available. Export
failure does not prevent work capture or block the host; explicit ingestion
reports `environment_handoff: "unavailable"` separately from capture health.

Claude starts MCP servers before `SessionStart` runs, so a Claude MCP companion
never sees that export. With no `NEXUS_HOST_SESSION_ID` or `NEXUS_WORK_CONTEXT`,
it binds to Claude's own `CLAUDE_CODE_SESSION_ID`, so its calls (a remediation
acknowledgement in particular) carry the same session the prompt hook delivered
to. Codex and agy export no session variable to MCP servers, but stamp every
tool call's `_meta` with the thread or conversation that made it
(`x-codex-turn-metadata.session_id`, `antigravity.google/conversation_id`), the
same identity their hooks report. The companion binds each request to that
declaration, which outranks the process identity because one companion may serve
several host threads; only the named host's own key is read. Hosts that declare
neither keep the generated `mcp-` session.

V16 adds a rebuildable `has_host_capture` candidate index to work subjects and
receipt-order indexes for independent root/activity reads. Backfill examines only
retained session observations carrying host adapter metadata; original source
observations remain unchanged. The candidate flag is monotonic across retained
reports, while canonical projection still decides whether a corrected root is
host-owned. Thus standalone roots do not consume the harness window, and a
corrected-away host label does not falsely display as current ownership. Imports
rebuild the hint from the original observations.

For explicit backlog recovery, `nexus work flush --limit 256` selects up to 256
retained boundaries within a 1 MiB payload window and a ten-second delivery
budget. Repeat while queued work remains. Ordinary automatic flush keeps its
sixteen-record window and 250 ms network budget. Both paths retain uncertain
acknowledgments for canonical receipt reconciliation and never rerun workloads.

After an explicit recovery pass drains pending work, normal settled-receipt
retention is reclaimed before returning health. This restores bounded admission
for subsequent callbacks without removing pending observations or authoritative
server history. Legacy receipt reclamation can take additional filesystem time
beyond the network delivery budget.

Legacy companion roots that predate capture labels retain harness ownership when
their original Nexus producer, recorded Codex/Claude actor and exact deterministic
host-root identity agree. Import uses the retained original actor. This is source
identity evidence, not a title or nearby-activity guess. The candidate migration
includes these legacy reports; canonical metadata derives the host marker from
active opening observations. Standalone `nexus-cli` command roots are excluded.
No source event, historical parent or timestamp is rewritten.

## Execution flow evidence

Compact interval nodes retain server-owned `execution_qualified`,
`accounting_role`, `executor`, `call_mode` and
`returned_at`, plus source conflicts and gaps. `nexus.flow.mode` in the activity's
declaration context or an `Invocation observed` milestone may be `synchronous` or
`asynchronous`; absence stays unknown.
Native pre/post-tool callbacks describe a synchronous *invocation*, including a
launcher that returns while its worker continues separately. Its observed finish
is the tool result return, never a finish of the dispatched worker. An asynchronous
activity's `Result consumed` milestone supplies its return timestamp independently
of execution completion. Multiple distinct return timestamps remain a conflict.
The chart requires qualified boundaries and resolved parentage before showing
returns; completion alone is never a background join.

Native capture reuses the usage classifier's known CLI-operation names to add a
`Tool operation observed` milestone (`nexus.tool.operation`). It retains at most
three names, such as `cargo test` or `git diff`, without command arguments, paths,
outputs, or unrecognized program names. Projection appends a single unambiguous
operation description to the original tool name. Historical generic labels stay
generic; they are not reconstructed from missing inputs.

Execution roles describe observed intervals, not CPU utilization or model tokens.
The browser subtracts observed synchronous call waits from their caller's ribbon.
Explicit same-executor execution/wait children may qualify parts of a container;
all other container time remains unknown. Existing aggregate accounting definitions
and immutable source observations are unchanged.

Work projections reuse the existing Tools operation records by exact
project/host/session/invocation identity. `operations` preserves concrete names,
category IDs and names, descriptions, and deterministic/inferred evidence; no
command is reparsed or classified again during a read. This works for legacy
native callback records as well as new captures. Reads retain one bounded
session cache (8192 operation rows / 4 MiB), disclose truncation, and omit a
partially fetched invocation. Native companion tool callbacks establish a
synchronous invocation even when they predate the explicit mode milestone;
caller-authored activities and background worker completion do not establish it.
Analytics receipt timestamps never fill missing source start or finish times.

An execution with no observed finish has an open boundary marker and a
`finish unobserved` label. It does not reserve or paint the remainder of the
session as a task duration. Container envelopes may span the observed session
horizon, retaining unknown state. Unobstructed children start 72 pixels from
their parent and collision packing adds space only where required.

New native captures also put up to three deterministic operation/category pairs
in a separate `Tool classification observed` milestone in the durable work outbox.
This reuses the same resolver as Tools and survives an unavailable analytics write;
the original operation milestone and declaration stay replay-compatible. Richer
persisted Tools classifications take precedence on reads. Compact interval nodes
include at most three operations and disclose `tool_operations_truncated`; full
activity detail retains all correlated operations. Default chart height grows
with the number of activities so a long sequence uses vertical scrolling rather
than forcing labels into dozens of horizontal lanes. UTC time stays proportional
between axis breaks. Jagged cuts shorten long observed waits between source
events, with a small amount of visible time on either side and ticks showing
true elapsed time. A qualified response followed by a prompt on the same host
also supports a break between prompts. Gaps within a pending request lack
that evidence.
The compact timeline's 512 KiB sub-budget accommodates category evidence within
the existing overall dashboard response bound; source and display truncation
remain separate. Reads never repair a missing callback using analytics receipt
times or infer model reasoning from gaps between tool calls.

Overview activity rows used only for timing statistics skip optional analytics
operation enrichment; selected timelines and activity detail retain full operation
evidence. Batched child discovery asks an indexed existence question per requested
subject, stopping at its first membership edge rather than collecting every child
before deduplicating parents. Neither optimization reduces the source population
or deletes observations and relationships.

Schema V26 covers the source-scope filter in the existing membership target index,
so exact whole-session sample counts do not fetch every membership payload.
Lookup key order and whole-root selection semantics remain unchanged.

Schema V27 indexes subject kinds so request-timing lookup does not repeatedly
scan all activity rows for each visible-root chunk, including after a cold start.
The query, membership verification, and aggregate limits remain unchanged.

The host-only overview excludes indexed container-only roots before loading
their source observations. Its hidden count covers these excluded host-index
identities, including ambiguous declarations; they still count toward the bounded
source identity scan. Explicit root selection retains full detail and activities,
and the all-origin overview retains its ordinary projection behavior.

Whole-root sampling seeks distinct member identities in root recency order and
loads at most the remaining capacity plus one overflow identity per root. Exact
capacity, duplicate membership events, whole-root inclusion, and the oversized
newest-root fallback retain their existing meanings without counting every
member of roots outside the selected window.

The browser offers rolling 24-hour, 7-day, 14-day, and 30-day Work ranges
and defaults to seven days. `work_dashboard` applies the server-computed
`occurred_after` cutoff to candidate roots and any overview activity
sample before projection. The ordered source-time indexes cover all-origin
and host-root reads. An explicitly selected session and its observed
descendants remain available for older deep links. MCP callers can supply
the same cutoff explicitly to `nexus_work`'s `dashboard` action.

### Selected-session evidence and delegation

A selected dashboard projects its session and member activities directly instead
of recomputing the overview and every unrelated root. The browser keeps its
lightweight picker population separately and loads selected-call observations
only on demand. Selected dashboard statistics cover that session, including its
root duration/day accounting and source-day fallback for a missing start. No
overview roots are omitted or counted as hidden in a selected response; project overview truncation does not mark complete
selected evidence as partial. Read the overview separately for project totals.
Refresh invalidates selected evidence. Started activities use
their retained source timestamp; missing start timestamps are resolved in a
batch rather than one query per activity.

The host picker excludes roots with a currently active, unambiguous `delegates`
link from a recorded work parent. Corrected/conflicted links do not establish
parentage. Explicit child sessions remain directly addressable and linked from
parent evidence. A nested host starting a new logical session with a known
parent activity records that delegation. Names such as QA or review are never
used to guess parentage. Automatic capture continues to omit raw arguments,
environment values, output, prompts, email bodies, and file bodies; inspection
shows retained safe operation descriptions and observations only.
