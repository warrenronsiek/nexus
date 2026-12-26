// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::set_runner_draining
use super::{runners, stamp, transaction, DbConnection, Store, TransactionMode};
use crate::runner_identity::RunnerDrainStatus;
use anyhow::Result;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

impl Store {
    pub fn set_runner_draining(
        &mut self,
        runner: Uuid,
        draining: bool,
        now: DateTime<Utc>,
    ) -> Result<RunnerDrainStatus> {
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| set_draining(connection, runner, draining, now),
        )
    }
}

fn set_draining(
    connection: &mut DbConnection,
    runner: Uuid,
    draining: bool,
    now: DateTime<Utc>,
) -> Result<RunnerDrainStatus> {
    let active_runner = runners::table
        .find(runner.to_string())
        .filter(runners::revoked_at.is_null());
    let previous = active_runner
        .clone()
        .select(runners::draining_since)
        .first::<Option<String>>(connection)?;
    let next = if draining {
        previous.clone().or_else(|| Some(stamp(now)))
    } else {
        None
    };
    if next != previous {
        diesel::update(active_runner)
            .set(runners::draining_since.eq(&next))
            .execute(connection)?;
    }
    Ok(RunnerDrainStatus {
        runner_id: runner,
        draining_since: next.map(|time| time.parse()).transpose()?,
    })
}

pub(in crate::persistence) fn draining_since(
    connection: &mut DbConnection,
    runner: Uuid,
) -> Result<Option<DateTime<Utc>>> {
    let value = runners::table
        .find(runner.to_string())
        .select(runners::draining_since)
        .first::<Option<String>>(connection)?;
    Ok(value.map(|time| time.parse()).transpose()?)
}
