// @feature execution
// @spec docs/features/execution.md
// @feature tickets
// @feature persistence
// @spec docs/features/tickets.md
// @spec docs/features/persistence.md

use super::{not_found, records};
use crate::{
    agent_traces::TraceReference,
    persistence::{backend::DbConnection, schema::*},
    tickets::TicketLinkTarget,
};
use anyhow::{ensure, Result};
use diesel::{dsl::exists, prelude::*};

pub(super) fn require(
    connection: &mut DbConnection,
    project: &str,
    target: &TicketLinkTarget,
) -> Result<()> {
    ensure!(
        target_exists(connection, project, target)?,
        not_found("ticket link target")
    );
    Ok(())
}

fn target_exists(
    connection: &mut DbConnection,
    project: &str,
    target: &TicketLinkTarget,
) -> QueryResult<bool> {
    macro_rules! present {
        ($query:expr) => {
            diesel::select(exists($query)).get_result(connection)
        };
        ($table:ident, $id:expr) => {
            present!($table::table
                .filter($table::project_id.eq(project))
                .filter($table::id.eq($id)))
        };
    }
    match target {
        TicketLinkTarget::SosReport { id } => present!(sos_reports, id),
        TicketLinkTarget::SosIssue { id } => present!(sos_issues, id),
        TicketLinkTarget::CodeConcern { id } => present!(code_concerns, id),
        TicketLinkTarget::Papercut { id } => present!(papercuts, id),
        TicketLinkTarget::Work { subject } => {
            present!(work_subjects::table.find((project, subject.scope(), subject.id())))
        }
        TicketLinkTarget::Delivery { subject } => {
            present!(delivery_records::table.find((project, subject.kind.as_str(), &subject.id)))
        }
        TicketLinkTarget::AuditRun { id } => present!(audit_records::table
            .find((project, id))
            .filter(audit_records::kind.eq("run"))),
        TicketLinkTarget::ExecutionRun { id } => present!(
            crate::persistence::schema::execution_runs::table.find((project, id.to_string()))
        ),
        TicketLinkTarget::Eval { id } => present!(eval_records, id),
        TicketLinkTarget::Trace { reference } => trace_exists(connection, project, reference),
        TicketLinkTarget::ExternalIssue { .. } | TicketLinkTarget::ExternalPullRequest { .. } => {
            Ok(true)
        }
        TicketLinkTarget::Ticket { id } => present!(records, id),
    }
}

fn trace_exists(
    connection: &mut DbConnection,
    project: &str,
    reference: &TraceReference,
) -> QueryResult<bool> {
    let mut events = trace_events::table
        .filter(trace_events::project_id.eq(project))
        .filter(trace_events::application_id.eq(&reference.application_id))
        .filter(trace_events::environment.eq(&reference.environment))
        .filter(trace_events::trace_id.eq(&reference.trace_id))
        .into_boxed();
    if let Some(event_id) = &reference.event_id {
        events = events.filter(trace_events::event_id.eq(event_id));
    }
    diesel::select(exists(events)).get_result(connection)
}
