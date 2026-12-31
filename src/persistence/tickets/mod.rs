// @feature hooks
// @spec docs/features/hooks.md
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
use diesel::{dsl::exists, prelude::*};

pub(super) use rows::{EntryRow, FeatureRow, LinkRow, TicketRow};

/// Ticket history stays appendable after a resolution. For an overdue check
/// the first resolution is sufficient, even if later notes were added.
pub(super) fn ticket_still_open(
    connection: &mut DbConnection,
    project: &str,
    subject: &str,
) -> Result<bool> {
    let resolution = entries::table
        .filter(entries::project_id.eq(project))
        .filter(entries::ticket_id.eq(subject))
        .filter(entries::kind.eq(TicketEntryKind::Resolution.as_str()));
    let ticket = records::table
        .find((project, subject))
        .filter(diesel::dsl::not(exists(resolution)));
    Ok(diesel::select(exists(ticket)).get_result(connection)?)
}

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
