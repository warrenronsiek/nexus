---
feature: remote-connectivity
---

# Remote runner identity

The runner registry binds a stable machine identity and group to explicit
canonical project IDs. A time-limited invitation allows one enrollment. The
registry stores a digest of the random invitation and consumes it in the same
transaction that registers the issued credential. The enrolling installation
supplies a certificate signing request. The issuer verifies possession of the
request key and constructs a new client-only certificate with the registered
machine identity and a controller-selected lifetime.

The credential registry stores only certificate fingerprints and their validity
period. Renewal retires the prior fingerprint atomically. Revocation disables
the runner, including outstanding invitations and active certificates. The
project check matches a current credential and an exact canonical project. A
network caller must first prove possession of its certificate key using mTLS.

`nexus runner prepare-enrollment --state-dir DIR` securely creates or reuses the
runner's local key and prints the public signing request. The key stays in the
operator's private state directory. Runner TLS requires a certificate from a
dedicated client CA and reads the verified peer certificate from the TLS
connection. The existing service bearer credential provides no runner identity.

The registry and credentials belong to one controller deployment. The portable
application stream excludes trust state, including invitations and memberships.
Machines enroll with the destination controller after a transfer. Existing job
fences retain the originating runner ID and cannot be adopted by a new identity.

## Enroll a runner

Enable the dedicated listeners explicitly with
`--runner-enrollment-listen ADDRESS`, `--runner-workload-listen ADDRESS`, and
`--runner-tls-dir DIR` on `nexus-server`. Use separate addresses. The directory
must be private and owned by the server user. Install `server.pem` and
`server-key.pem` for both HTTPS listeners, and `runner-ca.pem` and
`runner-ca-key.pem` for the dedicated client certificate authority. The key files
must have mode 0600 or stricter. The server certificate must cover the advertised
controller hostnames. Keep the two listeners on the runner network.

With controller database access through `NEXUS_DATABASE_URL`, create a private
invitation using `nexus-server runner-invite`.

```sh
nexus-server runner-invite --name worker-1 --group development \
  --project-id PROJECT_ID --enrollment-url https://controller.example:7444 \
  --workload-url https://controller.example:7445 --server-ca SERVER_ROOT_PEM \
  --runner-ca RUNNER_ROOT_PEM --output PRIVATE_DIR/invitation.json
```

Transfer the invitation file through a private channel. It expires after
30 minutes and the token is written only to the file. The CLI requires an
owned, private file and pins the controller CA supplied in it. The user must
obtain the file from the controller administrator through an authenticated
channel.

```sh
nexus runner enroll --state-dir PRIVATE_RUNNER_DIR --invitation-file PRIVATE_INVITATION_FILE
nexus runner check-connection --state-dir PRIVATE_RUNNER_DIR --project-id PROJECT_ID
```

The enrollment and workload listeners enforce TLS 1.3 and serve separate
routes. The enrollment listener accepts the one-use invitation with the signed
request over server-authenticated HTTPS. The workload listener requires a
certificate issued by the runner CA. A project check reads the current
controller grant and proves connectivity without claiming a job. Use
`nexus-server runner-revoke RUNNER_ID` to revoke that grant.

Enrollment enables machine identity. Job requests use the workload listener and
derive the machine identity from its authenticated TLS peer. The controller
checks the project grant and updates the lease within one writer transaction.
Each machine has at most one active lease. A different machine cannot use a
copied job or attempt ID, even when both machines have the same project grant.
The controller checks the active fence and phase for acceptance, start,
heartbeat, completion, and rejection. Exact completion retries return the same
result. Conflicting retries fail. An expired attempt is interrupted on a later
authorized poll and its remaining ordered actions are stopped.

Use an installed command policy with `runner.machine_id` set to the UUID from
enrollment and `runner.enabled = true`. Keep both private directories outside
the workspace. A remote machine-bound policy is excluded from the local SQLite
daemon's automatic poller.

```sh
nexus runner poll --state-dir ENROLLED_DIR --policy-dir POLICY_DIR \
  --project PROJECT_ALIAS --capability CAPABILITY
nexus execution approve --state-dir POLICY_DIR ASSIGNMENT_JSON
nexus runner run-pending --state-dir ENROLLED_DIR --policy-dir POLICY_DIR
```

Save the exact `assignment` object from the poll reply as `ASSIGNMENT_JSON`.
While approval is pending, repeat the same poll to renew the lease. The runner
checks the returned assignment against its pending receipt and the installed
policy, records start intent locally, launches the fixed isolated command, and
records the result before reporting it. If reporting fails, rerunning the
pending command retries the recorded result.

## Opt in to the controller listeners with Compose

The base Compose services run the controller and database. To expose the
separate runner endpoints, add a Compose override such as
`compose.runner.yml`.

```yaml
services:
  nexus:
    command:
      - --listen
      - 0.0.0.0:7337
      - --runner-enrollment-listen
      - 0.0.0.0:7444
      - --runner-workload-listen
      - 0.0.0.0:7445
      - --runner-tls-dir
      - /var/lib/nexus-runner-tls
    ports:
      - "${NEXUS_RUNNER_BIND_ADDRESS:-127.0.0.1}:7444:7444"
      - "${NEXUS_RUNNER_BIND_ADDRESS:-127.0.0.1}:7445:7445"
    volumes:
      - type: bind
        source: ./private/controller-tls
        target: /var/lib/nexus-runner-tls
        read_only: true
        bind:
          create_host_path: false
```

Validate the merged configuration first.

```sh
docker compose -f docker-compose.yml -f compose.runner.yml config --quiet
```

For a controller intended to serve remote runners, set
`NEXUS_RUNNER_BIND_ADDRESS` to the controller's private runner-facing
interface and allow access to the two ports only from that network. Make
the TLS directory accessible to the controller container user, UID 10001
in the packaged image. The runner connects to the controller over HTTPS.
If a network proxy sits in the path, use TLS passthrough on the workload
listener so the controller verifies the runner's client certificate.

Mount only the controller's TLS material for these listeners. The runner
keeps its own credential, local policy, workspace, and developer tools on
its machine. Each machine makes outbound connections to the controller.

## Run the daemon and renew the credential

Set `runtime.execution_state_dir` to the installed policy directory and
`runtime.execution_enrollment_dir` to the private enrollment directory, both
as absolute paths. Start Nexus through its normal daemon lifecycle. One worker
per policy directory polls eligible command and agent capabilities, holds one pending
lease, and waits for approval. Read the pending assignment with
`nexus execution pending --state-dir POLICY_DIR` and approve its exact assignment
using the same command as for manual polling. The daemon records start intent
before launching the command and reuses its pending receipt after restart.

With one eligible offer the daemon can wait up to two seconds per poll. The
controller releases the database lease between checks. With several offers the
daemon rotates its checks so that one empty offer does not delay the rest.

For a persistent Linux worker, the runner user can run the normal daemon
via a user-level systemd unit. Set the installed binary and configuration
paths to their absolute locations.

```ini
[Unit]
Description=Nexus daemon with an enrolled execution policy

[Service]
ExecStart=/absolute/path/to/nexus --config /absolute/private/runner.toml daemon
Restart=on-failure

[Install]
WantedBy=default.target
```

Use one daemon per configured socket and lock. Keep the policy and enrollment
directories outside the checkout, owned by the non-root runner user.
An operator can stop the service locally or drain the enrolled machine on the
controller to suspend new leases.

The remote daemon renews the machine certificate within four hours of expiry.
`nexus runner renew --state-dir DIR` also requests renewal explicitly. A private
intent retains the exact signing request, so the still-valid previous TLS
certificate can recover the same issuance after interrupted delivery. The
previous certificate loses workload access immediately after renewal. If it
expires or the identity is revoked before recovery, obtain a fresh invitation
and enroll in a new private identity directory.

Running workers check cancellation intent with their fenced workload
heartbeat. Current runners verify the heartbeat before spawning and poll it
during execution. A current runner talking to a controller without the
heartbeat operation fails closed before spawning. An older runner receives a
renewal error when it next heartbeats after a cancellation request.

The runner checks support for fenced evidence publication before it spawns
a process. A controller on an earlier protocol revision rejects the check.
Upgrade the controller before deploying runners that use typed results or
retained logs. Controllers continue to accept the legacy bounded completion
operation from enrolled older runners.

### Rotate controller TLS material

The controller loads the TLS files when the listeners start. For routine
server certificate renewal under the already pinned server CA, replace
`server.pem` and `server-key.pem` together in the private TLS directory,
preserve their ownership and permissions, and restart the controller.
Verify the new certificate through `nexus runner check-connection`.

Treat replacement of either pinned trust root as a controlled enrollment
change. Drain the old runners and let active work reach a terminal state.
Install the new TLS material, issue fresh invitations with the current CA
certificates, and enroll in new private identity directories. Revoke the old
registrations when the new connections have been verified. Existing attempt
fences remain attached to their recorded runner identities.

## Drain and inspect runners

Use `nexus-server runner-drain RUNNER_ID` with controller database access to
stop issuing new leases to that machine. Existing leases can complete under
their current fences. A drained runner receives control state on polls and
running heartbeats. Use `nexus-server runner-drain RUNNER_ID --resume` to
resume assignment. Repeating a drain returns the original timestamp.
Revocation still ends access independently from drain.

`nexus-server runner-list --project-id PROJECT` returns a bounded page of
runner identities, groups, drain and revocation timestamps, current
certificate expiry, last accepted workload contact, and the active attempt
ID if that attempt belongs to the selected project. The read-only
`nexus_runner_inventory` MCP tool and browser **Runners** view use the same
project-scoped inventory. Select **Hook runs on this runner** for attempts in
the current project. Use `next_after` as the `--after` or MCP `after`
cursor for the next page.

An execution hook may select an enrolled machine ID or registered group.
The server evaluates group membership from the authenticated runner record,
and matches project, capability, and exact policy revision before leasing.

Each authenticated poll can refresh the controller's observation of the
offered project alias, capability, and policy revision. An entry shows up to
16 recently observed routes for that project on its latest observed policy.
These records reflect runner advertisements and can be stale between polls.
The controller samples repeat observations at most once every ten seconds
and reports contact older than 45 seconds as stale. Inventory excludes
enrollment tokens and certificate material. Portable snapshots omit
controller runner identities, capability observations, and drain state.

The controller understands the latest drain-aware poll and heartbeat as
well as the earlier operations. Earlier runners stop receiving leases while
drained and continue to report existing attempts through their existing
protocol. Upgrade the controller before deploying a runner that sends the
new operations.
