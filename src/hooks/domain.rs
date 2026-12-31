// @feature hooks
// @spec docs/features/hooks.md
// @boundary internal-events: expose only bounded identities, machine labels, times and counts.
use super::{Condition, CountField, Firing, SubjectField};
use crate::automation_input::valid_name;
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// A single vocabulary drives parsing, policy binding, persistence and discovery.
macro_rules! events {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub(crate) enum DomainEvent {
            $(#[serde(rename = $name)] $variant,)+
        }

        impl DomainEvent {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$variant,)+];

            pub(crate) fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)+ }
            }
        }
    };
}

events! {
    PapercutUpvoteCountChanged => "papercut.upvote_count_changed",
    PapercutReported => "papercut.reported",
    PapercutChanged => "papercut.changed",
    SosReported => "sos.reported",
    SosIssueChanged => "sos.issue_changed",
    SosReportCount => "sos.issue_report_count_changed",
    SosTriageFailed => "sos.triage_failed",
    TicketOpened => "ticket.opened",
    TicketEntry => "ticket.entry_added",
    TicketTagged => "ticket.tagged",
    TicketLinked => "ticket.linked",
    WorkObserved => "work.observed",
    WorkStarted => "work.activity_started",
    WorkFinished => "work.finished",
    SessionSeen => "session.seen",
    SessionStopped => "session.stopped",
    PromptReceived => "session.prompt_received",
    ToolInspected => "tool.inspected",
    ToolCompleted => "tool.completed",
    ClaimCreated => "claim.created",
    ClaimsReleased => "claim.released",
    GitReconciled => "git.reconciled",
    ConflictChanged => "conflict.changed",
    AdvisoryIgnored => "advisory.ignored",
    AuditRecorded => "audit.recorded",
    ConcernObserved => "code_concern.observed",
    CodeMapPublished => "code_map.published",
    DeliveryObserved => "delivery.observed",
    DeliveryWatch => "delivery.watch_poll",
    EvalRecorded => "eval.recorded",
    EvalBlob => "eval.blob_changed",
    MemoryAdded => "memory.added",
    MemoryCompaction => "memory.compaction",
    TraceEvent => "trace.event",
    UsageObserved => "usage.observed",
    AnalyticsCall => "analytics.call",
    AnalyticsAction => "analytics.action",
    AnalyticsTaxonomy => "analytics.taxonomy_changed",
    AnalyticsInventory => "analytics.inventory",
    AnalyticsSkill => "analytics.skill_document_changed",
    ExecutionChanged => "execution.changed",
}

impl DomainEvent {
    pub(crate) fn storage_kind(self) -> &'static str {
        match self {
            Self::PapercutUpvoteCountChanged => super::PAPERCUT_TRANSITION_KIND,
            other => other.name(),
        }
    }

    pub(super) fn count_field(self) -> CountField {
        match self {
            Self::PapercutUpvoteCountChanged => CountField::UpvoteCount,
            Self::SosReportCount => CountField::ReportCount,
            _ => CountField::Count,
        }
    }

    pub(super) fn subject_field(self) -> SubjectField {
        match self {
            Self::PapercutUpvoteCountChanged => SubjectField::PapercutId,
            _ => SubjectField::SubjectId,
        }
    }

    pub(super) fn validate(self, condition: &Condition, firing: &Firing) -> Result<()> {
        let legacy = self == Self::PapercutUpvoteCountChanged;
        let subject = match firing {
            Firing::OncePerSubject { subject, .. } => Some(*subject),
            Firing::PerEvent { .. } => None,
        };
        ensure!(
            subject.map_or(!legacy, |field| field == self.subject_field()),
            "invalid subject field or firing policy for {}",
            self.name()
        );
        if let Condition::ThresholdCrossing {
            field,
            value,
            operator,
            state,
        } = condition
        {
            ensure!(
                !legacy || state.is_none(),
                "papercut upvote events have no state filter"
            );
            ensure!(
                *field == self.count_field(),
                "invalid count field for {}",
                self.name()
            );
            ensure!(
                operator.crossing_at(*value).is_some(),
                "invalid internal threshold"
            );
        } else {
            ensure!(!legacy, "papercut upvote events require threshold_crossing");
        }
        Ok(())
    }
}

pub(crate) struct DomainFact {
    pub(crate) event: DomainEvent,
    pub(crate) subject_id: String,
    pub(crate) record_id: String,
    pub(crate) state: String,
    pub(crate) occurred_at: DateTime<Utc>,
    pub(crate) counts: Option<(u64, u64)>,
}

impl DomainFact {
    pub(crate) fn new(event: DomainEvent, subject_id: &str) -> Self {
        Self {
            event,
            subject_id: subject_id.into(),
            record_id: subject_id.into(),
            state: "recorded".into(),
            occurred_at: Utc::now(),
            counts: None,
        }
    }

    pub(crate) fn record(mut self, id: &str) -> Self {
        self.record_id = id.into();
        self
    }

    pub(crate) fn state(mut self, state: &str) -> Self {
        self.state = state.into();
        self
    }

    pub(crate) fn at(mut self, time: DateTime<Utc>) -> Self {
        self.occurred_at = time;
        self
    }

    pub(crate) fn count(mut self, previous: u64, current: u64) -> Self {
        self.counts = Some((previous, current));
        self
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DomainTransition {
    pub(crate) project_id: String,
    pub(crate) transition_id: String,
    pub(crate) subject_id: String,
    pub(crate) record_id: String,
    pub(crate) state: String,
    pub(crate) occurred_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) previous_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) report_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) elapsed_seconds: Option<u64>,
}

fn bounded_id(id: String) -> String {
    if id.is_empty() || id.len() > 1024 || id.contains('\0') {
        format!("opaque:{}", blake3::hash(id.as_bytes()).to_hex())
    } else {
        id
    }
}

impl DomainTransition {
    pub(crate) fn new(project: &str, fact: DomainFact) -> Self {
        Self {
            project_id: project.into(),
            transition_id: uuid::Uuid::new_v4().to_string(),
            subject_id: bounded_id(fact.subject_id),
            record_id: bounded_id(fact.record_id),
            state: if valid_name(&fact.state) {
                fact.state
            } else {
                "unknown".into()
            },
            occurred_at: fact.occurred_at,
            previous_count: fact.counts.map(|(previous, _)| previous),
            report_count: fact.counts.map(|(_, current)| current),
            count: None,
            elapsed_seconds: None,
        }
    }

    pub(crate) fn validate(&self, event: DomainEvent) -> Result<()> {
        ensure!(
            super::identity(&self.transition_id)
                && crate::config::canonical_project_id(&self.project_id)
                    == Ok(self.project_id.as_str())
                && valid_name(&self.state)
                && [&self.subject_id, &self.record_id]
                    .iter()
                    .all(|id| { !id.is_empty() && id.len() <= 1024 && !id.contains('\0') }),
            "invalid domain transition"
        );
        let current = if event == DomainEvent::SosReportCount {
            ensure!(
                self.count.is_none() && self.report_count.is_some(),
                "expected issue report count"
            );
            self.report_count
        } else {
            ensure!(self.report_count.is_none(), "unexpected issue report count");
            self.count
        };
        ensure!(
            matches!((self.previous_count, current), (None, None))
                || matches!((self.previous_count, current), (Some(a),Some(b)) if b >= a),
            "invalid count transition"
        );
        Ok(())
    }
}
