---
name: nexus-tickets
description: Record a new agent assignment, keep its plan and chronological notes, link the resulting work and evidence, and find related prior tickets.
---

# Record the request and its outcome

Use `nexus_tickets` or `nexus tickets` in the repository's Nexus project. A
ticket describes a distinct assignment. Its ID carries that intent across
agent sessions, plans, reviews, implementation, and delivery.

## Start and continue an assignment

- At intake, turn a new assignment into a short title and a summary of the
  requested result. Include material constraints and acceptance criteria when
  the requester supplied them. Use the caller's assignment identity when known
  and save a stable creation key. Submit only the content needed for the work.
- Reuse an existing ticket ID for steering, follow-ups, resumed work, and
  delegation on the same request. Pass it explicitly to contributors and
  reviewers. Create a separate ticket for an independently assigned task and
  link the two if they relate.
- Add area tags using the repository and feature keys used in the Code Map.
  Search by text, feature, or linked record to find prior work before settling
  the approach. Read matching entries and their evidence through the ticket ID.
- If delivery is unavailable, keep the original keyed request for a retry and
  continue the assignment. An acknowledged response supplies the ticket ID.
  Keep raw prompts, transcripts, and sensitive material out of ticket text.

For a quick submission, use `nexus tickets create --key KEY --title TITLE
--summary SUMMARY`. Use the MCP tool's input schema or `nexus tickets schema`
for the full contract. Pass the equivalent JSON object to `nexus tickets request
FILE`, using `-` for stdin. This example records a caller's task ID and a feature.

```json
{
  "action": "create",
  "key": "runner:dispatch-0416",
  "assignment": "dispatch-0416",
  "title": "Keep delivery retries tied to the original run",
  "summary": "After restarting the service, replay must retain the original run ID.",
  "features": [{"repository": "example/nexus", "key": "delivery-coordination"}]
}
```

## Record plans, changes, and evidence

- Use `set_plan` after drafting a plan. A revised plan is a new entry with a
  new key. The latest plan is current and previous versions remain readable.
- Use `comment` for notes, `kind: "addendum"` for scope changes, and
  `kind: "resolution"` when you have an outcome worth recording. Entries form
  one chronological log. A resolution explains the observed result and its
  evidence. Later work can append directly to the same ticket.
- Reuse the same key and payload when replaying a create, plan, or comment.
  Give each genuinely new plan or note a new key. A key collision with
  different content is an error. Use `tag` and `link` to add associations.
- Link to canonical record IDs for SOS, Code concerns, Audit, execution,
  and delivery evidence. Add a link to a ticket when it supports the overall
  request and to a specific entry when it supports that entry. Use `backlinks`
  to look up tickets that already reference a known record.
- When opening a PR, record what it changes and link the PR. Record a merge
  when observed and a deployment when independently verified. If the work was
  superseded, withdrawn, or resolved without a PR, describe that outcome in a
  resolution entry using the evidence you have.

This comment attaches an observed PR to the entry. Substitute the registered
Delivery PR ID and the ticket ID returned by Nexus. For a PR with only a
provider record, use `external_pull_request` with its provider, repository,
and provider-assigned ID. Include its URL when available.

```json
{
  "action": "comment",
  "ticket_id": "TICKET_ID",
  "key": "retry-fix-pr-opened",
  "body": "Opened a PR that replays outstanding deliveries under their original IDs.",
  "links": [{"kind": "delivery", "subject": {"kind": "pull_request", "id": "PR_RECORD_ID"}}]
}
```

## Link Audit evidence precisely

Follow the [Audit skill](../nexus-audit/SKILL.md) and the applicable control's
procedure. When the ticket itself is the audit subject, identify it by ticket
ID and include the entry ID if the procedure covers a particular entry. For a
review of an exact revision, staged diff, or release, retain that exact subject
and attach the ticket as evidence. Read the Audit run for its observed result,
findings, and follow-up. An outcome written by the implementing agent is its
own record.

For overdue investigations, use [nexus-hooks](../nexus-hooks/SKILL.md)
with `ticket.opened`. A `resolution` entry satisfies the outstanding-work
check. Use `ticket.entry_added` to react to plans, comments, addenda or
resolutions and `ticket.tagged` or `ticket.linked` for new associations.
