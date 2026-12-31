---
name: nexus-hooks
description: Validate and preview Nexus hooks, submit manual events, and apply internal event, count and elapsed hooks.
---

# Configure a Nexus hook

Use an internal trigger for changes Nexus already records. Use a webhook for
an external sender. Host lifecycle hooks capture observations and remain
advisory. Installing a host integration does not enable an automation.

## Preview a hook definition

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
and any retry deadline. The configured controller also reports its
loaded signed source routes. Follow `next_after` using `--after` or the MCP
`after` field for more internal subscriptions.

Call the read-only `nexus_runner_inventory` MCP tool to discover the enrolled
runners and their recently advertised capability aliases and policy revisions
for the bound project. The local runner still decides whether to accept each
assignment.

Use the browser Hooks view or `nexus_execution_read` to review retained
receipts for the bound project. List with `kind = "execution_runs"` and drill
into one run with `kind = "execution_run"` and its `run_id`. Review any
requested action approval locally using the execution skill.

## Choose an internal event

Discover internal event schemas with `nexus hooks events` or by calling
`nexus_execution_read` with `kind = "hook_events"`.
For each event, check the listed condition types, subject field, count
field, firing policies and payload schema. Use `[trigger]` with
`type = "internal"`, the exact event, and the policy project alias. Use
`[trigger.condition]` with one of these choices.

- `type = "event"` reacts to an observation. Add `state = "resolution"`
  on `ticket.entry_added` to select a resolution. Use `policy = "per_event"`
  under `[trigger.firing]` for each qualifying entry.
- `type = "threshold_crossing"`, `field = "/report_count"`,
  `operator = "exceeds"`, and `value = 10` on
  `sos.issue_report_count_changed` selects the eleventh linked report.
  Use `field = "/count"` on other domain events to count matching changes
  per subject since activation.
- `type = "elapsed"`, `seconds = 604800` on `ticket.opened` selects
  tickets with no resolution entry after seven days. Use `seconds = 10800`
  and `state = "shell"` on `work.activity_started` to investigate a shell
  activity with start evidence and no observed finish after three hours.

For a single investigation per subject, set `policy = "once_per_subject"`
and `subject = "/subject_id"` in `[trigger.firing]`. Map the subject and
record IDs to an approved capability. A preview sample supplies the event
fields, including `elapsed_seconds` for a deadline or `previous_count` and
the selected count for a crossing. The service checks current evidence at
dispatch. Review the [examples and source list](../../docs/features/hooks.md#internal-events).

## Preview a ticket investigation

Save this as `ticket.toml`. The operator's `investigate` capability must
accept `kind`, `subject` and `age_seconds` and allow `ticket.opened`.

```toml
version = 1
id = "unresolved-ticket"
enabled = false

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
kind = { constant = "ticket" }
subject = { event = "/subject_id" }
age_seconds = { event = "/elapsed_seconds" }
```

Save this as `ticket.json` and run
`nexus hooks test ticket.toml --input ticket.json`.

```json
{
  "project_id": "project-a",
  "transition_id": "event-11",
  "subject_id": "ticket-7",
  "record_id": "ticket-7",
  "state": "open",
  "occurred_at": "2026-12-01T12:00:00Z",
  "elapsed_seconds": 604800
}
```

Expect one action for `ticket-7`. Change `elapsed_seconds` to 604799 and
expect no actions. Preview uses supplied time. The live consumer also
checks for resolution entries before queuing a run.

## Diagnose missing work

1. **No match in preview** — Check the event name, state, pointer and
   boundary. For repeated SOS reports use the issue count after triage.
   A raw report ID groups only that report.
2. **Preview matches but no run** — Check the project, enabled revision
   and retry deadline with `nexus hooks list`. Verify the start or crossing
   happened after activation. Check for a prior firing, a ticket resolution
   or completion evidence for the activity or session. Missing shell finish
   evidence alone cannot establish that a process is stuck.
3. **Run exists but no agent starts** — Inspect the run and runner inventory.
   Check the installed profile, provider adapter and allowed source. Have
   the operator review `nexus execution pending --state-dir DIR` on the
   selected runner. A queued run is separate from an approved attempt.

## Papercut counts

For an internal papercut threshold, get the sample payload contract with
`nexus hooks papercut-event-schema`. Include both
`previous_upvote_count` and `upvote_count`. Crossing a threshold maps actions.
A subsequent increment above it yields an empty action list.
Set `cooldown_seconds` in `[trigger.firing]` to space automatic runs for
different subjects. A qualifying crossing waits until the cooldown has elapsed.

Use [nexus-execution](../nexus-execution/SKILL.md) when the operator needs to
review capability declarations or approve an exact assignment.

## Manual delivery and replay

An operator with an enabled local daemon and private policy can use
`nexus hooks trigger MANIFEST --input EVENT --state-dir DIR --database DB`
to enqueue an enabled webhook manifest. Internal events cannot be submitted this way. Retrying the same delivery gives the same run ID.
The worker then presents a pending assignment for exact local approval.
If the queue is full, retry the same delivery after capacity frees.
Internal events and deadlines wait automatically and resume from the
committed transition.

An operator can use `nexus hooks replay RUN_ID --project-id PROJECT
--operation-id UUID --manifest MANIFEST --input EVENT --state-dir DIR
--database DB` after the original run settles. Supply the same event bytes
and the current enabled manifest. Keep the operation UUID for retries.
The new run links to the original and requires its own approvals. For a signed
event on a shared controller, use `nexus-server execution-replay` with the
current private source directory and the original event file.

For a committed internal condition, use the original firing's run ID and omit
`--input`. The controller equivalent is `nexus-server hook-replay`.
Use the current enabled revision and review the original evidence and condition
in the run detail. The replay creates its own approvals without rearming the
subject.

## Activate an internal trigger

To activate an internal trigger, authorize its exact event in each capability's
enabled private execution policy and require local approval. Use the existing
SQLite database of the intended daemon. Run
`nexus hooks apply MANIFEST --state-dir DIR --database DB`. The manifest's
actions must resolve to one canonical project. The running service consumes
eligible changes committed after activation. Applying the same definition
again preserves pending transitions, counters and timers. Applying a new
revision resets this pending state. Use `enabled = false` to pause consumption. Runs already queued remain available for exact local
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
