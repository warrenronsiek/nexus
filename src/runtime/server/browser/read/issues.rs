// @feature observability-ui
// @spec docs/features/observability-ui.md
use super::context;
use crate::coordination::api::{PapercutCommand, PapercutListCursor, ServiceRequest, SosCommand};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IssueRead {
    Papercuts { after: Option<PapercutListCursor> },
    PapercutGet { papercut_id: String },
    SosList {},
    SosGet { issue_id: String },
}

impl IssueRead {
    pub(super) fn into_request(self, project_id: Option<String>) -> ServiceRequest {
        match self {
            Self::Papercuts { after } => ServiceRequest::Papercuts(PapercutCommand::List {
                context: context(),
                project_id,
                after,
            }),
            Self::PapercutGet { papercut_id } => ServiceRequest::Papercuts(PapercutCommand::Get {
                context: context(),
                project_id,
                papercut_id,
            }),
            Self::SosList {} => ServiceRequest::Sos(SosCommand::List { context: context() }),
            Self::SosGet { issue_id } => ServiceRequest::Sos(SosCommand::Get {
                context: context(),
                issue_id,
            }),
        }
    }
}
