// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::replay_execution
use super::{cancellation::run_has_open_actions, enqueue, runs, DbConnection, Store};
use crate::execution::{ExecutionEventReport, ExecutionReplay, QueueSubmission};
use crate::persistence::schema::execution_event_receipts as receipts;
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = receipts)]
pub(in crate::persistence) struct EventReceiptRow {
    project_id: String,
    run_id: String,
    event_fingerprint: String,
    replay_of: Option<String>,
}

pub(super) fn record_event(
    connection: &mut DbConnection,
    run_id: Uuid,
    submission: &QueueSubmission,
) -> Result<()> {
    if let Some(event_fingerprint) = submission.event_fingerprint.as_ref() {
        let row = EventReceiptRow {
            project_id: submission.project_id.clone(),
            run_id: run_id.to_string(),
            event_fingerprint: event_fingerprint.clone(),
            replay_of: None,
        };
        diesel::insert_into(receipts::table)
            .values(&row)
            .execute(connection)?;
    }
    Ok(())
}

impl Store {
    pub(super) fn execution_event_report(
        &mut self,
        project: &str,
        run: Uuid,
    ) -> Result<Option<ExecutionEventReport>> {
        let receipt = receipts::table
            .find((project, run.to_string()))
            .select(EventReceiptRow::as_select())
            .first::<EventReceiptRow>(&mut self.connection)
            .optional()?;
        receipt.map(EventReceiptRow::report).transpose()
    }

    pub fn replay_execution(
        &mut self,
        original: Uuid,
        operation: Uuid,
        submission: QueueSubmission,
        now: DateTime<Utc>,
    ) -> Result<ExecutionReplay> {
        self.write_execution(|connection| {
            replay_execution_in(connection, original, operation, submission, now)
        })
    }
}

pub(in crate::persistence) fn replay_execution_in(
    connection: &mut DbConnection,
    original: Uuid,
    operation: Uuid,
    mut submission: QueueSubmission,
    now: DateTime<Utc>,
) -> Result<ExecutionReplay> {
    submission.delivery_id = format!("replay:{original}:{operation}");
    validate_original(connection, original, &submission)?;
    let run = enqueue(connection, &submission, now)?;
    associate_replay(connection, &submission.project_id, run, original)?;
    Ok(ExecutionReplay {
        run_id: run,
        replay_of: original,
    })
}

impl EventReceiptRow {
    fn report(self) -> Result<ExecutionEventReport> {
        Ok(ExecutionEventReport {
            fingerprint: self.event_fingerprint,
            replay_of: self.replay_of.map(|run| run.parse()).transpose()?,
        })
    }
}

fn validate_original(
    connection: &mut DbConnection,
    original: Uuid,
    submission: &QueueSubmission,
) -> Result<()> {
    let id = original.to_string();
    let key = (&submission.project_id, &id);
    let original_hook = runs::table
        .find(key)
        .select((runs::hook_id, runs::source))
        .first::<(String, String)>(connection)
        .optional()?
        .context("original run does not exist in this project")?;
    ensure!(
        original_hook.0 == submission.hook_id && original_hook.1 == submission.source,
        "replay requires the original hook and source under the current policy"
    );
    let fingerprint = receipts::table
        .find(key)
        .select(receipts::event_fingerprint)
        .first::<String>(connection)
        .optional()?
        .context("original run has no retained event fingerprint")?;
    ensure!(
        submission.event_fingerprint.as_deref() == Some(fingerprint.as_str()),
        "replay input differs from the accepted event"
    );
    ensure!(
        !run_has_open_actions(connection, &submission.project_id, &id)?,
        "settle or cancel the original run before replaying it"
    );
    Ok(())
}

fn associate_replay(
    connection: &mut DbConnection,
    project: &str,
    run: Uuid,
    original: Uuid,
) -> Result<()> {
    let original_id = original.to_string();
    let target = receipts::table.find((project, run.to_string())).filter(
        receipts::replay_of
            .is_null()
            .or(receipts::replay_of.eq(&original_id)),
    );
    ensure!(
        diesel::update(target)
            .set(receipts::replay_of.eq(original_id.clone()))
            .execute(connection)?
            == 1,
        "could not record the original run for replay"
    );
    Ok(())
}
