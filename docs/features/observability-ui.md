---
feature: observability-ui
---

# Read-only web observability

Coordination's event counts remain exact. PostgreSQL schema V25 supplies a compact
project-key count index so a project containing most history does not cause a
payload-table scan. Its query-plan regression uses populated, visible history;
the existing composite indexes remain available for ordered event pages.

## What this feature does

Nexus serves an authenticated browser application for Coordination, Work history,
Tickets, Hooks, Runners, Pull requests, Audits, Evaluations, Tool intelligence, Skills, Application traces, Code concerns,
Papercuts, SOS, and Agent memory. Selecting a session, metric, area, or record
reveals its evidence. The
application replaces the native and Pi terminal dashboards. Pi retains its
headless tool/skill capture, capability inventory, and automatic memory context.

The application is read-only. Memory supports browsing,
summary expansion and health inspection. Adding notes remains a CLI/MCP
operation; summary invalidation and requested consolidation remain CLI administration. Login and
logout change only browser authentication state. Viewing history never runs an
evaluation, fetches an artifact's bytes, retries work, or advances delivery.

Elm owns application state, navigation, pickers, requests, selection, and
evidence presentation. D3.js owns SVG visualizations and reports chart selection
or viewport events through Elm ports. Vite compiles and packages the application.
Static assets and a closed read API are served by the existing Nexus service and
port in Docker Compose; there is no separately versioned UI container. `nexus web`
serves the same interface using the invoking CLI's configured local SQLite daemon
or remote service transport.

The Code concerns destination includes a [code map](code-map.md). Its measure
and grouping selectors reflect project data, and a selected tile drills into
subjects or opens the contributing concern evidence.

The [delivery coordination](delivery-coordination.md) destination lists PRs and
their registered shepherds, with Rollouts and Remediation tabs. Selected records
show exact Git revisions, observed checks, original contributions and rationale,
feature/file mappings, environment attempts, and responsibility history. Contact
availability stays unknown without matching presence evidence. The watch panel
shows retained attempt/success times and failures; it does not assert that a
cached provider snapshot is current. Registration, handoff, request responses,
native messaging, Git operations, and promotion stay outside browser reads.
PR and contribution details request the project's existing coordination dashboard
for mapped paths only. The current claims/overlaps panel shows source time and
sample truncation, names counterpart sessions where retained, and links to their
Coordination views. It keeps current activity separate from contribution
provenance and preserves a labeled stale snapshot when that supplemental read fails.

The [Hooks](hooks.md#inspect-registered-hooks-and-runs) destination shows
project-scoped definitions and retained run receipts. Definitions display the
event, condition, firing policy, and routes for each internal subscription.
Filter runs by exact hook ID, source, action state, and UTC dates. A selected
run shows the original firing evidence, revision, ordered action states, and
attempt timestamps. Internal firings show the relevant counts or elapsed time
and link to the source ticket, SOS issue, papercut, or work activity when
available. A leased action can be waiting for local review or start. The
runner holds its exact approval receipt. Structured output and attempt log
pages require browser content access to be enabled on the serving process.

The [Runners](remote-connectivity.md#drain-and-inspect-runners) destination lists
registered machines for the selected project. Rows show the group, control
state, and last recorded workload contact. Expand a row to read its runner
ID, enrollment timestamp, and any certificate expiry, drain, or revocation
timestamps. The browser reads one inventory page at a time. Drain, resume,
and revocation remain explicit controller CLI operations.

## Developer metrics design

The browser follows the pinned Leonxlnx taste-skill's data-terminal app direction:
neutral graphite surfaces, compact panel headers, a divided metric strip,
readable tabular figures, quiet chart grids, and one thin blue selection rule.
Self-hosted Public Sans and IBM Plex Mono require no third-party font requests.
One Lucide SVG set supplies all navigation and control icons; visible text keeps
navigation understandable, and decorative SVGs are hidden from assistive naming.

Desktop navigation stays labeled. Below 1100px, a keyboard-accessible Menu control
expands the navigation and closes after selecting a destination. Charts and the
branching session waterfall use shared semantic CSS colors. Labels,
source-time axes, and exact metadata retain meaning independently of color.
Metric definitions, unknown values, bounded history and stale snapshots remain
explicit. See `web/DESIGN.md` for tokens, exceptions, and verification guidance.

## Why it exists

Humans need to recognize patterns across sessions and results: parallel work,
long-running subtasks, repeated remedies, changing metrics, and unused supplied
capabilities. A browser provides timelines with elapsed-time axes, scrollable branching
waterfalls, and interactive charts while retaining the domain's existing evidence
and uncertainty. Nexus remains a repository of observations; a richer view does
not change ownership of agents, runners, objectives, or deployment policy.

## Data flow

```mermaid
flowchart TD
    A[nexus setup with browser username and password file] --> B[Private Argon2 credential record]
    C[Browser login form] --> D[Same-origin browser authentication]
    B --> D
    D --> E[Expiring HttpOnly session cookie]
    E --> F[Closed read-only browser API]
    G[Elm routes, filters, selection and metadata] --> F
    F --> H[Existing typed service operations]
    H --> I[Diesel projections in SQLite or PostgreSQL]
    I --> H
    H --> F
    F --> G
    G --> J[D3 SVG charts]
    J -->|selection and viewport events| G
    K[Pi host events and memory activation] --> L[Headless local MCP companion]
    L --> H
```

## Reading the flowchart

1. **Setup** accepts a browser username and password file or standard input. It
   writes a private credential record containing a salted Argon2 password hash.
2. **Private credential record** stays on the host or persistent service volume;
   neither its hash nor the agent API bearer secret is sent to the browser.
3. **Login form** is Elm state. A password is used for authentication and cleared
   after submission; browser storage does not retain credentials or bearer tokens.
4. **Browser authentication** verifies the configured credential under the
   selected same-origin policy and establishes a browser-only session.
5. **Session cookie** is expiring, HttpOnly, and SameSite=Strict. An externally
   configured HTTPS origin also requires Secure cookies.
6. **Closed read API** admits only explicitly enumerated reads and validates their
   scope, fields, pagination, and limits. It never forwards arbitrary service or
   MCP methods and never accepts a browser write action.
7. **Elm** requests and decodes domain responses, preserves active scope and
   selection, and presents exact metadata alongside summaries.
8. **Typed service operations** reuse existing domain validation, projections, and
   transport. A native web launcher keeps remote credentials server-side.
9. **Diesel projections** remain the only application database access path. The UI
   does not query database tables or duplicate domain aggregation.
10. **D3 charts** render data supplied by Elm. They do not fetch data, authenticate,
    make domain decisions, or mutate retained observations. Events return to Elm.
11. **Pi host events** continue to report tool/skill use and availability and obtain
    first-prompt memory context without opening an interface.
12. **Headless MCP companion** retains bounded queues, correlated responses,
    fail-open capture, configured executable/configuration, and bounded shutdown.

## Authentication and deployment

Configure a browser credential with `nexus setup --refresh --web-user viewer
--web-password-file PATH`, or use `-` to read the password from standard input.
`--web-credentials-file PATH` selects the output credential file; the default is
`nexus/web-credentials.json` under the operating system's user data directory.
Ordinary setup without credential flags preserves an existing credential.
Password text and hashes are excluded from ordinary status/configuration output.
Browser credentials are separate from the privileged agent bearer credential.

`nexus web` defaults to `127.0.0.1:7338` and supports `--listen`,
`--credentials-file`, and `--public-origin`. The Compose service reads
`NEXUS_WEB_CREDENTIALS_FILE` from its persistent service volume, conventionally
`/var/lib/nexus/web-credentials.json`; `NEXUS_WEB_ORIGIN` selects an HTTPS public
origin. Plain HTTP browser access is limited to loopback hosts. An external
installation terminates TLS at its trusted reverse proxy and configures the exact
HTTPS origin. Host and Origin checks do not trust forwarded headers to establish
that origin. Browser sessions grant inspection access to the configured service;
project IDs remain namespaces, not independent authorization boundaries.

Compose and a native launcher using a local daemon support global project reads.
A native launcher using the remote agent transport requires an explicit project
for coordination and usage reads: that transport supplies omitted scopes from
its configured project. Authenticated session metadata identifies this limit and
the configured default project. Elm selects that project and omits the misleading
All projects choice; the browser API rejects binding-dependent unscoped reads.
Project discovery, category definitions, and explicit global memory reads retain
their global meaning. The Compose browser supports global inspection directly.

The same release image serves both API and application assets. Versioned updates
therefore replace and roll back the existing `nexus` service as one unit, retaining
its credential volume and deployment configuration. Installed users need no Node,
Elm, Vite, or D3 build tools. Missing browser credentials disable browser login
without changing agent API credentials or agent capture.

## Inspection surfaces

Every screen starts from a project picker. Coordination and Work history add
a session picker and Evaluations an agent picker. The URL carries the selections
(`project`, `session`, `set`), so links, reloads, and Back restore them. Lists
open their evidence inline or in a record view. Errors and stale snapshots
remain explicit. "Show more" follows server cursors.

**Coordination** shows live sessions, live claims, and counts of conflicts and
delivered messages in the selected range. The session picker lists sessions by recent
coordination activity with their conflict and message counts. A picked session
reads as a chronological conversation: overlaps detected with a named other
session, the warnings Nexus delivered to this session, warnings it delivered to
the other session about this one, and overlaps that ended when a claim was
released or expired.

**Tools and Skills** retain rolling seven-day observations. Tools separates
Activities, Capabilities and Opportunities. Each activity row expands into the
commands that performed it, with one histogram of runs per six-hour bin per
command. Skills lists named skills by invocations; expanding one shows the
latest skill text a client reported, or says that none was received. Charts
distinguish invocations from operations and known zero use from unknown
availability. Opportunity matches are leads, not proof of interchangeability.

**Work history** starts with average or total elapsed time by activity kind
across sampled sessions. The session picker lists harness roots with recorded
work beyond their containers. Selecting a session opens a scrollable execution
tree. Time runs down and individual calls branch right at observed boundaries.
Parallel work has separate lanes, and an open marker shows an unobserved finish.
Selecting a call shows its kind, recorded elapsed time, outcome, and correlated
operation evidence. Zoom and horizontal pan support long or wide sessions.
Colors, labels, and the legend distinguish subagents, tests, scripts, reviews,
tools/commands, and prompts. See [Execution flow](#execution-flow) for ribbon
and return evidence. Inclusive durations can overlap.

**Tickets** searches a project's retained assignments by text and by repository
and feature key. Select a result to read the request, current plan, and
chronological entries. A matching entry in the results opens that exact entry,
including an earlier plan or an addendum. Select a feature tag to find other
tickets in that area. The URL retains search filters, ticket, and entry.
Evidence opens its viewer destination where available, or displays the retained
record ID. Supported evidence views, including Audit runs and registered pull
requests, show a **Linked tickets** section when tickets cite the record. Ticket
creation and updates use CLI or MCP. See [Tickets](tickets.md).

**Evals** names each group by its recorded agent or system, then suite/target
identity, repository and model composition. Picking an agent draws one chart per
metric definition with individual results as dots over time, the definition's
calculation as readable text, and the latest exact values. Revisions remain
separate series, values keep their original representation, and Nexus chooses
no optimization direction.

**Code concerns** starts with summary counts, ranked problem areas and reports
per day. Selecting an area lists its concerns; expanding one shows its summary and
its encounters, remedies, resolutions and returns in order. Overlapping area
totals are not additive and reports are not an objective defect rate.

**Application traces** is a project-scoped destination for retained application
agent conversations. Application, environment, and agent pickers use recorded
scope values and retain their selections in the URL. Tool and skill usage show
invocation counts, then drill into matching calls and their outcomes. A call or
SOS report can open a specific event, with a link to the full conversation. The
Tool intelligence and Skills destinations link to these application views.

Trace detail requests metadata first. Full captured text and structured payloads
require `NEXUS_TRACE_BROWSER_CONTENT=1` on the browser server and a viewer action
to reveal content. The closed browser route suppresses payload requests by default.
Trace payloads render as text, and the existing browser credentials, project
scope, request bounds, and no-store policy apply to trace reads.

**Papercuts and SOS** retain their separate meaning and lifecycle. Both list the
most encountered (reported) first, then the most recent. Expanding one shows every
report in order with its reporter and time. Reporting, upvotes, resolution,
consolidation and triage remain outside the browser read contract. An open list is
not a complete registry; explicit CLI dumps preserve that role.

**Memory** shows notes, summaries, pending work and summarizer health, then the
layered context. Each row carries its aggregation level and the number of notes
it covers; levels double their coverage. Expanding a summary shows its text and
the entries it was built from, which expand in turn. Source text is historical
evidence. The browser offers no add, invalidate, or consolidate operation,
including through its read API.

Project discovery reads the persisted project catalog, which records the project
whenever an agent request (lifecycle hook, command, or agent read) resolves it, so
projects that have only work, eval, reporting, memory, or usage history appear
without a coordination session. Recording is throttled to once per minute per
project, never waits beyond the lifecycle store budget, and fails open. Browser
inspection uses a non-recording binding, so viewing a project never makes it look
recently active. The 128 most recent projects are returned with truncation.

Each project carries an optional `display_name` reported by its client: a
repository binding names its project after the repository (the parent of the Git
common directory, so linked worktrees share it), and local transport derives the
same name. The picker shows that name, then observed worktrees, then the opaque
ID. Global memory does not invent a project namespace. A failed catalog read is
reported as an error; a project named in the URL stays selectable.

## Implementation and validation

`web/src/Main.elm` owns the application; Elm wire/state modules decode responses
and reject stale request results, and `web/src/Waterfall.elm` derives the
human-rooted session tree. `web/src/charts.ts` renders D3 SVG charts through
ports, and Vite emits the tracked `web/dist` assets. The canonical gate rebuilds
and verifies them against the staged bundle. Cargo, Docker, and release builds
embed those exact CI-validated assets. All retained strings are
rendered as text, never interpreted as HTML or instructions. Source metadata and
exact metric literals survive presentation; preview omissions are labeled.

The screens above use these closed reads beyond each feature's existing list and
dashboard reads: `coordination_session_index` and `coordination_session_timeline`
(Coordination picker and conversation), `analytics_commands` (per-command
histograms), `skill_get` (latest reported skill text), `papercut_get` (every report
of a papercut), `sos_get`, `concern_get`, `memory_expand` (inline evidence), and
`ticket_search`, `ticket_get`, and `ticket_backlinks` (ticket evidence).
Each is project-scoped like its feature and validated by its owning domain.

`src/runtime/server/browser/` owns credentials, sessions, origin enforcement,
and the closed mapping from browser queries to existing service reads. Scope or
filter changes invalidate obsolete responses, polling does not overlap an active
read, and failures retain the last successful snapshot with an explicit stale
notice. The browser obtains `ui.refresh_interval_ms` from an authenticated
preferences read and retains it across pages, including direct links; Refresh
retries a failed configuration read. Counts remain unavailable until a successful response. Pagination uses
server cursors rather than reconstructing IDs or treating a bounded page as an
export. Login expiry returns to authentication without widening privileges.

Validation must cover the locked Elm/Vite build and chart contracts, browser
login/logout and expiry, origin/cookie policy, unauthenticated denial, rejection
of every write family, scoped pagination and stale reads, exact eval values, and
selectable work descendants with metadata. Production Compose smoke coverage
must prove that the served assets and authenticated reads share its service
image. Retained Pi tests cover headless capture, inventory, memory activation,
and bounded MCP lifecycle; installation tests cover their full import closure
and removal of known retired UI files while preserving unrelated extensions.

## Execution flow

Time flows down; collision-spaced branches retain individual calls and observed
returns. Filled ribbons show server-qualified execution; dotted ribbons show
waiting, and hollow dashes mean unobserved state. Paired jagged marks shorten
long observed waits and the time from a recorded response to the next prompt
on the same host. Ticks on both sides show true
elapsed time, and nearby padding keeps events clear of the cut. Background workers retain their
own state and join only at observed consumption. Elm owns state and controls;
D3 owns geometry. See [work history](work-history.md#execution-flow-evidence)
for capture and qualification contracts.

Work labels use concrete operations and activity buckets from Tools when exact
invocation correlation exists. Selection retains classification provenance.
Missing execution finishes show an open marker instead of a session-long dotted
ribbon; the original source gap remains explicit. Collision packing reuses space
past these markers and keeps unobstructed children close to their parent.
The compact timeline has a 512 KiB sub-budget for enriched interval records,
within the existing 896 KiB overall dashboard cap and 1 MiB browser response cap.
Secondary lists are trimmed before the primary timeline when necessary; all
remaining truncation is disclosed.
Duration labels prefer reported elapsed nanoseconds. UTC coordinates locate the
observation; they do not independently qualify its elapsed duration.

The [Audits](audit-registry.md) destination shows recorded control runs grouped
by control, day, categorical result, and follow-up on the displayed page.
Selecting a run drills into its pinned definition and append-only history.

## Recent history windows

Work history, Coordination, Pull requests, evaluations, Code concern reports,
and the audit run list accept rolling 24-hour, 7-day, 14-day and 30-day
ranges. Seven days is the browser default. The range is part of the URL and
the server computes the cutoff. Persisted source time orders Work sessions,
last observation or conflict-update time scopes the Coordination picker,
event time scopes Coordination history, record update time scopes delivery
lists, and source occurrence time scopes evaluations, concern encounters
and audit runs. An audit's explicit date fields
override its preset. Direct record reads and selected Work descendants
retain their existing identity-based retrieval.

The project and time predicates apply before the existing page and byte
limits. SQLite and PostgreSQL have matching indexes for the browser's Work,
Coordination, delivery, and concern windows. Evaluations and audit runs reuse their existing
source-time indexes.

The Coordination screen initially reads the visible counts and session picker.
Selecting a session fetches its timeline and retains those two views. Timeline
loading and errors stay in the timeline panel. Skills reads only skill
observations for its overview and retrieves skill text on expansion. The
evaluation picker groups arrive with the result series.

## Review navigation and scoped evidence

Code concerns open on the Code map; Problem areas and All concerns remain local
views. The map keeps the project and history range, and concern counters name
their populations and units. Bucket drill-down is encoded in a closed `detail`
query in the URL; Back restores the previous scope. Work call selection uses
`call` alongside the selected session and lazily loads `work_get`. Refresh
refreshes that evidence too. Project-specific cache keys prevent cross-project
reuse. Specialized audit control, version, and date filters live in an Advanced
filters disclosure, expanded when active.

Evaluation selection is by recorded agent, across its retained configurations.
One compact panel represents each metric name/unit/assessment-scope family.
Different calculation recipes remain selectable, original definition identities
and exact values remain inspectable, and no aggregate score or optimization
direction is invented. Model filtering uses recorded model dimensions. Overview
counters give way to the selected agent's measurements.

Application trace execution rows pair only matching agent/capability/invocation
IDs on the loaded page. Source order, exact event IDs, recorded parents, versions,
outcomes, and optional durations remain inspectable. Unpaired or ambiguous
lifecycles remain unknown. A model-only producer does not establish missing tool
calls. Metadata reads do not request captured content. Delivery separates
recorded terminal outcomes from nonterminal records on each page, shows provider
observation time separately from Nexus update time, and never treats age or a
registered rollout as proof of completion.
