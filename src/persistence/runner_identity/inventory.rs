// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::list_project_runners
// @boundary runner-inventory: decode typed route metadata from authenticated observations.
use super::{certificates, projects, runners, stamp, DbConnection, Store};
use crate::{
    persistence::schema::execution_attempts as attempts,
    runner_identity::{machine_runner, RunnerInventory, RunnerInventoryEntry, RunnerState},
};
use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use diesel::prelude::*;
use std::collections::BTreeMap;
use uuid::Uuid;

const PAGE_SIZE: usize = 20;
const CONTACT_WRITE_INTERVAL: TimeDelta = TimeDelta::seconds(10);
const CONTACT_FRESHNESS: TimeDelta = TimeDelta::seconds(45);

impl Store {
    pub fn list_project_runners(
        &mut self,
        project: &str,
        after: Option<Uuid>,
        now: DateTime<Utc>,
    ) -> Result<RunnerInventory> {
        let active_certificates = certificates::runner_id
            .eq(runners::id)
            .and(certificates::retired_at.is_null());
        let rows = projects::table
            .inner_join(runners::table)
            .left_join(certificates::table.on(active_certificates))
            .filter(projects::project_id.eq(project))
            .filter(runners::id.gt(after.map_or_else(String::new, |id| id.to_string())))
            .order(runners::id)
            .limit((PAGE_SIZE + 1) as i64)
            .select((
                InventoryRow::as_select(),
                certificates::expires_at.nullable(),
                projects::advertised_routes,
            ))
            .load(&mut self.connection)?;
        let mut page = page(rows, now)?;
        let active = active_attempts(&mut self.connection, &page, project, now)?;
        for runner in &mut page.runners {
            runner.active_attempt_id = active
                .get(&machine_runner(runner.runner_id))
                .map(|id| id.parse())
                .transpose()?;
        }
        Ok(page)
    }
}

pub(in crate::persistence) fn runner_group(
    connection: &mut DbConnection,
    runner: Uuid,
) -> QueryResult<String> {
    runners::table
        .find(runner.to_string())
        .select(runners::runner_group)
        .first(connection)
}

pub(in crate::persistence) fn record_contact(
    connection: &mut DbConnection,
    runner: Uuid,
    now: DateTime<Utc>,
) -> QueryResult<()> {
    let target = runners::table.find(runner.to_string()).filter(
        runners::last_contact_at
            .is_null()
            .or(runners::last_contact_at.le(stamp(now - CONTACT_WRITE_INTERVAL))),
    );
    diesel::update(target)
        .set(runners::last_contact_at.eq(stamp(now)))
        .execute(connection)?;
    Ok(())
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = runners)]
struct InventoryRow {
    id: String,
    name: String,
    runner_group: String,
    created_at: String,
    revoked_at: Option<String>,
    draining_since: Option<String>,
    last_contact_at: Option<String>,
}

fn active_attempts(
    connection: &mut DbConnection,
    page: &RunnerInventory,
    project: &str,
    now: DateTime<Utc>,
) -> Result<BTreeMap<String, String>> {
    let machines: Vec<_> = page
        .runners
        .iter()
        .map(|runner| machine_runner(runner.runner_id))
        .collect();
    let rows = attempts::table
        .filter(attempts::runner.eq_any(machines))
        .filter(attempts::project_id.eq(project))
        .filter(attempts::result.is_null())
        .filter(attempts::expires_at.gt(stamp(now)))
        .order((attempts::runner, attempts::id))
        .limit(PAGE_SIZE as i64)
        .select((attempts::runner, attempts::id))
        .load::<(String, String)>(connection)?;
    Ok(rows.into_iter().collect())
}

fn page(
    mut rows: Vec<(InventoryRow, Option<String>, String)>,
    now: DateTime<Utc>,
) -> Result<RunnerInventory> {
    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let runners = rows
        .into_iter()
        .map(|(row, expiry, routes)| row.report(expiry, &routes, now))
        .collect::<Result<Vec<_>>>()?;
    let next_after = runners
        .last()
        .filter(|_| has_more)
        .map(|runner| runner.runner_id);
    Ok(RunnerInventory {
        runners,
        next_after,
    })
}

impl InventoryRow {
    fn report(
        self,
        expiry: Option<String>,
        routes: &str,
        now: DateTime<Utc>,
    ) -> Result<RunnerInventoryEntry> {
        let dates = InventoryDates::from_row(&self, expiry.as_deref())?;
        let state = self.state(dates.last_contact_at, now);
        Ok(RunnerInventoryEntry {
            runner_id: self.id.parse()?,
            name: self.name,
            group: self.runner_group,
            state,
            created_at: dates.created_at,
            revoked_at: dates.revoked_at,
            draining_since: dates.draining_since,
            last_contact_at: dates.last_contact_at,
            certificate_expires_at: dates.certificate_expires_at,
            advertised_routes: serde_json::from_str(routes)?,
            active_attempt_id: None,
        })
    }

    fn state(&self, contact: Option<DateTime<Utc>>, now: DateTime<Utc>) -> RunnerState {
        if self.revoked_at.is_some() {
            RunnerState::Revoked
        } else if self.draining_since.is_some() {
            RunnerState::Draining
        } else {
            match contact {
                None => RunnerState::AwaitingContact,
                Some(last) if now - last > CONTACT_FRESHNESS => RunnerState::Stale,
                Some(_) => RunnerState::RecentlyObserved,
            }
        }
    }
}

struct InventoryDates {
    created_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    draining_since: Option<DateTime<Utc>>,
    last_contact_at: Option<DateTime<Utc>>,
    certificate_expires_at: Option<DateTime<Utc>>,
}

impl InventoryDates {
    fn from_row(row: &InventoryRow, expiry: Option<&str>) -> Result<Self> {
        let optional = |value: Option<&str>| value.map(str::parse).transpose();
        Ok(Self {
            created_at: row.created_at.parse()?,
            revoked_at: optional(row.revoked_at.as_deref())?,
            draining_since: optional(row.draining_since.as_deref())?,
            last_contact_at: optional(row.last_contact_at.as_deref())?,
            certificate_expires_at: optional(expiry)?,
        })
    }
}
