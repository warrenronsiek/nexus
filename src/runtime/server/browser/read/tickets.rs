// @feature observability-ui
// @feature tickets
// @spec docs/features/observability-ui.md
// @spec docs/features/tickets.md
use crate::tickets::{TicketAction, TicketFeature, TicketLinkTarget};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub(super) enum TicketRead {
    #[serde(rename = "ticket_search")]
    Search {
        #[serde(default)]
        filter: TicketSearch,
    },
    #[serde(rename = "ticket_get")]
    Get {
        ticket_id: String,
        entry_id: Option<String>,
        after: Option<String>,
        limit: Option<u32>,
    },
    #[serde(rename = "ticket_backlinks")]
    Backlinks {
        target: TicketLinkTarget,
        after: Option<String>,
        limit: Option<u32>,
    },
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TicketSearch {
    query: Option<String>,
    feature: Option<TicketFeature>,
    target: Option<TicketLinkTarget>,
    after: Option<String>,
    limit: Option<u32>,
}

impl TicketRead {
    pub(super) fn into_action(self) -> TicketAction {
        match self {
            Self::Search { filter } => TicketAction::Search {
                query: filter.query,
                feature: filter.feature,
                target: filter.target,
                after: filter.after,
                limit: filter.limit,
            },
            Self::Get {
                ticket_id,
                entry_id,
                after,
                limit,
            } => TicketAction::Get {
                ticket_id,
                entry_id,
                after,
                limit,
            },
            Self::Backlinks {
                target,
                after,
                limit,
            } => TicketAction::Backlinks {
                target,
                after,
                limit,
            },
        }
    }
}
