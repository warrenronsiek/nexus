---
feature: usage-analytics
---

# Usage analytics

Schema V24 indexes analytics session/invocation correlation and call-to-action
joins so Work enrichment does not scan the complete analytics history per session.

## What this feature does

Usage analytics records the tools, skills, and repository scripts that Nexus observes agent hosts using. It presents a rolling seven-day summary in the authenticated read-only web interface so a person can assess whether installed tools and skills are changing agent behavior.

The metrics are explicitly observational. Nexus captures client-side lifecycle events exposed by Codex, Claude, and Pi whether the companion uses a local daemon or shared service, but does not claim visibility into hosted tools or processes launched beneath an opaque command.

## Why it exists

Installing agent tools and skills does not show whether agents actually use them. Generic coordination events are bounded for display, may contain private output, and cannot reliably deduplicate completion hooks, so they are not a sound analytics source. A typed fact projection gives each observed invocation a stable identity and keeps privacy-sensitive arguments and output out of aggregate reporting.

## Data flow

```mermaid
flowchart LR
    A[Codex and Claude lifecycle hooks] --> D[Typed capability observation]
    B[Pi extension lifecycle events] --> D
    C[nexus exec fallback] --> D
    I[Remote completed tool] --> J[Bounded client filesystem derivation]
    J --> D
    D --> E[Idempotent capability projection]
    E --> F[Rolling seven-day query]
    F --> G[Read-only usage API]
    G --> H[Web Tools and Skills views]
```

## Required behavior

- Tool starts and completions upsert one invocation keyed by project, host, session, kind, and invocation ID. A completion received without a start still creates the invocation.
- Script executions are child capability uses derived conservatively from shell commands. The outer shell tool remains visible, and wrapper-backed observations do not create a second inferred script row.
- Skill uses retain their evidence method. Explicit Pi `/skill:name` input is authoritative; successful direct reads and conservative read-only shell commands targeting `SKILL.md` provide inferred evidence for hosts without a skill lifecycle hook. Stronger evidence promotes an existing same-turn observation rather than incrementing the count.
- In remote companion mode, filesystem-derived script paths and successful skill-manifest identities are computed beside the checkout, bounded, and authenticated with the completed lifecycle request. The server never opens a client path.
- Stored analytics contain typed identity, source, outcome, timestamps, and optional model metadata, but never raw arguments, environment values, tool output, or error text. The single deliberate document is skill instruction text: the newest version of a successfully read `SKILL.md` (at most 64 KiB) per project and skill, so people can read what a counted skill says.
- Queries use a server-defined rolling seven-day window, support global and project scope, return deterministic count ordering, and expose whether the bounded result was truncated.
- Local mode scopes facts by derived Git identity; remote clients configured with the same explicit project ID contribute to one shared project summary across clones.
- Lifecycle capture is advisory and fail open. Charts are labeled as observed by Nexus, and capture health exposes received, recorded, and dropped observations without claiming visibility into events that never reached Nexus.
- The headless Pi extension captures events whenever loaded, independently of browser use. Capture uses a bounded asynchronous queue and cannot change a tool result.
- `nexus exec -- PROGRAM [ARG ...]` is an exact fallback for scripts that automatic shell-command inference cannot identify. It preserves child stdio and exit behavior.

## Implementation details

Persistence owns the normalized capability projection and typed Diesel aggregates. Coordination converts host lifecycle input into observations and performs deterministic script and skill evidence extraction. Explicit skill and wrapped-script reports enter one typed `ExplicitUsageInput` lifecycle that resolves project identity, touches the session, records the capability, and translates storage failures into the same fail-open hook response; each variant still constructs its own evidence and outcome. Script detection rejects source text beyond 1 MiB, examines at most 256 shell segments, and stops after 64 repository-relative results before performing more filesystem work. Skill inference opens only regular manifests without following symlinks and reads at most 64 KiB. With a local daemon that derivation runs beside the service. With a remote service, the companion applies a separate 250-millisecond capture budget and omits optional evidence rather than delaying the primary completed-tool request, then includes successful bounded evidence in the bearer-authenticated request. The server requires the evidence session and agent to equal the lifecycle caller and stores only the same privacy-safe normalized capability facts plus the skill manifest described below; the supplemental evidence contains no other file contents, commands, environment values, output, or credentials. Because the shared secret authenticates a client assertion rather than proving filesystem state, the metrics remain explicitly observational.

The browser’s Skills view scopes the usage aggregates to skill records before
ranking them. The general usage read first selects the 64 highest-count `(kind, name)` dimensions in deterministic order. It then loads only bounded aggregate detail and, per selected dimension, a database-side distinct count of `(project, agent, session)` identities. If dimension or detail capacity is exceeded, the response is marked `truncated` instead of allocating an unbounded history. An earlier version materialized at most 4,096 distinct session rows across all dimensions in kind order; high-cardinality script sessions exhausted that budget before any skill or tool row, so every skill reported zero sessions.

Runtime exposes lifecycle ingestion and typed usage reads through MCP. Direct Streamable HTTP clients do not receive filesystem-derived evidence automatically because the remote service never opens `X-Nexus-Project-Root`; they must use or reproduce the companion-side observation contract if they need it. The headless Pi extension owns automatic host-event forwarding and availability inventory. The Elm web application owns inspection state and polling; D3 renders charts from the same typed analytics projections.

Existing dashboard event windows are not an analytics source. Usage aggregation runs separately and less frequently so the high-frequency coordination dashboard does not increase lifecycle-store contention.

## Skill text

When the companion identifies a successful `SKILL.md` read (direct read or conservative read-only shell command, the same evidence that produces an `instruction_read` observation), it reuses that single bounded, symlink-refusing read of at most 64 KiB of UTF-8 to report the manifest text alongside the derived skill identity. The display path is repository-relative when the manifest is inside the checkout and otherwise starts at the folder that owns the nearest `skills/` directory (for example `.codex/skills/tdd/SKILL.md`); absolute client paths never leave the client. The server never opens the path; it stores the newest version per project and `skill:<name>` resource with a SHA-256 hash and the frontmatter `description`; an unchanged hash costs one primary-key lookup and no write. Storage failure never drops the skill observation or the lifecycle response.

The `skill` analytics read (browser kind `skill_get`) returns `name`, `description`, `content`, `content_hash`, `source_path`, and `observed_at` (when this version was first stored). A global read selects the newest version across projects. Skills observed only through `nexus_skill_use`, Pi `/skill:name` input, or older companions have null text; an inventoried description is returned when one exists. Version skew: an older server rejects the new `skill_document` evidence field, so upgrade the shared service before its companions.

## Command histograms

The `commands` analytics read (browser kind `analytics_commands`) is the second aggregation level beneath a summary category. It counts the same leaf operations as the summary's operation denominator, grouped by concrete operation name (`rg`, `sed`, a named script, a host tool). The rolling seven-day window ends at the current time rounded up to a whole second and is divided into exactly 28 contiguous six-hour bins starting at `window_start`. Each `COUNT(...) FILTER (WHERE ...)` bin is a typed Diesel aggregate, so one grouped scan returns the complete zero-filled grid on SQLite and PostgreSQL without backend-specific date functions. The top 20 names are returned by count then name; when more exist, `truncated` is true and a second ungrouped scan yields totals from which a final `other` series is derived.

## Activities, availability, and opportunities

The Tools tab starts with **Activities**, with separate **Capabilities** and **Opportunities** views. Skills retain their own tab. Activities answer what work was attempted and capabilities retain the concrete host tool, CLI operation, or repository script. The `nexus_usage` MCP tool exposes the older tool, script, and skill projection. Historical shell arguments were never saved. Historical activity purpose and availability remain unknown where evidence is absent.

```mermaid
flowchart LR
    H[Host lifecycle] --> F[Exact invocation facts]
    H --> D[Conservative CLI and named-script resolution]
    I[Host and repository inventory] --> E[Availability evidence]
    D --> A[Identified operations]
    H --> R[Local redaction and bounded memory queues]
    I --> R
    R --> B[Server reserves a daily classification budget]
    B --> M[Local companion invokes restricted classifier]
    M --> L[Validated category and purpose labels]
    L --> A
    L --> E
    F --> Q[Seven-day activity and capability reads]
    A --> Q
    E --> Q
    Q --> O[Recurring alternative implementations]
    Q --> T[Web charts, lists, and paged details]
    O --> T
```

The invocation fact keeps the original host tool name and caller namespace, outcome, parent relationship, and timestamps. Starts remain visible if completion never arrives. A completion identifies at most 64 operations. Deterministic CLI rules use bounded, known verbs rather than private arguments. Standard commands remain CLI capabilities even when their precise purpose needs inference; unknown executables keep unknown origin. Native named tools retain their identity when they accept code or command arguments. Inline-program provenance is reserved for generic execution tools, and a repository script that shadows a standard CLI is counted once. A named repository script keeps its relative identity. A pre-execution snapshot of `scripts/`, `tools/`, and `.githooks/` distinguishes scripts already supplied from scripts introduced during that session; incomplete snapshots or paths outside that coverage yield unknown origin. Repository scans visit at most 1,024 entries, return at most 256 resources, and stop after 25 milliseconds. Metadata fingerprints invalidate a named script's classification after edits.

Calls and operations are different denominators. A call may identify multiple operations and occur in multiple categories. Parents with observed children retain their exact capability use but do not add activity operations. The API never computes a misleading adoption percentage. A capability with zero uses and observed exposure is distinguishable from one whose availability is unknown. Exposure counts mean the resource was offered or discoverable at some point in that session; they do not prove availability at each invocation. A later inventory change does not erase earlier exposure evidence.

Pi reports its configured tool catalog, active tools, descriptions, and definition fingerprints at session start and when changed, with periodic retries during subsequent tool calls. SDKs that do not provide this inventory keep unknown host-tool availability. Codex and Claude still contribute concrete observed tool identities, deterministic CLI activity, script provenance, and semantic classification through the stdio companion; their host-wide inventories are not invented. Direct HTTP lifecycle clients contribute facts but need the companion (or the explicit inventory/classification reporting contract) for local enrichment. `nexus exec` script observations are available through `nexus_usage`.

The local companion owns classification so a shared service never acquires filesystem access or executes model providers. It removes outputs and errors before normalization. It redacts literals, comments, absolute paths, URLs, environment assignments, and opaque tokens from bounded input, retaining safe known CLI operation names embedded in programs. Redaction is conservative best effort; custom identifiers may still reach the configured provider. Named-script source is read only beside the checkout, within the checkout, and bounded to 8 KiB. No source, command, argument, environment value, output, error text, or classifier prompt is stored in the analytics projection or transmitted by the classification-report API. Only validated generic category labels, short purpose descriptions, fingerprints, and provenance persist.

Classification uses the analyst provider/model configuration independently of `analyst.enabled`. It runs from an isolated temporary working directory with the CLI's operational tools, child-agent delegation, MCP integrations, hooks, web access, and session persistence disabled. The Codex classifier ignores unrelated user configuration and execpolicy rules while preserving authentication and the explicit Nexus provider/model settings. It receives no Nexus service secrets. Like every Nexus provider child it carries `NEXUS_INTERNAL_PROCESS=1`; a companion started under that marker neither classifies nor records lifecycle usage, so Nexus's own model work never appears as observed tool use. A model result describes inferred intent, not proof that a branch in an inline program executed. Unclear, failed, expired, or dropped work remains explicitly unclassified. Queue saturation and model failures never change a lifecycle response. Actual observations have a separate bounded queue and priority over catalog enrichment. Transient inputs expire after two minutes and disappear when the companion exits; they are never queued on disk.

The server reserves at most one attempt per project/pattern/policy/day and enforces a global daily budget (default 128). Classification defaults to a 30-second timeout and can be disabled under `[analytics]`. A report must match a reserved subject and source fingerprint. Repeated matching actions reuse labels. Known tool definitions supply categories to later calls without another per-call model call; these carry separate definition evidence. Deferred enrichment only fills invocations from the matching definition version, preserving earlier unknown observations after a definition changes. Classification revisions retain the classifier model and policy version; facts remain independent of taxonomy. Categories are automatically created as needed; `nexus_analytics` also supports category rename and merge. Merged IDs redirect future observations and supplied-tool comparisons.

`nexus_analytics` exposes summary, commands, skill, catalog, opportunities, examples, categories, inventory, classification reservation/reporting, rename, and merge actions. Reads respect authenticated project binding. The catalog pages 32 resources by default (maximum 64), including zero-use entries; implementations page 32 records. Summaries expose their top-64 truncation. Opportunity matching uses up to 4,096 session/category memberships and offered-resource memberships and marks truncation. Suggestions compare categories only in matching observed sessions; a category match is a lead, not a guarantee of suitability. A CLI is identified as a standard CLI, not mislabeled as an agent-written program.

Migration V11 adds separate call, operation, resource, exposure, category, and revision projections on SQLite and PostgreSQL. Portable stream version 3 includes all six tables and still accepts complete version-2 streams. The web application rejects superseded scope responses, preserves successful data on read errors with a stale notice, renders retained text safely, and discloses provenance/model metadata on demand.

The initial built-in category catalog is seeded in one database transaction. Concurrent readers cannot observe a partially seeded taxonomy, and the first lifecycle hook pays for one catalog commit rather than one durable commit per category.

Work history reuses these same persisted operation classifications through exact
native invocation identity. Concrete operation labels and category/evidence
metadata in Work therefore agree with Tools, including for historical calls;
viewing Work does not launch another classifier or reconstruct missing arguments.
The work outbox independently retains up to three deterministic operation/category
pairs from this same resolver, so optional analytics enrichment failure does not
remove the safe operation label from new work captures. Persisted Tools labels
and inference provenance take precedence when present.

## Internal hooks

The [internal hooks](hooks.md) source `usage.observed` groups new invocations
and changes from pending to completed by capability kind and name.
`analytics.call` captures host tool state changes and `analytics.action` tracks
newly recorded operations. `analytics.inventory` reports the first exposure
snapshot and changed membership, `analytics.skill_document_changed` reports a
new document version and `analytics.taxonomy_changed` reports project-scoped
classification results. The payloads use opaque IDs for tools, actions,
invocations and resources. They exclude arguments, output and skill contents.
