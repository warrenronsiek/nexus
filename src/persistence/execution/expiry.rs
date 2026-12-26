// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::reconcile_execution_expiry
use super::timeline::Timeline;
use super::{attempts, interrupt, jobs, timestamp, AttemptRow, DbConnection, Store};
use anyhow::Result;
use chrono::{DateTime, Utc};
use diesel::prelude::*;

const EXPIRY_BATCH: i64 = 32;

impl Store {
    pub fn reconcile_execution_expiry(&mut self, now: DateTime<Utc>) -> Result<usize> {
        self.write_execution(|connection| {
            let interrupted = interrupt_overdue_attempts(connection, now)?;
            let expired = expire_unleased_jobs(connection, now)?;
            Ok(interrupted + expired)
        })
    }
}

fn interrupt_overdue_attempts(connection: &mut DbConnection, now: DateTime<Utc>) -> Result<usize> {
    let rows = attempts::table
        .filter(attempts::result.is_null())
        .filter(attempts::expires_at.le(timestamp(now)))
        .order((attempts::expires_at, attempts::project_id, attempts::id))
        .limit(EXPIRY_BATCH)
        .select(AttemptRow::as_select())
        .load::<AttemptRow>(connection)?;
    for row in &rows {
        interrupt(connection, &row.fence()?, row, now)?;
    }
    Ok(rows.len())
}

fn expire_unleased_jobs(connection: &mut DbConnection, now: DateTime<Utc>) -> Result<usize> {
    let overdue = jobs::table
        .filter(jobs::status.eq_any(["queued", "waiting"]))
        .filter(jobs::deadline.le(timestamp(now)))
        .order((jobs::deadline, jobs::project_id, jobs::id))
        .limit(EXPIRY_BATCH)
        .select((jobs::project_id, jobs::id))
        .load::<(String, String)>(connection)?;
    for (project, job) in &overdue {
        let run = diesel::update(jobs::table.find((project, job)))
            .set((
                jobs::status.eq("expired"),
                jobs::inputs_json.eq(super::EMPTY_INPUTS),
            ))
            .returning(jobs::run_id)
            .get_result::<String>(connection)?;
        Timeline {
            project,
            run: &run,
            now,
        }
        .append(connection, "expired", Some(job.clone()), None)?;
    }
    Ok(overdue.len())
}
