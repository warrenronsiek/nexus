// @feature tickets
// @spec docs/features/tickets.md
use crate::tickets::{TicketAction, TicketResponse};
use serde::Serialize;

pub type TicketCommand = super::ContextCommand<TicketAction>;

#[derive(Debug, Serialize)]
pub struct TicketEnvelope {
    pub ok: bool,
    pub project_id: String,
    #[serde(flatten)]
    pub response: TicketResponse,
}

#[derive(Debug, Serialize)]
pub struct TicketErrorEnvelope {
    pub ok: bool,
    pub error_code: &'static str,
    pub error: String,
}
