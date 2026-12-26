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

`nexus hooks papercut-event-schema` describes the payload for
`papercut.upvote_count_changed`. A `reaches 10` condition fires when the prior
count is below ten and the new count is at least ten. The registry records
committed count changes from reports, upvotes, and consolidation while a
subscription is active.

Apply a papercut manifest with
`nexus hooks apply MANIFEST --state-dir DIR --database DB`. The installed
policy must authorize this source and bind each action to the same canonical
project. Activation is prospective. Reapplying the same revision preserves
pending transitions, and applying a disabled definition pauses the subscription.
The service consumes committed transitions in batches. Cursor progress, each
firing receipt, and its ordered run are committed together. Each stable hook
fires once per canonical papercut and threshold, including aliases created by
consolidation. Reopening a papercut preserves that lifetime. The local worker
requires exact assignment approval before execution.
When the execution queue is full, the subscription keeps the blocked crossing
pending and retries after five seconds. Earlier processed transitions commit
normally. Other ready subscriptions can continue while it waits.

Set `cooldown_seconds` in `[trigger.firing]` to wait between automatic
firings from distinct subjects. Values range from 1 to 86400 seconds. The
cooldown uses the most recent committed automatic firing of this project and
hook across revisions. The cursor holds a qualifying crossing until it is
eligible, including after a restart. Omit the field to allow distinct subjects
to queue without a cooldown. An explicit replay remains subject to queue
capacity and runner approval.

The committed transition ID correlates the original threshold crossing with
its firing receipt and run. Explicit replays link to that original run. The
workspace executors have no Nexus event-publishing channel. The hosted
provider gateway authorizes only the model's inference endpoints. In this
release an action cannot enqueue another hook event as part of its run.

On PostgreSQL, a controller operator can apply or pause the same policy with
`nexus-server papercut-hook-apply --manifest MANIFEST --state-dir POLICY`.

## Inspect registered hooks and runs

Use `nexus hooks list` through the configured service, or call
`nexus_execution_read` with `kind = "hook_subscriptions"`. Inspect the
active revision, enabled state, capability and project aliases, and
papercut threshold, cooldown, and next retry when present. Pass the returned
`next_after` to `--after` or the MCP `after` field for the next page of
papercut subscriptions.

The same request shows the serving node's loaded, signed webhook routes for the
bound project, including the endpoint path and signing protocol. The response
contains no signing keys, policy paths, or input mappings. Changes to private webhook configuration take effect when the serving process starts.
Select **Definitions** in the browser's **Hooks** destination and follow an
entry to its filtered run history.

With direct operator database access, run
`nexus hooks subscriptions --project-id PROJECT --database DB` or
`nexus-server papercut-hook-list --project-id PROJECT`. These offline commands
read applied papercut subscriptions. Use the serving-node read to see which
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

For a committed papercut firing, use the local replay command without
`--input`. On PostgreSQL, use `nexus-server papercut-hook-replay RUN_ID
--project-id PROJECT --operation-id UUID --manifest MANIFEST --state-dir POLICY`.
Select the original firing run and supply the same enabled revision that is
currently applied. Nexus retrieves the retained count transition, checks the
current threshold, and resolves the subject to its current canonical papercut
in the same transaction as enqueue. Replay leaves the original firing and
subscription cursor intact. The run detail shows the original transition,
counts, subject and condition revision.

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
