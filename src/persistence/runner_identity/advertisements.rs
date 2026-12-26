// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
// @feature persistence
// @spec docs/features/persistence.md
// @boundary runner-advertisements: persist bounded route metadata from authenticated polls.
use super::{projects, DbConnection};
use crate::{execution::RunnerOffer, runner_identity::RunnerAdvertisement};
use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use diesel::prelude::*;
use uuid::Uuid;

const MAX_ROUTES: usize = 16;
const OBSERVATION_INTERVAL: TimeDelta = TimeDelta::seconds(10);

pub(in crate::persistence) fn observe_offer(
    connection: &mut DbConnection,
    machine: Uuid,
    offer: &RunnerOffer,
    now: DateTime<Utc>,
) -> Result<()> {
    let machine = machine.to_string();
    let row = projects::table.find((&machine, &offer.project_id));
    let previous: String = row.select(projects::advertised_routes).first(connection)?;
    let mut routes: Vec<RunnerAdvertisement> = serde_json::from_str(&previous)?;
    if update_routes(&mut routes, offer, now) {
        diesel::update(row)
            .set(projects::advertised_routes.eq(serde_json::to_string(&routes)?))
            .execute(connection)?;
    }
    Ok(())
}

fn update_routes(
    routes: &mut Vec<RunnerAdvertisement>,
    offer: &RunnerOffer,
    now: DateTime<Utc>,
) -> bool {
    let matches = |route: &RunnerAdvertisement| {
        route.policy_revision == offer.policy_revision
            && route.project == offer.project
            && route.capability == offer.capability
    };
    if routes
        .iter()
        .any(|route| matches(route) && now - route.observed_at < OBSERVATION_INTERVAL)
    {
        return false;
    }
    routes.retain(|route| route.policy_revision == offer.policy_revision && !matches(route));
    routes.push(RunnerAdvertisement {
        project: offer.project.clone(),
        capability: offer.capability.clone(),
        policy_revision: offer.policy_revision.clone(),
        observed_at: now,
    });
    routes.sort_by_key(|entry| std::cmp::Reverse(entry.observed_at));
    routes.truncate(MAX_ROUTES);
    true
}
