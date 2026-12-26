// @feature tickets
// @spec docs/features/tickets.md
// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @feature agent-traces
// @spec docs/features/agent-traces.md
// @feature audit-registry
// @spec docs/features/audit-registry.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @feature runtime
// @feature agent-memory
// @feature papercuts
// @feature sos
// @spec docs/features/runtime.md
// @spec docs/features/agent-memory.md
// @spec docs/features/papercuts.md
// @spec docs/features/sos.md
pub mod agent_traces;
pub mod agents;
pub(crate) mod analytics;
pub mod audit;
mod automation_input;
pub mod code_concerns;
pub mod code_map;
pub mod config;
pub mod coordination;
pub mod delivery;
pub mod evals;
pub mod execution;
mod git_process;
pub mod hooks;
mod identity;
pub mod installation;
pub mod memory;
mod optional_hint;
pub mod papercuts;
pub mod persistence;
mod process_capture;
mod record_source;
pub mod runner_identity;
pub mod runtime;
mod secret_file;
pub mod sos;
pub mod tickets;
pub mod updater;
pub mod work_history;

pub use config::{Config, LoadedConfig};
pub use coordination::NexusService;

pub(crate) mod private_state;
