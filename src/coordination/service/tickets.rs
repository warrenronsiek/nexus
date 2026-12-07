// @feature tickets
// @spec docs/features/tickets.md
use super::{NexusService, StorageOperation};
use crate::coordination::{
    api::{ServiceResponse, TicketCommand, TicketEnvelope, TicketErrorEnvelope},
    workspace::ProjectBinding,
};
use crate::{tickets::TicketRejection, work_history::WorkActor};
use anyhow::{Context, Result};

impl NexusService {
    pub(super) fn ticket_command(
        &self,
        command: TicketCommand,
        binding: &ProjectBinding,
    ) -> ServiceResponse {
        let result = (|| -> Result<TicketEnvelope> {
            let project = self.resolve_project(binding, command.context.project_root.as_deref())?;
            let actor = WorkActor {
                agent: command.context.agent,
                session_id: command.context.session_id,
                model_id: command.context.model,
                config_hash: self.loaded.hash.clone(),
            };
            let response = self
                .store
                .acquire(command.command.database_operation())
                .context("ticket store unavailable")?
                .ticket_command(&project.id, &actor, &command.command)?;
            Ok(TicketEnvelope {
                ok: true,
                project_id: project.id,
                response,
            })
        })();
        match result {
            Ok(response) => ServiceResponse::Tickets(Box::new(response)),
            Err(error) => ServiceResponse::TicketError(TicketErrorEnvelope {
                ok: false,
                error_code: match error.downcast_ref::<TicketRejection>() {
                    Some(TicketRejection::Invalid(_)) => "invalid_input",
                    Some(TicketRejection::Conflict(_)) => "conflict",
                    Some(TicketRejection::NotFound(_)) => "not_found",
                    None => "unavailable",
                },
                error: error.to_string(),
            }),
        }
    }
}
