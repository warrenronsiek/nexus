---
feature: coordination
---

# Coordination

Explicit operations bound application-store acquisition to five seconds and report
unavailability when the store stays busy. Waiting callers release their workers;
they do not silently begin work after an arbitrarily long queue delay. Lifecycle
capture retains its existing shorter fail-open acquisition budget.

## What this feature does

Coordination turns an agent's lifecycle activity into useful, non-binding context for other agents. It recognizes which paths an agent intends to change, remembers those intentions as expiring claims, compares new work with existing work, and reports overlap without taking control away from either agent.

The central promise is deliberately narrow: Nexus helps an agent see concurrent work; it never decides whether the agent may proceed. Every hook response remains permissive, including malformed-input and storage-failure paths.

## Why it exists

Two capable agents can independently make reasonable changes that collide because neither can see the other's local intent. Git exposes the collision late, after work has already been duplicated or implementations have diverged. Coordination moves that information earlier while preserving each agent's responsibility for its own work product.

Path claims are therefore signals, not locks. Severity describes likely coordination cost, not permission. A destructive overlap or overlapping line range deserves stronger context than two known, disjoint hunks, but neither becomes an enforcement decision.

## Data flow

```mermaid
flowchart TD
    A[Typed ServiceRequest] --> B[NexusService handle]
    B --> C{Request kind}
    C -->|Prompt| D[Resolve local or remote project identity and summarize task]
    C -->|Pre-tool| E[Extract path intents]
    C -->|Post-tool| F[Record completion state]
    C -->|Session stop| G[Release session claims]
    C -->|Query or command| H[Read or update projections]
    D --> I[Observe session and prompt]
    E --> J[Read active claims for each path]
    J --> K[Classify overlap]
    K --> L[Persist claim, conflict, and advisory]
    L --> M[Permissive HookResponse with context]
    F --> N[Mark claims modified and record ignored advisories]
    G --> O[Mark session stopped and claims released]
    I --> P[(Persistence)]
    N --> P
    O --> P
    H --> P
    T[Local Git or authenticated client evidence] --> U[Bounded file-wide reconciliation intents]
    U --> P
    P --> Q{Storage result}
    Q -->|Success| R[Typed ServiceResponse]
    Q -->|Failure on lifecycle hook| S[Fail-open HookResponse]
```

## Reading the flowchart

1. **Typed ServiceRequest** is the closed service boundary. Runtime adapters decode wire JSON before coordination begins, so the core does not dispatch on arbitrary method strings or maps.
2. **NexusService handle** is the deep entry point. It accepts one request and owns sequencing, storage locking, error translation, and the advisory-only invariant.
3. **Request kind** selects one enumerated workflow. Adding a workflow requires extending the request and response types rather than inventing another loosely shaped payload.
4. **Resolve local or remote project identity and summarize task** applies an explicit `ProjectBinding`. Local requests derive a stable opaque ID from the canonical Git common directory and retain the current worktree for filesystem reconciliation. Remote requests use the trimmed configured `project_id` across clones, retain the client root only as a lexical base for normalizing reported paths, and deliberately persist no server-readable worktree path.
5. **Extract path intents** translates tool-specific payloads into typed path, operation, and optional line-range records. Unknown tools produce no claims rather than guessed claims.
6. **Read active claims for each path** considers claims from other sessions that have not expired or been released.
7. **Classify overlap** deterministically assigns informational, warning, or critical severity based on operations and line ranges. Nexus first selects at most the advisory cap of distinct other sessions, then returns each selected session's strongest active claim on the path, so a session with many recent edits can neither flood the caller nor hide another session or its own older, stronger overlap.
8. **Persist claim, conflict, and advisory** records both history and queryable projections before returning context. A project, path, and unordered session pair identify one conflict projection. Its severity is monotonic within one overlap episode: weaker observations cannot hide an active stronger overlap. An explicit resolution remains stable until a later observation is strictly more severe; an `ended` projection (see below) reopens on any later observation because that is a new episode. Both transitions append a `conflict_reopened` event. Each advisory occurrence remains in history, and its message names the other session as `<display name or agent> (session <first 8 characters of its ID>)`, for example `codex (session 3f2a9c1b) has an active claim on src/lib.rs`. Naming is presentation only: if the counterpart cannot be looked up, the advisory still arrives with an `unknown` agent label.
9. **Permissive HookResponse with context** always reports `permitted: true`. Advisories are information for the calling agent.
10. **Record completion state** records success or failure. Successful tool calls move matching claims to `modified` only inside the resolved project; configured history can note successful completion after an advisory. This records continuation, not proof that the host delivered the warning or that the agent read it.
11. **Release session claims** ends a session's active coordination footprint without deleting history, then ends the project's stored-open conflicts whose overlap no longer holds. Session stop and explicit release are project-qualified, so equal host-assigned session IDs in different project namespaces cannot affect one another.
12. **Read or update projections** covers status, event, session, claim, conflict, usage, memory, papercut, resolution, release, and explicit analysis commands. Capability observations, agent memory, and papercuts share the typed service boundary but remain separate features and projections from coordination history.
13. **Persistence** is a separate capability. Coordination asks for domain operations and receives typed records rather than Diesel rows or JSON maps.
14. **Local Git or authenticated client evidence** keeps filesystem observation where the checkout is readable. The local daemon reads Git directly; a remote stdio companion periodically submits an authenticated assertion for its active sessions.
15. **Bounded file-wide reconciliation intents** accept only validated repository-relative paths and operations. They renew advisory reconciliation claims without sending file content or pretending the server read the client filesystem. A local tick selects at most the 64 most recently seen eligible sessions, groups them by project and worktree, reads each distinct checkout once, caps each shared snapshot at 2,048 paths and 256 KiB of path text, and attributes it back to every selected session in that group.
16. **Storage result** preserves normal errors for explicit commands but converts lifecycle failures or contention into an immediate fail-open response, so background reconciliation cannot hold up an agent tool call.

## Implementation details

[Internal hooks](hooks.md) can subscribe to session observations, prompts,
tool inspections and completions, claims, releases, Git reconciliation,
ignored advisories, and conflict changes. Tool completion uses the state
`tool_succeeded` or `tool_failed`. Conflict states include `detected`,
`reopened`, `ended`, `resolved`, and `analyzed`. A session observation
can recur throughout a session. The hook payload includes bounded identity
and status evidence. The consumer evaluates these events asynchronously.

The primary entry point is `NexusService::handle` in `src/coordination/service.rs`. `ServiceRequest` and response records live in `api.rs`; domain states such as `RecordScope`, `ConflictScope`, `ToolCompletion`, `ClaimState`, and `Severity` live in `domain.rs`. Memory and papercut request handling are delegated to feature-scoped service modules and return typed feature-domain values. Memory consolidation and papercut duplicate review never run in a lifecycle request.

Prompt synopses are lazy character transformations: stop at the first period,
collapse Unicode whitespace between words, and apply the configured character
limit without scanning a remaining prompt tail. Adjacent characters determine
separators without a mutable output counter or pending-space flag. The service
then enforces the independent UTF-8 byte ceiling before persistence; synopsis
storage and full-prompt storage retain their separate privacy settings.

`classifier.rs` owns deterministic tool-payload extraction and overlap classification. One tool call can yield at most 256 distinct path intents, 256 KiB of aggregate canonical path text, and 4 KiB per path. Patch and shell parsing accepts at most 1 MiB of source text, and patch scanning stops after 8,192 lines. Inputs beyond those observation bounds contribute no additional claims rather than extending store-mutex work without limit; the underlying tool remains permitted. `usage_detection.rs` separately identifies conservative script invocations inside observed shell commands; analytics normalization and fail-open recording live in `usage.rs`. Open-ended tool input is isolated behind `ToolPayload`. Its boundary accepts
native objects and a single JSON-encoded object layer from Claude MCP hook
templates. Decoding is limited to 1 MiB; ordinary strings, non-object JSON,
malformed input, and oversized strings remain opaque rather than failing hooks.
This normalization is shared by path extraction and usage detection; these extractors may inspect that boundary value, but storage and service interfaces do not accept anonymous maps. `workspace.rs` isolates local Git process execution and the distinction between a durable project ID, an optional lexical claim root, and an optional server-readable worktree.

Live coordination is a derived view, not the persisted session status. A session is
visible in active queries and dashboard records only when its stored status is
active and either it was observed within `coordination.claim_ttl_seconds` or it
still owns an unexpired claimed/modified lease. Idle sessions disappear without a
stop hook and reappear on their next lifecycle observation; Nexus does not infer
process death or rewrite history. A stopped session is never live.

The `open` conflict query, dashboard conflict records, and `open_conflicts` count
show unresolved overlaps only while **both original sessions** own a current live
claim on the same project/path. Replacement claim IDs do not hide an overlap.
Release, stop, or lease expiry removes it from the live view immediately.

Stored conflict status follows the same lifetime. A stored-`open` conflict whose
owners no longer both hold a live claim on its path moves to `ended` (distinct
from an explicit `resolved`), and a `conflict_ended` event records the closure.
Its `updated_at` becomes the time the overlap actually ended: the earliest of the
two owners' last claim end on the path (release time, or lease expiry), never
earlier than its last observation. Session stop and explicit release run one
bounded closure pass (at most 64 conflicts) for their project after their own
write; that pass is projection maintenance, so its failure never fails the stop or
release. Expiry has no write of its own, so the daemon and server also run a
closure pass at startup and every `coordination.reconcile_seconds`, repeating
bounded passes (at most 32 per tick) and releasing the store between them. The
startup pass closes conflicts left open by releases and expiries before this
behavior existed. `conflicts --all` and `sessions --all` retain historical
observations. Live session counts describe
recent coordination evidence, not OS processes or connected MCP clients. Git
reconciliation reports a dirty-worktree footprint; its claim count is not the
number of files an agent deliberately selected for editing.

### Session coordination history

Two project-scoped reads present coordination from one session's point of view.
Session identity is the pair of project and session ID, so both reads require a
project (the remote envelope project or an explicit `project_id`) and never span
projects.

`session_index` returns at most 200 sessions with `truncated` set when the project
has more. Each session carries its record (`session_id`, `project_id`, `agent`,
`worktree`, `status`, `task_summary`, `display_name`, `last_seen_at`) plus
`last_activity_at`, `conflicts` (conflicts in which it owns either claim, over its
whole history), and `advisories` (advisories Nexus delivered to it). Sessions rank
by `last_activity_at` descending, then session ID: the later of `last_seen_at` and
the latest update of a conflict the session is party to. Every hook that delivers
an advisory first advances the requester's `last_seen_at`, so
only the quiet owner of an existing claim can be more recently active than it was
seen. Candidates are therefore the 201 most recently seen sessions plus the owners
of the 201 most recently updated conflicts.

`session_timeline` takes a `session_id` (1 to 512 bytes, no control characters)
and returns `session` (that record with `display_name`, or `null` with no entries
when the project has no such session), `entries`, and `truncated`. Entries are
oldest first and bounded to the newest 500. Each has `id`, `at`, `type`, `path`,
`severity`, `message`, `direction`, `counterpart`, `conflict_id`, and `status`:

- `conflict_detected` at the conflict's `created_at`, with its current message;
- `advisory` for every advisory Nexus delivered to this session, and for every
  advisory delivered to a counterpart about a conflict this session is party to;
- `conflict_resolved` at `updated_at` for a conflict that is `resolved` (explicit)
  or `ended` (claims released or expired); `status` tells them apart.

`direction` is `received` when Nexus told this session and `sent` when Nexus told
the counterpart about this session's claim. A detecting hook notifies the owner of
the conflict's left claim, so conflict entries use that owner to choose a
direction. `counterpart` is `{session_id, agent, display_name}` for the other
session (agent `unknown` when its record is unavailable), or `null` when an
advisory references no conflict. Conflict entries and advisories referencing a
conflict carry the conflict's current `status`. The read loads at most 501 of the
newest party conflicts and advisories each; when either source is truncated, the
response keeps only the span both sources cover completely and reports
`truncated: true`. A reopened conflict keeps one `conflict_detected` entry at its
first detection; each later episode appears through its advisories.

The dashboard and status counts also report `recent_conflicts` (conflicts first
detected within the last seven days) and `recent_advisories` (advisories delivered
within the last seven days), scoped like the other counts.

Ordinary projection reads are server-bounded before Diesel materializes them: sessions and claims return at most 64 rows, conflicts at most 32, and each response adds a `truncated` flag without changing its existing array field. These three reads share one typed `BoundedRecordQuery` lifecycle for project binding, store access, truncation-preserving response construction, and error translation, while their record and scope types remain explicit variants. Visible session synopses are capped at 1 KiB, including historical rows. One lifecycle request queries, persists, and returns at most 32 overlap advisories across all extracted intents; active-claim selection groups by other session before applying that remaining cap and uses a constant number of bounded lookups per selected session to preserve the exact classifier priority. Later intents still receive claims but cannot amplify conflict transactions after that global budget is exhausted. Recording remains advisory and fail open.

`NexusService::handle` selects local identity. The authenticated service calls `handle_remote` with the project ID carried outside the feature payload by the companion envelope or `X-Nexus-Project-ID`. This preserves one typed feature API while preventing a remote path from being mistaken for a path on the server. Agents in separate compute environments participate in the same claims, memory, usage, papercuts, and SOS aggregates when and only when their configured project IDs match.

SOS is another typed coordination workflow rather than a free-form event. The service commits the bounded source report before returning, emits a private triage job containing the already-resolved project and report IDs, and later applies a strict model decision through the persistence transaction. Its public list and detail reads are database-bounded, while its explicit dump action is a complete registry. Resolve and deprecate commands append lifecycle evidence; a later linked report automatically reopens the aggregate.

The wire decoder rejects control characters and bounds lifecycle identities before classification or persistence can fan one request out into claims: session and invocation identifiers are at most 512 bytes, agent and tool/skill names are at most 256 bytes, and a lexical project root is at most 4 KiB. Invalid lifecycle metadata follows the existing fail-open hook contract and creates no projections. Tool extraction independently caps one request at 256 intents, 256 KiB of aggregate path text, and 4 KiB per path. The database repeats the durable projection limits for both supported backends: session agents, worktrees, and summaries are capped at 256 bytes, 4 KiB, and 1 KiB; claim identities and paths at 512 bytes and 4 KiB; and conflict claim references, paths, and messages at 512 bytes, 4 KiB, and 8 KiB. Upgrade sanitation preserves valid UTF-8 prefixes and shared legacy associations before enforcement is installed, and its retrying allocator avoids every preexisting bounded identity or project path rather than assuming its generated namespace is unused.

Explicit conflict analysis also carries that project binding through dispatch. A local request may give the provider the service's trusted local worktree, while a remote request always uses the model boundary's empty temporary directory. The stored conflict path remains untrusted coordination data and never selects a server-side provider working directory. Remote provider failures use fixed diagnostics rather than returning stderr or internal error chains.

`client_evidence.rs` keeps remote filesystem observations distinct from ordinary service requests. The stdio companion periodically computes Git status for active local roots and attaches locally derived script/skill identities to completed tool requests. Reconciliation rotates through pages bounded to 2,048 paths and 256 KiB of path text so later paths are not permanently starved. Server validation bounds counts and byte lengths, rejects absolute and parent-traversing paths and line ranges, and requires completed-tool evidence to match the request's session and agent. The official companion drops invalid optional inferred entries rather than dropping the primary lifecycle event; independently supplied malformed envelopes remain strict errors. The supplemental envelope carries path operations and normalized identities, not file contents, diffs, environment values, outputs, or credentials. Authentication establishes the service-wide trust domain, while the caller-supplied project ID selects a namespace rather than an authorization boundary. It cannot make an untrusted client filesystem independently verifiable, so reconciled claims retain the same advisory semantics as every other claim.

Local Git observation is itself bounded and fail open. Each Git command has a five-second deadline, captures at most 4 MiB from each of stdout and stderr through in-memory pipes, and uses no unbounded output file. The crate-private `process_capture` module supplies the nonblocking, byte-bounded pipe mechanism also used by model providers, while Git retains its own timeout, process-group cleanup, overflow diagnostic, and fail-open policy. The selected snapshot shares the client-evidence ceiling of 2,048 paths and 256 KiB of aggregate path text before any per-session persistence work begins. A deadline or stream overflow terminates and reaps the command's process group; reconciliation then contributes no paths for that observation instead of delaying agent work or retaining partial evidence.

The main invariants are:

- lifecycle responses are always permissive;
- a claim never grants exclusivity;
- the classifier, not an LLM, determines severity;
- local project identity is stable across Git worktrees and remote project identity is stable across clones that share an explicit project ID;
- omitted remote read scopes default to the envelope project, while explicit cross-project inspection remains available inside the shared-secret trust domain after its project ID is trimmed and validated to the same 256-byte, control-free wire contract;
- persisted session identity is the pair of project ID and caller session ID;
- SOS project identity comes from the service binding rather than report metadata, and model-selected links cannot escape the supplied project-local candidates;
- dynamic tool shapes do not escape the extraction boundary;
- one tool request cannot expand into unbounded path claims or per-intent database work;
- each other session contributes at most one advisory per inspected path;
- one lifecycle response contains at most 32 advisories;
- Git reconciliation observes edits that bypass hooks only for active sessions: the local daemon processes at most 64 recent sessions per tick and reads Git once per project/worktree group, while the remote companion tracks lifecycle sessions and reports bounded client-side Git evidence at `coordination.reconcile_seconds`. Session stop removes a remote session from later ticks, otherwise idle sessions age out after `coordination.claim_ttl_seconds`, overlapping or missed ticks are skipped, and failures remain best effort and fail open.

Unit tests cover extraction, severity, typed request decoding, local service overlap behavior, bounded recent-session selection, grouped local reconciliation with per-session attribution, and two distinct clone roots sharing one remote project without persisting either root as a worktree. Process tests in `tests/mcp_hooks.rs` exercise the local flows through a real MCP process, daemon socket, and SQLite database. Remote runtime tests prove client-side reconciliation plus derived script/skill evidence, while the PostgreSQL integration test covers the shared project binding.

Store-contention recovery tests release the held lock from the retry callback rather than relying on a 20 ms sleep completing inside the 100 ms lifecycle budget. Each service attempt retains the same 100 ms deadline and 1 ms retry interval. A typed acquisition-timeout error produces `recorded: false, retryable: true` only before any store guard or lifecycle write exists; poisoned locks and other failures are not marked retryable. The companion can retry this explicit no-write result inside its existing 2.5-second response budget. Separate deterministic tests cover retry exhaustion, and the real concurrent fail-open test keeps its bounded-response assertion.

## Cross-checkout coordination

The local stdio companion resolves the checkout used by each native tool call before
loading its project configuration. Shell `workdir`/`cwd`, literal Git `-C` options,
and native file-edit paths determine that checkout; relative file paths retain the
caller's actual directory. Repository configuration, endpoint, credentials, and
project namespace follow the target checkout through normal configuration layering.
The shared service never inspects a client path on its own filesystem.

Before literal `git merge` and `git cherry-pick` calls, the companion reads incoming
committed path metadata and reports bounded write/delete intents. It never executes
the requested integration, external diff drivers, or shell orchestration. Commands
are limited to eight revisions, 256 paths, and 256 KiB of Git output; each read has
a 250 ms deadline within the 750 ms checkout-resolution budget. Unsupported
integration options, batched shell commands, unavailable directories, or exhausted
capture limits fail open with a model-visible notice that conflict coverage is
unavailable. This is not a general shell or JavaScript interpreter.

A host session can visit several checkouts and project bindings. Reconciliation
retains each visited root and its configured client instead of replacing the
previous root. Stop is sent to every observed binding. A bounded owner-only local
journal retains routing metadata for the native session-end hook after its MCP
companion exits; it contains credential-file paths, never credential values or tool
payloads. The journal permits 32 visits per host and 4,096 host journals, with a
256 KiB file limit. Incomplete cleanup preserves its journal; ordinary claim expiry
remains the safety net when shutdown delivery fails.

Worktrees share Git-common-directory configuration. Independent clones require
explicit namespace onboarding: from the new clone run
`nexus install --share-project-with /path/to/existing/checkout`. This copies only
the resolved project ID and refuses different remote service endpoints; it does
not copy credentials or merge historical project records. Verify the resolved
configuration in each clone, including environment overrides.

Teardown journals are needed only for visits outside the initial checkout or
configuration. Their storage failures never disable primary tool coordination;
failed shutdown delivery still relies on claim expiry. MCP and native session
stop share one journal reader and cleanup path, and a single private directory
lock avoids accumulating a lock file for every completed host. Pi sends session
stop before closing its companion at shutdown.

File intent routing canonicalizes existing parent directories and retains any
uncreated suffix, so directory symlinks and platform path aliases share the same
repository-relative claims as the physical checkout.

Git reconciliation persists at most 32 paths per store acquisition. Each batch
commits its lease renewals, new claims and reconciliation event atomically, then
releases the shared store. Between batches it waits one 1 ms lifecycle acquisition
retry interval, allowing foreground callbacks to acquire the store. Both local
worktree scans and remote evidence pages use this path; the 2,048-path observation
page and attribution stay intact. A stop between batches prevents later batches
from recreating claims. A failed batch rolls back its claims and events; earlier
committed batches remain durable and later observations can retry the remainder.

The PostgreSQL pool reserves a lease for lifecycle hooks and their bounded
reconciliation batches. Interactive reads, expensive history, explicit writes,
and maintenance draw from their own capacity. Aggregate transactions serialize
through a database-scoped transaction lock to preserve memory and conflict
history ordering. Readiness checks prolonged holds and probes the database
independently. SQLite uses a single store.

`sessions` accepts the exact stored `session_id` and recorded worktree as optional
filters. They apply before the result bound and can be combined with the
project and active/all scope. The browser's Coordination picker separately
uses a bounded observation and conflict window. Its counts are scoped to that
window.
