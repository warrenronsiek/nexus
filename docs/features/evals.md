---
feature: evals
---

# Evaluation history

## What

Nexus retains the caller's evaluation definitions, motivations, reported executions,
assessment passes, comparisons, and decisions as immutable project-scoped records.
It stores what was tried and why it changed. Callers own execution, grading,
sampling, retries, budgets, routing, and improvement loops. Nexus never executes
an imported artifact or launches an evaluation.

## Why

A score alone cannot explain what it measured or why a case existed. Typed links
connect immutable case, suite, grader, metric, repository, model, and target revisions to
the changes that motivated them, then to runs and individual calls, grades, and
decisions. Historical missing rationale remains an explicit gap.

## Data flow

```mermaid
flowchart TD
    C[Caller records definitions and evidence] --> V[Validate typed records and references]
    V --> T[Atomic immutable bundle publication]
    T --> D[(SQLite or PostgreSQL)]
    G[Pinned Git file or LFS identity] --> V
    B[Necessary new bytes] --> U[Bounded resumable chunk upload]
    U --> H[Verify complete SHA-256 content]
    H --> D
    D --> Q[Bounded list, detail, and why traversal]
    D --> E[Portable export with external Git dependencies]
```

The caller supplies closed typed records and its own occurrence times. Nexus
binds project and actor provenance, validates identifiers and content bounds, and
checks every internal link before publishing the complete bundle. Existing
identical records replay without changing their original attribution; conflicting
immutable content fails the entire transaction. The selected database is the
authority for recorded facts and uploaded bytes. Query projections expose their
limits and never interpret artifact bytes as instructions.

## Implementation

`src/evals/` owns public record types, their closed variants, relationship
derivation, and validation. `Store::record_eval_bundle` publishes records and
indexed links/dimensions through Diesel's typed DSL. `Store::list_eval_records`
uses opaque ID cursors with a server receipt-time cutoff and bounded
project/kind/repository/model/text filters. Later ingestion cannot enter an
already-started traversal, including records with earlier occurrence times.
`id_prefix` selects literal, case-sensitive record-ID prefixes (1–512 UTF-8
bytes, nonblank and control-free). It composes with the existing filters and
receipt-cutoff cursor. SQL wildcard characters remain literal. V18 supplies a
backend-specific prefix index; a character-prefix equality check preserves exact
case on SQLite as well as PostgreSQL. Use this filter to navigate a known record
namespace without searching unrelated record bodies. `search` retains its
case-normalized literal substring search over titles and encoded records.
PostgreSQL migration V33 adds a trigram index for this predicate. The service
admits one eval text search at a time, independent of interactive reads, and
PostgreSQL cancels any search statement that runs for two seconds. An expired
search returns an error; the caller can narrow the search term or add filters
and retry with the same cursor.
`Store::get_eval_record` returns the original typed body and provenance.
`Store::why_eval_record` follows the recorded evidence graph with a bounded
visited set, including incoming superseding explanations/decisions, regrading,
artifact verifications, and caller-reported lifecycle events. Ordinary incoming
run references are not expanded.
A truncated graph is explicitly marked.

Metric revisions retain meaning, arbitrary unit and value-format descriptions,
optional value-schema and interpretation text, and a calculation definition with
description, optional formula, pinned source artifacts, population, aggregation,
exclusions, and missing-data policy. Every revision links its motivating change.
Measurements name an exact metric revision and assessment subject (including a
whole run), explanation, input records, and artifact evidence. Their value is
opaque exact inline text, an artifact reference, or an unavailable reason. Inline
text preserves empty values, large integers, decimal precision, JSON, CSV, and
caller-defined representations without numerical coercion. Nexus neither parses
the declared format nor validates it against the optional schema, executes its
calculation, normalizes units, or enforces an optimization policy.

Comparisons may name exact metric revisions, measurement records, or both;
measurement links already resolve their definitions. Historical
inline numeric grades and comparison metrics remain supported with their original
wire representation; that float path is optional for new comparisons. Definition
changes append motivated metric revisions. Correcting a measurement appends a
replacement with the same metric revision and subject, preserving the original
value. `why` follows definitions, calculation inputs/sources, and incoming
measurement corrections. Units or names alone establish no semantic equivalence.

Git is the default backing for committed code, prompts, tool definitions, skills,
fixtures, and images. Pinned references include repository, full commit, object
format, relative path, and optional verified blob identity. LFS payload identities
remain distinct from pointer identities. Repository/model/target links preserve
pair histories and arbitrary named target components. A Git reference does not
upload a checkout, fetch a URL, execute filters, or guarantee external retention.
Capture provenance and later verification are independent records.

New bytes use SHA-256 content identities and at most 256 KiB per chunk. Begin is
idempotent by project/digest/length; chunks are immutable and conflicting retries
fail. Only a complete digest-verified upload can back a newly accepted artifact.
Chunk retrieval exposes verified bytes only. Empty content is supported. The
caller may explicitly abort an unverified upload and retry corrupt or interrupted
content. Verified evidence cannot be aborted. Each upload has a server-generated
UUID retained in portable transfer; verification must publish against that same
generation, so aborting and beginning another upload cannot reuse an older
verification result.

The per-blob limit is 1 GiB. Service verification reads each immutable chunk under
a short store guard, hashes outside the guard, and publishes only after checking
the declared count. Larger content remains Git/LFS backed or is divided into
caller-owned artifacts. This limit is explicit rather than silent truncation.

Records accept at most 64 inputs per bundle, 64 KiB per encoded record, 128 direct
links, and 64 items per ordinary page or why traversal. Histories can be retrieved
over successive pages. A record's score, attempt status, declared capture state,
and artifact availability remain separate. Regrading adds a new grade record
and retains the old grader and outputs. Selection events identify effective and
receipt time without selecting an unknown fork automatically.

Component-local grades pin their supporting call IDs. Every pinned call must name
the grade's exact attempt and runtime instance. Model filters follow only those
calls; empty pins leave the model association unknown. Target declarations,
sibling calls, later ingestion, and import order cannot assign a model to that
component's score. Repository participation remains linked through the attempt.

Revision ancestry must be acyclic and retain its stable identity. A trial's case
must belong to the run's pinned suite. Retry and call parents retain their trial
and attempt scope respectively; regrades retain their assessment subject, and a
selection predecessor must name the same selection scope. These constraints are
checked before publication and again during portable import. All temporal
predecessor chains must also be acyclic; ancestry validation is bounded to 4096
records for both temporal chains and revision graphs.

Run, trial, and attempt state changes use immutable `lifecycle` records linking
the subject and optional previous event for that exact subject. Original reported
states remain unchanged. Event occurrence and receipt times remain distinct;
Nexus records the caller's report without inferring a timeout or executing work.
Ordinary detail reads include a derived `lifecycle` view with the initial state
and up to 64 report frontiers: reports not continued by another report. A linear
history exposes its latest report, while competing branches remain separate
frontiers with their record IDs, states, occurrence and receipt times. More than
64 frontiers sets `truncated`; Nexus chooses no winner and rewrites no facts.

Portable format 4 includes records, their links and filter dimensions, upload
metadata, and chunks. Format 2 and 3 imports remain supported. Git dependencies
remain external in these reference-preserving database snapshots; export does
not claim a self-contained Git archive. Stream tables use extensible visited
tracking and encoded-byte-aware batches. Existing snapshot size limits remain
explicit. Equivalent V12 migrations support SQLite and PostgreSQL.


## Visual history reads

The `dashboard` action of `nexus_evals` supplies the authenticated web overview
without client-side record fanout. Groups retain stable suite and target
identities across revisions, plus the exact indexed repository and model-label
sets of each result. Stable component/role-to-declared-model and repository
mappings distinguish compositions even when their aggregate model sets match.
The labels explicitly distinguish declared assignments from observed call
attribution.
Unknown model attribution stays unknown; component assessments use their pinned
call dimensions. A run can appear in more than one composition group.

An evaluation is for a named agent or system. A target revision may declare it in
the optional `agent` field (nonempty, control-free, at most 512 bytes); the field
is omitted from stored payloads when absent, so earlier content hashes are
unchanged. Each dashboard group carries `agent` and `agent_declared`: the declared
name, else the ID of a single-component target, else the target identity. The
group `label` is `agent · suite · model`, where the suite part is the suite title
unless that title merely repeats the end of the suite identity (as generated
`suite/part-N` titles do), in which case it is the identity without a redundant
`agent/` prefix. The model part is the first observed model label, followed by
`+N` when more exist. Groups remain keyed by suite/target identity, components,
repository and models, so the label is presentation, not identity.

Selecting `group_id` returns result series keyed by exact metric/grader revision
and assessment scope. Points retain the run, suite revision, target revision,
occurrence time (`occurred_at`), original value, optional `numeric_value`, and
correction predecessor, oldest first, so each series is directly a dot chart over
time. Superseded results
are counted separately and excluded from plotted frontiers; competing correction
branches remain separate points. Distinct definition revisions never share a
series merely because their names or units match. Run status counts use current
lifecycle frontiers and show `conflicted` for branches instead of choosing one.

Charts optionally approximate values with explicit numeric formats (`number`,
`decimal`, `integer`, `float`, `numeric`, or `json number`) and legacy numeric
grades. Arbitrary formats, including numeric-looking category codes, remain
opaque. A finite scalar is plotted only when its JSON-number text
roundtrips and its magnitude is within the safe integer range. Precise decimals,
large integers, structured values, artifacts, and unavailable values retain their
exact representation and do not become zero. This is a display convenience,
not a new metric storage type or optimization policy. Metric meaning and the
caller's calculation description remain alongside the series.

The source read is capped at 4096 run, grade, and measurement records or 8 MiB
of payloads. The browser defaults to the last seven days and also offers
24 hours, 14 days, and 30 days. It sends an occurrence-time cutoff to the
server. MCP dashboard callers can supply `occurred_after` for the same
indexed path. When a cutoff is provided, the source read starts with the most
recent occurrence inside that window. With no cutoff, the source read starts
with the most recently received records. Dependencies can predate the window
and have a separate 4096-record/8 MiB bound. Missing context and bounded lifecycle frontiers
are disclosed. Responses cap groups at 512/192 KiB, series at 64/448 KiB, and
points per series at 512/256 KiB, keeping recent points and pinning the selected group metadata through display
bounds. Individual group metadata arrays also have count/byte bounds.
`truncated` and notices
distinguish partial source coverage from partial display rows; counts describe
the captured source population, never an unbounded all-history claim. Ordinary
paginated immutable history retrieval remains available for complete audit work.

Lifecycle frontier reads check indexed predecessor references for each candidate
report rather than scanning every predecessor in the project. Unrelated link
history does not change the frontier population or its existing bounds.

SQLite and PostgreSQL use the project-scoped occurrence-time index for a
windowed dashboard and the V15 receipt-order index for a dashboard without a
cutoff. Each source continuation seeks by the applicable timestamp and record
ID, preserving recent-first ordering and source bounds.

Dimension reads prefetch up to 1025 ordered rows per 64 source records and
retain at most 1 MiB of encoded complete groups. A cut or uncached group falls
back to the ordinary 129-row read with its existing 128-dimension disclosure.
Prefetching does not consume dependency capacity or change grouping semantics.

Source fetches use bounded 256-row pages while retaining the same 4096-record
and 8 MiB population limits.

Lifecycle lookup selects lifecycle record kinds and keeps each predecessor check
inside a scalar correlated predicate. PostgreSQL cannot flatten that check into
a scan of all project links when a new project's statistics underestimate its
history. The existing target index supplies the project/record probe.

The dashboard batches lifecycle frontier lookups for runs in its selected
population and reuses run grouping context across results. An oversized batch
falls back to the bounded single-run lookup. The browser uses the picker groups
from the same response as the selected result series.

### Agent selection and bounded dependency batches

The dashboard accepts optional `agent` selection across configuration groups;
`group_id` continues to select an exact captured configuration. Exact series
identity remains definition revision plus assessment scope. Expanded calculation
evidence retains source artifact IDs as well as prose. Points include
recorded model dimensions for presentation filters. No score is recomputed.
The browser also accepts existing configuration IDs in its agent selector so
previous `set` links remain inspectable. This compatibility is confined to the
selection boundary; configuration identity and recorded history are unchanged.
Selected agent configurations are prioritized before the bounded group display
cap so a linked agent retains its picker and provenance context.

Dashboard dependency reads prefetch three bounded graph frontiers in typed
Diesel batches (at most 256 records per round and 4 MiB per page). This does not
change the existing 4096-record/8-MiB admission order, truncation notices, source
precision, or fallback semantics. A 65-run regression enforces a query budget
without imposing a hardware-dependent wall-clock assertion. Unused prefetched
payloads do not consume dependency capacity. Dashboard run/result counts retain
the captured source population for both agent and group selection; per-group
counts remain on each configuration.

## Internal hooks

The `eval.recorded` [internal hook](hooks.md) receives the new record ID and
its kind, with a state suffix where available. For example, `run.failed` groups
by suite, `trial.completed` by case, `attempt.failed` by trial, and
`grade.completed` by grader. Lifecycle, decision and verification records use
the subject they describe. Other records use their own IDs. `eval.blob_changed`
reports `started`, `verified` or `aborted` for one digest and upload ID.
Replays and imported records do not create new events.
