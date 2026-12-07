// @feature tickets
// @feature persistence
// @spec docs/features/tickets.md
// @spec docs/features/persistence.md
// @entrypoint Store::ticket_command

mod budget;
mod queries;
mod rows;
mod targets;
mod writes;

use super::{
    backend::DbConnection,
    schema::{
        ticket_entries as entries, ticket_features as features, ticket_links as links,
        ticket_records as records,
    },
    transaction::{transaction, TransactionMode},
    Store,
};
use crate::{tickets::*, work_history::WorkActor};
use anyhow::Result;
use chrono::{DateTime, SecondsFormat, Utc};

pub(super) use rows::{EntryRow, FeatureRow, LinkRow, TicketRow};

impl Store {
    pub fn ticket_command(
        &mut self,
        project: &str,
        actor: &WorkActor,
        action: &TicketAction,
    ) -> Result<TicketResponse> {
        let project = crate::config::canonical_project_id(project)
            .map_err(|_| invalid("invalid project identity"))?;
        action.validate()?;
        if action.is_read() {
            return queries::read(&mut self.connection, project, action);
        }
        actor.validate().map_err(invalid)?;
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| writes::Writer::new(connection, project, actor, Utc::now()).write(action),
        )
    }
}

pub(super) struct AuditTicketLink<'a> {
    pub(super) ticket_id: &'a str,
    pub(super) entry_id: Option<&'a str>,
    pub(super) run_id: &'a str,
}

pub(super) fn link_audit_run(
    connection: &mut DbConnection,
    project: &str,
    actor: &WorkActor,
    link: AuditTicketLink<'_>,
    recorded_at: DateTime<Utc>,
) -> Result<()> {
    writes::Writer::new(connection, project, actor, recorded_at).link(
        link.ticket_id,
        link.entry_id,
        &TicketLinkTarget::AuditRun {
            id: link.run_id.into(),
        },
        writes::LinkOrigin::Audit,
    )?;
    Ok(())
}

fn invalid(message: impl std::fmt::Display) -> TicketRejection {
    TicketRejection::Invalid(message.to_string())
}

fn not_found(label: &str) -> TicketRejection {
    TicketRejection::NotFound(format!("{label} was not found in this project"))
}

fn timestamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Nanos, true)
}
