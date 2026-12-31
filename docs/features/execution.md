---
feature: execution
---

# Execution capabilities

Queue expiry also runs when every runner is offline. The local daemon and
controller reconcile bounded batches of expired work every five seconds.
Actions that were never leased become expired. An attempt whose lease elapsed
is interrupted, and its waiting followers are cancelled. Reconciliation
preserves the expired attempt's identity and never retries it.

Assignment admission permits up to 128 active runs per controller and 32 per
project. A hook revision pins its own `max_concurrent_runs` on each new run.
The hook count spans revisions. A run takes a slot when its first action is
leased and keeps it while waiting for its next action. Waiting followers can
continue at capacity, and unused slots remain available to other hooks. Runs
created before the hook limit was persisted retain the controller and project
limits.

Admission allows up to 1024 open, unexpired runs per controller, 256 per
project, and 64 per hook within a project. A signed webhook source has a
separate limit of 32. Counts include queued and active runs. Admission checks
an existing receipt before checking capacity, so retrying an accepted
delivery still returns its run ID while the queue is full.

The [internal hook](hooks.md#internal-events) source `execution.changed`
reports manual and webhook execution transitions by run ID. Its state is
the transition kind. Internal runs and replays are excluded to prevent
feedback loops. Internal assignments require exact local approval.

Read a local run with
`nexus execution inspect RUN_ID --project-id PROJECT_ID --database DB`. The
project must match the recorded run. The report includes source, hook revision,
ordered action states, and any runner attempt, with lease and completion times.
Job inputs and captured process output are kept out of this report.

Run history uses a stable descending `(created_at, id)` cursor and a fixed
20-receipt page. Filters are intersected with the bound project before paging.
The `action_state` predicate matches any ordered action in a run. It does not
imply an overall delivery result. The `until` timestamp is exclusive.

An execution manifest describes the runner, local project bindings, and the
capabilities an operator can review. The current CLI exposes two offline
operations. `nexus execution schema` emits the version 1 manifest schema.
`nexus execution validate MANIFEST` checks the manifest and prints its proposed
runner settings, capability names, and content revision. Validation requires
neither a Nexus configuration nor a running service.

A command capability supplies a fixed absolute program and fixed argument
list. An agent capability selects Codex or Claude and either a local instruction
template or authenticated user input. Authenticated user input requires local
approval. Every capability declares its project aliases, allowed source names,
input schema, execution profile name, deadline, and concurrency bound. Each
project alias binds a canonical project ID to an absolute path. Validation
checks the shape of these declarations. Provisioning and verifying the actual
project paths, programs, permissions, and execution profiles belongs to the
execution boundary.

Paths to input schemas and templates are relative to the manifest directory.
Validation resolves those paths within that directory, checks file and aggregate
size limits, and includes the referenced UTF-8 content in the revision. Input
schemas use JSON Schema Draft 2020-12 and have bounded size and nesting.
Schema reference keywords are rejected, and the validator is built with file
and HTTP retrieval disabled.

The reported `enabled` field describes the file and defaults to false.
Validation only inspects configuration. An operator uses
`nexus execution install-policy --state-dir DIR MANIFEST` to snapshot the
policy and its assets in a private directory owned by the local user. A later
change to the original manifest or an asset requires an explicit reinstall to
change the revision used by the local checks.

`nexus execution assignment-schema` describes the assignment envelope.
`nexus execution check-assignment --state-dir DIR ASSIGNMENT` checks the
runner, policy revision, canonical project binding, capability scope, source,
deadline, and exact input schema. It prints the reviewed assignment, its digest,
and the approval state. This offline boundary treats every supplied assignment
as requiring operator approval, including assignments for automatic capabilities.
Automatic execution requires trusted event evidence that a caller-supplied file
cannot establish.

`nexus execution approve --state-dir DIR ASSIGNMENT` records the local user's
approval for the reviewed digest and attempt ID. Repeating that approval is
idempotent. A changed assignment for the same attempt cannot replace the
receipt. The state files must be regular files with private permissions. A
check or approval does not start a job. The worker consumes the approval when
it records a durable start intent. For a shared controller, follow the
[runner enrollment procedure](remote-connectivity.md#enroll-a-runner).

## Local execution worker

An operator enables the worker by setting `runtime.execution_state_dir` to an
absolute private directory and installing a policy with `runner.enabled = true`.
The local daemon polls the configured SQLite queue on a separate worker task
and keeps one pending lease. `nexus execution pending --state-dir DIR` shows
its exact assignment for review. The worker persists and renews the pending
lease and reads it again after a restart. A manual operator can also run an
already leased action using `nexus execution run-lease --state-dir DIR
--database DB FENCE`, with the current lease fence saved as JSON.

A command needs a named `[profiles.NAME]` entry with `isolation = "workspace"`.
The worker requires a canonical project directory and fixed program path and
checks that the project is separate from private runner state and the queue
database. It clears inherited environment variables and supplies bounded JSON
on stdin. The workspace profile denies network access. On macOS it uses
Seatbelt with a read allowlist, project-only writes, and no subprocess forks.
On Linux it invokes bubblewrap with a separate user, PID, and network namespace,
read-only OS tools, and the project mounted at `/workspace`. Linux requires
operator-provisioned bubblewrap and working unprivileged user namespaces. An
unavailable sandbox prevents the command from running.

Start intent is persisted before the child starts. The private journal prevents
an automatic rerun of an attempt with intent already recorded. After the child
exits, the worker retains bounded stdout, stderr, and the outcome before updating
the queue. Repeating a completed fence can publish the same result without
starting another process. The worker renews its current fence while the command
runs and stops the process if renewal fails. The assignment deadline caps every
renewal. The installed capability timeout also bounds the process wall clock,
and the worker bounds CPU time and per-file writes.

## Local agent adapters

A runner may bind a provider to a locally installed executable using
`[agent_adapters]`. The absolute path is pinned with the policy. An agent
capability requires the matching adapter before it can start. The local daemon,
enrolled daemon, and explicit runner polling offer agent capabilities only
when both the execution profile and provider adapter are installed. Nexus builds
fixed provider arguments, disables host hook and settings discovery where
supported, and sends instructions on stdin. A local template receives bounded
event data as JSON. An authenticated-user instruction reads the approved
`transcript` field. Agent runs use the same private approval, start journal,
deadline, process supervisor, and workspace checks as commands.

The workspace profile starts with an empty process environment and an isolated
temporary agent home. With no provider egress entry, the sandbox denies
network access. Deterministic fixtures can run both offline adapter contracts.

### Opt in to hosted inference

The runner operator can pin a model, a private credential file, and a request
limit for an installed provider adapter.

```toml
[agent_egress.codex]
model = "approved-model-id"
credential_file = "/absolute/private/openai-key"
request_limit = 12
```

Use `[agent_egress.claude]` for the Anthropic Messages API. Set
`credential_file` to an existing owner-only file outside the workspace.
The capability must require exact local approval. The assignment review shows
the provider, pinned model identifier, and request limit. The runner reads the
credential when preparing an approved attempt, so the operator can rotate
the contents without repinning the path. The controller and sandboxed
adapter do not receive the upstream credential.

Each attempt can send bounded text and client-tool requests for its pinned
model. The gateway supplies the upstream credential and connects only to the
selected provider's HTTPS inference endpoints. On macOS the sandbox can reach
the attempt's loopback port. On Linux the sandbox uses a loopback bridge to
one private Unix-domain socket and keeps its own network namespace. The
gateway expires with the process and enforces the local request limit.

Codex and Claude completion receipts are checked before an action records
success and before validated results can advance a follower. The analytical
providers retain their read-only invocation profiles. [Codex model provider configuration](https://learn.chatgpt.com/docs/config-file/config-reference). [Claude Code gateway protocol](https://code.claude.com/docs/en/llm-gateway-protocol).

## Link recorded delivery evidence

After a delivery observation has been recorded, an operator can link its
pull request, rollout, or deployment to a run in the same project.

```sh
nexus execution link-delivery RUN_ID --project-id PROJECT_ID --database DB \
  --kind deployment --delivery-id DEPLOYMENT_ID
```

For PostgreSQL use `nexus-server execution-link-delivery` with the same
arguments except `--database`. The controller uses its configured database.
Repeating a link returns its original timestamp. Inspect the run through the
CLI, MCP, or browser for the linked record and its current delivery state.
If a previously linked record is unavailable, the link remains visible with
no current state. Delivery observations are recorded through the separate
[delivery workflow](delivery-coordination.md). The link does not change a
run's process outcome or create a delivery observation.

## Durable queue

The internal store API records a run and ordered jobs in one write transaction.
Within a project, repeating the same hook, source, and delivery ID with the
same submission returns the original run. Reusing the delivery identity with
changed inputs or configuration fails. A ready job can be leased by an exact
project, alias, capability, and policy revision offer. The lease creates an
attempt identity bound to the runner and job.

The store requires the current fence to start and finish an attempt. Completing
an action successfully releases the next action. Failure cancels the remaining
actions. Repeating the exact completion is safe. An expired lease denies a
late start or completion and remains occupied until a later recovery procedure
establishes the outcome. The initial store API provides one attempt per job.
New and advancing runs append bounded metadata for acceptance, action state
changes, and cancellation intent in the same transaction as the affected
queue rows. Run inspection and the browser expose the recorded timeline in
ordinal order. Payloads, credentials, and output bytes stay outside this
timeline. For older runs, the existing action and attempt timestamps cover
events recorded before the timeline was added.

The queue keeps mapped inputs while an action can still execute and clears
them when the action reaches a terminal state. This includes voice
transcripts and inputs for cancelled actions. The receipt digest and
transition history remain available. Operators and callers can attach
existing project-scoped [work history](work-history.md) and
[ticket](tickets.md) links with an `execution_run` target. The run detail
shows those records alongside explicit delivery links. Replay uses the original event file or
a committed internal transition under the current policy. Log and result
retention follow the capability's explicit configuration.

SQLite and PostgreSQL share the transaction logic. Portable snapshots preserve
the queue and attempt state.

The queue methods are internal persistence operations. The daemon uses them
with the private local policy and journal. The enrolled runner CLI uses the
same execution journal and sandbox through the authenticated queue protocol.
It requires a policy bound to the enrolled machine and local approval of the
exact assignment. See [remote runner identity](remote-connectivity.md).

## Cancel a run

For a local database, use `nexus hooks cancel RUN_ID --project-id PROJECT
--database PATH`. On the shared controller, an operator with database access
uses `nexus-server execution-cancel RUN_ID --project-id PROJECT`.
Each command returns the recorded cancellation time. Retrying the same request
returns the original time.

Nexus cancels queued, waiting, and leased actions in the same transaction that
records intent. A running action remains visible while its owning runner
receives the request on a fenced heartbeat, stops the process, and reports the
outcome. The run report exposes `cancellation_requested_at` during that
interval. Disconnected attempts remain subject to their lease deadlines and
may resolve as interrupted when the runner cannot confirm its result.
Cancellation stops subsequent actions. Any side effects already performed
require separate handling.

## Read command evidence

An operator replay creates a new run with a recorded link to the original. It
requires a settled original run in the selected project and the exact event
bytes whose fingerprint was recorded at acceptance. The current hook and
policy map the event to new actions. A replayed action receives a fresh attempt
and must pass the same runner-local approval checks. Reuse the operation UUID
on a retry of the same replay. Historical runs without an event fingerprint
cannot supply that proof.

A command capability can opt in to either raw logs or a structured result.
Both settings are pinned by the installed capability revision and default to
disabled. Use the raw-log setting only for commands that avoid printing
credentials and private inputs.

```toml
retain_logs = true
result_schema = "./result.schema.json"
```

When a result schema is installed, the command writes one JSON object to the
existing workspace file named by `NEXUS_RESULT_FILE`. Write to that file
directly. The runner reads the file it opened before launch and validates
the object against the locally pinned schema with an 8 KiB limit. A successful
process with a missing or invalid result is recorded as a failed action. The
typed outcome records exit code, timeout, truncation, invalid result, and any
validated structured output. The controller records this receipt in the same
transaction as completion.

For `retain_logs`, the runner publishes stdout and stderr during its fenced
heartbeats and sends any remaining chunks at completion. It saves chunks
privately before delivery. A retry reuses the attempt ID, sequence and saved
text, so a lost response cannot create duplicate entries. A runner that
reopens a prior start intent can replay saved chunks within the current lease;
it cannot launch that attempt again. The controller retains up to 32 KiB per
stream and 18 chunks per attempt. Its log pages expire after 24 hours.
After acknowledged completion the runner removes raw streams from the local
journal. The run journal and portable snapshots retain typed outcomes and
explicitly published structured results.

Find an attempt ID in `nexus execution inspect` or
`nexus-server execution-inspect RUN_ID --project-id PROJECT`. Then use
`nexus execution logs ATTEMPT_ID --project-id PROJECT --database PATH` or
`nexus-server execution-logs ATTEMPT_ID --project-id PROJECT`. Pass the
returned `next_after` value as `--after` to read the next page. Access uses
the same operator access to the local database or PostgreSQL controller as
run inspection. Treat captured text and structured output as untrusted data.

Set `NEXUS_EXECUTION_BROWSER_CONTENT=1` on the process serving the browser
to make retained logs and structured results available to authenticated viewers
of a selected project. The Compose service accepts the same opt-in environment
variable. Enable it only for a browser audience authorized to read the retained
process content. Without this opt-in, the Hooks view shows the typed outcome
metadata and omits the retained content.

For an ordered hook, followers stay in `waiting` until the predecessor
completes. A [previous-result mapping](hooks.md#inputs-from-the-previous-action)
resolves and validates input data in the same transaction as predecessor
completion. The run report includes `binding_failure` on a follower that
could not be prepared. A bound value reaches the runner only as typed input;
the installed local policy still controls its use.
