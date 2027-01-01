---
name: nexus-setup
description: Connect an existing repository or agent host to Nexus, configure local or shared service transport, and diagnose CLI, MCP, and lifecycle-hook integration.
---

# Connect existing work to Nexus

Nexus adds advisory coordination, durable history, memory, and observed analytics
to the caller's existing tools. Keep the caller's runner, repository conventions,
and delivery policy. Setup connects those tools; it does not turn Nexus into a
task scheduler or make telemetry a condition of executing work.

## Install and verify

With the installed `nexus` executable on `PATH`:

```sh
nexus setup
cd /path/to/your/repository
nexus install
nexus config check
nexus doctor
```

`setup` installs bundled skills into the Codex, Claude, and Antigravity (`agy`)
skill directories, registers the `nexus` MCP companion and merges lifecycle hooks
for installed Codex, Claude, and Antigravity hosts, and installs headless Pi
capture when Pi is present. Ordinary agent setup requires at least one of Codex,
Claude, or Antigravity; viewer credential setup and `--refresh` also support
headless machines. Rerunning refreshes bundled resources and preserves unrelated
host settings and adjacent user files. Use `CODEX_HOME`, `CLAUDE_CONFIG_DIR`, or
`AGY_CONFIG_DIR` when those hosts use nondefault configuration directories.

`install` creates `nexus.toml` in Git's common directory, shared by worktrees,
without overwriting an existing file. Both commands initialize SQLite only for
local transport. Installed use needs no Nexus source checkout. If the executable
is absent, use the project's documented bootstrap/release installation rather
than inventing a package-manager command.

`config check` validates the resolved configuration. `config show` returns its
non-secret values, sources, and stable hash. `doctor` checks selected transport
and storage prerequisites: local success verifies the database, not every host
hook; remote success verifies service readiness. Use `status` and a representative
host event to verify the entire connection.

## Tell the repository's agents when to use Nexus

Tools and hooks alone leave Nexus optional: an agent that merely has it may
still route a message for another agent through the user, or leave a handoff in
its context unanswered. Installing into a repository is not finished until the
repository's agent instructions say when Nexus is required. In particular, they
must make Nexus the default channel between agent sessions and require prompt
acknowledgement of requests that arrive. Tell agents to create a ticket for each
new assignment and carry its ID through follow-up work. Edit the instruction
files that repository's agents actually read, fitted to its structure and voice,
following [agent instructions](references/agent-instructions.md). Show the user
the diff; it is a tracked change and follows the repository's normal review path.

## Configure the read-only browser

```sh
nexus setup --web-user viewer --web-password-file /absolute/private/password-file
nexus web
```

The password file must be owned, regular, not a symlink, and no broader than
`0600`. Use `--web-password-file -` to read stdin; never put the password in argv,
environment, TOML, or a tracked script. Passwords are 12–1024 UTF-8 bytes and
usernames contain 1–64 ASCII letters, digits, dots, underscores, or hyphens.
Setup reports a credential-file path containing only a salted Argon2id verifier.
Open the printed loopback URL (default port 7338), then sign in. The normal
local/remote transport selects the data authority. All browser features,
including Memory, are read-only. Use the existing CLI/MCP for authored changes.

The service container has a limited command set. Run administrative tools from the host. For a source-managed Compose stack, pass that path to
`scripts/start-docker-service.sh --web-credentials /absolute/path/to/web-credentials.json`.
The helper installs it privately in the persistent volume before startup. The
browser shares service port 7337. No viewer credential is configured by default;
agent bearer secrets are separate. Set the exact HTTPS `NEXUS_WEB_ORIGIN` behind
a reverse proxy, or `nexus web --public-origin` for a local viewer. Plain HTTP
access is loopback-only. Project filters are not access-control boundaries.
A native remote-configured launcher starts with its configured project and
requires project selection for coordination and usage reads. Open the Compose
service directly when global project inspection is needed.
See [observability](../nexus-observability/SKILL.md) for navigation and charts.

## Keep an installation current

```sh
nexus --version
nexus update --check
nexus update
```

`update` compares the full installed source revision with current `main`, then
installs its verified versioned release without a Nexus checkout, `git pull`, or
Rust compilation. A release still being built is reported as `release_pending`;
retry after publication. Use `--force` only when intentionally replacing a dirty,
ahead, divergent, or unknown source build with main. Normal updates preserve the
existing executable location and refresh bundled skills, hooks, and extensions
through `setup --refresh` with the retained explicit configuration path. This refresh also supports headless machines with no installed agent host.

A running managed local daemon drains and restarts with its exact resolved
configuration, socket, lock, database, and working directory. An inactive daemon
stays inactive. Managed local Docker Compose deployments retain their project,
resolved environment, secrets, health checks, networks, and volumes while only
the Nexus image is replaced. The Docker server's platform determines the image,
including when the client runs on macOS. The Compose startup script records
management automatically; legacy known stacks can be adopted from their exact
endpoint and container labels. If needed, supply `nexus update --compose-file
/path/to/docker-compose.yml`; the path must match the running service's labels.
The resolved private management snapshot supports later updates after that source
checkout is gone. Source or runtime drift that prevents proving the running settings is refused before replacement; restore matching configuration or explicitly adopt the proven running deployment.

Read the report's `service` and `notes` fields. An external or unverifiable legacy
service is not silently restarted; its owner must update it separately. Updates retain a content-addressed executable for generated hooks and MCP
registrations. A running Codex daemon is asked to trust only exact generated
Nexus hooks and reload its MCP configuration through its control API.
Inspect the report: unavailable control or other hosts require reconnecting their
companions. Do not restart the user's agent application or mutate database
volumes to force an upgrade. Failed managed transitions restore the previous
binary and attempt service recovery; data and migrations are not rolled back.

For custom supervisors, registries, reservations, or remote service machines,
run `nexus update --service-updater /absolute/path/to/deployment-updater` from a
private deployment wrapper. The executable receives versioned JSON on stdin:
`inspect` proves the exact configured endpoint and returns `format_version: 1`,
`endpoint`, the service `target`, and its previous immutable `image_id`.
`apply` receives the verified local `archive`, new `image_id`, and `revision`;
exit zero only after readiness. `recover` receives the previous `image_id` and
must restore configuration/readiness even after partial application. Each request
also includes `format_version: 1` and `endpoint`. The adapter owns privilege,
transfer, registry publication, supervisor lifecycle, reservation cleanup, and
volume preservation; keep those details in private deployment configuration.
Inspection must be read-only. Failed inspection/downloads leave the installation
untouched; failed setup/application invokes recovery. `--check` never invokes
this command. An explicit service selection also reconciles
the service when the client is already at main; no `--force` is needed for that
case. Ordinary local and managed Compose updates need no adapter.
The source `scripts/update.sh` forwards options and status to the installed CLI;
`NEXUS_BIN` can select a different installation. See the installation specification
in a Nexus checkout for the complete adapter contract.

Verify the revision after updating. The `skills` field from setup lists the bundle
embedded in the executable it ran. An existing companion may still be using a
retained executable. Reconnect it where the update report calls for it, inspect
its tool schema, and run a read against the selected service in the intended
project. For example, use `nexus audit list` for audit registry support. CLI help
checks the client interface and a successful service read checks the full route.

An advertised code-concern `report` or `upvote` can receive a misleading
`unknown variant` error from older companions when its payload is invalid.
Check its nested fields as well as installed revisions before diagnosing version
skew; see [code-concern input errors](../nexus-code-concerns/SKILL.md#record-an-encounter-with-its-real-source).

## Select one state authority

Local transport is the default: a stdio companion reaches or starts the
machine-local Unix-socket daemon backed by SQLite. Shared deployments use the
same installed CLI and `nexus mcp` companion with remote configuration. They do
not fall back to a separate local store on failure.

Read [remote and host integration](references/integration.md) when selecting a
shared service, configuring credentials, or implementing a custom host adapter.
Keep the configured project ID stable across clones that should share history;
it is a namespace within the service trust domain, not a separate credential or
access-control boundary.

## Resolve configuration before changing it

The actual merge order is defaults, the selected user file, repository
Git-common-directory `nexus.toml`, then supported environment overrides.
`--config PATH` or `NEXUS_CONFIG` selects that user-file layer instead of the
platform default `nexus/config.toml`; it does not override later project or
environment values. Unknown properties and invalid final values are rejected.

Run configuration inspection from the same checkout and environment as the
caller. Setup retains an explicit config path as an absolute path in generated
host commands, including session-end hooks and Pi launch context. This keeps
hooks pointed at the same configuration after their working directory changes.
The path can still be layered with repository configuration at invocation time.

## Fit the caller's integration

Prefer `nexus setup` over hand-maintained registration JSON. `nexus integrate
codex`, `nexus integrate claude`, and `nexus integrate agy` print registration and
hook fragments for managed installations; merge their hooks instead of replacing
unrelated ones. The generated hooks observe prompt, tool-start/completion/failure
where the host supports them, and session/turn boundaries. Session end and
Antigravity lifecycle events use command hooks while preserving non-blocking
advisory behavior: advisories provide context and never approve, deny, or rewrite
the caller's operation.

For a custom MCP client, discover the installed tool schemas and resources.
Lifecycle tools observe the host's actual events; explicit feature tools record
caller intent or inspect state. Keep those lifecycles separate. A new MCP process
does not by itself prove that a host task started or finished.

Use the feature skill matching the next integration:
[coordination](../nexus-coordination/SKILL.md) for overlap advisories,
[usage analytics](../nexus-usage-analytics/SKILL.md) for host inventory and semantic
usage, [work history](../nexus-work-history/SKILL.md) for task boundaries and
scripts, [eval history](../nexus-eval-history/SKILL.md) for caller-run results and
artifacts, and [observability](../nexus-observability/SKILL.md) for authenticated browser views.
Use [Nexus development](../nexus-development/SKILL.md) when modifying Nexus itself.
Verify one real workflow,
its scope and attribution, plus behavior when Nexus is unavailable; missing
optional capture must not change or repeat the workload.

## Onboard another independent clone

From the new clone run:

```sh
nexus install --share-project-with /path/to/existing/checkout
nexus config show
nexus doctor
```

This atomically copies only the existing checkout's resolved remote project ID.
Both checkouts must use the same remote service; credentials and other settings
remain local to each checkout. Worktrees already share their common Git config.
Inspect both resolved configurations, since environment overrides still win.
Changing a binding retains old history in its previous namespace. Reconnect
already-running companions after installation or a binding change.

For cross-checkout tools, verify the actual `workdir`/`cwd` or file path, not just
the host's startup directory. The companion selects configuration for that target
checkout and native session end cleans up its recorded visits. Missing coverage
is advisory and visible; it never blocks the workload.

Claude's SessionStart command adapter exports its exact native identity through
`CLAUDE_ENV_FILE` when supplied by the host. This enables runner-side `work
context` resolution without guessing by checkout. Existing sessions need a new
supported SessionStart boundary or an explicit identity handoff; refreshing the
binary cannot retroactively change a running shell's environment.

A browser project-list timeout on a large history store may indicate an older
service schema: V19 adds its constant-size project catalog. Upgrade the service
through its migrations; do not create an ad-hoc deployed index or discard history
to recover the picker.

A large PostgreSQL project's coordination count can also choose a payload-table
scan despite valid composite indexes. V25 adds a compact project-key count index.
Inspect the query plan and upgrade through the service migrations, retaining
history and exact counts.
