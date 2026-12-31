---
feature: tickets
---

# Tickets

Tickets preserve what an agent was asked to do, how the request changed, and
what came of it. A distinct assignment gets one project-bound ticket with a
title, a summary, and an optional caller assignment reference. Follow-ups and
delegated attempts on the same assignment share its ticket ID across host
sessions. Work History continues to own execution identity and timing. The
caller decides when the work is finished and where it is delivered.

## Recording an assignment

Agents deliberately submit a summary at intake through `nexus_tickets` or
`nexus tickets create`. A caller with a structured assignment can submit the same
operation with its stable assignment key. Host callbacks continue to record
execution or coordination evidence through their existing paths. Ticket
creation does not copy the prompt, infer an assignment from a turn or subagent
callback, or introduce a blocking hook. The agent continues the work if Nexus is
unavailable and can retry the same keyed submission.

The caller supplies a stable creation key within the bound project, and Nexus
assigns the corresponding ticket ID. An exact retry returns the original
identity, actor, and recorded time. A conflicting create under the same key
fails. Use the original key across transport retries and a distinct key for
each independent assignment. The optional caller assignment reference and a
Work History link preserve different source identities. Nexus does not match
distinct assignments by text or host session.

## Timeline

The ticket displays one timestamped sequence in append order.

| Entry | Meaning |
| --- | --- |
| Plan | A drafted or revised approach. The latest plan is current and earlier versions remain in the timeline. |
| Comment | A note about the work or its evidence. |
| Addendum | A change to the request, constraints, or acceptance criteria. |
| Resolution | An optional account of the observed outcome. |

The caller creates plan revisions with `set_plan` and other entries with
`comment`. Both take a stable mutation key within the ticket. Exact replay
retains the original entry receipt. Reusing that key for changed content is a
conflict. Each entry has its own identity and attributable recording time.
The ticket can accept later work and evidence after a resolution. An opened PR,
a merge, and a verified deployment can each have their own entry. Tickets have
no transition rules, completion timestamp, or mandatory resolution.

An [internal hook](hooks.md) can watch `ticket.opened` from creation or
`ticket.entry_added` with the entry kind as its state. For an elapsed-time
check on `ticket.opened`, the service checks again for a resolution entry
before queueing an investigation. Any resolution satisfies this check.
Later notes and links remain available without restarting the clock.

## Relationships and discovery

Feature tags pair a repository identity with its feature key so tickets use the
same coordinates as the Code Map. Typed links connect a whole ticket or an exact
timeline entry to a related record. Stable IDs and exact external coordinates
preserve provenance through renames and concurrent work. Repeated tag/link
writes are idempotent. Backlinks find project tickets that cite a known record.
Internal targets must exist in the same Nexus project. They include tickets,
SOS reports and issues, Code concerns, Papercuts, Audit runs, evaluations, Work
History records, Delivery records, and application traces. Delivery links reuse
the existing Delivery subject, including its project-local ID for a registered
pull request. External issues and unregistered PRs use provider, repository,
and record ID, with an optional URL.

The Audit run records a Ticket reference as the exact subject when the control
audits the request itself. When the control covers a Git revision, exact staged
patch, or other independent subject, preserve that subject and include the
Ticket reference as evidence. Supply an entry ID when the association pertains
to a particular entry. The Audit registry retains the execution result,
findings, and follow-up. Recording the relationship does not change either
record's outcome.

Search uses a case-insensitive literal substring across ticket ID, title,
summary, and all timeline entries, including earlier plans and later addenda.
When the caller combines text, feature, and related-record filters, each filter
must match. A matching entry can be retrieved independently of the current
timeline page. Search, detail, and backlinks use bounded reads with cursors.
Pages obey both a row limit and a serialized response budget. A detail response
sets `more_links` when the displayed forward links omit retained evidence.
Related-record filters and paged backlinks query the complete link index.

## Persistence

`TicketAction` defines the typed input contract and `Store::ticket_command`
owns project-scoped persistence and queries. V32 adds ticket, entry, feature,
and link tables in both SQLite and PostgreSQL. Create and append publish the
record and its initial links atomically. They use the existing serialized write
contract to assign entry order and make retries safe across concurrent calls.
Audit-generated backlinks share that transaction and can accumulate beyond the
manual link limit.

New tags and links emit `ticket.tagged` and `ticket.linked` in the same
transaction, including associations created with the ticket or an entry.
Hook events identify the ticket and the new record. They omit title, summary,
entry text, and linked content. Exact retries create no additional events.

## Interfaces

`nexus tickets schema` exposes the action contract. `nexus tickets request FILE`
accepts those same JSON actions (`-` reads standard input). The CLI also exposes
`create`, `set-plan`, `comment`, `tag`, `link`, `get`, `search`, and `backlinks`.
MCP uses the same typed actions, and the authenticated browser exposes
project-bound reads. The bundled [Tickets skill](../../skills/nexus-tickets/SKILL.md)
is installed by `nexus setup` and available as the `nexus://skills/nexus-tickets`
MCP resource. The [setup instructions](../../skills/nexus-setup/references/agent-instructions.md)
show how to add ticket intake to repositories' existing agent guidance.

A ticket can link to an existing execution run with the target
`{"kind":"execution_run","id":"RUN_UUID"}`. The run must belong to the
ticket's project. The Hooks run detail shows related tickets through the
same project-scoped backlink reader.
