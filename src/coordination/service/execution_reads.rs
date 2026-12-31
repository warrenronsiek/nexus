// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
use super::NexusService;
use crate::coordination::api::{
    ExecutionQuery, ExecutionReadData, ExecutionReadRequest, ExecutionReadResponse, ServiceResponse,
};
use crate::coordination::workspace::{self, ProjectBinding};
use anyhow::{ensure, Context, Result};

impl NexusService {
    pub(crate) fn consume_internal_hooks(&self) {
        let result = self
            .store
            .acquire(super::DatabaseOperation::Maintenance)
            .and_then(|mut store| store.consume_internal_hook_batch(chrono::Utc::now()));
        if let Err(error) = result {
            eprintln!("Nexus internal hook consumer will retry: {error}");
        }
    }

    pub fn configure_webhook_registrations(
        &mut self,
        registrations: Vec<(String, crate::hooks::WebhookRegistrationReport)>,
    ) {
        self.webhook_registrations = registrations;
    }

    fn hook_subscriptions(&self, project: &str, after: Option<&str>) -> Result<ExecutionReadData> {
        let mut page = self
            .history_store()?
            .list_internal_hook_subscriptions(project, after)?;
        page.webhooks.extend(
            self.webhook_registrations
                .iter()
                .filter(|(owner, _)| owner == project)
                .map(|(_, registration)| registration.clone()),
        );
        Ok(ExecutionReadData::HookSubscriptions(page))
    }

    pub(super) fn execution_read(
        &self,
        read: ExecutionReadRequest,
        binding: &ProjectBinding,
    ) -> ServiceResponse {
        match self.read_execution(read, binding) {
            Ok(data) => {
                ServiceResponse::Execution(Box::new(ExecutionReadResponse { ok: true, data }))
            }
            Err(error) => ServiceResponse::error(error),
        }
    }

    fn read_execution(
        &self,
        read: ExecutionReadRequest,
        binding: &ProjectBinding,
    ) -> Result<ExecutionReadData> {
        let project = match binding {
            ProjectBinding::Local => workspace::identify(binding, read.project_root.as_deref())?.id,
            _ => binding
                .default_read_project(None)
                .context("select a project for execution reads")?,
        };
        match read.query {
            ExecutionQuery::HookEvents => Ok(ExecutionReadData::HookEvents(
                crate::hooks::domain_event_catalog(),
            )),
            ExecutionQuery::HookSchemas => {
                Ok(ExecutionReadData::HookSchemas(crate::hooks::schemas()))
            }
            ExecutionQuery::HookDraft { draft } => draft.check().map(ExecutionReadData::HookDraft),
            ExecutionQuery::HookSubscriptions { after } => {
                self.hook_subscriptions(&project, after.as_deref())
            }
            ExecutionQuery::Runs { filter } => self
                .history_store()?
                .list_execution_runs(&project, filter)
                .map(ExecutionReadData::Runs),
            ExecutionQuery::Run {
                run_id,
                include_output,
            } => self.read_run_detail(&project, run_id, include_output),
            ExecutionQuery::Logs { attempt_id, after } => {
                ensure!(
                    after.is_none_or(|sequence| (0..crate::execution::evidence::MAX_LOG_CHUNKS)
                        .contains(&sequence)),
                    "invalid execution log cursor"
                );
                self.history_store()?
                    .read_execution_logs(&project, attempt_id, after, chrono::Utc::now())
                    .map(ExecutionReadData::Logs)
            }
        }
    }
    fn read_run_detail(
        &self,
        project: &str,
        run_id: uuid::Uuid,
        include_output: bool,
    ) -> Result<ExecutionReadData> {
        let mut run = self.history_store()?.inspect_execution(project, run_id)?;
        if let Some(report) = run.as_mut().filter(|_| !include_output) {
            report.redact_output();
        }
        Ok(ExecutionReadData::Run {
            run: run.map(Box::new),
        })
    }
}
