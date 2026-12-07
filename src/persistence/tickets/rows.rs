// @feature tickets
// @feature persistence
// @spec docs/features/tickets.md
// @spec docs/features/persistence.md

use super::{entries, features, links, records};
use crate::tickets::{Ticket, TicketEntry, TicketEntryKind, TicketFeature, TicketLink};
use anyhow::Result;
use diesel::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = records)]
pub(in crate::persistence) struct TicketRow {
    pub(super) project_id: String,
    pub(super) id: String,
    pub(super) title: String,
    pub(super) summary: String,
    pub(super) assignment: Option<String>,
    pub(super) actor_json: String,
    pub(super) created_at: String,
    pub(super) content_hash: String,
    pub(super) search_text: String,
}

impl TicketRow {
    pub(super) fn decode(self) -> Result<Ticket> {
        Ok(Ticket {
            id: self.id,
            title: self.title,
            summary: self.summary,
            assignment: self.assignment,
            actor: serde_json::from_str(&self.actor_json)?,
            created_at: self.created_at.parse()?,
        })
    }
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = entries)]
pub(in crate::persistence) struct EntryRow {
    pub(super) project_id: String,
    pub(super) ticket_id: String,
    pub(super) id: String,
    pub(super) ordinal: i64,
    pub(super) kind: String,
    pub(super) body: String,
    pub(super) actor_json: String,
    pub(super) created_at: String,
    pub(super) content_hash: String,
    pub(super) search_text: String,
}

impl EntryRow {
    pub(super) fn decode(self, links: Vec<TicketLink>, more_links: bool) -> Result<TicketEntry> {
        Ok(TicketEntry {
            id: self.id,
            ticket_id: self.ticket_id,
            kind: TicketEntryKind::from_stored(&self.kind)?,
            body: self.body,
            actor: serde_json::from_str(&self.actor_json)?,
            created_at: self.created_at.parse()?,
            links,
            more_links,
        })
    }
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = features)]
pub(in crate::persistence) struct FeatureRow {
    pub(super) project_id: String,
    pub(super) ticket_id: String,
    pub(super) repository: String,
    pub(super) key: String,
}

impl FeatureRow {
    pub(super) fn decode(self) -> TicketFeature {
        TicketFeature {
            repository: self.repository,
            key: self.key,
        }
    }
}

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = links)]
pub(in crate::persistence) struct LinkRow {
    pub(super) project_id: String,
    pub(super) id: String,
    pub(super) ticket_id: String,
    pub(super) entry_id: Option<String>,
    pub(super) target_key: String,
    pub(super) target_json: String,
    pub(super) audit_generated: bool,
    pub(super) actor_json: String,
    pub(super) created_at: String,
}

impl LinkRow {
    pub(super) fn decode(self) -> Result<TicketLink> {
        Ok(TicketLink {
            ticket_id: self.ticket_id,
            entry_id: self.entry_id,
            target: serde_json::from_str(&self.target_json)?,
            actor: serde_json::from_str(&self.actor_json)?,
            created_at: self.created_at.parse()?,
        })
    }
}
