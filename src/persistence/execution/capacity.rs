// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{jobs, runs, timestamp, DbConnection, JobRow};
use crate::execution::RunnerOffer;
use chrono::{DateTime, Utc};
use diesel::prelude::*;

const CONTROLLER_SLOTS: i64 = 128;
const PROJECT_SLOTS: i64 = 32;

diesel::alias! {
    const OCCUPIED: Alias<Occupied> = jobs as occupied;
    const OWNER: Alias<Owner> = runs as owner;
}

/// A queued follower keeps its run's slot across worker changes and restarts.
#[diesel::dsl::auto_type]
fn ongoing() -> _ {
    let statuses: [&'static str; 2] = ["leased", "running"];
    OCCUPIED.filter(
        OCCUPIED.field(jobs::status).eq_any(statuses).or(OCCUPIED
            .field(jobs::status)
            .eq("queued")
            .and(OCCUPIED.field(jobs::ordinal).gt(0_i32))),
    )
}

#[diesel::dsl::auto_type]
fn hook_occupancy<'a>(project: &'a str) -> _ {
    ongoing()
        .inner_join(
            OWNER.on(OWNER
                .field(runs::project_id)
                .eq(OCCUPIED.field(jobs::project_id))
                .and(OWNER.field(runs::id).eq(OCCUPIED.field(jobs::run_id)))),
        )
        .filter(OWNER.field(runs::project_id).eq(project))
        .filter(OWNER.field(runs::hook_id).eq(runs::hook_id))
        .count()
        .single_value()
}

#[diesel::dsl::auto_type]
fn vacancy<'a>(project: &'a str) -> _ {
    let controller_slots: i64 = CONTROLLER_SLOTS;
    let project_slots: i64 = PROJECT_SLOTS;
    let hook: hook_occupancy<'a> = hook_occupancy(project);
    let controller = ongoing().count().single_value();
    let project_count = ongoing()
        .filter(OCCUPIED.field(jobs::project_id).eq(project))
        .count()
        .single_value();
    controller
        .lt(controller_slots)
        .and(project_count.lt(project_slots))
        .and(
            runs::max_concurrent_runs
                .is_null()
                .or(hook.lt(runs::max_concurrent_runs)),
        )
}

pub(super) fn next_job(
    connection: &mut DbConnection,
    offer: &RunnerOffer,
    group: Option<&str>,
    now: DateTime<Utc>,
) -> QueryResult<Option<JobRow>> {
    jobs::table
        .inner_join(
            runs::table.on(jobs::project_id
                .eq(runs::project_id)
                .and(jobs::run_id.eq(runs::id))),
        )
        .filter(
            runs::runner_machine
                .is_null()
                .or(runs::runner_machine.eq(&offer.runner)),
        )
        .filter(
            runs::runner_group
                .is_null()
                .or(runs::runner_group.eq(group)),
        )
        .filter(jobs::project_id.eq(&offer.project_id))
        .filter(jobs::project_alias.eq(&offer.project))
        .filter(jobs::capability.eq(&offer.capability))
        .filter(jobs::policy_revision.eq(&offer.policy_revision))
        .filter(jobs::status.eq("queued"))
        .filter(jobs::deadline.gt(timestamp(now)))
        .filter(jobs::ordinal.gt(0).or(vacancy(&offer.project_id)))
        .order((jobs::created_at, jobs::id))
        .select(JobRow::as_select())
        .first(connection)
        .optional()
}
