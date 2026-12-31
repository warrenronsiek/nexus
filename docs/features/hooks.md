---
feature: hooks
---

# Hook definitions

Hooks describe how validated events map into ordered requests for local
capabilities. `nexus hooks schema` prints the version 1 hook manifest schema.
`nexus hooks validate MANIFEST` validates its declaration and fingerprints any
referenced input schema. A webhook declaration binds a source name, a JSON
Schema asset, and a JSON Pointer to the delivery ID. Schema resolution is
offline and bounded by the same rules as execution capability manifests.

`nexus hooks test MANIFEST --input EVENT` validates the sample event, then
resolves each action's inputs from event JSON Pointers or typed constants. The
command works without service configuration or a running daemon. The response
identifies the manifest revision and contains the ordered mapped actions.
This preview accepts sample data without verifying a live source or recording
an event, receipt, or job.

An operator can submit a sample as real local work using
`nexus hooks trigger MANIFEST --input EVENT --state-dir DIR --database DB`.
This requires an enabled webhook manifest, an installed local execution policy,
and a compatible canonical project and input schema for each action. The command
returns a durable run ID. Repeating the same manual delivery returns that ID.
Manual deliveries use their own deduplication namespace and still require
approval of the runner's exact assignment. The command cannot submit internal
domain events or expose a live webhook endpoint.

`nexus hooks events` lists internal event names and versions with generated
payload, condition, and firing schemas. Agents can request the same catalog
with `nexus_execution_read` and `kind = "hook_events"`. Request
`kind = "hook_schemas"` for the versioned manifest schemas and byte limits.
To validate without placing files on the controller, send
`kind = "hook_draft"` with a `draft` object containing `manifest_toml` and
the contents of the referenced schema as `schema_json` for webhook hooks.
Include the original sample as the `event_json` string to preview input
mappings. Internal hooks use the catalog schema. The service checks only
the supplied draft and returns the same revision as the offline CLI given
identical bytes. It does not open referenced controller files or enqueue work.

MCP also serves the
bundled guides at `nexus://skills/nexus-hooks` and
`nexus://skills/nexus-execution`.

## Internal events

The service publishes bounded facts in the transaction that records a change
when a project has an enabled subscription for that source. The daemon and
PostgreSQL controller evaluate those facts asynchronously. Each hook names an
event, project alias, condition, firing policy, and ordered actions. Include
the exact event name in each capability's `source_allowlist` and use
`approval = "required"`. The trigger and all actions must resolve to the same
canonical project. The executor uses the pinned policy, runner selector, and
local approval for the exact assignment. A hook can request an investigation.
An agent with the appropriate access can record a resolution after checking
the evidence.

### Preview an investigation

The [example directory](../../examples/hooks/) contains three disabled hooks
and a shared agent policy. Run these commands from the repository root.
They work offline and leave the queue untouched.

```sh
cd examples/hooks
nexus execution validate capabilities.toml
for hook in repeated-bug unresolved-ticket long-shell; do
  nexus hooks validate "$hook.toml"
  nexus hooks test "$hook.toml" --input "$hook.json"
done
```

Each sample should return `matched: true` and one `investigate` action.
Try the edits in the last column on a copy of the JSON. Repeat the preview
and expect `matched: false` and an empty action list.

| Hook | What qualifies | Change the sample to miss |
| --- | --- | --- |
| [repeated-bug](../../examples/hooks/repeated-bug.toml) | One SOS issue goes from 10 to 11 linked reports | Set `previous_count` to 9 and `report_count` to 10 |
| [unresolved-ticket](../../examples/hooks/unresolved-ticket.toml) | Seven days have passed since opening | Set `elapsed_seconds` to 604799 |
| [long-shell](../../examples/hooks/long-shell.toml) | A shell activity reaches three hours | Set `state` to `test` or `elapsed_seconds` to 10799 |

The downloadable hooks add a constant `kind` to the minimal mappings below.
This lets the shared [instruction template](../../examples/hooks/investigate.md)
distinguish an issue, ticket and activity even if their IDs coincide. Keep
the [input schema](../../examples/hooks/inputs.json) and template beside
[capabilities.toml](../../examples/hooks/capabilities.toml) when copying it.

### Activate one investigation locally

1. In a private copy of the example policy, replace the project path,
   canonical project ID and Codex executable path. Keep only the desired
   event in `source_allowlist`. Merge the capability into any existing policy
   before installing a replacement. Review the [agent sandbox and inference
   settings](execution.md#local-agent-adapters). The default sandbox has no
   network access. Provide any approved supporting evidence in the workspace.
2. Enable the runner in the policy and the selected hook in its own file.
   Set `POLICY` to the absolute private state directory outside the workspace
   and `DB` to the **existing** SQLite file used by this project's daemon.
   For example, run these commands from the private copy for the ticket rule.

   ```sh
   nexus execution validate capabilities.toml
   nexus execution install-policy --state-dir "$POLICY" capabilities.toml
   nexus hooks apply unresolved-ticket.toml --state-dir "$POLICY" --database "$DB"
   nexus hooks list
   ```

3. Check that the configured service lists the enabled revision in the
   intended project. Set `runtime.execution_state_dir` to the same private
   directory for the [local worker](execution.md#local-execution-worker).
   Only new openings after activation start deadlines. For a short trial
   in a test project, set `seconds` to 60 **before** applying, then open a
   new ticket. Allow time for the consumer and worker to pick up the run.
4. Inspect the run in Hooks and use `nexus execution pending --state-dir "$POLICY"`.
   Review the exact assignment with the [execution skill](../../skills/nexus-execution/SKILL.md)
   before approval. The sample agent can recommend a resolution from available
   evidence. It has no direct ticket write access. An authorized caller can
   record the outcome using the [ticket skill](../../skills/nexus-tickets/SKILL.md).

To stop new firings, apply the same hook ID with `enabled = false` while the
installed runner policy is still enabled. Review [activation and recovery](#activation-and-recovery)
before changing any live subscription.

### More than ten reports of one bug

SOS groups reports by issue at triage. The crossing uses the number of
distinct reports linked to that issue, including its first report. Reports
awaiting triage contribute only when linked. Counts span resolution and
reopening. The following definition requests a single investigation on the
eleventh link. Replace `backend` and `investigate` with installed aliases.
The capability must accept the string `subject` and integer `count`.

```toml
version = 1
id = "repeated-bug"
enabled = true

[trigger]
type = "internal"
project = "backend"
event = "sos.issue_report_count_changed"

[trigger.condition]
type = "threshold_crossing"
field = "/report_count"
operator = "exceeds"
value = 10

[trigger.firing]
policy = "once_per_subject"
subject = "/subject_id"

[[actions]]
capability = "investigate"
project = "backend"

[actions.inputs]
subject = { event = "/subject_id" }
count = { event = "/report_count" }
```

Save the following as `report.json` and run
`nexus hooks test repeated-bug.toml --input report.json` to inspect the action.

```json
{
  "project_id": "project-a",
  "transition_id": "event-11",
  "subject_id": "issue-7",
  "record_id": "report-11",
  "state": "linked",
  "occurred_at": "2026-12-01T12:00:00Z",
  "previous_count": 10,
  "report_count": 11
}
```

### Unresolved tickets and long-running commands

For these two examples, use the following manifest and a capability that
accepts the string `subject` and integer `age_seconds`. The ticket starts its
clock at creation. Any resolution entry satisfies the deadline, including
one written while the controller was offline. A plan, comment, or linked PR
does not resolve the ticket.

```toml
version = 1
id = "unresolved-ticket"
enabled = true

[trigger]
type = "internal"
project = "backend"
event = "ticket.opened"

[trigger.condition]
type = "elapsed"
seconds = 604800

[trigger.firing]
policy = "once_per_subject"
subject = "/subject_id"

[[actions]]
capability = "investigate"
project = "backend"

[actions.inputs]
subject = { event = "/subject_id" }
age_seconds = { event = "/elapsed_seconds" }
```

For three hours of shell execution, use a distinct ID such as
`long-shell` and replace the two trigger tables with the following.

```toml
[trigger]
type = "internal"
project = "backend"
event = "work.activity_started"

[trigger.condition]
type = "elapsed"
state = "shell"
seconds = 10800
```

The clock starts at the observed execution boundary. At dispatch Nexus
rechecks the start and the available activity and session completion evidence.
A missing finish can indicate a capture gap. The assignment identifies the
activity for investigation. The hook never terminates the command.

### Conditions and firing policies

Use `nexus hooks events` or `hook_events` to discover each source's condition
types, firing policies, count and subject fields, and JSON schemas. The
following rules apply to the shared domain payload.

- `event` matches each committed change. An optional `state` restricts any
  condition to an exact machine label. For example, use `ticket.entry_added`
  with `state = "resolution"` and `policy = "per_event"` to react to each
  resolution.
- `threshold_crossing` with `operator = "reaches"` compares the prior count
  below the cutoff with the new count at or above it. `exceeds` requires the
  new count to be strictly greater than the cutoff and the prior count at or
  below it. Both include jumps across the boundary. Use `/count` for the
  number of matching events per subject since activation. `/report_count`
  and `/upvote_count` use the owning registries' lifetime totals.
- `elapsed` takes 1 to 31,536,000 seconds. It schedules a durable deadline
  from `occurred_at`. Open tickets, work starts, open SOS issues, papercut
  reports, active sessions and open conflicts have a current-state check.
  Other sources delay the reaction to the recorded event. A preview uses
  the supplied `elapsed_seconds` and does not query live state.
- `once_per_subject` takes `subject = "/subject_id"`. An action or policy
  edit preserves the receipt for the same hook, event, condition and
  subject. `per_event` omits `subject` and gives each matching transition
  its own run. Both accept `cooldown_seconds` from 1 to 86400.
- Inputs may select `/project_id`, `/transition_id`, `/subject_id`,
  `/record_id`, `/state` and `/occurred_at`. The subject groups related
  records. The record identifies the observation when available. A
  threshold also supplies `/previous_count` and the selected count.
  Elapsed rules supply `/elapsed_seconds` at evaluation. Source payloads
  omit raw prompts, command lines, report text, transcript content and
  credentials. IDs and labels remain untrusted data.

The original `papercut.upvote_count_changed` contract retains its own
`/papercut_id`, `/previous_upvote_count` and `/upvote_count` fields and
once-per-canonical-subject semantics. `nexus hooks papercut-event-schema`
prints the payload. Consolidation preserves prior firings across aliases.

### Sources

| Domain | Event names and grouping |
| --- | --- |
| Tickets | `ticket.opened`, `ticket.entry_added`, `ticket.linked`, `ticket.tagged` by ticket |
| SOS | `sos.reported`, `sos.triage_failed` by report, `sos.issue_changed`, `sos.issue_report_count_changed` by issue |
| Papercuts | `papercut.reported`, `papercut.changed`, `papercut.upvote_count_changed` by canonical issue |
| Work | `work.observed`, `work.activity_started`, `work.finished` by activity or session |
| Coordination | `session.seen`, `session.stopped`, `session.prompt_received`, `tool.inspected`, `tool.completed`, `advisory.ignored`, `git.reconciled`, `claim.released` by session, `claim.created` by claim, `conflict.changed` by conflict |
| Delivery | `delivery.observed`, `delivery.watch_poll` by delivery subject or watch |
| Code | `code_concern.observed` by concern, `code_map.published` by producer and measure |
| Evaluations and audits | `eval.recorded` by record, `eval.blob_changed` by digest, `audit.recorded` by control |
| Project memory | `memory.added`, `memory.compaction` by memory space |
| Traces | `trace.event` by application, environment and trace |
| Usage | `usage.observed`, `analytics.call`, `analytics.action`, `analytics.inventory`, `analytics.taxonomy_changed`, `analytics.skill_document_changed` |
| Execution | `execution.changed` by run for manual and signed deliveries |

See each feature specification for the corresponding state labels. Counts
follow committed event order, including within ingestion batches. Historical
imports, projection rebuilds, global memory and global taxonomy changes do
not generate project events. Automatic hook runs and replays cannot trigger
another hook through their execution timeline.

### Activation and recovery

Use `nexus hooks apply MANIFEST --state-dir POLICY --database DB` locally or
`nexus-server hook-apply --manifest MANIFEST --state-dir POLICY` on PostgreSQL.
Activation is prospective. A new revision starts at the current watermark
and discards pending deadlines and occurrence counters. An identical
reapply preserves pending work. Apply a disabled revision to pause new runs.
Already queued work retains its original policy and approvals.

The consumer processes bounded batches, rotating among ready subscriptions.
It advances the cursor in the same transaction as timer or counter changes,
firing receipts and run admission. A full queue defers the crossing or
deadline for five seconds. A cooldown uses the last automatic firing across
revisions. Both survive restarts. Explicit replay retains the original
evidence and does not rearm the subscription.

## Inspect registered hooks and runs

Use `nexus hooks list` through the configured service, or call
`nexus_execution_read` with `kind = "hook_subscriptions"`. Inspect the
active revision, enabled state, capability and project aliases, and
source, condition, firing policy, cooldown, and next retry when present. Pass the returned
`next_after` to `--after` or the MCP `after` field for the next page of
internal subscriptions.

The same request shows the serving node's loaded, signed webhook routes for the
bound project, including the endpoint path and signing protocol. The response
contains no signing keys, policy paths, or input mappings. Changes to private webhook configuration take effect when the serving process starts.
Select **Definitions** in the browser's **Hooks** destination and follow an
entry to its filtered run history.

With direct operator database access, run
`nexus hooks subscriptions --project-id PROJECT --database DB` or
`nexus-server hook-list --project-id PROJECT`. These offline commands
read applied internal subscriptions. Use the serving-node read to see which
signed routes that process loaded.

The authenticated **Hooks** screen shows run receipts for the selected
project. Filter by hook ID, source, enrolled runner, action state, or UTC dates. Inspect a run
for its ordered actions, leased runner, timeout, cancellation, and result
evidence. A successful process is recorded independently of any downstream
verification or delivery. When a run has linked delivery evidence, its
detail links to the project-scoped record and shows its current state.
Use `nexus hooks validate MANIFEST` to check a
definition and `nexus hooks test` to preview input mappings.

Agents can use `nexus_execution_read` with `kind = "execution_runs"` to list
runs in their bound project, `kind = "execution_run"` with a `run_id`,
or `kind = "execution_logs"` with an `attempt_id` for retained log pages.
Set `include_output` explicitly when requesting a run's structured result.
See [read command evidence](execution.md#read-command-evidence) for retention
and browser content policy.

For an operator replay on a local SQLite queue, run
`nexus hooks replay RUN_ID --project-id PROJECT --operation-id UUID --manifest
MANIFEST --input EVENT --state-dir POLICY --database DB`. For an accepted
webhook on the shared controller, run `nexus-server execution-replay RUN_ID
--project-id PROJECT --operation-id UUID --source-dir SOURCES --input EVENT`.
Provide the original event bytes and the currently installed, enabled hook.
Nexus checks the original source, hook ID, and project before queueing a new
run using the current policy. Preserve `UUID` across retries of the request.

For a committed internal firing, use the local replay command without
`--input`. On PostgreSQL, use `nexus-server hook-replay RUN_ID
--project-id PROJECT --operation-id UUID --manifest MANIFEST --state-dir POLICY`.
The previous `papercut-hook-apply`, `papercut-hook-list` and
`papercut-hook-replay` commands remain aliases. Select the original firing run
and supply the currently applied enabled revision. Nexus rechecks the retained
transition against that condition. Papercut replay resolves the subject to
its current canonical issue. A replay leaves the original firing and cursor
intact, and requires independent approval. The run detail shows the original
transition, subject and condition revision.

## Dedicated signed webhook ingress

The PostgreSQL controller enables webhook delivery only when both
`--webhook-listen` and `--webhook-sources-dir` are set. To receive signed
events in the local SQLite queue, configure the same private sources on the
daemon.

```toml
[runtime.webhook]
listen = "127.0.0.1:47931"
sources_dir = "/absolute/path/to/private/webhook-sources"
```

Start the configured local daemon. An unavailable local ingress leaves the
Unix coordination socket available and reports the bind or setup failure in
the daemon log. Local ingress runs with the local queue and cannot be combined
with runner-only enrollment mode. Configure `runtime.execution_state_dir` and
install the corresponding policy to run queued actions after exact approval.

Bind to loopback and place an HTTPS proxy in front of the socket. Forward only `POST /v1/hooks/<source>` with no
query string. Preserve the public Host header, authentication headers, and
original uncompressed body. Keep the controller's other listeners off this
public proxy route.

The source directory must be mode 0700 and owned by the controller. Its
mode-0600 `sources.toml` pins each source to one manifest and one installed
execution-policy snapshot. Use the same snapshot revision on the runner.
The controller checks that every routed capability requires local approval.
An event can supply only the schema-checked action inputs selected by that
manifest. Change a source or its key by replacing the private file and
restarting the listener. An absent source has no route to the queue.

```toml
[sources.voice]
manifest = "/var/lib/nexus/hooks/voice.toml"
policy_dir = "/var/lib/nexus/hook-policy"

[sources.voice.signature]
type = "ed25519"
key_id = "voice-2026"
authority = "hooks.example.com"
public_key = "<standard base64, 32-byte Ed25519 public key>"
```

The controlled-sender profile uses the following
[RFC 9421 header format](https://datatracker.ietf.org/doc/html/rfc9421) and
[RFC 9530 content digest](https://www.rfc-editor.org/rfc/rfc9530).
Replace the time placeholders with Unix seconds and sign the canonical
signature base defined by RFC 9421. The authority is lowercase and excludes
the default HTTPS port. Creation may be up to 30 seconds in the future.
Expiry must follow creation by at most five minutes. The configured
`idempotency_key` points to a delivery identifier inside the signed JSON.

```http
Content-Digest: sha-256=:<base64 SHA-256 of raw body>:
Signature-Input: sig1=("@method" "@authority" "@path" "content-digest");created=<seconds>;expires=<seconds>;keyid="voice-2026";alg="ed25519"
Signature: sig1=:<base64 Ed25519 signature>:
```

For GitHub, use `type = "github"` and `secret = "<random 32–256 byte secret>"`
under the source's `.signature` table. Use a distinct secret for each source
and configure JSON delivery. The
[GitHub contract](https://docs.github.com/en/webhooks/using-webhooks/validating-webhook-deliveries)
authenticates the original bytes via `X-Hub-Signature-256`. Scope deliveries
using fields in the signed body, including the repository identity and
accepted action when relevant. Select a stable, unique string from the signed
body as the manifest's idempotency key. The GitHub adapter has no signed
freshness guarantee. GitHub delivery and event headers are outside the
authentication contract.

Accepted requests return HTTP 202 with `run_id` and `duplicate`.
Exact re-delivery within the credential's validity window returns the same
run ID with `duplicate: true`, including after restart. A different payload or execution revision using an existing source
and delivery ID returns HTTP 409, even after the source points to a new hook.
The listener accepts JSON bodies of at most 64 KiB. A supplied non-JSON
content type is rejected. Wrong credentials and unconfigured source names
return the same unauthorized response on the webhook route. The listener
admits up to 60 authenticated requests
per source per minute per process. The shared queue caps each source route at
32 open, unexpired runs across controller processes, subject to the hook,
project, and controller limits. Exceeding a rate or queue limit returns HTTP
429. Browser, agent bearer, and runner authentication remain on their own
listeners.

Choose a runner when the hook targets an enrolled machine. Use
`[execution.runner]` with `type = "machine"` and the enrolled UUID as
`id`, or `type = "group"` with the registered group as `name`. Both
selectors pin the route at queue time. The policy revision, project, and
capability still have to match. An unavailable target leaves the work queued
until a matching runner polls or the deadline passes.

### Example dependency update and verification

A dependency monitor can send project-specific alerts to a signed route named
`dependency-monitor`. Start with this disabled manifest in
`dependency-update.toml`.

```toml
version = 1
id = "dependency-update"
enabled = false

[trigger]
type = "webhook"
source = "dependency-monitor"
schema = "dependency-event.json"
idempotency_key = "/event_id"

[[actions]]
capability = "update-dependency"
project = "backend"
[actions.inputs]
package = { event = "/package" }

[[actions]]
capability = "verify-update"
project = "backend"
[actions.inputs]
revision = { previous = "/revision" }
```

Save a schema as `dependency-event.json`.

```json
{
  "type": "object",
  "required": ["event_id", "package"],
  "additionalProperties": false,
  "properties": {
    "event_id": {"type": "string", "minLength": 1, "maxLength": 128},
    "package": {"type": "string", "minLength": 1, "maxLength": 128}
  }
}
```

Preview with an event such as
`{"event_id":"dependency-example","package":"example-library"}`.
The `update-dependency` capability validates the package input and declares
a result schema that supplies `revision`. The `verify-update` capability
accepts that revision. Both capabilities allow `dependency-monitor` and
require local approval.

### Example signed voice instruction

A controlled sender can submit a transcript through the signed `voice`
route. Start with this disabled manifest in `voice.toml`.

```toml
version = 1
id = "voice-instruction"
enabled = false

[trigger]
type = "webhook"
source = "voice"
schema = "voice-event.json"
idempotency_key = "/event_id"

[[actions]]
capability = "voice-instruction"
project = "backend"
[actions.inputs]
transcript = { event = "/transcript" }
```

Place this schema beside the manifest as `voice-event.json`.

```json
{
  "type": "object",
  "required": ["event_id", "transcript"],
  "additionalProperties": false,
  "properties": {
    "event_id": {"type": "string", "minLength": 1, "maxLength": 128},
    "transcript": {"type": "string", "minLength": 1, "maxLength": 4096}
  }
}
```

Save `{"event_id":"voice-example","transcript":"Summarize the test layout."}`
as `sample.json` and run
`nexus hooks test voice.toml --input sample.json`. The preview displays the
exact transcript that would be sent to the runner. The local
`voice-instruction` capability needs a schema requiring `transcript`,
`instruction_source = "authenticated_user"`, `approval = "required"`, and
`source_allowlist = ["voice"]`. A valid source signature proves the sender
identity. The operator checks the transcript and its intended action during
local approval.

### Inputs from the previous action

An action after the first may bind an input to a JSON Pointer in the
immediately preceding action's structured output.

```toml
[[actions]]
capability = "check-summary"
project = "backend"
[actions.inputs]
passed = { previous = "/verification/passed" }
```

The producing capability must declare a result schema. The hook pins the
receiving capability's input schema. A dry-run shows these pointers under
`previous_inputs`, with event and literal inputs under `inputs`. It performs
no execution. When the previous action completes, Nexus validates the full
set of bound inputs before queuing the next action. The next runner sees
those exact inputs in its assignment and independently applies local policy
and any required approval. A missing result, missing pointer, schema mismatch
or size overflow records a binding failure and stops the remaining chain.
