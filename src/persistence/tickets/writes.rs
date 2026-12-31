// @feature hooks
// @spec docs/features/hooks.md
// @feature tickets
// @feature persistence
// @spec docs/features/tickets.md
// @spec docs/features/persistence.md

use super::{
    entries, features, invalid, links, not_found, queries, records, targets, timestamp, EntryRow,
    FeatureRow, LinkRow, TicketRow,
};
use crate::{
    hooks::{DomainEvent, DomainFact},
    identity::stable_id,
    persistence::{backend::DbConnection, hooks::publish},
    tickets::*,
    work_history::WorkActor,
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use diesel::{dsl::max, prelude::*};
use serde::Serialize;

struct RequestDraft<'a> {
    key: &'a str,
    title: &'a str,
    summary: &'a str,
    assignment: Option<&'a str>,
    features: &'a [TicketFeature],
    links: &'a [TicketLinkTarget],
}

struct EntryDraft<'a> {
    ticket_id: &'a str,
    key: &'a str,
    kind: TicketEntryKind,
    body: &'a str,
    links: &'a [TicketLinkTarget],
}

struct LinkDraft<'a> {
    ticket_id: &'a str,
    entry_id: Option<&'a str>,
    target: &'a TicketLinkTarget,
    origin: LinkOrigin,
}

#[derive(Clone, Copy)]
pub(super) enum LinkOrigin {
    Manual,
    Audit,
}

pub(super) struct Writer<'a> {
    connection: &'a mut DbConnection,
    project: &'a str,
    actor: &'a WorkActor,
    time: DateTime<Utc>,
}

impl<'a> Writer<'a> {
    pub(super) fn new(
        connection: &'a mut DbConnection,
        project: &'a str,
        actor: &'a WorkActor,
        time: DateTime<Utc>,
    ) -> Self {
        Self {
            connection,
            project,
            actor,
            time,
        }
    }

    pub(super) fn write(&mut self, action: &TicketAction) -> Result<TicketResponse> {
        match action {
            TicketAction::Create {
                key,
                title,
                summary,
                assignment,
                features,
                links,
            } => self
                .create(RequestDraft {
                    key,
                    title,
                    summary,
                    assignment: assignment.as_deref(),
                    features,
                    links,
                })
                .map(|ticket| TicketResponse::Created { ticket }),
            TicketAction::SetPlan {
                ticket_id,
                key,
                body,
            } => self
                .add_entry(EntryDraft {
                    ticket_id,
                    key,
                    body,
                    kind: TicketEntryKind::Plan,
                    links: &[],
                })
                .map(|entry| TicketResponse::EntryAdded { entry }),
            TicketAction::Comment {
                ticket_id,
                key,
                body,
                kind,
                links,
            } => self
                .add_entry(EntryDraft {
                    ticket_id,
                    key,
                    body,
                    kind: kind.unwrap_or(TicketEntryKind::Comment),
                    links,
                })
                .map(|entry| TicketResponse::EntryAdded { entry }),
            TicketAction::Tag { ticket_id, feature } => self.tag_ticket(ticket_id, feature),
            TicketAction::Link {
                ticket_id,
                entry_id,
                target,
            } => self
                .link(ticket_id, entry_id.as_deref(), target, LinkOrigin::Manual)
                .map(|link| TicketResponse::Linked { link }),
            _ => unreachable!("ticket reads are dispatched separately"),
        }
    }

    fn tag_ticket(&mut self, ticket_id: &str, feature: &TicketFeature) -> Result<TicketResponse> {
        self.source(ticket_id, None)?;
        self.tag(ticket_id, feature)?;
        Ok(TicketResponse::Tagged {
            ticket_id: ticket_id.into(),
            feature: feature.clone(),
        })
    }

    fn create(&mut self, draft: RequestDraft<'_>) -> Result<Ticket> {
        let id = stable_id(&["ticket", self.project, draft.key]);
        let fingerprint = content_hash(&(
            draft.title,
            draft.summary,
            draft.assignment,
            draft.features,
            draft.links,
        ))?;
        let row = records::table
            .find((self.project, &id))
            .select(TicketRow::as_select())
            .first(self.connection)
            .optional()?;
        match row {
            Some(row) => same_content(&row.content_hash, &fingerprint).and_then(|()| row.decode()),
            None => self.insert_ticket(id, fingerprint, draft),
        }
    }

    fn insert_ticket(
        &mut self,
        id: String,
        content_hash: String,
        draft: RequestDraft<'_>,
    ) -> Result<Ticket> {
        let row = TicketRow {
            project_id: self.project.into(),
            search_text: format!("{id}\n{}\n{}", draft.title, draft.summary).to_lowercase(),
            id,
            title: draft.title.into(),
            summary: draft.summary.into(),
            assignment: draft.assignment.map(str::to_owned),
            actor_json: serde_json::to_string(self.actor)?,
            created_at: timestamp(self.time),
            content_hash,
        };
        diesel::insert_into(records::table)
            .values(&row)
            .execute(self.connection)?;
        self.register_record(DomainFact::new(DomainEvent::TicketOpened, &row.id).state("open"))?;
        for feature in draft.features {
            self.tag(&row.id, feature)?;
        }
        self.attach_links(&row.id, None, draft.links)?;
        row.decode()
    }

    fn add_entry(&mut self, draft: EntryDraft<'_>) -> Result<TicketEntry> {
        let id = stable_id(&["ticket-entry", self.project, draft.ticket_id, draft.key]);
        let fingerprint = content_hash(&(draft.kind, draft.body, draft.links))?;
        let row = queries::entry(self.connection, self.project, draft.ticket_id, &id)?;
        let row = match row {
            Some(row) => same_content(&row.content_hash, &fingerprint).map(|()| row),
            None => self.insert_entry(id, fingerprint, draft),
        }?;
        queries::decode_entry(self.connection, self.project, row)
    }

    fn insert_entry(
        &mut self,
        id: String,
        content_hash: String,
        draft: EntryDraft<'_>,
    ) -> Result<EntryRow> {
        self.source(draft.ticket_id, None)?;
        let row = self.entry_row(id, content_hash, &draft)?;
        diesel::insert_into(entries::table)
            .values(&row)
            .execute(self.connection)?;
        self.register_record(
            DomainFact::new(DomainEvent::TicketEntry, &row.ticket_id)
                .record(&row.id)
                .state(&row.kind),
        )?;
        self.attach_links(draft.ticket_id, Some(&row.id), draft.links)?;
        Ok(row)
    }

    fn entry_row(
        &mut self,
        id: String,
        content_hash: String,
        draft: &EntryDraft<'_>,
    ) -> Result<EntryRow> {
        let ordinal = entries::table
            .filter(entries::project_id.eq(self.project))
            .filter(entries::ticket_id.eq(draft.ticket_id))
            .select(max(entries::ordinal))
            .first::<Option<i64>>(self.connection)?
            .unwrap_or(0)
            .checked_add(1)
            .context("ticket entry sequence exhausted")?;
        Ok(EntryRow {
            id,
            ticket_id: draft.ticket_id.into(),
            ordinal,
            project_id: self.project.into(),
            kind: draft.kind.as_str().into(),
            body: draft.body.into(),
            actor_json: serde_json::to_string(self.actor)?,
            created_at: timestamp(self.time),
            content_hash,
            search_text: draft.body.to_lowercase(),
        })
    }

    fn attach_links(
        &mut self,
        ticket_id: &str,
        entry_id: Option<&str>,
        targets: &[TicketLinkTarget],
    ) -> Result<()> {
        targets.iter().try_for_each(|target| {
            self.link_existing(LinkDraft {
                ticket_id,
                entry_id,
                target,
                origin: LinkOrigin::Manual,
            })
            .map(|_| ())
        })
    }

    fn tag(&mut self, ticket_id: &str, feature: &TicketFeature) -> Result<()> {
        let row = FeatureRow {
            project_id: self.project.into(),
            ticket_id: ticket_id.into(),
            repository: feature.repository.clone(),
            key: feature.key.clone(),
        };
        if features::table
            .find((self.project, ticket_id, &row.repository, &row.key))
            .select(features::ticket_id)
            .first::<String>(self.connection)
            .optional()?
            .is_some()
        {
            return Ok(());
        }
        let count = features::table
            .filter(features::project_id.eq(self.project))
            .filter(features::ticket_id.eq(ticket_id))
            .count()
            .get_result::<i64>(self.connection)?;
        ensure!(
            count < MAX_FEATURES as i64,
            invalid("too many ticket features")
        );
        diesel::insert_into(features::table)
            .values(row)
            .execute(self.connection)?;
        let tag = stable_id(&[
            "ticket-feature",
            self.project,
            ticket_id,
            &feature.repository,
            &feature.key,
        ]);
        publish(
            self.connection,
            self.project,
            DomainFact::new(DomainEvent::TicketTagged, ticket_id)
                .record(&tag)
                .at(self.time),
        )
    }

    pub(super) fn link(
        &mut self,
        ticket_id: &str,
        entry_id: Option<&str>,
        target: &TicketLinkTarget,
        origin: LinkOrigin,
    ) -> Result<TicketLink> {
        self.source(ticket_id, entry_id)?;
        self.link_existing(LinkDraft {
            ticket_id,
            entry_id,
            target,
            origin,
        })
    }

    fn link_existing(&mut self, draft: LinkDraft<'_>) -> Result<TicketLink> {
        let target_key = draft.target.key();
        let id = stable_id(&[
            "ticket-link",
            self.project,
            draft.ticket_id,
            draft.entry_id.unwrap_or(""),
            &target_key,
        ]);
        let previous = links::table
            .find((self.project, &id))
            .select(LinkRow::as_select())
            .first(self.connection)
            .optional()?;
        match previous {
            Some(row) => row.decode(),
            None => self.insert_link(id, target_key, draft),
        }
    }

    fn insert_link(
        &mut self,
        id: String,
        target_key: String,
        draft: LinkDraft<'_>,
    ) -> Result<TicketLink> {
        self.validate_link(&draft)?;
        let row = LinkRow {
            id,
            project_id: self.project.into(),
            ticket_id: draft.ticket_id.into(),
            entry_id: draft.entry_id.map(str::to_owned),
            target_key,
            target_json: serde_json::to_string(draft.target)?,
            audit_generated: matches!(draft.origin, LinkOrigin::Audit),
            actor_json: serde_json::to_string(self.actor)?,
            created_at: timestamp(self.time),
        };
        diesel::insert_into(links::table)
            .values(&row)
            .execute(self.connection)?;
        self.register_record(
            DomainFact::new(DomainEvent::TicketLinked, &row.ticket_id).record(&row.id),
        )?;
        row.decode()
    }

    fn validate_link(&mut self, draft: &LinkDraft<'_>) -> Result<()> {
        targets::require(self.connection, self.project, draft.target)?;
        if matches!(draft.origin, LinkOrigin::Manual) {
            self.check_manual_capacity(draft.ticket_id, draft.entry_id)?;
        }
        Ok(())
    }

    fn check_manual_capacity(&mut self, ticket_id: &str, entry_id: Option<&str>) -> Result<()> {
        let count = queries::source_links(self.project, ticket_id, entry_id)
            .filter(links::audit_generated.eq(false))
            .count()
            .get_result::<i64>(self.connection)?;
        ensure!(
            count < MAX_LINKS as i64,
            invalid("too many links for a ticket or entry")
        );
        Ok(())
    }

    fn register_record(&mut self, fact: DomainFact) -> Result<()> {
        publish(self.connection, self.project, fact.at(self.time))?;
        super::super::dashboard::touch_project(self.connection, self.project, None, self.time)
    }

    fn source(&mut self, ticket_id: &str, entry_id: Option<&str>) -> Result<()> {
        match entry_id {
            Some(id) => {
                ensure!(
                    queries::entry(self.connection, self.project, ticket_id, id)?.is_some(),
                    not_found("ticket entry")
                );
            }
            None => {
                ensure!(
                    records::table
                        .find((self.project, ticket_id))
                        .select(records::id)
                        .first::<String>(self.connection)
                        .optional()?
                        .is_some(),
                    not_found("ticket")
                );
            }
        }
        Ok(())
    }
}

fn content_hash(value: &impl Serialize) -> Result<String> {
    Ok(blake3::hash(&serde_json::to_vec(value)?)
        .to_hex()
        .to_string())
}

fn same_content(stored: &str, supplied: &str) -> Result<()> {
    ensure!(
        stored == supplied,
        TicketRejection::Conflict("ticket key already has different content".into())
    );
    Ok(())
}
