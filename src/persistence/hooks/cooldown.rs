// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{execution, firings, DbConnection};
use crate::{hooks::PapercutHookRegistration, persistence::schema::execution_runs as runs};
use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use diesel::{dsl::exists, prelude::*};

/// Use the most recent automatic firing. Replays never make a new firing receipt.
pub(super) fn next_firing_at(
    connection: &mut DbConnection,
    hook: &PapercutHookRegistration,
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>> {
    let Some(seconds) = hook.cooldown_seconds else {
        return Ok(None);
    };
    let cooldown = TimeDelta::seconds(i64::from(seconds));
    let previous = latest_firing(connection, hook, now - cooldown)?;
    previous
        .map(|instant| Ok(instant.parse::<DateTime<Utc>>()? + cooldown))
        .transpose()
}

fn latest_firing(
    connection: &mut DbConnection,
    hook: &PapercutHookRegistration,
    after: DateTime<Utc>,
) -> QueryResult<Option<String>> {
    let firing = firings::table
        .filter(firings::project_id.eq(runs::project_id))
        .filter(firings::run_id.eq(runs::id))
        .filter(firings::hook_id.eq(runs::hook_id));
    runs::table
        .filter(runs::project_id.eq(&hook.project_id))
        .filter(runs::hook_id.eq(&hook.hook_id))
        .filter(runs::created_at.gt(execution::timestamp(after)))
        .filter(exists(firing))
        .order(runs::created_at.desc())
        .select(runs::created_at)
        .first(connection)
        .optional()
}
