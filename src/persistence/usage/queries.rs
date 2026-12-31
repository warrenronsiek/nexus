// @feature persistence
// @feature usage-analytics
// @spec docs/features/persistence.md
// @spec docs/features/usage-analytics.md
use super::{capability_uses, query_window_limit, DbConnection, UsageWindow};
use diesel::dsl::{count, count_star};
use diesel::prelude::*;
use std::collections::BTreeSet;

pub(super) type DimensionCountRow = (String, String, String, String, i64);
pub(super) type SessionCountRow = (String, String, i64);
pub(super) type DimensionKeyRow = (String, String, i64);

pub(super) const MAX_USAGE_DETAIL_ROWS: usize =
    crate::coordination::api::MAX_USAGE_DIMENSION_RESULTS * 3 * 6 * 6;

pub(super) fn top_dimension_keys(
    connection: &mut DbConnection,
    window: &UsageWindow<'_>,
) -> QueryResult<Vec<DimensionKeyRow>> {
    let mut query = capability_uses::table
        .filter(capability_uses::first_observed_at.ge(&window.start))
        .filter(capability_uses::first_observed_at.lt(&window.end))
        .group_by((capability_uses::kind, capability_uses::name))
        .select((capability_uses::kind, capability_uses::name, count_star()))
        .order((
            count_star().desc(),
            capability_uses::name.asc(),
            capability_uses::kind.asc(),
        ))
        .limit(query_window_limit(
            crate::coordination::api::MAX_USAGE_DIMENSION_RESULTS,
        ))
        .into_boxed();
    if let Some(project_id) = window.project_id {
        query = query.filter(capability_uses::project_id.eq(project_id));
    }
    if let Some(kind) = window.capability {
        query = query.filter(capability_uses::kind.eq(kind.to_string()));
    }
    query.load(connection)
}

pub(super) fn dimension_counts(
    connection: &mut DbConnection,
    window: &UsageWindow<'_>,
    selected: &BTreeSet<(String, String)>,
) -> QueryResult<Vec<DimensionCountRow>> {
    let kinds = selected
        .iter()
        .map(|(kind, _)| kind.as_str())
        .collect::<BTreeSet<_>>();
    let names = selected
        .iter()
        .map(|(_, name)| name.as_str())
        .collect::<Vec<_>>();
    let mut query = capability_uses::table
        .filter(capability_uses::first_observed_at.ge(&window.start))
        .filter(capability_uses::first_observed_at.lt(&window.end))
        .filter(capability_uses::kind.eq_any(&kinds))
        .filter(capability_uses::name.eq_any(&names))
        .group_by((
            capability_uses::kind,
            capability_uses::name,
            capability_uses::outcome,
            capability_uses::evidence,
        ))
        .select((
            capability_uses::kind,
            capability_uses::name,
            capability_uses::outcome,
            capability_uses::evidence,
            count_star(),
        ))
        .order((
            capability_uses::kind.asc(),
            capability_uses::name.asc(),
            capability_uses::outcome.asc(),
            capability_uses::evidence.asc(),
        ))
        .limit(query_window_limit(MAX_USAGE_DETAIL_ROWS))
        .into_boxed();
    if let Some(project_id) = window.project_id {
        query = query.filter(capability_uses::project_id.eq(project_id));
    }
    query.load(connection)
}

pub(super) fn session_counts(
    connection: &mut DbConnection,
    window: &UsageWindow<'_>,
    selected: &BTreeSet<(String, String)>,
) -> QueryResult<Vec<SessionCountRow>> {
    let kinds = selected
        .iter()
        .map(|(kind, _)| kind.as_str())
        .collect::<BTreeSet<_>>();
    let names = selected
        .iter()
        .map(|(_, name)| name.as_str())
        .collect::<Vec<_>>();
    // A session is identified by project, agent, and host session. The database counts those
    // identities per selected dimension, so one high-cardinality kind cannot starve another.
    let session_identity = capability_uses::project_id
        .concat(SESSION_IDENTITY_SEPARATOR)
        .concat(capability_uses::agent)
        .concat(SESSION_IDENTITY_SEPARATOR)
        .concat(capability_uses::session_id);
    let mut query = capability_uses::table
        .filter(capability_uses::first_observed_at.ge(&window.start))
        .filter(capability_uses::first_observed_at.lt(&window.end))
        .filter(capability_uses::kind.eq_any(kinds))
        .filter(capability_uses::name.eq_any(names))
        .group_by((capability_uses::kind, capability_uses::name))
        .select((
            capability_uses::kind,
            capability_uses::name,
            count(session_identity).aggregate_distinct(),
        ))
        .into_boxed();
    if let Some(project_id) = window.project_id {
        query = query.filter(capability_uses::project_id.eq(project_id));
    }
    query.load(connection)
}

/// Unit separator: lifecycle validation rejects control characters in project and agent identities.
const SESSION_IDENTITY_SEPARATOR: &str = "\u{1f}";
