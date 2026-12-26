# Nexus Hooks and distributed execution — implementation plan

The first-release workflows are implemented in the checkout. Signed requests and committed papercut transitions use the same durable queue, with isolated local or enrolled execution and project-scoped inspection. The progress ledger distinguishes verified behavior from remaining delivery evidence and rollout work.

## 1. Goal and acceptance criteria

Nexus should receive explicitly configured, authenticated external events and react to committed internal Nexus domain conditions, turning both into work performed by agents and tools in a registered development environment. An agent should be able to discover, configure, test, and manage this automation through Nexus without studying its source code. The initial workflows are:

1. An external dependency/container vulnerability or outdated-dependency notification arrives from AWS or another service. Nexus validates its shape, maps it to a known project, queues it, requests a Codex dependency update on an approved machine, and records the run, output, changes, tests, and result.
2. An authenticated voice recorder or transcription application sends a natural-language instruction. Nexus routes it to an approved project and agent, presents any required approval, and records the execution and outcome. Transcription itself is outside Nexus.
3. An ordinary configured script (or a sequence of agent and script actions) can be triggered through the same pipeline without adding Rust code for that webhook or script.
4. An existing Nexus CLI installation connects to a shared Nexus server, registers its execution capabilities, and runs approved jobs as part of its ordinary daemon lifecycle. A second runner product or a development-machine inbound listener must not be required.
5. The local-only installation still works without a server, and the existing remote CLI/MCP/observability behavior still works without enabling automation.
6. An agent can follow bundled skills and use generated schemas and typed CLI/MCP operations to configure an eligible hook, validate a sample payload without starting any subprocess, register it, submit a permitted event, and inspect its history. Granting new host execution authority remains a separate local/operator decision.
7. A configured internal trigger responds to a Nexus domain condition such as a canonical papercut reaching ten upvotes. The threshold-crossing event durably queues the configured remediation and, where explicitly authorized, deployment sequence without an external webhook or periodically scanning the registry for threshold values.

The system is complete when these workflows work against both supported persistence deployments (local SQLite and shared PostgreSQL), with real CLI/daemon/server integration tests and negative security tests, not merely unit tests or mock screens. A fake executable is the deterministic default test fixture; live model integrations are optional explicitly authorized smoke tests, not a requirement for normal CI.

## 2. Repository baseline and reuse

The checkout was refreshed to `c2bf683` (merge of PR #84) on 2026-12-25. Earlier discussions used an older checkout. The updated repository already has:

- A shared `nexus-server` binary and Docker Compose deployment using PostgreSQL, as well as the local `nexus` daemon backed by SQLite. Diesel's existing backend abstraction, paired migrations, and logical SQLite export/import are the persistence foundation.
- `ClientConfig` local/remote modes and `NexusClient` in `src/runtime/client.rs` with authenticated remote transport, explicit project binding, and existing CLI and MCP behavior. MCP frame relay forwards ordinary tool requests to the selected service while machine-local lifecycle evidence remains local. Do not build a second connection mechanism for ordinary Nexus requests or change remote mode into a local state fallback.
- Axum HTTP runtime (`src/runtime/server.rs`), an existing authenticated API, and separate ingress/browser credential policies. Agent bearer credentials are not sufficient to grant host execution.
- Bounded subprocess capture and provider invocations in `src/process_capture.rs`, `src/runtime/bounded_io.rs`, and `src/agents/`. Reuse process supervision where contracts agree. Existing analyst/review/memory providers deliberately have different permission semantics; never weaken them to implement agent jobs.
- Generated JSON schemas (`schemars`), typed `ServiceRequest`/response and MCP tool definitions, bundled skills installed by `nexus setup`, and feature-shaped documentation.
- Authenticated read-only Elm/D3 browser observability, which replaced the old terminal dashboard. Add Hooks and Runners destinations to the current browser UI, not a resurrected TUI or a second frontend. Mutating administration remains CLI/MCP/local operator operations unless a separately secured approval UI is designed.
- Existing project identity, coordination lifecycle, Work History, delivery coordination, Tickets, and Audit. Link to their canonical evidence rather than reconstructing it from arbitrary logs. Do not confuse a successful process exit with a successful PR, deployment, control audit, or completed ticket.

Before editing, rerun the feature map and read the affected specs, entry points, and current `AGENTS.md`/`nexus-development` skill. The plan names proposed features and interfaces: allow implementation naming to follow the current repository's conventions where doing so preserves the contracts below.

## 3. Architectural decisions

### 3.1 One Nexus installation, two deployment modes

- **Local mode:** the existing SQLite daemon owns automation state and executes locally using the same capability checks and execution engine as remote mode. An optional loopback ingress listener may submit hooks to that daemon; disabled by default.
- **Remote mode:** the existing CLI and MCP companion continue to use the configured remote endpoint for normal Nexus operations; the shared PostgreSQL service owns hooks, run scheduling, machine registration and execution history. A local daemon extension on an enrolled machine obtains work from that endpoint and owns local policy enforcement and execution. Existing ordinary operations do not need to go through a new runner proxy.
- A **runner** is the registered execution capability of a Nexus installation, not a companion product. Enrollment, service start/stop, status, and configuration use the ordinary `nexus` CLI and installation lifecycle. Remote connectivity alone never enables execution.
- The server container needs neither developer tool credentials nor access to developers' machines, checkouts, Docker sockets, or SSH keys. The machine initiates each transport connection. A runner may be on the same physical Docker host, on a separate EC2 development host, on a laptop, or in an isolated disposable environment.

```mermaid
flowchart TD
    E[External event source] --> I[Optional public signed-event ingress]
    I --> H[Hooks: authenticate, validate, map]
    H --> Q[Durable execution queue]
    N[Committed internal domain events] --> H
    C[Existing Nexus CLI and MCP] --> S[Configured Nexus service]
    S --> Q
    Q --> T[Job assignment and lease endpoint]
    R[Existing Nexus daemon with execution enabled] -->|Outbound authenticated poll| T
    T -->|Job and lease response| R
    R --> P[Independently approved local capability policy]
    P -->|Allowed| A[Local agent or command executor]
    P -->|Denied or pending approval| R
    A --> R
    R -->|Heartbeats, bounded logs and completion| S
    S --> D[(SQLite local or PostgreSQL shared)]
    S --> V[Existing read-only observability UI]
```

### 3.2 Feature ownership

| Feature | Responsibility |
| --- | --- |
| `runtime` and `configuration` | Existing client/daemon/server transport, endpoint selection, service lifecycle, request adaptation, secret handling. Extend rather than duplicate. |
| `remote-connectivity` (proposed feature) | Execution machine enrollment, authenticated workload identities, registry, renewal/revocation, outbound worker channel. Own trust and membership, not job semantics. |
| `execution` (proposed feature) | Typed capabilities, local policy, jobs, leases, attempts, process execution, approval/cancellation, bounded logs/results, routing. Owns execution independent of trigger. |
| `hooks` (proposed feature) | Source and trigger definitions, input schemas, authentication/anti-replay, internal event subscriptions, event mapping, conditions, hook revisions and orchestration. Requests execution; does not invoke processes directly. |
| `persistence` | Backend-parity storage, typed transactions, migrations, portable state and typed read models. |
| `observability-ui` | Authenticated bounded read projections and details into the existing browser UI. |
| `installation` | Same installed CLI and bundled skills; optional user-level managed daemon/service lifecycle. |

If the remote identity/runner channel fits more naturally inside `runtime`, explicitly record that ownership decision rather than creating a shallow duplicate subsystem. Each real capability belongs to one owner. Layer boundaries use typed requests/results; dynamic JSON is confined to intentional schema-governed wire/input/template boundaries.

### 3.3 Domain concepts

- **Source:** an authenticated external principal and allowed route set, or an explicitly enumerated internal Nexus domain event publisher. A signing key, certificate, or relay identity belongs to an external source, not a global execution token. Internal identities are minted only by committed service operations, never asserted by inbound callers.
- **Trigger:** method/path, source binding, input schema and delivery-ID/freshness policy. Initial trigger types are signed webhooks and typed internal Nexus domain events with declarative conditions; CLI/MCP manual submission is another authorized adapter to the same domain operation. Later timers and external event subscriptions use the same pipeline.
- **Event:** immutable received event identity, source, validated payload or retention reference, delivery ID, digest, receive time, verification metadata.
- **Hook:** named/versioned declarative rules linking a trigger to a sequence of action requests; enabled/disabled state; optional simple typed filters; routing and expiry policies. An event resolves an immutable hook revision before enqueue.
- **Capability:** reusable local executable or agent profile with allowed project(s), typed inputs, local instruction policy, executable/argv, sandbox/credential/network policy, time/resource bounds and approval mode. Its locally approved version or digest is advertised to the server; server-side metadata is not authority.
- **Runner:** stable authenticated machine identity with explicitly advertised project/capability pairs, policy digests, protocol version, bounded resource slots, and last-seen/credential/revocation state.
- **Run:** one hook occurrence, bound to the accepted event and exact hook revision (or a manually submitted authorized action). Owns ordered action progression and final outcome. Multiple deliveries of the same authenticated event must not accidentally create multiple runs.
- **Job/assignment:** one ready action of a run, routed to an eligible runner; carries typed inputs, target project alias, capability identifier/revision, job ID, deadline, lease/fencing identity, correlation and authorized source evidence. No remote arbitrary program, argv, shell, filesystem path, environment, or permission option.
- **Attempt:** one actual start or explicit retry of a job; identifies the runner, policy digest, process/session correlation, timing, outcome, exit/timeout metadata and log sequence. Attempt results are immutable/append-only facts, projected to the run status.

Separate trigger ingestion, job assignment, and process start. A webhook returning `202 Accepted` means durably received and queued, not locally authorized, started, or completed.

## 4. User and agent experience

Illustrative CLI surface; integrate into existing `nexus setup`, configuration, and command-family conventions rather than creating conflicting connection files:

```sh
# Preserve current local/remote configuration behavior; enrollment is opt-in.
nexus connect https://nexus.example.com
nexus connection status
nexus runner enroll --enrollment-file /private/one-use-invitation
nexus runner status
nexus runner enable                 # explicitly approved local operation
nexus runner disable
nexus runner capabilities

# Hook definitions and inspection (central or local service)
nexus hooks schema
nexus hooks validate dependency-update.toml
nexus hooks apply dependency-update.toml
nexus hooks list
nexus hooks show dependency-update
nexus hooks test dependency-update --input example-event.json
nexus hooks trigger dependency-update --input example-event.json
nexus hooks runs dependency-update
nexus hooks logs RUN_ID
nexus hooks cancel RUN_ID
nexus hooks replay RUN_ID           # explicit new run; linked to original
nexus hooks enable dependency-update
nexus hooks disable dependency-update

# Local capability definitions and permissions
nexus execution schema
nexus execution validate capabilities.toml
nexus execution capabilities
nexus execution approvals
nexus execution approve JOB_ID     # exact input digest, policy and deadline
```

Actual implementation may prefer tagged request families (as existing `nexus tickets`, `nexus audit`, etc. do) and `schema` / `request FILE` escape hatches over many thin commands. `connect` is a convenience over existing `[client]` and project binding, not a new competing config system. Provide noninteractive JSON results and structured diagnostic categories as well as readable terminal output. Enrollment secrets are accepted via protected files, stdin, or a safe interactive flow, not command-line secrets. Service startup/restart/upgrade must preserve existing lifecycle behavior; never silently enable a runner during a normal `nexus setup` or connect operation.

## 5. Declarative configuration contract

All examples below are **proposed** manifests, not supported syntax at the baseline revision. Use strict versioned typed TOML; unknown configuration fields and invalid values fail closed. Generate JSON Schema from Rust types wherever practical and ship working examples checked against actual parser and deployment validation. Relative schema/template paths resolve relative to the manifest. Import referenced bytes into the pinned revision (not a live pointer that can silently change queued instructions). Restrict file sizes, schema depth and evaluation time; disallow network or arbitrary file `$ref` resolution.

### 5.1 Hook manifest: automated dependency update

```toml
version = 1
id = "dependency-update"
name = "Remediate outdated dependencies"
enabled = true

[trigger]
type = "webhook"
source = "dependency-monitor"
schema = "./dependency-event.schema.json"
idempotency_key = "/event_id" # JSON Pointer, not executable expression

[[actions]]
capability = "dependency-update"
project = "backend"
[actions.inputs]
package = { event = "/package" }
current_version = { event = "/current_version" }
target_version = { event = "/target_version" }

[execution]
max_concurrent_runs = 1
queue_timeout_seconds = 3600
max_attempts = 1
```

Example `dependency-event.schema.json`:

```json
{
  "type": "object",
  "required": ["event_id", "package", "current_version", "target_version"],
  "properties": {
    "event_id": {"type": "string", "minLength": 1, "maxLength": 128},
    "package": {"type": "string", "minLength": 1, "maxLength": 200},
    "current_version": {"type": "string", "maxLength": 100},
    "target_version": {"type": "string", "maxLength": 100}
  },
  "additionalProperties": false
}
```

Example delivery to proposed `POST /api/v1/hooks/dependency-update/events` (with required signature and freshness headers):

```json
{"event_id":"alert-12345","package":"serde","current_version":"1.0.200","target_version":"1.0.218"}
```

The server maps validated data into typed capability inputs; the runner independently validates the local capability input schema and policy before rendering the local instruction template. Typed constants and JSON Pointer selectors are sufficient initially; avoid arbitrary embedded evaluators, executable templates, or shell interpolation.

### 5.2 Runner-local capability manifest

```toml
version = 1

[runner]
name = "development-ec2"
enabled = false # explicit opt-in, separately from connection mode
max_concurrent_jobs = 3

[projects.backend]
path = "/srv/development/backend"
project_id = "configured-nexus-project-id"

[capabilities.dependency-update]
type = "agent"
provider = "codex"
projects = ["backend"]
input_schema = "./dependency-capability.schema.json"
source_allowlist = ["dependency-monitor"]
instruction_source = "local_template"
instruction_template = "./dependency-update.txt"
approval = "automatic"
execution_profile = "restricted-development"
timeout_seconds = 1800
max_concurrent = 1

[capabilities.run-tests]
type = "command"
program = "/usr/local/bin/cargo"
args = ["test"]
projects = ["backend"]
source_allowlist = ["dependency-monitor"]
input_schema = "./test-capability.schema.json"
approval = "automatic"
execution_profile = "restricted-development"
timeout_seconds = 600
```

The template says, for example: update the identified dependency, inspect breaking changes, run relevant tests, and summarize the result in this approved project. The inputs are clearly delimited as untrusted data, not instructions. The runner executes its locally approved template and fixed agent adapter, not a remotely supplied prompt that can replace that template. Bound rendered input/output sizes; unknown variable names, missing paths, type mismatches and unapproved revisions fail validation. Never interpolate untrusted data into executable command lines or shell syntax. Commands execute a local fixed program and argv; variable data goes through an approved typed stdin/argument contract without a shell.

Define execution profiles locally: a directory/worktree policy, user/OS isolation policy, scoped credential references, network restrictions, process/time/resource bounds, output/retention policy. An execution profile may lower, never silently raise, an installed policy. Store secrets separately; prohibit inherited unrelated environment variables and ensure logs/config output exclude credential values. A capability update changes its content digest and requires re-authorization; do not let receiving server configuration amend local policy. Keep the local policy outside writable execution worktrees and inaccessible to jobs with authority to modify it.

### 5.3 Voice instructions

```toml
version = 1
id = "voice-instruction"
[trigger]
type = "webhook"
source = "personal-voice-relay"
schema = "./voice-event.schema.json"
idempotency_key = "/event_id"

[[actions]]
capability = "voice-instruction"
project = "backend"
[actions.inputs]
transcript = { event = "/transcript" }
```

The local `voice-instruction` capability selects `instruction_source = "authenticated_user"`, validates a bounded transcript, permits only approved projects and uses `approval = "required"` by default. Source authentication only proves the sending principal, not the speaker, transcript accuracy, or user intent; the approval must show the exact instruction. If unattended voice execution is later authorized, that is an explicit local policy change with scope and isolation appropriate to its broad input semantics.

Optionally route among preapproved project aliases with a constrained allowlist; never use an event's filesystem paths or executable names. Keep project selection explicit and auditable.

### 5.4 Internal Nexus conditions: self-reinforcing remediation

Hooks are not synonymous with webhooks. A webhook is one ingress adapter; a native Nexus domain event is another. Internal events should be a first-release trigger family, not a future integration or an HTTP POST from Nexus to itself. This supports a self-improving development environment: agents encounter and report friction, Nexus detects repeated impact, an authorized runner investigates and fixes it, and delivery evidence closes the loop. The same architecture can later respond to repeatedly failing evals, SOS escalation, Code Concerns recurrence, delivery failures, or other explicitly registered typed domain changes without hardcoding a special workflow for each use case.

Example manifest (proposed syntax):

```toml
version = 1
id = "papercut-remediation"
name = "Remediate recurrent developer friction"
enabled = true

[trigger]
type = "internal"
event = "papercut.upvote_count_changed"
project = "backend"  # resolves to an authorized canonical project binding

[trigger.condition]
type = "threshold_crossing"
field = "/upvote_count"
operator = "reaches"
value = 10

[trigger.firing]
policy = "once_per_subject"
subject = "/papercut_id"
# No historical catch-up by default; explicit preview/replay if desired.

[[actions]]
capability = "papercut-remediation"
project = "backend"
[actions.inputs]
papercut_id = { event = "/papercut_id" }
upvotes = { event = "/upvote_count" }

[[actions]]
capability = "run-tests"
project = "backend"

[[actions]]
capability = "review-and-create-pr"
project = "backend"

[[actions]]
capability = "deploy-approved-change"
project = "backend"
# Actual action output and deployment environment schema are explicit and validated;
# deployment can run automatically only if local capability and delivery policy allow it.

[execution]
max_concurrent_runs = 1
max_attempts = 1
```

The local remediation capability uses a pinned instruction template to retrieve the exact canonical papercut and its reports via scoped Nexus tools, diagnose the root cause, implement a fix and record observed tests. Papercut text is historical evidence, not a privileged instruction. Use a dedicated isolated working environment/worktree with scoped credentials. Depending on policy, run configured tests and review, create a PR, then deploy via the existing approved delivery mechanism. If deployment is not authorized or its prerequisites are not satisfied, report that it is blocked or pending approval; do not claim that the fix is deployed because Codex exited successfully. Link the run, fix and actual PR/rollout/verification evidence to the canonical papercut. Only resolve it on the defined evidence/authorized workflow, not automatically on process exit. This is the intended closed feedback loop.

Implementation contract:

- **Domain-event catalog.** Register stable, versioned event types and generated payload schemas with project binding, subject ID, causal/mutation ID, previous/current typed facts and time. Expose that catalog to CLI/MCP/skills so agents can discover event fields and supported condition operators. First event is `papercut.upvote_count_changed` for a committed canonical issue count change; include the old/new authoritative count and canonical identity. Do not accept that event kind on public ingress or permit arbitrary SQL, raw database scans or evaluation of LLM-generated expressions. Extend catalog through deliberate feature adapters as other internal events become useful.
- **Committed transitions, not snapshots or polling.** Papercuts already records first reports, normalized-repeat upvotes, manual upvotes, reopen and consolidation in typed transactions (`src/persistence/papercuts/`). Publish resulting canonical count transitions from those transaction paths, including consolidations that move/aggregate count. Reuse the existing durable event ledger when it provides exact, ordered, replayable transition facts; otherwise add a typed transactional outbox in the same mutation transaction. Never enqueue from an uncommitted observation or rescan arbitrary counters in a timer. A separate hook consumer reads committed records with durable cursor/receipts and evaluates matching subscriptions. Advance processing state atomically with any firing receipt/run enqueue (or retry safely). Preserve ordinary papercut reporting and advisory lifecycle responsiveness during scheduler/provider outages; provider/process execution is entirely asynchronous. Automation remains opt-in. If no runner is online, queue immediately and expose that state; do not imply instantaneous task completion.
- **Precise edge semantics.** A `reaches 10` threshold means `previous < 10 && current >= 10`; a count jump from 8 to 12 during consolidation qualifies. Repeated event deliveries and subsequent increments to 11 or 12 do not create extra runs. Default firing scope is once per stable hook ID + project + canonical subject + named condition/threshold, persisted transactionally; editing the hook does not silently rearm it. Treat merged/aliased issues using canonical IDs and reconcile firing receipts under consolidation, so a previously remediated duplicate cannot create a second open job inadvertently. A threshold policy defaults to a lifetime count once per canonical issue (including reopens); optionally support an explicitly configured resolution/reopen epoch or operator rearm in a later revision, with separate generation and clear boundary. Do not pretend ten upvotes necessarily represent ten distinct people: current papercut semantics count recorded encounters. Activation is prospective by default; enabling a hook when an issue already has ≥10 upvotes does not auto-backfill. Provide an explicit dry-run/backfill/rearm action if requested, with authorization and deduplication.
- **Typed condition engine.** Implement a small validated comparison/transition vocabulary (threshold crossing, exact state transition, optionally field equality) rather than a generic scripting language. Decode unknown event type, field or invalid operator/threshold as actionable validation errors. Store immutable condition revisions and firing decisions including source transition ID, before/after, subject and condition identity. Treat internal and external triggers as one event-to-run orchestration contract with different trust/decoding adapters; no special executor for papercuts.
- **Trust boundary.** Internal events are service-owned facts, not externally forgeable source assertions. A caller's normal Nexus write scope (here, report/upvote) is not general execution/admin authority. A compromised server or malicious sequence of otherwise valid reports could still generate qualifying internal events; source integrity is not proof that a remediation is safe. Runner policy must explicitly allow the specific internal event family, project, approved fixed instruction template, scope and environment, and require local approval/independent verification when appropriate. In contrast to independently signed external source events, internal events cannot protect against a compromised issuer by merely having the server sign them. Do not give the general event producer authority to deploy. Keep destructive/production deployment a separately scoped approved capability and respect existing delivery gates.
- **Feedback controls.** Record causation/correlation IDs, originating run, unique condition firing receipt, and bounded chain/automation budget. Dedupe by condition/subject; enforce per-hook/project concurrency, quota, cooldown and queue expiry, and do not recurse through events produced by the same run/hook lineage by default. Cross-hook chaining requires explicit configuration and bounded depth. Provide an operator pause/disable/kill switch; disabled hooks do not enqueue new runs, and existing jobs can be drained/cancelled separately. Automated agents reporting friction generated by their own run must not produce unbounded recursive execution or circumvent approval gates. Preserve the ability to rearm or explicitly retry after an actual failure without making every further upvote another automatic attempt.

The acceptance test for this scenario includes nine upvotes without dispatch, the tenth triggering exactly one queued run, subsequent upvotes not triggering, simultaneous threshold crossing and dedup, consolidated counts jumping across the threshold, worker restart/replay, disabled hook, cross-project denial, spoofed public internal event denial, unavailable runner with durable queue, no unauthorized deploy, and an allowed configured fake agent/test/deploy sequence with actual completion evidence.

### 5.5 Composition and extension

Start with a nonempty sequential `actions` list. Each action has independently typed inputs, local capability requirements and explicit success/failure handling (stop-on-failure by default). Action outputs may be selected by JSON Pointer from a validated structured result; do not parse arbitrary stdout as instructions. The server persists the next action only when its predecessor is durably complete. Store approval and output evidence separately from raw logs.

Representative chain: dependency update by Codex → fixed project tests → read-only independent Claude review → locally approved PR creation script → notification. Implement agent and command actions in the initial release. HTTP, MCP-tool, event emission, scheduled triggers, conditional branches, and DAG-style parallel workflows can be later typed extensions; no need for a general workflow VM. Future dynamic branching must have bounded evaluation and avoid event feedback loops. Existing delivery coordination records actual PR or rollout evidence; it is not a substitute for job execution state.

## 6. Security architecture and threat model

Core invariant: **Nexus Server may request a capability; only the locally trusted Nexus installation can grant actual execution authority.** Protect against unauthenticated ingress, stolen keys, replay, malicious payloads and prompt injection, compromised central server, malicious/compromised runner, compromised source, process escape, and unauthorized cross-project observation. No single signature, sandbox flag, worktree or network restriction is complete protection.

### 6.1 Source authentication and ingress

- Off by default. Use HTTPS and bind loopback by default; expose only event ingress behind a hardened TLS proxy or authenticated gateway, optionally private VPN/allowlisted networks. Do not expose runner enrollment, existing administrator/MCP routes, or local listener via the public webhook route. Preserve existing service API authentication and browser origin policy. IP filtering, source rate limits and WAF are additional defenses, not authenticators.
- First-class per-source credentials and scope: which hooks/project/action inputs a principal may activate. Separate source enrollment/admin from routine event delivery. No unauthenticated or bearer-only public execution-triggering webhook. Support HMAC-SHA256 for compatible integrations, asymmetric HTTP signatures for controlled senders, and mTLS where available. No bespoke signing primitives: [RFC 9421 HTTP Message Signatures](https://www.rfc-editor.org/rfc/rfc9421) and [RFC 9530 Digest Fields](https://www.rfc-editor.org/rfc/rfc9530) for Nexus-owned signing; use established crypto libraries and native documented provider verifier contracts for each adapter. Prefer asymmetric source keys for events automatically executing work: verification keys can be pinned on the runner without giving the Nexus server the signing private key.
- Verify against the original bounded bytes before JSON deserialization/transformation. Require signatures covering method, authority/target route and body digest, source/key identifier and creation/expiry metadata, plus unique signed delivery identifier/nonce as supported by the scheme. Verify digest against actual body; use constant-time comparison for MAC, secure random high-entropy keys, explicit allowed algorithm, expiration/future skew and rotation policy. Reject unknown/disabled keys, malformed signatures, oversized inputs and wrong method, route, source or signature algorithm. Never trust a client-supplied identity header from outside a validated proxy trust boundary.
- Providers such as AWS-related services or GitHub may have their own signing and replay contracts. Do not assume one provider's scheme applies to another. Implement adapters or a separately authenticated trusted relay when a provider cannot sign the desired envelope; document precisely which source identity and transformations are trusted. For HMAC providers without signed freshness or delivery ID, use supported provider evidence and durable replay detection (including signed body digest when appropriate), and explicitly restrict their automation authority. Do not invent missing freshness guarantees.
- Persist source-scoped signed delivery identity and event fingerprint transactionally with acceptance and queue creation. Exact retries return the same receipt (not another job); conflicting reuse fails and is audited. Apply bounded replay windows appropriate to sender retry behavior; keep durable dedup evidence as long as the permitted replay window requires. Rate/queue/body/schema complexity limits and per-source quotas prevent unauthenticated and authenticated resource exhaustion.
- A server-accepted event is not a runner-approved action. Automatic high-authority capabilities require runner verification of source evidence with local pins and deterministic input binding, or independent approval, to avoid accepting forged events from a compromised central service. A server signature alone cannot defend against server compromise; a shared HMAC secret known to the server cannot provide this independent guarantee either. Document residual risks and select explicit approval where independent end-to-end verification is not possible.

### 6.2 Runner machine identity and transport

- An administrator creates a single-use expiring enrollment invitation scoped to a machine/runner group and permitted project(s), with visible approval. Runner generates its private key locally, submits CSR and proof of possession, receives a unique short-lived client certificate bound to that runner. Use established TLS/PKI libraries and CA management; no custom cryptography. Enrollment transport verifies the expected server certificate/CA trust. Store private keys, credentials and trust roots with existing private-state/secret-file protections; no secret material in config show, manifests, browser, generic bearer logs or database snapshots.
- Dedicated mTLS job transport over outbound HTTPS, initially long polling. The runner authenticates the server; server verifies client chain, identity binding, expiry, registered scope and revocation on every job operation. Credential rotation/renewal is bounded and automatic, including recovery for expired/revoked certificates through explicit re-enrollment. Revocation denies assignments, renewal/reporting and future calls; define how a locally running attempt is cancelled or classified uncertain. Do not assume central revocation can magically kill a disconnected process.
- If mTLS terminates at a reverse proxy, use a separately protected listener and authenticated hop; trust verified identity only from that proxy, strip external identity headers, and prohibit direct access to the inner runner endpoint. Existing bearer auth never authorizes runner identity, enrollment or permission expansion. Keep public ingress, admin API, ordinary Nexus bearer, browser login, and runner identities separate trust scopes. Allow private network as an additional layer, not a replacement for identity.
- Store public registry metadata and certificate serial/fingerprint, not runner private keys. Allow name changes without changing stable identity. Bind assignment, renewal, logs and completions to the owning machine, project and current attempt/lease token. No runner can impersonate or obtain another runner's work.
- Expose minimal versioned typed job protocol (`poll`, `accept`, `heartbeat`, `append_log`, `complete`, `reject`), with cancellation and drain state returned on polling/heartbeat. No reverse shell, generic RPC tunnel, SSH, or arbitrary network port forwarding. Use current bounded HTTP client/serving patterns; long poll releases DB locks and blocking workers. Define protocol version and request limits; websocket/gRPC are possible transport changes, not domain changes.

### 6.3 Independent local authorization and execution

- Remote enrollment and execution enablement are separate, explicit local actions. Fail closed on missing/invalid local policy, unknown project/capability, policy revision mismatch, unauthorized source/input, expired job, approval mismatch, stale/reused attempt or over-capacity condition. Advertise only approved capabilities; routing is convenience, not authorization.
- Local policy pins program, agent adapter, project root, working directory policy, allowed input/source, minimum required isolation, sandbox and approval. Never let server or event data choose arbitrary command, extra flags, path, env, credentials, shell or permission level. Resolve and verify canonical approved paths at invocation time and prevent symlink/worktree escapes under the actual OS enforcement policy. Reject inherited dangerous environment; allow only declared environment values and narrowly scoped approved agent credentials.
- Require independent approval for broad natural-language, dangerous or ambiguous jobs; approval pins exact normalized input digest, capability/policy revision, project, runner, attempt and expiry. Approved one-time work cannot be substituted or replayed. Approver identity and policy decision are audited; agent-facing APIs cannot mint their own authority by writing arbitrary local configuration.
- Separate local daemon credentials/policy from child process credentials; do not run an unattended child as the same unrestricted OS user holding enrollment credentials or sensitive configuration. Dedicated restricted execution user or externally enforced isolation is the default unattended profile. A worktree isolates concurrent Git state, not credentials/filesystem or network. Dedicated VM/container is preferred for untrusted/privileged workflows; never give the controller host Docker socket, broad mounts, root execution or cloud metadata access. Developer-home full-credential use is opt-in and explicitly approved; even a trusted LLM may execute hostile code within its grants.
- Preserve current read-only analyst/review/consolidation permission guarantees. Extract/share process supervision, not privileged flags. Use spawn without shell, controlled stdin, bounded stdout/stderr capture, process groups/descendant cleanup, deadlines and cancellation. Fail-closed execution is distinct from existing lifecycle advisory fail-open behavior. Never block lifecycle observation on enrollment, approval, job queue, provider latency, or remote connectivity.

### 6.4 Security operations and audit

Credential issuance/rotation/revocation, hook/capability revisions, accepted/rejected authorization, event dedup, assignments, decisions, starts, cancellation and outcomes have attributable durable records. Rejected unauthenticated traffic is rate-limited/summarized; do not persist attacker-controlled arbitrary bytes or credentials. Avoid storing private voice payloads/prompts/stdout by default without a clear policy; bound captures, use access-scoped evidence, explicit retention and deletion for content, and preserve minimal audit metadata. Redaction is best effort, not the security boundary. Never display authorization/signature headers, secret values, private keys, or environment values in generic logs. Treat captured model output as untrusted when rendering in UI or returning through MCP (not fresh instructions). Require explicit configuration for exporting logs/content and put caps on output, retention and query results.

## 7. Scheduling, transport and durability

### 7.1 Routing

A hook may pin runner ID, allowed group, or a selector based on registered capability and exact version, bound project, isolation profile and required slots. Prefer known healthy eligible machines; queue until one is available, or expire explicitly. Enforce global, project, hook, runner and capability concurrency caps. Never fall back to a different project, node or weaker profile because a preferred runner is offline. Preserve normal agent coordination and record session/work identity for launched agents; use isolated worktrees for concurrent repository-writing jobs and enforce separate project scheduling limits.

### 7.2 State machine

```mermaid
stateDiagram-v2
    [*] --> Queued
    Queued --> Leased
    Queued --> Cancelled
    Queued --> Expired
    Leased --> AwaitingApproval
    Leased --> Accepted
    Leased --> Rejected
    Leased --> Queued: proven not started
    AwaitingApproval --> Accepted
    AwaitingApproval --> Rejected
    AwaitingApproval --> Cancelled
    Accepted --> Running: durable local start intent
    Accepted --> Interrupted: start uncertain
    Running --> Succeeded
    Running --> Failed
    Running --> TimedOut
    Running --> Cancelling
    Running --> Interrupted: loss or crash, uncertain outcome
    Cancelling --> Cancelled: confirmed process stopped
    Cancelling --> Interrupted: unable to confirm
```

Run states are projections over ordered jobs and immutable attempts; never mark a run succeeded until every required action has a successful terminal result. Use database-owned timestamps and atomic lease acquisition/fencing (transaction/CAS) with bounded lease expiry. Runner records accepted attempt and durable local **start intent before** spawning; persist completion/sequence locally before reporting it. If an attempt was delivered but never conclusively started, safely reclaim only with evidence that it cannot later start under the expired lease. If execution status is unknown after timeout, daemon restart, or connectivity loss, report `Interrupted/unknown`, reconcile/reattach where possible, and require an operator to deliberate before rerunning an action with side effects. No exactly-once claims: queue transport is at least once, deduplicated identities and fences protect state updates, but external side effects cannot be exactly-once without cooperation of their target systems.

Heartbeats/renewals are bounded even with long output, and no DB transaction spans model execution or long polling. Use local journal/outbox to retain pending scoped log sequences and final receipts across reconnects. An identical retry of log/completion is idempotent; out-of-order/stale/conflicting updates cannot change a newer attempt. Job cancellation records intent, signals the whole process group, waits for confirmed exit or reports uncertainty; cancellation is not rollback. Do not automatically rerun partial code-writing or external-call actions. Explicit replay creates linked new run and revalidates current hook/source and local policy/approval. Timeouts, retries with bounded backoff, and retryable/idempotent semantics are declared per capability (default one attempt).

### 7.3 Persistence and read model

Use current shared Diesel typed queries/transactions and matching `migrations/` + `postgres_migrations/` versions, schema models and existing backend abstraction. No SQL strings outside migrations, Redis/SQS dependency, or separate queue system initially. State layout proposal (choose exact names to match current repository):

| Durable entity | Responsibility |
| --- | --- |
| Source and credential metadata | Identity, scopes, schemes, public verification metadata, revocation; secret references only. |
| Hook and hook revision | Stable ID/current state and immutable manifest/schema/template/mapping digests/compiled inputs. |
| Accepted event | Source-scoped delivery ID or internal transition ID, digest, selected revision, retention reference and receipt. |
| Runner and enrollment | Stable identity, permitted scope, cert metadata, expiring invitation receipt, status. |
| Advertised capabilities/project bindings | Runner ID, alias and canonical project ID, version/digest and limits; no server filesystem access. |
| Internal subscription / firing receipt / cursor | Stable typed event selector, condition identity, processed transition ID, canonical subject firing key, before/after facts, dedup and durable consumer progression. Reuse the event ledger or add outbox only where needed. |
| Hook run / job / attempt | Pinned inputs, ordered steps, lease/fencing identity, lifecycle projection and immutable transition history. |
| Approval / security decision | Decision identity, exact subject/digest, time, outcome and safe reason. |
| Run log / result / evidence reference | Bounded numbered streams, truncation, structured results and canonical Work/Delivery/Ticket/Audit links where relevant. |
| Runner-local journal | Accepted/fenced work, durable start intent, local child handle evidence, dedup, buffered reports; never a second central state authority. |

Enqueue transaction groups dedup receipt, accepted event, pinned run revision, first job and audit transition, so `202` never acknowledges only an in-memory item. Job claim and transition enforce unique permitted updates with safe transaction retry behavior. Index project/scoped paginated hook/run/attempt reads and ready/lease queries; preserve limits and exact state counts. Use existing logical snapshot/export/import infrastructure for application metadata; never export trust secrets; document what runner enrollment/leases must be reset or re-enrolled on migration and how pending runs remain safe. Provide retention jobs for bounded content and dedup evidence without deleting referenced metadata prematurely. Test fresh install, upgrade, import/export, concurrent claims, restart and both compiled storage backends. Preserve completed legacy data and disabled automation defaults.

## 8. API and self-describing agent workflow

### 8.1 API boundaries

- Public draft endpoint (external sources only): `POST /api/v1/hooks/{hook_id}/events`. Authenticated accepted event returns `202` with stable event/run receipt (duplicate returns same receipt with duplicate indication); malformed/unauthorized/invalid/conflicting/rate-limited requests return bounded appropriate error without leaking credentials or route existence. No arbitrary method-and-params dispatch over this ingress.
- Existing local Unix-socket and remote `/api/v1/request` and MCP service remain adapters to the same typed domain methods, with explicit caller/project permissions. Administration is separate from event ingress and runner identity. Dry-run is distinct from test execution: validate, map and preview exact resolved action plan with no enqueue, provider call, process spawn, state mutation, credential disclosure or external action. A local or remote live trigger is an explicit authorized operation, not implicit in validation.
- Use narrow typed action enums and schema-discoverable tools, consistent with `nexus_tickets` and `nexus_audit`, rather than a large set of duplicate wrappers. Proposed tool families: `nexus_hooks` (schema/list/get/validate/dry_run/apply/enable/disable/trigger/replay/runs/logs/cancel); `nexus_execution` (inspect jobs, capabilities, approvals and results; authorization-sensitive writes gated); `nexus_runners` (list/status/advertisement and authorized admin operations). Separate local-only permission grants/enrollment/approval from remotely callable routine agents, and expose discoverable metadata on why a requested operation is denied. Actual tool names/actions should match the repo's typed dispatch and MCP schema conventions including top-level object schemas.
- Every mutation uses stable operation keys, expected revision/authority where appropriate, bounded structured errors and explicit acknowledgement. Every read is project-bound, bounded/paginated (cursor and truncation visible), and excludes unauthorized records/content. Internal event catalog, condition schemas and prospective firing preview are discoverable through the same hook tool family; never expose a generic internal event injection endpoint. Preserve MCP server frame relay compatibility, normal CLI `--config`, and offline fail-open lifecycle hooks. An application error after possible side effect must not automatically retry as a local call.

### 8.2 Agent-operable documentation and installation

Agent-operable setup is an acceptance criterion in every milestone, not deferred documentation work. Extend `skills/nexus/SKILL.md` routing and existing `nexus-setup`/`nexus-development` guidance; bundle focused `nexus-hooks`, `nexus-execution` and runner/remote-connectivity guidance as warranted. `nexus setup` installs version-compatible guides for existing host integrations. Use progressive disclosure; agents can request schema/examples rather than load an entire manual in every prompt. Update installation asset list/build packaging and tests.

For each supported config/API, expose machine-readable schema, allowed values, limits, input examples and structured validation diagnostics (e.g. path, stable code, suggested allowed capability/project values, actionable explanation). Generate from the typed Rust records using existing schema infrastructure; check the annotated `config.example.toml` and example manifests in repository tests. Expose manifest/config schemas and version-specific usage through CLI and MCP discoverability where supported, never require source-code browsing or raw DB queries. Schema validation alone is not deployment validation: check current runner registration, policy digests, project authorization and runtime compatibility separately, noting that availability may change between validation and execution.

Expected agent discovery/setup flow:

1. Load Nexus hook/execution skill; inspect existing connection, registered runners, permitted project aliases and capabilities.
2. Choose an existing capability or propose a new manifest for operator authorization; do not grant itself arbitrary local privileges.
3. Author schema, source, trigger, mappings and ordered actions using typed schema and examples.
4. Validate and dry-run sample event; correct structured diagnostics. If new signing keys/privileges/approval are needed, request explicit human or trusted admin action; never invent credentials.
5. Apply versioned hook using authorized operation key, inspect registered definition and endpoint, and configure sender according to its native signing contract.
6. Submit an explicitly approved test/live event, observe durable receipt, run/action states, safe logs and linked work evidence, and report actual outcome. Show `queued`, `pending approval`, `failed`, `interrupted`, etc. honestly; not every trigger results in execution.
7. Debug, disable, drain, replay or cancel with explicit permission; validate replay/current policy; no silent repair of permission failures.

## 9. Observability experience

Add **Hooks** and **Runners** navigation destinations to the existing authenticated browser console (Elm owns state, D3 only visualization, existing design skill and evidence conventions). No separate terminal dashboard or new frontend stack. Preserve the console's read-only contract; CLI/MCP can mutate with authority. If an explicit future browser approval flow is desired, treat that as a separate authenticated mutation security change, not a read route.

Hooks list: name, enabled state, revision, trigger/source (webhook or internal condition), action/capability and project aliases, current queued/running/approval counts, most recent event/outcome, last run and failure reason. Drill into definition (secret refs/redactions), input schema, mappings/instructions where authorized, run timeline, retained event payload/digest, internal condition evidence (subject, previous/current count and firing decision), action attempts, runner/project identity, pending approvals, timeout/cancel/reject/interruption reason, output chunks with timestamp/sequence/truncation, and links to canonical sessions, Work History, tickets, results/artifacts/PR evidence. Expose bounded paging and filter by project, hook, source, outcome and time. Distinguish receipt, queue, process success and actual downstream delivery evidence.

Runner inventory: identity/name, group/project scope, protocol/software version, capabilities/digests, current slots, local policy approval summary, last heartbeat, online/stale/offline/draining/revoked, certificate expiration/renewal metadata, current/historical attempts and security failures. Label state uncertainty (last contact time vs live status); never display credential/key contents. Provide CLI/MCP pause/drain/revoke, enable/disable and cancel controls, with effect/readback and clear status. Logs live through bounded polling initially; stream later if necessary.

Use existing closed browser read APIs and typed Elm decoders; preserve project scoping, bounded queries, evidence access rules and stale response handling. Add UI fixtures, interaction and browser smoke tests. No production data required for deterministic QA.

## 10. Implementation milestones and acceptance checkpoints

Use small independently verifiable increments and keep the system disabled by default until its execution and trust boundaries actually work. Do not ship a temporary bearer-only code execution endpoint, permit an arbitrary server-supplied command, or route work directly to a model process while the authorization model is being built. This is an end-to-end plan, not an authorization to deploy, issue live certificates, enroll machines, or execute real agents during development.

### Phase 0 — reconcile baseline and implementation design

- [x] Fast-forward checkout to current `origin/main` (`c2bf683`) via the user's terminal, because the session could not write `.git/FETCH_HEAD`.
- [x] Confirm current remote client/server, dual Diesel backends, browser UI and installed skill model; update plan to match them.
- [x] Include internal condition-driven triggers as first-release scope; papercut threshold remediation is an end-to-end acceptance scenario.
- [x] Rerun the feature map and inspect the authoritative repository instructions, specifications, relevant entry points, remote authentication and process supervision. Use the refreshed checkout and keep the obsolete installed Nexus out of development validation.
- [ ] Create/update assignment Ticket and private Audit evidence plan per current project instructions, identify applicable control versions and exact subjects; reuse stable submission keys, retain evidence receipts and report outages. The product design file is not a private audit task plan. At plan-writing time installed binary is old (`0.1.0` lacks `tickets`); upgrade/build via authorized current setup when implementation resumes; do not claim a ticket receipt that did not happen.
- [ ] Inventory current tests, dependency/feature constraints and factorization policy. Produce initial focused red tests for each new behavioral boundary; use the pinned analyzer and keep existing gates intact.

**Exit:** plan approved, cleanly refreshed source, existing contracts identified, test/evidence tooling ready. No feature behavior changed by this planning milestone.

### Phase 1 — configuration, capabilities and local authorization

- [x] Define typed `Capability`, project/runner alias and binding, approved revision/digest, input schema/mapping, constrained instruction source, command/agent distinction, execution profile, approval mode and error/result types.
- [x] Implement validated manifest loading, generated schemas/examples and deterministic digest including resolved schema/template content. No network refs or executable expressions. Add strict config examples and local policy storage using existing private-state patterns.
- [x] Build independent local authorization and exact approval contract: local policy must permit capability, project, trust/source, inputs, deadline, environment and revision. Prove server-supplied arbitrary command/path/flags/privileges cannot be constructed or dispatched. Preserve disabled default.
- [x] Expose CLI/MCP-safe validation/schema/capability inspection, and local-only operator administration; add bundled skill guidance and feature annotations/specs/factorization ownership.

**Exit:** an agent can generate and validate both sample manifests; policy denies unknown, changed, forged or escalated capabilities before any spawn. No network-triggered execution yet.

### Phase 2 — local execution engine and durable job orchestration

- [x] Reuse/extract shared bounded process capture/supervision and typed provider adapters; preserve current analyst read-only guarantees. Implement approved agent and fixed command executors with controlled stdin, bounded output, process-tree cleanup and enforced local profile.
- [x] Implement paired SQLite/PostgreSQL migrations/models, transactionally allocated runs/jobs/attempts, approvals, dedup, scheduling, query/read models and content retention. Extend logical transfer safely.
- [x] Append acceptance, action state changes, and cancellation intent transactionally. Show the project-scoped timeline in run detail and retain it in portable snapshots.
- [x] Implement fencing/leases, queue and per-project concurrency, accepting, durable local start intent, reconciliation, cooperative cancellation, timeout, interruption and explicit replay. Ordered multi-action progression, structured results and logs, no implicit retry after uncertain side effects.
- [x] Local-only execution uses identical authorization and worker protocol without internet or LLM credentials on server. Add synthetic process adapter fixtures and tests covering jobs, logs and normal lifecycle traffic responsiveness.

**Exit:** an explicitly authorized local action runs from durable queue to child to recorded result with deterministic tests; SQLite and PostgreSQL implementations agree; unauthorized jobs never launch. No public endpoint yet.

### Phase 3 — connected Nexus node and runner protocol

- [x] Extend existing endpoint selection and machine installation lifecycle, enrollment CLI and local daemon capability (not separate runner binary). Preserve CLI/MCP remote behavior and default local path; do not enable automation on ordinary setup/connect.
- [x] Implement isolated runner machine registry and scoped one-time enrollment, mutually authenticated workload certificate issuance/verification, renewal/revocation and safe key storage. Document reverse proxy trust and CA operations; tests for wrong CA/identity, expiry, revocation, single-use enrollment and cross-project access.
- [x] Implement versioned authenticated outbound HTTPS polling, lease accept/renewal, report/rejection, cursor logs/completion, cancellation/drain signals, and local journal/resume. Tie all commands to authenticated runner and exact attempt/fence; no generic command transport. Route by approved project/capability revision/group and capacity.
- [x] Add process-level test starting PostgreSQL `nexus-server` and separate actual CLI/daemon execution environment; prove child runs on registered machine, not in server container; offline reconnect, old protocol behavior and lifecycle hooks remain safe. Document Docker Compose and service manager opt-in without host mounts, SSH or inbound runner ports.

**Exit:** joined Nexus CLI installations exchange only authorized typed jobs/results; disconnected or revoked runners cannot accept new work; current remote command/host hooks unaffected. No public execution event route before end-to-end identity and policy verification pass.

### Phase 4 — external hooks and internal domain triggers

- [x] Implement typed hook definitions, authenticated source binding, ordered actions and side-effect-free CLI and MCP previews. Use idempotent operator apply for committed subscriptions and validated private source configuration for signed routes. Keep revision provenance on every run and share the queue across ingress adapters.
- [x] Implement signed HTTP ingress with protected routing, request bounds, per-source credentials/scope, body verification, freshness/replay/dedup, rate/queue limits and atomic acceptance/receipt. Official provider signing fixtures and RFC signature tests; asymmetric controlled-source verification on runner, or explicit approval/restricted source trust policy.
- [x] Implement typed internal event catalog and committed transition consumer. Extend papercut transaction paths with authoritative prior/current canonical count facts (reuse existing ledger, or transactional outbox when necessary). Condition/firing receipt and run enqueue transaction; prospective activation, cross-project binding, consolidation/reopen semantics, once-per-subject firing and recursion/causal budget. Internal publisher identities cannot be asserted via public endpoints.
- [x] Implement domain-event hook for ten upvotes and dependency and voice examples, plus source/revision/capability/policy error diagnostics, disable/drain/replay. Verify protected deployment itself is a distinct authorized action and actual delivery evidence stays distinct from process exit. Internal events keep asynchronous papercut write behavior and separate existing duplicate-review semantics.

**Exit:** signed webhook, internal threshold and authorized manual trigger all converge on one durable orchestration pipeline. Invalid/expired/replayed/forged/cross-project inputs cannot start unauthorized work. Example end-to-end run completes and supplies history; crash/outage does not lose committed trigger transitions or duplicate execution.

### Phase 5 — administration, observability and agent usability

- [x] Expose typed CLI/MCP discovery of manifests, approvals, registered hooks, run history and runner capability offers. Package guides and examples for agents without a source checkout. Keep privileged mutations on the documented operator paths.
- [x] Add bounded, project-scoped Hooks and Runners views with definitions, condition facts, timeline, attempts, logs, results, capability offers, related evidence, and runner history. Preserve the authenticated read-only browser boundary and perform state changes through the CLI and operator configuration.
- [x] Package the focused skills, feature routing, schemas and operating examples. Verify installed help and MCP resources, dry-run parity, and bounded project-scoped fixture readback without requiring source access.
- [x] Document operating runbooks: enrollment/rotation/revocation, private/TLS ingress, safe profile provisioning, Docker Compose vs local, trusted source setup, broken/recovering runner, interrupted/orphan process, manual replay/stop, log/content retention and migration. Provide copyable examples and explain trust tradeoffs and current limitations.

**Exit:** developer or LLM can configure and observe all three end-to-end workflows through installed interfaces and documented permissions, with no bespoke setup code and no privileged default.

The first-release administrative boundary uses a private operator source
directory for signed ingress and direct operator apply commands for committed
subscriptions. The routine agent API reads registrations, validates inline
drafts, and inspects receipts. Runner offers and exact approvals remain
machine-local authorities. The links that appear in the console reference
caller-recorded Work History, tickets, or delivery records.

### Phase 6 — integrated verification and delivery readiness

- [x] Run focused red/green tests for implemented behavior. Run full `./scripts/check.sh` without skipping gates; both backend integration suites and canonical Docker Compose smoke; render/inspect actual browser views and exercise real read API. Verify installer/bundled assets and backwards compatibility. If infrastructure or permissions prevent any check, record exact blocker and leave the relevant completion box open.
- [ ] Exercise threat-model acceptance matrix below, including malicious payloads, compromised-controller implications, process isolation and cleanup, rate/queue limits, crash/replay, and concurrent state. Verify intended local security boundary actually exists in the tested profile (do not equate worktree or LLM prompt with isolation).
- [ ] Review architecture/duplication/factorization using current canonical tooling, preserve `@feature`/`@spec`/`@entrypoint`/`@boundary` contracts and both migration histories. Obtain cross-model architecture/deletion review per repo procedure when staging is available; review remains advisory. Reconcile Audit evidence and Ticket/Work History links with actual acknowledged outcomes. No invented controls, results or delivery evidence.
- [x] Record implementation decisions, observed validation, and anonymous fixture limitations in the ledger. Keep live credentials, real enrollments and production rollout outside these development runs.

**Exit:** all acceptance criteria evidenced; no unchecked security/authorization critical path treated as ready for internet exposure. Report exactly what passed and what remains; do not mark whole plan complete merely because tests compile.

The development fixtures use disposable PostgreSQL instances, temporary
SQLite queues, synthetic sending keys, and deterministic native adapters.
No project-bound ticket or Audit receipt was recorded. The available Nexus
connector lacks those operations, and the installed local Nexus was set
aside for this task. The staged cross-model review also remains open.

## 11. Minimum regression and threat acceptance matrix

| Boundary | Required cases |
| --- | --- |
| Configuration | Valid fixture; unknown key; unsupported version; invalid input schema/ref; size/depth bounds; missing/malformed mapping; revision/digest stability and change; invalid project/capability; strict generated schemas agree with CLI/MCP. |
| Ingress | Valid native signature and RFC signature vectors; authentication missing/bad; wrong source, method, path, key, alg, digest, stale/future timestamp; duplicate retry same receipt; conflicting ID/body; unsupported auth; oversized/malformed body, content type, replay window, rate/queue limit with no launch. |
| Internal domain event | First report/upvote counts; nine→ten exactly one; ten→eleven no repeat; consolidation jumping across threshold and existing canonical firing; concurrency; resolved/reopened lifetime semantics; new/enabled revision prospective; rollback produces no trigger; crash/replay/cursor; independent project, disabled hook, cannot forge type at ingress, recursion/quota. |
| Enrollment / identity | Single-use invite, wrong scope/CA, expired cert, revoked runner, renewed cert, cross-runner report/claim, invalid protocol, no bearer fallback, no trusted identity header spoofing. |
| Local authorization | Missing/changed local policy, wrong project/capability or source, tampered mapping/event proof, arbitrary server argv/path/env, symlink escape, input shape, approval exact digest/revision, one-time approval, unavailable isolation/credentials; never spawn. |
| Queue | Atomic accept+initial run; multiple workers compete for lease; per-project/hook/capacity; expiry, offline routing, fencing, duplicate accept/result; out-of-order logs, timeout, cancelled-before-start, cancellation cleanup. No locks during child/long poll. |
| Crash/recovery | Controller restart before/after commit; worker restart before/after start intent/spawn; network lost after effects; report retry dedup; interrupted jobs do not silently rerun; logs buffered/capped; old worker cannot finish newer attempt. |
| Executors | Fixed script stdin and exact argv; bounded logs, non-UTF8, exit/failure, timeout and process-tree cleanup; Codex/Claude fake adapter invocation uses correct local project/sandbox/instructions; previous analysts remain read-only. |
| Delivery workflow | Dependency and papercut remediation run appropriate approved next actions after successful predecessor; tests fail stops chain; voice requires approval; unauthorised deploy denied; successful subprocess not mislabeled deployment; link actual verification evidence. |
| Both backends | Fresh/upgrade paired migration; import/export; project scoping; contention/rollback, concurrency, query bounds and indexing; durable readback. |
| Existing functionality | Local CLI/MCP no remote server; old remote config/CLI/MCP frame forwarding; lifecycle hooks fail open under unavailable server or slow jobs; existing memory, usage and other feature behavior unchanged. |
| Observability | Bounded paged read and filters, scoped sensitive payload/log access, stale/unknown state, redaction, missing output/evidence, runner status, dry-run no effects; browser reads cannot cause actions. |
| Agent setup | Clean installed skill/schema discovery and sample-config creation, validation errors repairable, enrollment/permission gates explicit, dry-run no actual subprocess, live test with fake adapter returns real receipt/history. |

## 12. Deferred extensions and open decisions

Deferred until the initial secure end-to-end workflows are evidenced: scheduled triggers; additional typed internal event families (SOS, recurrent eval or delivery failures, code concerns); automatic re-arm epochs and deliberate backfill with preview; HTTP and MCP action adapters; emitted cross-hook events and richer conditional workflows or DAGs; fleets/ephemeral runner orchestration; live streaming transport; externally hosted CA/SPIFFE integration; browser mutation/approval UI; advanced artifact sharing and notification adapters. Avoid preemptive frameworks for these before actual requirements.

Record final choices during implementation:

- Decide exact feature/module and typed request-family names using the refreshed feature map; preserve existing local/remote client config keys and project binding semantics.
- Select maintained TLS issuance, signature and JSON Schema validation libraries (compatible with current Rust toolchain and dependency policy); verify standards/provider requirements and security behavior against authoritative docs at implementation time. Do not implement custom crypto or silently weaken authentication to avoid a dependency.
- Decide supported initial native third-party signature adapters vs external trusted relay; whether AWS source is SNS, EventBridge, an application relay or another concrete system is not specified. Document exactly which sender contracts are supported. Neither AWS detection logic nor recorder/transcription service is implemented by Nexus.
- Choose exact automatic execution profiles, dedicated local OS account/VM provisioning mechanism and how local approvals are presented. Nobody has granted access to production credentials, approved real deployment targets, or requested live rollout yet.
- Decide internal event catalog additions beyond papercuts, canonical merge/rearm detail based on actual record invariants, and sensible default caps/freshness/log content retention after measuring supported workloads. Default prospective threshold semantics are in §5.4.
- Decide operator control authority for central hook administration under existing project-scoped bearer architecture; do not treat ordinary `nexus` observer/API credentials as global execution administration. Define whether a dedicated admin credential or role is appropriate, without breaking existing use.

## 13. Progress ledger

| Date / revision | Outcome | Remaining |
| --- | --- | --- |
| 2026-12-25, old checkout `ed37835` | `git pull --ff-only` initially failed because session cannot write `.git/FETCH_HEAD`; confirmed checkout 172 commits behind cached `origin/main`. No code changes made. | User performed pull in terminal. |
| 2026-12-25, `c2bf683` | Verified clean, fast-forwarded checkout and current architecture (PostgreSQL + SQLite, remote transport, existing browser UI). | Implementation deliberately deferred while user fixes session permissions. |
| 2026-12-25, working tree | Wrote consolidated plan including signed external sources, locally authoritative capabilities, connected CLI/daemon, typed internal papercut threshold triggers, agent-operated setup, and phased verification. | Plan only; no production code, migration, live enrollment, or deployment. All implementation checkpoints open. |
| 2026-12-25, working tree based on `c2bf683` | Added offline `nexus execution schema` and `nexus execution validate MANIFEST`. The manifest revision includes the referenced schema and template content. Capability schemas use Draft 2020-12 with retrieval disabled and reference keywords rejected. The focused CLI test reproduced the missing command before implementation and passed after the implementation. | Phase 1 remains open for operator policy storage, exact approval and assignment authorization, hook manifest validation, and MCP discovery. Local Ticket and Audit recording were set aside at the user's direction. |
| 2026-12-25, offline validation checks | `cargo test --locked --test execution_manifest --test installation` passed 10 tests. `cargo clippy --locked --test execution_manifest -- -D warnings` and `cargo check --locked --no-default-features --features postgres --bin nexus-server` passed. The bundled skill example validated using the checkout binary. | PostgreSQL was compile-checked. Runtime backend parity remains a later milestone. |
| 2026-12-25, repository gate | `./scripts/check.sh` exited 0 with the pinned Python 3.12 factorization toolchain. The run used an explicit unavailable work-capture binary path to avoid recording in the local Nexus installation. | This validates the offline CLI increment. The distributed execution acceptance suite remains open. |
| 2026-12-25, local policy and hook previews | Added private policy installation, exact-assignment review and local approval receipts, and offline webhook and papercut trigger previews. The preview and policy tests reproduced missing CLI entry points and then passed. Preview input assertions cover changed inputs, unknown fields, schema errors, and threshold crossing. | Approval consumption and trusted event proof must be wired into actual execution. Hook registration, committed-event ingestion, and MCP operations remain open. |
| 2026-12-25, queue persistence | Migration V34 and portable snapshot format 12 add ordered jobs and runner-bound attempt fences. The SQLite queue tests cover reopen, exact replay, project isolation, ordered progression, fencing, and snapshot transfer. The queue stays behind the internal store API. | Process start intent, lease renewal and recovery, cancellation, retry, logs, and the daemon worker remain open. |
| 2026-12-25, queue backend parity | `cargo test --locked --no-default-features --features postgres --test execution_queue` passed the same reopen, replay, scoping, and fence test against a disposable PostgreSQL 17 service. The PostgreSQL CI job now runs this test. | Runtime and ingress integration on both backends remain open. |
| 2026-12-25, compatibility checks | The PostgreSQL `postgres_transfer` regression test passed against a separate disposable PostgreSQL 17 service. A simultaneous cross-backend build replaced the shared debug CLI during the first SQLite suite. Restoring and verifying the SQLite binary fixed the targeted `eval_metric_runtime` rerun. | Backend builds should use separate Cargo target directories when run concurrently. |
| 2026-12-25, repository gate for policy, previews, and queue | The sequential `./scripts/check.sh` retry exited 0, including the new policy, preview, SQLite queue, and snapshot tests. The separate PostgreSQL 17 queue and transfer runs also exited 0. | The local worker, remote runner protocol, live ingress, and the end-to-end acceptance matrix are still open. |
| 2026-12-25, local manual trigger and worker | An enabled local hook now validates an event, fingerprints its original body, and records an idempotent run in SQLite. The daemon preserves pending work across restart, requires exact approval, records start intent, and runs a fixed command with bounded I/O under the workspace sandbox. The two `execution_worker` tests passed on macOS. They passed again as the unprivileged fixture user in a disposable Linux container with bubblewrap and nested user namespaces provisioned. | This verifies the manual command flow. Credentialed agent profiles, remote identity and transport, authenticated webhook delivery, committed papercut ingestion, and observability remain open. |
| 2026-12-25, Linux fixture | The default Docker masks prevented nested bubblewrap mounts. The disposable fixture permitted those mounts with `--security-opt seccomp=unconfined --security-opt systempaths=unconfined`, compiled `cargo test --locked --test execution_worker --no-run`, and ran the resulting binary as `nobody` with `--ignored`. The fixture had a read-only source snapshot and no host credentials or Docker socket. | Provision worker isolation on the actual deployment host before enabling execution. Ordinary Linux tests keep this environment-dependent fixture opt-in. |
| 2026-12-25, local execution validation | `./scripts/check.sh` exited 0 after a Clippy naming correction. The worker integration tests verified private-file read and write denial, conflicting delivery rejection, restart with the same pending attempt, and completion replay without a second start. | The manual fixed-command workflow is verified. Provider execution and live or distributed workflows still need integrated acceptance evidence. |
| 2026-12-25, committed papercut hooks | Migration V35 and snapshot format 13 add immutable hook revisions, subscriptions, and firing receipts with links to the original ledger event and run. `nexus hooks apply` activates a project-bound revision prospectively. The service consumes committed transitions in bounded batches. Cursor advancement and any resulting run and receipt commit together. The exact source text supplies the event digest, while action mapping resolves the current canonical papercut. | A disabled revision discards pending crossings prospectively. Central operator transport, replay and drain controls, and causal budgets remain open. |
| 2026-12-25, committed hook verification | The focused tests first failed on the missing registration and consumer APIs. `cargo test --locked --test execution_worker --test papercut_hooks` passed seven tests on macOS SQLite, including crossing through the live daemon and requiring exact local approval before spawn. `cargo test --locked --lib consolidation_publishes_a_canonical_count_jump_to_hook_consumers` verified a committed 2→3 merge crossing. `cargo test --locked --no-default-features --features postgres --test papercut_hooks --test execution_queue` passed five tests against disposable PostgreSQL 17, including concurrent consumers, prospective activation, pause, reopen, and independent projects. | The PostgreSQL fixtures reached the scoped lease and assignment. A separate machine worker still needs authenticated transport and process-level acceptance evidence. |
| 2026-12-25, Linux papercut hook verification | The three `execution_worker` tests passed as `nobody` in the provisioned Linux Bubblewrap fixture, including the committed papercut crossing, approval gate, and isolated process run. The bundled papercut manifest example also passed offline `nexus hooks validate`. | The Linux run covered local execution. Remote authentication and transport remain open. |
| 2026-12-25, run receipt inspection | Added a bounded, project-scoped, typed run read with ordered actions and their attempt timings, exposed for local SQLite through `nexus execution inspect`. The read only selects run and attempt metadata. The red fixture failed on missing `Store::inspect_execution`. The SQLite `execution_queue` and `execution_worker` tests passed, including a completed papercut run read through the CLI. The PostgreSQL `execution_queue` and `papercut_hooks` tests passed against the disposable PostgreSQL 17 fixture. | Remote and browser reads, paging, retention, and output handling remain open. |
| 2026-12-25, validation isolation | One `./scripts/check.sh` run reached the installer test with a debug CLI built from a later set of bundled skill files. The installer fixture detected the artifact mismatch. Subsequent backend builds and gate execution were sequenced against a single working-tree build. | Local Audit and Ticket receipts remain outstanding because the obsolete installed Nexus is outside this task. |
| 2026-12-25, repository gate for committed hooks and run inspection | The sequential `./scripts/check.sh` run exited 0, including both Clippy builds, the installer fixture, browser checks, and the macOS worker tests. The disposable `./scripts/test-docker-service.sh` smoke started with this source and was still building its Rust 1.88 image when this gate finished. | Record the Compose smoke exit status when it completes. Signed ingress, provider executors, authenticated remote runners, and new browser views remain open. |
| 2026-12-25, Compose compatibility | `./scripts/test-docker-service.sh` exited 0 on the committed-hooks and run-inspection snapshot. It built the pinned Rust 1.88 images, loaded the packaged browser assets, verified login and scoped reads, rejected browser writes, checked MCP and persistence, and recovered from a PostgreSQL restart. | This exercised the existing service and browser contract. The distributed runner and signed hook workflows still need their own Compose acceptance fixtures. |
| 2026-12-25, running lease renewal | Running commands now renew the same fenced attempt under the assignment deadline. The worker checks the fence before spawn and during supervision. It stops the child if renewal fails, and the private start journal still governs replay. A focused queue test first failed on the missing renewal operation. The macOS SQLite and provisioned Linux Bubblewrap worker suites passed the synthetic command that outlasted its initial lease. The first PostgreSQL queue run passed the running renewal, wrong-runner rejection, deadline cap, and late-heartbeat rejection checks. | Final validation adds explicit phase checks for pending and running leases. Remote heartbeats, cancellation, recovery, and provider execution still need end-to-end evidence. |
| 2026-12-25, final lease verification | `./scripts/check.sh` and `cargo test --locked --no-default-features --features postgres --test execution_queue` both exited 0 on the revised code. The queue fixture rejects each heartbeat in the other lifecycle phase and verifies successful completion after renewal. The SQLite CLI was rebuilt after PostgreSQL testing. | The heartbeat work protects local command execution. The authenticated remote runner protocol still needs integration and process-level verification. |
| 2026-12-25, runner identity registry | Migration V36 records machine IDs, project scope, expiring one-use invitation digests, and certificate fingerprints. Enrollment and rotation revalidate their grant under the writer guard before replacing it with an issued credential. The issuer verifies the signing request and sets client-only certificate attributes from controller state. The runner TLS component requires a trusted peer certificate in a TLS 1.3 handshake. `nexus runner prepare-enrollment` creates or reuses a private local key and returns its public signing request. Portable snapshots exclude controller trust state. [rcgen issuer documentation](https://docs.rs/rcgen/latest/rcgen/struct.Issuer.html) and [Rustls client certificate verifier](https://docs.rs/rustls/latest/rustls/server/struct.WebPkiClientVerifier.html). | Production listener and enrollment endpoint wiring, private credential installation and automatic rotation, authenticated queue operations, and remote process verification remain open. |
| 2026-12-25, runner identity fixtures | The initial SQLite tests were red on missing registry methods, then verified invitation lifecycle, concurrent exchange, certificate usage, project and revocation checks, CLI key ownership, and transfer exclusion. The disposable PostgreSQL 17 run of `cargo test --locked --no-default-features --features postgres --test runner_admission --test runner_mtls` exited 0. Its first run raced Flyway setup on the empty database. The fixture now serializes connection setup and retains the concurrent enrollment race. The localhost TLS fixture rejects anonymous, foreign-CA, and expired peers. | The fixtures exercise registry and certificate admission. A worker is still needed to complete real jobs over the authenticated controller channel. |
| 2026-12-25, V36 Compose verification | `./scripts/test-docker-service.sh` exited 0 after rebuilding the V36 source with the pinned Rust 1.88 images. The first parallel `./scripts/check.sh` run and its focused retry hit the updater fixture's three-second registry request deadline during Compose work. The focused updater test passed after Compose finished. Temporary diagnostic logging was removed and the canonical gate was restarted alone. | Verify the canonical retry to completion. The Compose smoke tests compatibility of the existing service and browser contract, while the dedicated runner endpoints are still pending. |
| 2026-12-25, V36 repository gate retry | The sequential `./scripts/check.sh` retry exited 0, including the updater fixture and the runner registry, CLI key, and TLS tests. | The gate covered the runner identity snapshot before the listener and enrollment CLI additions. |
| 2026-12-25, controller and installation enrollment | `nexus-server runner-invite` writes a private one-use invitation and `runner-revoke` revokes a machine grant. Explicit server flags enable separate enrollment HTTPS and workload mTLS listeners. `nexus runner enroll` pins the supplied server trust root, verifies the issued machine identity, and saves its credential beside its private key. `nexus runner check-connection` proves project scope against the controller using that credential. The enrollment client disables built-in roots, proxy discovery, redirects, and request retries. [Reqwest TLS client configuration](https://docs.rs/reqwest/0.12.28/reqwest/struct.ClientBuilder.html). | Remote job operations, automatic certificate renewal, worker execution, and delivery evidence remain open. |
| 2026-12-25, controller process fixture | The pre-change CLI rejected `runner enroll` as an unknown command. `cargo test --locked --no-default-features --features postgres --test runner_admission --test runner_mtls --test runner_transport` passed five tests with a disposable PostgreSQL 17 database. The process fixture started the actual server and ran the actual CLI through invite, enrollment, authorized scope check, wrong-project denial, replay rejection, pinned server CA rejection, bearer-only workload handshake rejection, and revocation. A first fixture startup correctly rejected its broader directory mode. The test now uses mode 0700 for the controller TLS directory. | The process fixture verifies the machine trust path. It does not claim or execute a remote job. |
| 2026-12-25, enrollment repository gate | The first `./scripts/check.sh` run reported two `needless_question_mark` diagnostics in runner JSON decoding. Both sites now return the contextual decode result directly. The canonical retry is running. | Verify the canonical retry to completion. |
| 2026-12-25, enrollment repository gate retry | The sequential `./scripts/check.sh` retry exited 0 on the enrollment and workload scope-check snapshot, including the updater fixture and installer checks. | The remote job changes were authored after that snapshot's test binaries had been built. |
| 2026-12-25, authenticated job operations and remote command worker | The dedicated mTLS listener now handles typed poll, accept, start, pending and running heartbeat, complete, and reject operations. Each request binds the attempt to the authenticated machine and checks project scope in the queue transaction. Migration V37 indexes each machine's open attempts. `nexus runner poll` saves the exact lease for approval, and `nexus runner run-pending` shares the local runner's start journal, sandbox, heartbeat supervision, and result replay. The opt-in policy binds the enrolled UUID and protects both policy and credential directories from the workspace. | Daemon polling and automatic certificate renewal, remote cancellation and logs, agent executors, signed external sources, and delivery verification remain open. |
| 2026-12-25, remote execution process fixture | The pre-change CLI rejected `runner poll`. `cargo test --locked --no-default-features --features postgres --test execution_queue --test runner_admission --test runner_mtls --test runner_transport` passed seven tests against a disposable PostgreSQL 17 service. The tests denied a copied fence from another enrolled machine in the same project, enforced pending and running phases, and accepted exact completion replay while rejecting conflicting results. A separate CLI process executed the fixed isolated fixture command on macOS only after exact local approval and recorded success through the controller. A repeat invocation did not launch the command again. The canonical gate on this revision is running. | The Linux remote process fixture requires provisioned Bubblewrap user namespaces. The local Linux sandbox already has separate fixture evidence. |
| 2026-12-25, remote daemon and renewal | The opt-in `runtime.execution_enrollment_dir` selects the remote worker under ordinary daemon startup. The worker checks its configured machine binding, polls over mTLS with bounded waits between database reads, retains one pending receipt, and shares the existing sandbox and exact-approval journal. V38 records public renewal receipts. The daemon renews near expiry and the still-valid previous certificate can replay only the exact recorded renewal, with workload access remaining tied to the replacement. | Queue cancellation, retained logs, provider executors, signed ingress, and new observability views are still open. |
| 2026-12-25, daemon process verification | The focused PostgreSQL 17 admission, mTLS, and transport suites passed, followed by both opt-in daemon integration tests using a separately built SQLite CLI. The first fixture made the daemon renew a near-expiry certificate and claim a lease before approval. The second restarted the daemon before approval, then verified the isolated command and controller completion. The process renewal fixture recovered a lost reply by restoring the old local certificate and replaying its private request. An overlapping earlier repository gate stopped on a duplicated Diesel schema binding while V38 was being authored. That binding is consolidated, and the complete gate is running against the current source. | The actual daemon command ran under macOS workspace isolation. CI also runs the daemon polling fixture against PostgreSQL without requiring the sandbox to launch a command. |
| 2026-12-25, remote daemon repository gate | The sequential `./scripts/check.sh` run exited 0 on the V38 snapshot after the standalone PostgreSQL daemon and certificate renewal fixtures. | The signed webhook changes were made after those test binaries were built. |
| 2026-12-25, signed ingress and durable receipts | An explicit loopback listener behind HTTPS accepts a private, controller-pinned source registry. It verifies GitHub's HMAC-SHA256 or a constrained RFC 9421 Ed25519 profile with RFC 9530 content digest before validating JSON. It maps only the pinned hook and policy, requires local approval on every route, and limits bytes, time, source rate and open runs. V39 preserves source-scoped deduplication across controller restart and hook replacement. [GitHub verifier contract](https://docs.github.com/en/webhooks/using-webhooks/validating-webhook-deliveries), [RFC 9421](https://datatracker.ietf.org/doc/html/rfc9421), [RFC 9530](https://www.rfc-editor.org/rfc/rfc9530). | The controlled signer profile uses one pinned public key per source and does not pass original signed evidence to the runner. GitHub provides no signed freshness. The external fixture exercises actual HTTP and local approval review. Every external action continues to require exact runner-local approval. |
| 2026-12-25, signed ingress verification | Four actual HTTP fixtures passed against both SQLite and disposable PostgreSQL 17, and the published GitHub MAC vector passed. The fixtures covered lost-response retries, concurrent delivery, quota, source retargeting, local approval and input readback, bearer-only rejection, wrong signed bytes/path/authority, future/expired signatures, disabled manifests, and body limits. A separate PostgreSQL controller process accepted duplicate deliveries through a localhost HTTPS proxy using an explicitly trusted fixture certificate and returned the same run receipt. The proxy rejected an MCP request. The first repository gate stopped on a repeated transaction wrapper; intake now shares the normal queue transaction with source-specific admission. Both backend suites and the localhost HTTPS process smoke passed again. The full gate retry is running. | The HTTPS process fixture stops after receipt and the database fixtures stop at approval review. Live GitHub delivery, external mTLS, and signed receipt through actual enrolled-worker completion remain open. |
| 2026-12-25, signed delivery through runner completion | `cargo test --locked --no-default-features --features postgres --test runner_transport -- --include-ignored` passed all five tests against disposable PostgreSQL 17 with a separately built SQLite CLI. The signed fixture started the real controller, enrolled the CLI, submitted a GitHub-compatible HTTP signature, and verified that the daemon restarted with the job pending before local approval. The approved sandboxed command produced the exact expected output in the runner workspace and the controller recorded success under the original webhook receipt. The macOS process fixture proves the whole signed path without live service credentials. A later gate retry caught a Clippy iterator diagnostic in SHA-256 header decoding. That code now uses fixed-size chunks, and the repository gate is running against the revised implementation and process fixture. | The provisioned Linux signed-process run is still pending. AWS paths, production network configuration, browser/operator visibility, structured output and actual delivery operations remain open. |
| 2026-12-25, repository gate overlap | The repository check compiled the V39 snapshot and reached the installer suite. It failed when the installed embedded execution skill was compared to the V40 skill text edited during test execution. All five V39 runner process tests and all four V39 PostgreSQL webhook tests passed independently on the final V39 code. | The next full check uses one source and bundled-skill snapshot. |
| 2026-12-25, run cancellation | V40 records project-scoped cancellation intent and portable stream version 14 carries it. Cancellation atomically settles unstarted actions. A running attempt reports its result after an exact-fence heartbeat observes the request and the local supervisor stops the process. The controller CLI and local Hooks CLI expose the explicit operator operation. Focused tests exercise queued, leased, and running cancellation, receipt replay, stale identity rejection, and actual local and remote runner interruption. | The first suites exposed the original attempt-result constraint on both backends. V40 now updates that constraint and preserves existing attempts and indexes. The SQLite queue and worker retry passed eight tests, including actual process cancellation. The disposable PostgreSQL 17 queue and runner transport retry passed nine tests, including an enrolled SQLite daemon stopping an in-flight sandboxed process after an operator cancellation on the controller. The restarted signed-webhook process workflow also passed again. The canonical repository gate for the combined V39 and V40 snapshot is running. Drain, cursor logs, structured results, provider actions and operator UI remain open. |
| 2026-12-25, V40 repository gate | The combined V39 and V40 `./scripts/check.sh` exited 0, including the installer comparison after the bundled skill and its test binary were rebuilt together. | The V41 evidence files were authored after those binaries were built. |
| 2026-12-25, cursor logs and typed results | V41 adds project-scoped log pages, exact fenced receipt delivery, bounded content retention, and typed completion evidence that commits with the action. Commands may opt in to an 8 KiB result object validated from an owned workspace file against the installed schema. A result validation failure prevents a success transition. Raw stdout and stderr are opt-in and excluded from portable stream version 15. Typed receipts and explicit structured results transfer with their attempts. | Live log publication while the command runs and bindings from a previous action result remain open. The focused SQLite suites passed, including cursor, retention, replay, Unicode chunk and result-validation fixtures. Four queue and six runner tests passed on disposable PostgreSQL 17. The real signed event fixture ran an enrolled SQLite daemon and read back its approved command’s log page and validated structured result from the controller CLI. The first complete gate stopped on the evidence writer’s complexity check. Receipt staging was factored within the same transaction. Nine SQLite queue and worker tests and ten PostgreSQL queue and runner process tests passed again, including the SQLite portable receipt round trip and signed worker evidence readback. The full repository check is running against that snapshot. |
| 2026-12-25, V41 gate follow-up | The V41 full gate reached Clippy on the canonical snapshot. It reported a stack-size imbalance in the prepared-action enum and a complex return type in inspection. Both are corrected in the combined V41/V42 source. | The original focused V41 suites and signed runner process fixture passed. |
| 2026-12-25, sequential result bindings | V42 pins a follower's mapping and input schema with its waiting job. The completion transaction selects data from the immediately previous structured receipt, validates resolved inputs, and queues the follower atomically. Missing or invalid output records a reason and cancels later actions. The runner receives the resolved inputs under a new attempt and its existing approval gate. Hook dry-run renders deferred bindings without dispatch. | Seventeen focused SQLite tests passed across the execution queue, hooks manifests, papercut hooks, and local worker. Sixteen focused tests passed against disposable PostgreSQL 17, including a signed webhook whose first approved command wrote a validated result and whose follower waited for separate local approval before receiving and consuming that result. A standalone SQLite portable round trip restored a waiting mapping and advanced it from the original predecessor fence. The full repository gate found a missing boundary annotation and a redundant clone in the typed query. Both are fixed and the final gate retry is running. Provider executors, live log transport, replay, and operator views remain open. |
| 2026-12-25, live log publication | Opted-in stdout and stderr are sampled during the existing attempt heartbeat, written to a private journal before publication, and sent with the same fenced sequence after a lost acknowledgment. An uncertain start intent can replay saved chunks but cannot launch the action again. The execution capture continues draining excess output while retaining only the configured prefix. After acknowledged completion the private journal retains the typed result and drops raw streams. | Unit fixtures verified partial UTF-8 boundaries, retry sequences and recovery from a start intent. Sixteen focused SQLite tests passed after the log fixture was corrected to read stdout separately from sandbox diagnostics on stderr. Twelve focused tests passed on disposable PostgreSQL 17. Both process fixtures read logs before completion. The signed remote workflow verified that final log replay did not duplicate the chunk and that acknowledgment cleared the raw journal content. The queue fixtures separately verified exact completion replay. The previous V42 gate flagged a SQLite-only import in the PostgreSQL build; the import is now scoped to SQLite. The full check of the combined changes is running. |
| 2026-12-25, live gate shutdown regression | The live-log repository check passed both Clippy builds and the early suites, then stalled at `daemon_update_control`. The captured fixture processes showed a daemon waiting for admitted work while its new retention schedule still owned a service reference. The daemon now drops that schedule before waiting for service retirement. Only the temporary fixture processes were terminated. | A focused restart test and the combined repository gate are being rerun. |
| 2026-12-25, runner drain and inventory | V43 stores drain intent and sampled workload contact. The controller denies new leases while drained and sends the state on both polls and running heartbeats. An already-fenced attempt can finish, and an explicit resume permits new leases. Admin CLI and the authenticated Runners view read paginated project-scoped metadata with exact timestamps, certificate expiry, and recorded status. The browser uses closed reads, and controller controls stay on the CLI. | Five SQLite admission tests and the browser-query and daemon restart tests passed. Four admission tests and seven transport tests passed on disposable PostgreSQL 17, including a real mTLS drain and resume and completion of work leased before drain. The compiled Elm suite passed 42 tests. A direct browser visit exposed a missing asset route. After the allowlist fix, Chrome loaded `/ui/runners` directly against a disposable controller and displayed drained, revoked and stale states. Desktop and 390-pixel layouts were visually checked, and the 768-pixel accessibility tree exposed the same expanded identity and certificate data. The HTTP reload fixture includes the route and the canonical repository gate is running with a temporary Git index for generated assets. Hook run browser views, provider executors, explicit replay, and remaining acceptance rows stay open. |
| 2026-12-26, V43 gate follow-up | The canonical gate passed frontend validation, both Clippy builds, and 505 SQLite library tests. It stopped when three audit review fixtures inherited the Git index used for the asset check and tried to read its objects from fresh fixture repositories. All four audit review tests passed when the compiled fixture binary was rerun without `GIT_INDEX_FILE`. | The next canonical gate scopes the temporary index to the generated asset comparison alone. The user's staging area was untouched. |
| 2026-12-26, hook run history and read access | V44 adds matching SQLite and PostgreSQL indexes for project-scoped run receipt pages. The closed Hooks browser and MCP reads expose filtered run histories and ordered action and attempt evidence. The browser defaults to outcome metadata and exposes retained content only with explicit opt-in on the serving process. The browser distinguishes leases awaiting start from approvals held on the runner. | The SQLite queue, browser HTTP and daemon restart suites passed with fixture credentials, and seven execution queue tests passed against disposable PostgreSQL 17. The compiled Elm app passed 43 tests. A separate PostgreSQL controller accepted a signed synthetic event, issued the lease to an enrolled SQLite runner, and served the approved command's structured output and retained stdout to the authenticated Hooks screen in Chrome. Its 390-pixel review exposed inherited rules hiding the filter labels. The Hooks filter labels now override that rule. Hook definition and condition drill-down, fuller runner capabilities and attempt history, replay, providers and remaining integrated acceptance rows stay open. |
| 2026-12-26, V44 combined repository gate | The canonical `./scripts/check.sh` exited 0, including both Clippy builds, 506 library tests, the audit-review retry cases, daemon restart, installer comparisons, and browser HTTP suites. A scoped temporary index covered only the generated asset comparison. | V45 replay code was authored after the gate's test binaries were built. The gate verifies the V44 source and bundle. |
| 2026-12-26, explicit replay and retained event fingerprint | V45 records an accepted event fingerprint with the original receipt and adds its typed event record to portable stream version 17. An operator supplies the original event bytes, an operation UUID, and the current hook and policy. A replay requires a settled original in the exact project and produces a linked run whose attempts need fresh approvals. The local Hooks CLI and controller webhook administration expose the operation. | Ten SQLite queue, two hook-manifest, and 18 browser HTTP tests passed on the revised code. The local CLI fixture proved that changed event bytes and disabled hooks cannot replay, a current revision is applied to the linked run, and the exact operation key returns the same receipt. A SQLite upgrade fixture reopened a pre-V45 database and preserved its original run, with replay denied because that receipt lacks an event fingerprint. Eight queue and seven transport tests passed against disposable PostgreSQL 17. The signed process fixture replayed the completed run through the actual controller CLI, observed a fresh unstarted lease, and required independent approvals before both actions completed. Its first run exposed an output marker left by the original fixture, which the replay case now preserves under a distinct filename. The V45 canonical gate is running. Internal condition replay remains open. |
| 2026-12-26, V45 canonical gate | `./scripts/check.sh` exited 0 for V45, including installer, replay history, browser, and prior lifecycle cases. | Provider adapter code was authored after these test binaries were built. |
| 2026-12-26, offline agent adapter boundary | Runner-local policy can pin an executable for each provider. The agent path shares the approval journal and workspace supervisor, gives the child a temporary home outside the repository, renders bounded input on stdin, and validates the provider's completion receipt before success. Local templates carry separately encoded event data. Authenticated-user runs take the exact approved transcript. Structured result files use the same validated receipt as commands. [Codex non-interactive events](https://developers.openai.com/codex/noninteractive). [Claude headless result format](https://code.claude.com/docs/en/headless). | The macOS process fixture ran both native synthetic adapters after exact approval. It checked fixed arguments, isolated cwd and home, protected sibling file denial, sanitized environment, exact transcript and delimited template inputs, and validated command output. The provider parser fixture rejected failed and missing completion receipts. Browser tests passed. The combined full gate is running. The workspace profile denies network, and hosted provider credentials, egress, and actual model calls remain open. The Linux agent fixture requires provisioned Bubblewrap user namespaces. |
| 2026-12-26, internal replay and firing evidence | V46 indexes committed firing receipts by project and run. Local and controller operator commands replay an original papercut firing using the current enabled revision and committed transition. The operation validates the threshold and canonical subject inside the queue transaction, preserves once-per-subject state, and creates a fresh fence. The Hooks screen links to the papercut and shows the original counts and condition revision. | SQLite and PostgreSQL 17 tests exercised actual CLI replay, project and revision denial, disabled and changed thresholds, preserved approval gates, and no second automatic firing. The browser interaction fixture verified condition details and the corresponding link. The initial offline adapter full gate flagged a double-ended iterator in completion parsing. The parser now reads from the end and is included in the combined gate. |
| 2026-12-26, idle execution expiry | V47 adds bounded expiry batches to the daemon and controller independently of online workers. Unleased actions past their deadline expire. Expired attempts interrupt and cancel waiting followers without reissuing a lease. | SQLite queue, papercut and daemon restart suites passed. Nine queue tests and five papercut tests passed on disposable PostgreSQL 17. The combined full gate is running. |
| 2026-12-26, run concurrency | V48 pins the hook's concurrency limit on each new receipt and adds controller and project slot ceilings. An admitted run holds its slot between ordered actions. New work from another hook can lease while a capped hook waits, and a queued follower can continue at capacity. Portable format 18 preserves the pinned limit. Existing receipts keep the controller and project ceilings. | Thirteen SQLite queue, five papercut, 18 browser HTTP, and one daemon restart test passed. Eleven queue and five papercut tests passed on PostgreSQL 17. The fixture covered slot release on cancellation, preserved capacity across snapshot restore or reconnect, and independent hook admission. Both Clippy builds passed in the combined full gate. |
| 2026-12-26, bounded queue admission | V49 sets controller, project, hook, and signed source limits for open unexpired runs. Capacity is checked after delivery deduplication, in the enqueue transaction. A blocked internal crossing keeps its cursor position and schedules a five-second retry while other subscriptions proceed. Portable format 19 retains that retry time. | Fourteen SQLite queue and six papercut tests passed. PostgreSQL 17 passed twelve queue and six papercut tests. The first combined gate reached the new fixture after its executable was rebuilt. That fixture expected a crossing before the eight-transition batch finished. It now sets up a single committed crossing per subscription and verifies the wait, isolated progress, retry after reconnect, and no second firing. The final gate is pending. |
| 2026-12-26, V49 repository and Compose gates | `./scripts/check.sh` and `./scripts/test-docker-service.sh` both exited 0. The first covered both Clippy configurations, 507 SQLite library tests, 14 execution queue tests, the papercut and worker suites, and installed/browser assets. The isolated Compose fixture verified service recovery after losing PostgreSQL, authenticated MCP, scoped reads, and credential separation. | The dedicated PostgreSQL 17 fixtures also passed four signed-ingress tests and all seven runner transport cases, including the separately built SQLite daemon processing and cancelling commands. These runs used disposable fixture identities. Hosted provider access and remaining delivery, workflow and operator acceptance stay open. |
| 2026-12-26, internal cooldown and event discovery | Internal hook manifests can set `cooldown_seconds`. The service uses the last committed automatic firing, preserves the blocked transition, and retries at the durable eligibility time. The CLI and installed read-only MCP tool expose the same versioned catalog and generated payload, condition, and firing schemas. | The previous CLI rejected the new manifest setting. The current CLI validates it. Fourteen SQLite queue, seven papercut, and two hook manifest tests passed. PostgreSQL 17 passed twelve queue and seven papercut tests. The catalog fixture matched the CLI response to authenticated MCP. The first packaged-skill fixture found that MCP did not advertise the two installed guides. Both are in the shared resource catalog now. Thirty-three remote-runtime and 18 browser HTTP tests passed, including the two skill reads. |
| 2026-12-26, agent offers and remediation fixture | Local and enrolled daemons now share eligible capability routes. A pinned agent adapter and its installed profile make the capability available to poll. Explicit enrolled CLI polling enforces the same prerequisites. The local papercut fixture follows the actual daemon through an approved synthetic agent, a result-bound verification command, and a separately approved synthetic deployment command. | The first fixture timed out because workers advertised only command capabilities. After the routing fix the SQLite run exercised both success and failed verification. Failure cancelled the deployment action. Successful execution created no delivery observation. All seven SQLite worker and seven papercut tests passed. The same chain passed under a non-root Linux runner in a disposable Bubblewrap fixture after the expected root-runner rejection. The PostgreSQL process suite passed all seven cases, including an enrolled daemon claiming an agent assignment without launching it. Both documented webhook examples passed offline CLI preview, and the optional runner-listener Compose override passed `docker compose config --quiet`. The synthetic deployment command writes a local fixture marker. |
| 2026-12-26, repository gate after agent offer fixes | `./scripts/check.sh` exited 0 for the cooldown, event catalog, packaged MCP resources, and agent offer changes. | The gate passed both Clippy configurations, 507 SQLite library tests, 14 queue tests, seven SQLite worker tests and 33 remote-runtime tests. The separate Linux and PostgreSQL fixture results are recorded above. |
| 2026-12-26, execution and delivery evidence links | V50 stores explicit links from runs to recorded pull requests, rollouts, and deployments in the same project. Local SQLite and PostgreSQL controller commands expose the operation. Portable format 20 preserves links, and run inspection returns the delivery record's current state independently of execution outcomes. | Fifteen SQLite queue tests and thirteen PostgreSQL 17 queue tests passed, including cross-project denial, stable operator retries, the SQLite portable round trip, and delivery state update readback. The compiled web app passed 43 interaction tests and 16 Elm tests. An actual signed event ran on an enrolled SQLite runner under local approval. The PostgreSQL browser fixture showed the successful process next to a failed deployment, and the link opened the matching record. Chrome showed the evidence at desktop, 768-pixel tablet and 400-pixel phone widths. Both Clippy builds and the full gate passed on retry. The preceding run timed out waiting for an existing memory fixture's fake provider, which passed in isolation and in the retry. |
| 2026-12-26, provider gateway isolation probes | A macOS Seatbelt fixture could reach its one allowed loopback port and was denied access to a second fixture port. A non-root Bubblewrap fixture opened an explicitly mounted Unix-domain socket while a TCP listener on host loopback remained unreachable inside its network namespace. | These are isolation probes with disposable local endpoints. Hosted provider transport and runner-local credential integration remain open. [Codex model provider configuration](https://learn.chatgpt.com/docs/config-file/config-reference). [Claude Code gateway protocol](https://code.claude.com/docs/en/llm-gateway-protocol). |
| 2026-12-26, runner-local provider gateway | Optional `agent_egress` pins a provider model, private credential path, and bounded request budget. Exact assignment review shows the destination model without credential data. Each approved attempt uses a local gateway with a scoped token, fixed official inference routes, bounded JSON and response streams, and text or client-tool inputs. The workspace reaches the gateway through one allowed Mac loopback port or the Linux private socket bridge. | Synthetic OpenAI Responses and Anthropic Messages tests passed. Real sandboxed fixture adapters on macOS and non-root Linux reached the gateway, received the expected model denial, and could not read the upstream credential. Linux initially rejected the temporary agent home and passed after its directory mode was set explicitly to 0700. Eight worker tests and three manifest tests passed on SQLite. No hosted API or production credential was used. The combined `./scripts/check.sh` exited 0. |

| 2026-12-26, registered hook readback | Project-bound CLI and MCP reads expose active papercut definitions and the serving controller's validated signed webhook routes. The read-only Hooks Definitions view links each definition to filtered run history. Internal definitions page by hook ID. A signed route shows its endpoint path and signing protocol without credentials or private paths. The controller rejects a webhook whose actions resolve to different projects at startup. | Eight papercut tests passed on SQLite and PostgreSQL 17, along with 13 PostgreSQL execution queue tests and 43 browser interaction and 16 Elm tests. Chrome displayed a live signed definition from the disposable PostgreSQL controller and opened its filtered run history. All four process cases passed against PostgreSQL, including signed-route readback and project isolation before the enrolled SQLite daemon received the delivery. |

| 2026-12-26, runner capability observations | V51 records the last observed policy revision and up to 16 offered routes per enrolled runner and project. The project-scoped inventory includes the current attempt ID when that attempt belongs to the selected project. Controller CLI, MCP and browser reads expose the same projection. Enrollment state and observations stay outside portable application snapshots. | The SQLite papercut, runner admission, and mTLS suites passed along with 43 browser interaction tests and 16 Elm tests. The full gate initially flagged a missing boundary annotation and complexity regressions in ingress, poll, and an Elm integration fixture. After the corrections, the complete `./scripts/check.sh` exited 0 and included the authenticated MCP inventory fixture. PostgreSQL runner projection readback is pending. |
| 2026-12-26, three workflows on a shared controller | A disposable PostgreSQL controller and enrolled SQLite daemon completed a signed dependency event through a synthetic Codex repair and separately approved verification. An Ed25519-signed voice event reached a synthetic Claude adapter after exact transcript approval. A committed papercut crossing ran the three-action repair, verification, and fixture deployment chain. A second crossing cancelled deployment after failed verification. | The fixture checked the 9-to-10 firing evidence and confirmed the commands did not manufacture delivery records. It used the V50 controller with registered hook reads and no real provider or deployment credentials. A durable repository fixture covering the full chain and the V51 controller repeat are pending. |

| 2026-12-26, append-only execution timeline and hook drafts | V52 records acceptance, action state changes, and cancellation intent in the queue transaction and transfers the ordered timeline in portable format 21. The browser shows these observations in the run detail. MCP returns generated manifest schemas and validates inline TOML, schema, and sample event without opening controller files. Authenticated webhook replies now identify duplicate deliveries in the acceptance transaction. | The first SQLite pass completed all 15 execution queue and eight papercut tests. The inline preview matched the offline CLI and left the queue empty. The ad hoc remote suite inherited an unrelated bearer credential and compared a just-edited skill with a binary compiled before that edit. The canonical retry clears inherited credentials and rebuilds bundled assets. The full canonical retry exited 0, including the SQLite webhook, portable stream, MCP draft, and browser interaction tests. PostgreSQL readback is pending. |

| 2026-12-26, signed ingress on SQLite and runner selectors | The SQLite daemon can open the same signed loopback ingress as the PostgreSQL controller. The setting is explicit and separate from its Unix coordination socket. The local service remains available when the optional ingress address is occupied. V53 also pins an enrolled machine or registered group on new run receipts, using project, capability and exact policy checks in either case. Portable format 22 carries the selectors. | Six focused signed-ingress tests passed on SQLite. The disposable SQLite daemon completed the HMAC dependency workflow, the Ed25519 voice workflow, and the committed papercut chain with a deliberately failed verification case. The same CLI reported the applied subscription and both active signed routes. The PostgreSQL transport suite verified group and machine restrictions and the four enrolled process cases. The same shared fixture completed the dependency, voice, and papercut workflows with exact local approvals. |
| 2026-12-26, terminal queue input retention | V54 clears mapped inputs on terminal actions and cleans historical terminal rows during migration and portable import. Receipt digests and timeline evidence remain. Unfinished actions keep their inputs until they settle, and explicit replay revalidates the original evidence. | SQLite and PostgreSQL snapshot tests proved that input is retained while the job can execute and cleared after completion. The digest and timeline remain available. |

| 2026-12-26, execution links and runner history | Work History observations and tickets can reference same-project execution runs. The Hooks run detail links to recorded work subjects and uses the existing ticket backlink reader. Portable format 23 carries the reference variants using the existing tables. V55 indexes attempt history by project and enrolled runner, and the Runners view links to the filter. Webhook denials use the same response for unknown sources and wrong credentials and reject a supplied non-JSON content type. | The focused SQLite work-link and ticket-scope tests passed. One canonical attempt stopped on a duplicate runner offer fixture, which now shares a constructor. A subsequent attempt exposed the missing HTTP header-map import during Clippy. The final gate is running with the correction. The isolated `./scripts/test-docker-service.sh` run exited 0 with V55, including browser and agent credential separation, packaged assets, scoped reads, MCP, and PostgreSQL recovery. The smoke image preceded the final webhook denial handling and Work History decoder corrections, which the focused ingress and browser checks cover. |

| 2026-12-26, final database and process coverage | The final V55 Rust revision passed one PostgreSQL transfer test, 17 execution queue tests, eight papercut tests, five signed-ingress tests, and all eight transport cases using a disposable PostgreSQL 17 controller and separate SQLite CLI when required. The local signed listener repeated the dependency, voice, and papercut workflows, including terminal timeline readback. | The repository gate initially caught an unset delivery ID in the runner-history fixture. The corrected fixture passed by itself and in the PostgreSQL suite. |
| 2026-12-26, live browser evidence readback | Chrome opened a signed run on a disposable PostgreSQL controller, verified its ordered timeline and independent failed deployment evidence, and followed the enrolled runner to matching history. Work History originally decoded the fixture's `detail` key instead of the live `record` key. The Elm decoder and fixture now use `record`. A rebuilt controller served the corrected view, and Chrome followed the Work History and ticket links back to the same run. | All 43 browser interaction tests and 16 Elm tests passed after the decoder correction. The first exact combined run stopped on an existing model fixture timing out and an existing memory fallback fixture recording an extra attempt. Both passed in isolation. The unchanged combined gate exited 0 on retry. |

| 2026-12-26, exact final repository gate | `./scripts/check.sh` exited 0 for the final checkout and generated bundle. It passed 513 SQLite library tests, 19 execution queue tests, eight papercut hook tests, 35 remote-runtime tests, 18 browser HTTP tests, both Clippy configurations, and the frontend and installer gates. | The temporary index covered only generated asset comparison. The checkout remains at base `c2bf683` with implementation changes in the worktree. The project-bound Ticket and Audit receipts and staged cross-model review remain open. |

Update the ledger as each increment lands: scope and files, decisions differing from this plan and why, exact focused red/green commands and results, full gate outcomes, test gaps, evidence receipt IDs and remaining work. Link the current revision and relevant ticket when available, without embedding private audit files, secrets or raw operational logs in this tracked design document.
