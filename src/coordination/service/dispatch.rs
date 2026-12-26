// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature execution
// @spec docs/features/execution.md
// @feature audit-registry
// @spec docs/features/audit-registry.md
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @feature code-concerns
// @spec docs/features/code-concerns.md
// @feature evals
// @feature work-history
// @spec docs/features/work-history.md
// @spec docs/features/evals.md
// @feature coordination
// @feature usage-analytics
// @feature agent-memory
// @feature papercuts
// @feature sos
// @spec docs/features/coordination.md
// @spec docs/features/usage-analytics.md
// @spec docs/features/agent-memory.md
// @spec docs/features/papercuts.md
// @spec docs/features/sos.md
// @feature agent-traces
// @spec docs/features/agent-traces.md
// @feature tickets
// @spec docs/features/tickets.md
// @entrypoint NexusService::handle
use super::NexusService;
use crate::coordination::api::{
    ConfigResponse, RunnerInventoryResponse, ServiceRequest, ServiceResponse, ToolHookPhase,
    TraceReadRequest,
};
use crate::coordination::client_evidence::ClientFilesystemEvidence;
use crate::coordination::workspace::{self, ProjectBinding};
use anyhow::Context;

impl NexusService {
    pub fn handle(&self, request: ServiceRequest) -> ServiceResponse {
        self.handle_bound(request, &ProjectBinding::Local, None)
    }

    pub fn handle_remote(
        &self,
        project_id: impl Into<String>,
        request: ServiceRequest,
    ) -> ServiceResponse {
        self.handle_in(ProjectBinding::remote(project_id, None), request)
    }

    pub(crate) fn handle_in(
        &self,
        binding: ProjectBinding,
        request: ServiceRequest,
    ) -> ServiceResponse {
        self.handle_bound(request, &binding, None)
    }

    pub(crate) fn handle_remote_observed(
        &self,
        binding: ProjectBinding,
        request: ServiceRequest,
        evidence: ClientFilesystemEvidence,
    ) -> ServiceResponse {
        let response = self.handle_bound(request, &binding, evidence.derived_usage.clone());
        // Preserve the no-write guarantee of an acquisition-timeout response.
        if !matches!(&response, ServiceResponse::Hook(hook) if hook.retryable) {
            if let Some(project_id) = binding.default_read_project(None) {
                let _ = self.reconcile_remote_evidence(&project_id, &evidence, false);
            }
        }
        response
    }

    fn handle_bound(
        &self,
        request: ServiceRequest,
        project: &ProjectBinding,
        client_evidence: Option<crate::coordination::client_evidence::ClientDerivedUsage>,
    ) -> ServiceResponse {
        match request {
            request @ (ServiceRequest::UserPrompt(_)
            | ServiceRequest::ToolHook { .. }
            | ServiceRequest::SkillUse(_)
            | ServiceRequest::ScriptUse(_)
            | ServiceRequest::SessionStop(_)) => {
                self.handle_lifecycle(request, project, client_evidence)
            }
            request @ (ServiceRequest::Status
            | ServiceRequest::Events(_)
            | ServiceRequest::Sessions(_)
            | ServiceRequest::Claims(_)
            | ServiceRequest::Conflicts(_)
            | ServiceRequest::Projects
            | ServiceRequest::Dashboard(_)
            | ServiceRequest::CoordinationSummary(_)
            | ServiceRequest::UiPreferences
            | ServiceRequest::Usage(_)
            | ServiceRequest::MemoryStatus(_)
            | ServiceRequest::MemoryContext(_)
            | ServiceRequest::MemoryInspect(_)
            | ServiceRequest::MemorySearch(_)
            | ServiceRequest::MemoryExpand(_)
            | ServiceRequest::Config) => self.handle_read(request, project),
            request @ (ServiceRequest::SessionTimeline(_) | ServiceRequest::SessionIndex(_)) => {
                self.session_history(request, project)
            }
            ServiceRequest::Traces(read) => self.trace_read(read, project),
            ServiceRequest::Runners(read) => self.runner_inventory(read, project),
            ServiceRequest::Execution(read) => self.execution_read(read, project),
            request @ (ServiceRequest::Resolve(_)
            | ServiceRequest::Release(_)
            | ServiceRequest::Analyze(_)
            | ServiceRequest::MemoryAdd(_)
            | ServiceRequest::MemoryInvalidate(_)
            | ServiceRequest::MemoryConsolidate
            | ServiceRequest::Papercuts(_)
            | ServiceRequest::Analytics(_)
            | ServiceRequest::Sos(_)
            | ServiceRequest::Evals(_)
            | ServiceRequest::Work(_)
            | ServiceRequest::Delivery(_)
            | ServiceRequest::Audit(_)
            | ServiceRequest::Tickets(_)
            | ServiceRequest::Concerns(_)) => self.handle_command(request, project),
        }
    }

    fn runner_inventory(
        &self,
        read: crate::runner_identity::RunnerInventoryQuery,
        binding: &ProjectBinding,
    ) -> ServiceResponse {
        let result = (|| {
            let project = binding
                .default_read_project(None)
                .context("select a project for runner inventory")?;
            self.history_store()?
                .list_project_runners(&project, read.after, chrono::Utc::now())
        })();
        match result {
            Ok(page) => ServiceResponse::Runners(RunnerInventoryResponse { ok: true, page }),
            Err(error) => ServiceResponse::error(error),
        }
    }

    fn trace_read(&self, read: TraceReadRequest, binding: &ProjectBinding) -> ServiceResponse {
        let result = (|| {
            read.query.validate()?;
            let project_id = match binding {
                ProjectBinding::Local => {
                    workspace::identify(binding, read.project_root.as_deref())?.id
                }
                _ => binding
                    .default_read_project(None)
                    .context("select a project for trace reads")?,
            };
            self.history_store()?.trace_read(&project_id, read.query)
        })();
        match result {
            Ok(response) => ServiceResponse::Traces(Box::new(response)),
            Err(error) => ServiceResponse::error(error),
        }
    }

    fn handle_lifecycle(
        &self,
        request: ServiceRequest,
        project: &ProjectBinding,
        client_evidence: Option<crate::coordination::client_evidence::ClientDerivedUsage>,
    ) -> ServiceResponse {
        match request {
            ServiceRequest::UserPrompt(input) => self.user_prompt(input, project),
            ServiceRequest::ToolHook {
                phase: ToolHookPhase::Before,
                input,
            } => self.pre_tool_use(input, project, client_evidence),
            ServiceRequest::ToolHook {
                phase: ToolHookPhase::After(completion),
                input,
            } => self.post_tool_use(input, completion, project, client_evidence),
            ServiceRequest::SkillUse(input) => self.explicit_usage(input, project),
            ServiceRequest::ScriptUse(input) => self.explicit_usage(input, project),
            ServiceRequest::SessionStop(input) => self.session_stop(input, project),
            _ => unreachable!("non-lifecycle request routed as lifecycle"),
        }
    }

    fn handle_read(&self, request: ServiceRequest, project: &ProjectBinding) -> ServiceResponse {
        match request {
            ServiceRequest::Events(query) => self.events(query, project),
            ServiceRequest::Sessions(query) => self.bounded_records(query, project),
            ServiceRequest::Claims(query) => self.bounded_records(query, project),
            ServiceRequest::Conflicts(query) => self.bounded_records(query, project),
            ServiceRequest::Projects => self.projects(),
            ServiceRequest::Dashboard(query) => self.dashboard(query, project),
            ServiceRequest::Usage(query) => self.usage(query, project),
            ServiceRequest::MemoryStatus(query) => self.memory_status(query, project),
            ServiceRequest::MemoryContext(query) => self.memory_context(query, project),
            ServiceRequest::MemoryInspect(query) => self.inspect_memory(query),
            ServiceRequest::MemorySearch(query) => self.memory_search(query, project),
            ServiceRequest::MemoryExpand(query) => self.memory_expand(query),
            ServiceRequest::Config => ServiceResponse::Config(Box::new(ConfigResponse {
                ok: true,
                config: self.loaded.config.clone(),
                sources: self.loaded.sources.clone(),
                hash: self.loaded.hash.clone(),
            })),
            request => self.read_metadata(request, project),
        }
    }

    fn handle_command(&self, request: ServiceRequest, project: &ProjectBinding) -> ServiceResponse {
        match request {
            ServiceRequest::Resolve(command) => self.resolve(command),
            ServiceRequest::Release(command) => self.release(command, project),
            ServiceRequest::Analyze(command) => self.analyze(command, project),
            ServiceRequest::MemoryAdd(command) => self.memory_add(command, project),
            ServiceRequest::MemoryInvalidate(command) => self.memory_invalidate(command),
            ServiceRequest::MemoryConsolidate => self.memory_consolidate(),
            ServiceRequest::Papercuts(command) => {
                self.dispatch_papercuts(command, project).response
            }
            ServiceRequest::Sos(command) => self.dispatch_sos(command, project).response,
            ServiceRequest::Analytics(command) => self.analytics_command(command, project),
            request => super::history_ops::handle_history_command(self, request, project),
        }
    }
}
