// @feature tickets
// @feature persistence
// @spec docs/features/tickets.md
// @spec docs/features/persistence.md

use super::{
    budget, entries, features, invalid, links, not_found, records, timestamp, EntryRow, FeatureRow,
    LinkRow, TicketRow,
};
use crate::{
    persistence::backend::{escape_like, DbBackend, DbConnection, LIKE_ESCAPE},
    tickets::*,
};
use anyhow::Result;
use diesel::{dsl::exists, prelude::*};

const PAGE_SIZE: i64 = 16;

pub(super) fn read(
    connection: &mut DbConnection,
    project: &str,
    action: &TicketAction,
) -> Result<TicketResponse> {
    match action {
        TicketAction::Get {
            ticket_id,
            entry_id,
            after,
            limit,
        } => {
            let scope = Detail {
                ticket_id,
                selected_entry_id: entry_id.as_deref(),
                after: after.as_deref(),
                limit: *limit,
            };
            detail(connection, project, scope)
        }
        TicketAction::Search {
            query,
            feature,
            target,
            after,
            limit,
        } => {
            let scope = Search {
                text: query.as_deref(),
                feature: feature.as_ref(),
                target: target.as_ref(),
                after: after.as_deref(),
                limit: *limit,
            };
            search(connection, project, scope)
        }
        TicketAction::Backlinks {
            target,
            after,
            limit,
        } => backlinks(connection, project, target, after.as_deref(), *limit),
        _ => unreachable!("ticket writes are dispatched separately"),
    }
}

pub(super) fn entry(
    connection: &mut DbConnection,
    project: &str,
    ticket_id: &str,
    entry_id: &str,
) -> Result<Option<EntryRow>> {
    Ok(entries::table
        .find((project, ticket_id, entry_id))
        .select(EntryRow::as_select())
        .first(connection)
        .optional()?)
}

pub(super) fn source_links<'a>(
    project: &'a str,
    ticket_id: &'a str,
    entry_id: Option<&'a str>,
) -> links::BoxedQuery<'a, DbBackend> {
    let rows = links::table
        .filter(links::project_id.eq(project))
        .filter(links::ticket_id.eq(ticket_id))
        .into_boxed();
    match entry_id {
        Some(id) => rows.filter(links::entry_id.eq(id)),
        None => rows.filter(links::entry_id.is_null()),
    }
}

pub(super) fn decode_entry(
    connection: &mut DbConnection,
    project: &str,
    row: EntryRow,
) -> Result<TicketEntry> {
    let links = load_links(connection, project, &row.ticket_id, Some(&row.id))?;
    row.decode(links.items, links.more)
}

struct Detail<'a> {
    ticket_id: &'a str,
    selected_entry_id: Option<&'a str>,
    after: Option<&'a str>,
    limit: Option<u32>,
}

fn detail(
    connection: &mut DbConnection,
    project: &str,
    scope: Detail<'_>,
) -> Result<TicketResponse> {
    let ticket_id = scope.ticket_id;
    let ticket = load_ticket(connection, project, ticket_id)?;
    let related = detail_context(connection, project, &scope)?;
    let (entries, next_cursor) =
        timeline_page(connection, project, &scope, related.entry_bytes(&ticket)?)?;
    Ok(TicketResponse::Detail {
        ticket,
        entries,
        next_cursor,
        features: related.features,
        links: related.links.items,
        more_links: related.links.more,
        plan: related.plan,
        selected_entry: related.selected_entry,
    })
}

fn load_ticket(connection: &mut DbConnection, project: &str, ticket_id: &str) -> Result<Ticket> {
    records::table
        .find((project, ticket_id))
        .select(TicketRow::as_select())
        .first(connection)
        .optional()?
        .ok_or_else(|| not_found("ticket"))?
        .decode()
}

fn timeline_page(
    connection: &mut DbConnection,
    project: &str,
    scope: &Detail<'_>,
    bytes: usize,
) -> Result<(Vec<TicketEntry>, Option<String>)> {
    let start = scope.after.map(entry_cursor).transpose()?.unwrap_or(0);
    let limit = page_limit(scope.limit);
    let rows = ticket_entries(project, scope.ticket_id)
        .filter(entries::ordinal.gt(start))
        .order(entries::ordinal.asc())
        .limit(limit + 1)
        .select(EntryRow::as_select())
        .load(connection)?;
    budget::page(
        rows,
        limit,
        bytes,
        |row| row.ordinal.to_string(),
        |row| decode_entry(connection, project, row),
    )
}

struct DetailContext {
    features: Vec<TicketFeature>,
    links: LinkCollection,
    plan: Option<Box<TicketEntry>>,
    selected_entry: Option<Box<TicketEntry>>,
}

impl DetailContext {
    fn entry_bytes(&self, ticket: &Ticket) -> Result<usize> {
        let header_bytes = budget::size(&(
            ticket,
            &self.features,
            &self.links.items,
            &self.plan,
            &self.selected_entry,
        ))?;
        Ok(budget::PAGE_BYTES.saturating_sub(header_bytes + budget::ENVELOPE_BYTES))
    }
}

fn detail_context(
    connection: &mut DbConnection,
    project: &str,
    scope: &Detail<'_>,
) -> Result<DetailContext> {
    let ticket_id = scope.ticket_id;
    Ok(DetailContext {
        features: load_features(connection, project, ticket_id)?,
        links: load_links(connection, project, ticket_id, None)?,
        plan: current_plan(connection, project, ticket_id)?,
        selected_entry: scope
            .selected_entry_id
            .map(|id| selected_entry(connection, project, ticket_id, id))
            .transpose()?,
    })
}

fn selected_entry(
    connection: &mut DbConnection,
    project: &str,
    ticket_id: &str,
    entry_id: &str,
) -> Result<Box<TicketEntry>> {
    let row = entry(connection, project, ticket_id, entry_id)?
        .ok_or_else(|| not_found("ticket entry"))?;
    decode_entry(connection, project, row).map(Box::new)
}

fn current_plan(
    connection: &mut DbConnection,
    project: &str,
    ticket_id: &str,
) -> Result<Option<Box<TicketEntry>>> {
    let row = ticket_entries(project, ticket_id)
        .filter(entries::kind.eq(TicketEntryKind::Plan.as_str()))
        .order(entries::ordinal.desc())
        .select(EntryRow::as_select())
        .first(connection)
        .optional()?;
    row.map(|row| decode_entry(connection, project, row).map(Box::new))
        .transpose()
}

fn ticket_entries<'a>(project: &'a str, ticket_id: &'a str) -> entries::BoxedQuery<'a, DbBackend> {
    entries::table
        .filter(entries::project_id.eq(project))
        .filter(entries::ticket_id.eq(ticket_id))
        .into_boxed()
}

struct Search<'a> {
    text: Option<&'a str>,
    feature: Option<&'a TicketFeature>,
    target: Option<&'a TicketLinkTarget>,
    after: Option<&'a str>,
    limit: Option<u32>,
}

fn search(
    connection: &mut DbConnection,
    project: &str,
    scope: Search<'_>,
) -> Result<TicketResponse> {
    let pattern = scope.text.map(search_pattern);
    let mut rows = search_population(project, &scope, pattern.as_deref());
    if let Some((at, id)) = scope.after.map(time_cursor).transpose()? {
        rows = rows.filter(
            records::created_at
                .lt(at.clone())
                .or(records::created_at.eq(at).and(records::id.lt(id))),
        );
    }
    let limit = page_limit(scope.limit);
    let rows = rows
        .order((records::created_at.desc(), records::id.desc()))
        .limit(limit + 1)
        .select(TicketRow::as_select())
        .load(connection)?;
    let (items, next_cursor) = budget::page(
        rows,
        limit,
        budget::PAGE_BYTES - budget::ENVELOPE_BYTES,
        |row| format!("{}/{}", row.created_at, row.id),
        |row| search_hit(connection, project, row, pattern.as_deref()),
    )?;
    Ok(TicketResponse::Search { items, next_cursor })
}

fn search_population<'a>(
    project: &'a str,
    scope: &Search<'a>,
    pattern: Option<&'a str>,
) -> records::BoxedQuery<'a, DbBackend> {
    let mut rows = records::table
        .filter(records::project_id.eq(project))
        .into_boxed();
    if let Some(pattern) = pattern {
        rows = filter_text(rows, pattern);
    }
    if let Some(feature) = scope.feature {
        rows = filter_feature(rows, feature);
    }
    if let Some(target) = scope.target {
        rows = filter_target(rows, target);
    }
    rows
}

fn filter_text<'a>(
    rows: records::BoxedQuery<'a, DbBackend>,
    pattern: &'a str,
) -> records::BoxedQuery<'a, DbBackend> {
    let matching_entry = entries::table
        .filter(entries::project_id.eq(records::project_id))
        .filter(entries::ticket_id.eq(records::id))
        .filter(entries::search_text.like(pattern).escape(LIKE_ESCAPE));
    rows.filter(
        records::search_text
            .like(pattern)
            .escape(LIKE_ESCAPE)
            .or(exists(matching_entry)),
    )
}

fn filter_feature<'a>(
    rows: records::BoxedQuery<'a, DbBackend>,
    feature: &'a TicketFeature,
) -> records::BoxedQuery<'a, DbBackend> {
    let matching_feature = features::table
        .filter(features::project_id.eq(records::project_id))
        .filter(features::ticket_id.eq(records::id))
        .filter(features::repository.eq(&feature.repository))
        .filter(features::key.eq(&feature.key));
    rows.filter(exists(matching_feature))
}

fn filter_target<'a>(
    rows: records::BoxedQuery<'a, DbBackend>,
    target: &TicketLinkTarget,
) -> records::BoxedQuery<'a, DbBackend> {
    let matching_target = links::table
        .filter(links::project_id.eq(records::project_id))
        .filter(links::ticket_id.eq(records::id))
        .filter(links::target_key.eq(target.key()));
    rows.filter(exists(matching_target))
}

fn search_hit(
    connection: &mut DbConnection,
    project: &str,
    row: TicketRow,
    pattern: Option<&str>,
) -> Result<TicketSearchHit> {
    let features = load_features(connection, project, &row.id)?;
    let matching_entry = pattern
        .map(|pattern| {
            let found = entries::table
                .filter(entries::project_id.eq(project))
                .filter(entries::ticket_id.eq(&row.id))
                .filter(entries::search_text.like(pattern).escape(LIKE_ESCAPE))
                .order(entries::ordinal.desc())
                .select(EntryRow::as_select())
                .first(connection)
                .optional()?;
            found
                .map(|entry| decode_entry(connection, project, entry))
                .transpose()
        })
        .transpose()?
        .flatten();
    Ok(TicketSearchHit {
        ticket: row.decode()?,
        features,
        matching_entry,
    })
}

fn backlinks(
    connection: &mut DbConnection,
    project: &str,
    target: &TicketLinkTarget,
    after: Option<&str>,
    limit: Option<u32>,
) -> Result<TicketResponse> {
    let mut rows = links::table
        .filter(links::project_id.eq(project))
        .filter(links::target_key.eq(target.key()))
        .into_boxed();
    if let Some((at, id)) = after.map(time_cursor).transpose()? {
        rows = rows.filter(
            links::created_at
                .lt(at.clone())
                .or(links::created_at.eq(at).and(links::id.lt(id))),
        );
    }
    let limit = page_limit(limit);
    let rows = rows
        .order((links::created_at.desc(), links::id.desc()))
        .limit(limit + 1)
        .select(LinkRow::as_select())
        .load(connection)?;
    let (items, next_cursor) = budget::page(
        rows,
        limit,
        budget::PAGE_BYTES - budget::ENVELOPE_BYTES,
        |row| format!("{}/{}", row.created_at, row.id),
        LinkRow::decode,
    )?;
    Ok(TicketResponse::Backlinks { items, next_cursor })
}

fn load_features(
    connection: &mut DbConnection,
    project: &str,
    ticket_id: &str,
) -> Result<Vec<TicketFeature>> {
    Ok(features::table
        .filter(features::project_id.eq(project))
        .filter(features::ticket_id.eq(ticket_id))
        .order((features::repository.asc(), features::key.asc()))
        .select(FeatureRow::as_select())
        .load(connection)?
        .into_iter()
        .map(FeatureRow::decode)
        .collect())
}

struct LinkCollection {
    items: Vec<TicketLink>,
    more: bool,
}

fn load_links(
    connection: &mut DbConnection,
    project: &str,
    ticket_id: &str,
    entry_id: Option<&str>,
) -> Result<LinkCollection> {
    let manual = source_links(project, ticket_id, entry_id)
        .filter(links::audit_generated.eq(false))
        .order((links::created_at.asc(), links::id.asc()))
        .select(LinkRow::as_select())
        .limit(MAX_LINKS as i64)
        .load(connection)?;
    let mut audit = source_links(project, ticket_id, entry_id)
        .filter(links::audit_generated.eq(true))
        .order((links::created_at.desc(), links::id.desc()))
        .select(LinkRow::as_select())
        .limit(MAX_LINKS as i64 + 1)
        .load(connection)?;
    let has_more_audit = audit.len() > MAX_LINKS;
    audit.truncate(MAX_LINKS);
    let items = manual
        .into_iter()
        .chain(audit)
        .map(LinkRow::decode)
        .collect::<Result<_>>()?;
    let (items, limited) = budget::bound_links(items)?;
    Ok(LinkCollection {
        items,
        more: has_more_audit || limited,
    })
}

fn page_limit(requested: Option<u32>) -> i64 {
    requested
        .map(i64::from)
        .unwrap_or(PAGE_SIZE)
        .clamp(1, PAGE_SIZE)
}

fn entry_cursor(value: &str) -> Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid("invalid ticket entry cursor").into())
}

fn time_cursor(value: &str) -> Result<(String, String)> {
    let (at, id) = value
        .split_once('/')
        .ok_or_else(|| invalid("invalid ticket cursor"))?;
    if id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid("invalid ticket cursor").into());
    }
    let time = at.parse().map_err(|_| invalid("invalid ticket cursor"))?;
    Ok((timestamp(time), id.to_owned()))
}

fn search_pattern(value: &str) -> String {
    format!("%{}%", escape_like(&value.to_lowercase()))
}
