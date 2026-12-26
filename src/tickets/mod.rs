// @feature tickets
// @spec docs/features/tickets.md
// @entrypoint TicketAction

mod validation;
pub(crate) use validation::{MAX_FEATURES, MAX_LINKS};

use crate::{
    agent_traces::TraceReference,
    delivery::DeliverySubject,
    work_history::{WorkActor, WorkSubject},
};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum TicketAction {
    Create {
        key: String,
        title: String,
        summary: String,
        assignment: Option<String>,
        #[serde(default)]
        features: Vec<TicketFeature>,
        #[serde(default)]
        links: Vec<TicketLinkTarget>,
    },
    SetPlan {
        ticket_id: String,
        key: String,
        body: String,
    },
    Comment {
        ticket_id: String,
        key: String,
        body: String,
        kind: Option<TicketEntryKind>,
        #[serde(default)]
        links: Vec<TicketLinkTarget>,
    },
    Tag {
        ticket_id: String,
        feature: TicketFeature,
    },
    Link {
        ticket_id: String,
        entry_id: Option<String>,
        target: TicketLinkTarget,
    },
    Get {
        ticket_id: String,
        entry_id: Option<String>,
        after: Option<String>,
        limit: Option<u32>,
    },
    Search {
        query: Option<String>,
        feature: Option<TicketFeature>,
        target: Option<TicketLinkTarget>,
        after: Option<String>,
        limit: Option<u32>,
    },
    Backlinks {
        target: TicketLinkTarget,
        after: Option<String>,
        limit: Option<u32>,
    },
}

impl TicketAction {
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Self::Get { .. } | Self::Search { .. } | Self::Backlinks { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TicketFeature {
    pub repository: String,
    pub key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TicketEntryKind {
    Plan,
    Comment,
    Addendum,
    Resolution,
}

impl TicketEntryKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Comment => "comment",
            Self::Addendum => "addendum",
            Self::Resolution => "resolution",
        }
    }

    pub(crate) fn from_stored(value: &str) -> anyhow::Result<Self> {
        match value {
            "plan" => Ok(Self::Plan),
            "comment" => Ok(Self::Comment),
            "addendum" => Ok(Self::Addendum),
            "resolution" => Ok(Self::Resolution),
            _ => anyhow::bail!("unknown stored ticket entry kind"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TicketLinkTarget {
    SosReport {
        id: String,
    },
    SosIssue {
        id: String,
    },
    CodeConcern {
        id: String,
    },
    Papercut {
        id: String,
    },
    Work {
        subject: WorkSubject,
    },
    Delivery {
        subject: DeliverySubject,
    },
    AuditRun {
        id: String,
    },
    ExecutionRun {
        #[schemars(with = "String")]
        id: uuid::Uuid,
    },
    Eval {
        id: String,
    },
    Trace {
        reference: TraceReference,
    },
    ExternalIssue {
        provider: String,
        repository: String,
        id: String,
        url: Option<String>,
    },
    ExternalPullRequest {
        provider: String,
        repository: String,
        id: String,
        url: Option<String>,
    },
    Ticket {
        id: String,
    },
}

impl TicketLinkTarget {
    pub(crate) fn key(&self) -> String {
        use crate::identity::stable_id;
        match self {
            Self::SosReport { id } => stable_id(&["sos_report", id]),
            Self::SosIssue { id } => stable_id(&["sos_issue", id]),
            Self::CodeConcern { id } => stable_id(&["code_concern", id]),
            Self::Papercut { id } => stable_id(&["papercut", id]),
            Self::Work { subject } => stable_id(&["work", subject.scope(), subject.id()]),
            Self::Delivery { subject } => {
                stable_id(&["delivery", subject.kind.as_str(), &subject.id])
            }
            Self::AuditRun { id } => stable_id(&["audit_run", id]),
            Self::ExecutionRun { id } => stable_id(&["execution_run", &id.to_string()]),
            Self::Eval { id } => stable_id(&["eval", id]),
            Self::Trace { reference } => stable_id(&[
                "trace",
                &reference.application_id,
                &reference.environment,
                &reference.trace_id,
                reference.event_id.as_deref().unwrap_or(""),
            ]),
            Self::ExternalIssue {
                provider,
                repository,
                id,
                ..
            } => stable_id(&["external_issue", provider, repository, id]),
            Self::ExternalPullRequest {
                provider,
                repository,
                id,
                ..
            } => stable_id(&["external_pull_request", provider, repository, id]),
            Self::Ticket { id } => stable_id(&["ticket", id]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Ticket {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub assignment: Option<String>,
    pub actor: WorkActor,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TicketEntry {
    pub id: String,
    pub ticket_id: String,
    pub kind: TicketEntryKind,
    pub body: String,
    pub actor: WorkActor,
    pub created_at: DateTime<Utc>,
    pub links: Vec<TicketLink>,
    #[serde(default)]
    pub more_links: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TicketLink {
    pub ticket_id: String,
    pub entry_id: Option<String>,
    pub target: TicketLinkTarget,
    pub actor: WorkActor,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TicketSearchHit {
    pub ticket: Ticket,
    pub features: Vec<TicketFeature>,
    pub matching_entry: Option<TicketEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TicketResponse {
    Created {
        ticket: Ticket,
    },
    EntryAdded {
        entry: TicketEntry,
    },
    Tagged {
        ticket_id: String,
        feature: TicketFeature,
    },
    Linked {
        link: TicketLink,
    },
    Detail {
        ticket: Ticket,
        features: Vec<TicketFeature>,
        links: Vec<TicketLink>,
        #[serde(default)]
        more_links: bool,
        entries: Vec<TicketEntry>,
        plan: Option<Box<TicketEntry>>,
        selected_entry: Option<Box<TicketEntry>>,
        next_cursor: Option<String>,
    },
    Search {
        items: Vec<TicketSearchHit>,
        next_cursor: Option<String>,
    },
    Backlinks {
        items: Vec<TicketLink>,
        next_cursor: Option<String>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum TicketRejection {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
}
