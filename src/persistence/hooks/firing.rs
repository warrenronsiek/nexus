// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::replay_internal_firing
// @boundary committed-hook-firing: decode a retained, project-bound domain transition.
use super::{
    canonical_subject, events, execution, firings, subscriptions, transaction, DbConnection, Store,
    SubscriptionRow, TransactionMode,
};
use crate::execution::ExecutionReplay;
use crate::hooks::{
    DomainFiringReport, DomainTransition, HookReplayTarget, InternalHookRegistration,
    PapercutFiringReport, PapercutTransition, PAPERCUT_TRANSITION_KIND,
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

impl Store {
    pub fn replay_papercut_firing(
        &mut self,
        target: &HookReplayTarget,
        hook: &InternalHookRegistration,
        now: DateTime<Utc>,
    ) -> Result<ExecutionReplay> {
        self.replay_internal_firing(target, hook, now)
    }

    pub fn replay_internal_firing(
        &mut self,
        target: &HookReplayTarget,
        hook: &InternalHookRegistration,
        now: DateTime<Utc>,
    ) -> Result<ExecutionReplay> {
        ensure!(
            hook.project_id == target.project_id,
            "the current hook routes to a different project"
        );
        transaction(
            &mut self.connection,
            TransactionMode::Immediate,
            |connection| replay(connection, target, hook, now),
        )
    }

    pub(in crate::persistence) fn attach_firing(
        &mut self,
        project: &str,
        run: Uuid,
        report: &mut crate::execution::ExecutionRunReport,
    ) -> Result<()> {
        if let Some(firing) = find_firing(&mut self.connection, project, run)? {
            if firing.evaluation.is_some() {
                report.domain_firing = Some(firing.domain_report(&mut self.connection, project)?);
            } else {
                report.papercut_firing = Some(firing.report(&mut self.connection, project)?);
            }
        }
        Ok(())
    }
}

impl Firing {
    fn domain_report(
        self,
        connection: &mut DbConnection,
        project: &str,
    ) -> Result<DomainFiringReport> {
        let evaluation = self
            .evaluation
            .context("missing internal firing evidence")?;
        let definition: String = super::revisions::table
            .find((project, &self.hook_id, &self.revision))
            .select(super::revisions::definition)
            .first(connection)?;
        let hook: InternalHookRegistration = serde_json::from_str(&definition)?;
        Ok(DomainFiringReport {
            condition: hook.condition(),
            revision: self.revision,
            transition: serde_json::from_str(&evaluation)?,
        })
    }
}

fn replay(
    connection: &mut DbConnection,
    target: &HookReplayTarget,
    hook: &InternalHookRegistration,
    now: DateTime<Utc>,
) -> Result<ExecutionReplay> {
    require_active_revision(connection, hook)?;
    let firing = find_firing(connection, &target.project_id, target.original_run)?
        .context("the selected run has no original internal firing in this project")?;
    ensure!(
        firing.hook_id == hook.hook_id,
        "replay requires the original internal hook"
    );
    let submission = firing.replay_submission(connection, hook)?;
    execution::replay_execution_in(
        connection,
        target.original_run,
        target.operation_id,
        submission,
        now,
    )
}

fn require_active_revision(
    connection: &mut DbConnection,
    hook: &InternalHookRegistration,
) -> Result<()> {
    let active = subscriptions::table
        .find((&hook.project_id, &hook.hook_id))
        .select(SubscriptionRow::as_select())
        .first(connection)
        .optional()?;
    ensure!(
        hook.enabled && active.is_some_and(|row| row.enabled && row.revision == hook.revision),
        "apply the currently enabled internal hook revision before replaying"
    );
    Ok(())
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = firings)]
struct Firing {
    hook_id: String,
    subject_id: String,
    revision: String,
    threshold: i64,
    event_id: i64,
    evaluation: Option<String>,
}

fn find_firing(
    connection: &mut DbConnection,
    project: &str,
    run: Uuid,
) -> QueryResult<Option<Firing>> {
    firings::table
        .filter(firings::project_id.eq(project))
        .filter(firings::run_id.eq(run.to_string()))
        .select(Firing::as_select())
        .first(connection)
        .optional()
}

fn replay_domain(
    evaluation: &str,
    hook: &InternalHookRegistration,
    fingerprint: String,
) -> Result<crate::execution::QueueSubmission> {
    let event: DomainTransition = serde_json::from_str(evaluation)?;
    event.validate(hook.event)?;
    ensure!(
        event.project_id == hook.project_id && hook.condition().matches(&event)?,
        "the committed transition does not match the current condition"
    );
    hook.submission(&event, &event.transition_id, fingerprint)
}

impl Firing {
    fn replay_submission(
        &self,
        connection: &mut DbConnection,
        hook: &InternalHookRegistration,
    ) -> Result<crate::execution::QueueSubmission> {
        let payload = self.payload(connection, &hook.project_id, hook.event.storage_kind())?;
        if let Some(evaluation) = &self.evaluation {
            return replay_domain(evaluation, hook, payload.fingerprint());
        }
        let mut transition = payload.transition(&hook.project_id)?;
        ensure!(
            transition.crosses(hook.threshold as u64),
            "the committed transition does not match the current condition"
        );
        transition.papercut_id = canonical_subject(connection, &transition)?;
        hook.submission(
            &transition,
            &transition.transition_id,
            payload.fingerprint(),
        )
    }

    fn report(self, connection: &mut DbConnection, project: &str) -> Result<PapercutFiringReport> {
        let event = self.payload(connection, project, PAPERCUT_TRANSITION_KIND)?;
        let transition = event.transition(project)?;
        Ok(PapercutFiringReport {
            subject_id: self.subject_id,
            revision: self.revision,
            threshold: self.threshold.try_into()?,
            transition_id: transition.transition_id,
            occurred_at: event.created_at.parse()?,
            previous_count: transition.previous_upvote_count,
            current_count: transition.upvote_count,
        })
    }

    fn payload(
        &self,
        connection: &mut DbConnection,
        project: &str,
        kind: &str,
    ) -> Result<CommittedEvent> {
        events::table
            .find(self.event_id)
            .filter(events::project_id.eq(project))
            .filter(events::kind.eq(kind))
            .select(CommittedEvent::as_select())
            .first(connection)
            .optional()?
            .context("the committed domain transition is unavailable")
    }
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = events)]
struct CommittedEvent {
    created_at: String,
    payload_json: String,
}

impl CommittedEvent {
    fn transition(&self, project: &str) -> Result<PapercutTransition> {
        let transition: PapercutTransition = serde_json::from_str(&self.payload_json)?;
        ensure!(
            transition.project_id == project,
            "retained papercut event project mismatch"
        );
        Ok(transition)
    }

    fn fingerprint(&self) -> String {
        blake3::hash(self.payload_json.as_bytes())
            .to_hex()
            .to_string()
    }
}
