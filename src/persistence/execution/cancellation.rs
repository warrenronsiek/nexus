// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::cancel_execution
use super::{attempts, jobs, timestamp, DbConnection, Store};
use crate::{
    execution::ExecutionCancellation, persistence::schema::execution_cancellations as cancellations,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use diesel::{dsl::exists, prelude::*};
use uuid::Uuid;

impl Store {
    pub fn cancel_execution(
        &mut self,
        project: &str,
        run: Uuid,
        now: DateTime<Utc>,
    ) -> Result<ExecutionCancellation> {
        self.write_execution(|connection| cancel_run(connection, project, run, now))
    }
}

fn cancel_run(
    connection: &mut DbConnection,
    project: &str,
    run: Uuid,
    now: DateTime<Utc>,
) -> Result<ExecutionCancellation> {
    let id = run.to_string();
    let requested_at = match cancellation_time(connection, project, &id)? {
        Some(receipt) => receipt.parse()?,
        None => request_cancellation(connection, project, &id, now)?,
    };
    Ok(ExecutionCancellation {
        run_id: run,
        requested_at,
    })
}

use super::timeline::Timeline;

fn request_cancellation(
    connection: &mut DbConnection,
    project: &str,
    run: &str,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>> {
    ensure!(
        run_has_open_actions(connection, project, run)?,
        "no open execution run in this project"
    );
    record_intent(connection, project, run, now)?;
    let timeline = Timeline { project, run, now };
    timeline.append(connection, "cancellation_requested", None, None)?;
    cancel_unstarted(connection, timeline)?;
    Ok(now)
}

pub(super) fn run_has_open_actions(
    connection: &mut DbConnection,
    project: &str,
    run: &str,
) -> QueryResult<bool> {
    let open = jobs::table
        .filter(jobs::project_id.eq(project))
        .filter(jobs::run_id.eq(run))
        .filter(jobs::status.eq_any(["waiting", "queued", "leased", "running"]));
    diesel::select(exists(open)).get_result(connection)
}

fn record_intent(
    connection: &mut DbConnection,
    project: &str,
    run: &str,
    now: DateTime<Utc>,
) -> QueryResult<usize> {
    diesel::insert_into(cancellations::table)
        .values((
            cancellations::project_id.eq(project),
            cancellations::run_id.eq(run),
            cancellations::requested_at.eq(timestamp(now)),
        ))
        .execute(connection)
}

fn cancel_unstarted(connection: &mut DbConnection, timeline: Timeline<'_>) -> Result<()> {
    let Timeline { project, run, now } = timeline;
    let unstarted = jobs::table
        .filter(jobs::project_id.eq(project))
        .filter(jobs::run_id.eq(run))
        .filter(jobs::status.eq_any(["waiting", "queued", "leased"]));
    diesel::update(
        attempts::table
            .filter(attempts::project_id.eq(project))
            .filter(attempts::result.is_null())
            .filter(attempts::started_at.is_null())
            .filter(attempts::job_id.eq_any(unstarted.clone().select(jobs::id))),
    )
    .set((
        attempts::finished_at.eq(timestamp(now)),
        attempts::result.eq("cancelled"),
    ))
    .execute(connection)?;
    let jobs = diesel::update(unstarted)
        .set((
            jobs::status.eq("cancelled"),
            jobs::inputs_json.eq(super::EMPTY_INPUTS),
        ))
        .returning(jobs::id)
        .get_results(connection)?;
    timeline.actions(connection, "cancelled", jobs)
}

fn cancellation_time(
    connection: &mut DbConnection,
    project: &str,
    run: &str,
) -> QueryResult<Option<String>> {
    cancellations::table
        .find((project, run))
        .select(cancellations::requested_at)
        .first(connection)
        .optional()
}

pub(super) fn job_cancelled(
    connection: &mut DbConnection,
    fence: &crate::execution::ExecutionFence,
) -> QueryResult<bool> {
    let job = jobs::table
        .find((&fence.project_id, fence.job_id.to_string()))
        .select(jobs::run_id);
    diesel::select(exists(
        cancellations::table
            .filter(cancellations::project_id.eq(&fence.project_id))
            .filter(cancellations::run_id.eq_any(job)),
    ))
    .get_result(connection)
}

#[derive(serde::Serialize, serde::Deserialize, Queryable, Selectable, Insertable)]
#[diesel(table_name = cancellations)]
pub(in crate::persistence) struct CancellationRow {
    project_id: String,
    run_id: String,
    requested_at: String,
}
