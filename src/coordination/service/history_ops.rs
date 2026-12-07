// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @feature work-history
// @feature code-concerns
// @spec docs/features/work-history.md
// @spec docs/features/code-concerns.md
// @feature audit-registry
// @spec docs/features/audit-registry.md
// @feature evals
// @spec docs/features/evals.md
// @feature tickets
// @spec docs/features/tickets.md
use super::NexusService;
use crate::coordination::{
    api::{ServiceRequest, ServiceResponse},
    workspace::ProjectBinding,
};

pub(super) fn handle_history_command(
    service: &NexusService,
    request: ServiceRequest,
    project: &ProjectBinding,
) -> ServiceResponse {
    match request {
        ServiceRequest::Evals(command) => service.eval_command(command, project),
        ServiceRequest::Work(command) => service.work_command(command, project),
        ServiceRequest::Delivery(command) => service.delivery_command(command, project),
        ServiceRequest::Audit(command) => service.audit_command(command, project),
        ServiceRequest::Tickets(command) => service.ticket_command(command, project),
        ServiceRequest::Concerns(command) => service.concern_command(command, project),
        _ => unreachable!("non-history request routed as history command"),
    }
}

// The histories share bound recording/query transport.
// Types, rejection variants, projections and persistence remain feature-owned.
macro_rules! history_service_adapter {
    (
        command = $command:ident, actor = $actor:ident, rejection = $rejection:ident,
        envelope = $envelope:ident => $success:ident,
        error = $error:ident => $failure:ident,
        method = $method:ident, apply = $apply:ident, label = $label:literal
    ) => {
        impl NexusService {
            pub(super) fn $method(
                &self,
                command: $command,
                binding: &ProjectBinding,
            ) -> ServiceResponse {
                self.$apply(command, binding)
                    .map(|response| ServiceResponse::$success(Box::new(response)))
                    .unwrap_or_else(|error| {
                        let error_code = match error.downcast_ref::<$rejection>() {
                            Some($rejection::Invalid(_)) => "invalid_input",
                            Some($rejection::Conflict(_)) => "conflict",
                            None => "unavailable",
                        };
                        ServiceResponse::$failure($error {
                            ok: false,
                            error_code,
                            error: error.to_string(),
                        })
                    })
            }
            fn $apply(&self, command: $command, binding: &ProjectBinding) -> Result<$envelope> {
                let project =
                    self.resolve_project(binding, command.context.project_root.as_deref())?;
                let project_id = command
                    .command
                    .read_project()
                    .map(crate::config::canonical_project_id)
                    .transpose()
                    .map_err(|_| {
                        $rejection::Invalid(concat!("invalid ", $label, " project_id").into())
                    })?
                    .map(str::to_owned)
                    .unwrap_or(project.id);
                let actor = $actor {
                    agent: command.context.agent,
                    session_id: command.context.session_id,
                    model_id: command.context.model,
                    config_hash: self.loaded.hash.clone(),
                };
                use crate::coordination::service::StorageOperation;
                let response = self
                    .store
                    .acquire(command.command.database_operation())
                    .context(concat!($label, " store unavailable"))?
                    .$method(&project_id, &actor, &command.command)?;
                Ok($envelope { ok: true, response })
            }
        }
    };
}
pub(super) use history_service_adapter;
