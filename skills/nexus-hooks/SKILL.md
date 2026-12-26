---
name: nexus-hooks
description: Validate and preview Nexus hooks, submit manual events, and apply papercut threshold hooks.
---

# Preview a hook definition

Run `nexus hooks schema` to get the supported hook manifest shape. Define
one trigger and a nonempty sequence of actions. Each action names a known
capability and project alias, and can pass a literal input with
`{ constant = "value" }` or select a value by JSON Pointer with
`{ event = "/data/package" }`.

Use `nexus hooks validate MANIFEST` to check the definition and any input
schema. Use `nexus hooks test MANIFEST --input EVENT` to preview the mapped
actions for a sample event. A preview never enqueues work or authenticates a
sender. It can be used while the hook is disabled.

If you only have MCP access, use `nexus_execution_read` with
`kind = "hook_schemas"` for manifest schemas and limits. Send
`kind = "hook_draft"` with `draft.manifest_toml`, `draft.schema_json`
for a webhook, and optional `draft.event_json` to validate and preview
the same content without files on the controller. Supply schema and event
content as text. Call the operator to install a source or approve work.

Use `nexus hooks list` or `nexus_execution_read` with
`kind = "hook_subscriptions"` to check which hooks are installed in the bound
project. The response gives the enabled state, active revision, action routes,
and any papercut retry deadline. The configured controller also reports its
loaded signed source routes. Follow `next_after` using `--after` or the MCP
`after` field for more papercut subscriptions.

Call the read-only `nexus_runner_inventory` MCP tool to discover the enrolled
runners and their recently advertised capability aliases and policy revisions
for the bound project. The local runner still decides whether to accept each
assignment.

Use the browser Hooks view or `nexus_execution_read` to review retained
receipts for the bound project. List with `kind = "execution_runs"` and drill
into one run with `kind = "execution_run"` and its `run_id`. Review any
requested action approval locally using the execution skill.

Discover internal event schemas with `nexus hooks events` or by calling
`nexus_execution_read` with `kind = "hook_events"`.
For an internal papercut threshold, get the sample payload contract with
`nexus hooks papercut-event-schema`. Include both
`previous_upvote_count` and `upvote_count`. Crossing a threshold maps actions.
A subsequent increment above it yields an empty action list.
Set `cooldown_seconds` in `[trigger.firing]` to space automatic runs for
different subjects. A qualifying crossing waits until the cooldown has elapsed.

Use [nexus-execution](../nexus-execution/SKILL.md) when the operator needs to
review capability declarations or approve an exact assignment.

An operator with an enabled local daemon and private policy can use
`nexus hooks trigger MANIFEST --input EVENT --state-dir DIR --database DB`
to enqueue a manual event. Retrying the same delivery gives the same run ID.
The worker then presents a pending assignment for exact local approval.
If the queue is full, retry the same delivery after capacity frees.
Internal papercut crossings wait automatically and resume from the
committed transition.

An operator can use `nexus hooks replay RUN_ID --project-id PROJECT
--operation-id UUID --manifest MANIFEST --input EVENT --state-dir DIR
--database DB` after the original run settles. Supply the same event bytes
and the current enabled manifest. Keep the operation UUID for retries.
The new run links to the original and requires its own approvals. For a signed
event on a shared controller, use `nexus-server execution-replay` with the
current private source directory and the original event file.

For a committed papercut condition, use the original firing's run ID and omit
`--input`. The controller equivalent is `nexus-server papercut-hook-replay`.
Use the current enabled revision and review the original counts and condition
in the run detail. The replay creates its own approvals without rearming the
subject.

To activate a papercut trigger, authorize `papercut.upvote_count_changed`
in the private execution policy and run
`nexus hooks apply MANIFEST --state-dir DIR --database DB`. The manifest's
actions must resolve to one canonical project. The running service consumes
eligible registry changes committed after activation. Applying the same
definition again preserves pending transitions. Apply the definition with
`enabled = false` to pause consumption and discard pending crossings when
you next activate it. Runs already queued remain available for exact local
approval.

This example maps the canonical issue and count to an approved `remediate`
capability in the `backend` project. The capability's input schema must accept
`subject` as a string and `count` as an integer. Validate and preview this
definition before applying it with `enabled = true`.

```toml
version = 1
id = "papercut-remediation"
enabled = false

[trigger]
type = "internal"
event = "papercut.upvote_count_changed"
project = "backend"

[trigger.condition]
type = "threshold_crossing"
field = "/upvote_count"
operator = "reaches"
value = 10

[trigger.firing]
policy = "once_per_subject"
subject = "/papercut_id"

[[actions]]
capability = "remediate"
project = "backend"

[actions.inputs]
subject = { event = "/papercut_id" }
count = { event = "/upvote_count" }
```

For external delivery, use the dedicated webhook listener and private
source definitions described in [signed webhook ingress](../../docs/features/hooks.md#dedicated-signed-webhook-ingress).
Keep one pinned source per route and require exact local approval for every
capability on that route. Record the returned run ID and inspect the durable
run separately from the HTTP delivery receipt.

Use a [previous-result mapping](../../docs/features/hooks.md#inputs-from-the-previous-action)
when a follower needs validated data from its immediate predecessor. The
dry-run receipt distinguishes deferred result bindings from resolved event
and literal inputs.
