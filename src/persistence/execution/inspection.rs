// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::inspect_execution
use super::{attempts, jobs, runs, Store};
use crate::execution::{
    ExecutionActionReport, ExecutionAttemptReport, ExecutionRunReport, MAX_RUN_ACTIONS,
};
use crate::persistence::schema::{
    execution_cancellations as cancellations, execution_evidence as evidence,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::de::{value::StrDeserializer, DeserializeOwned};
use uuid::Uuid;

impl Store {
    pub fn inspect_execution(
        &mut self,
        project: &str,
        id: Uuid,
    ) -> Result<Option<ExecutionRunReport>> {
        let mut run = self.read_run_report(project, id)?;
        if let Some(report) = run.as_mut() {
            self.attach_run_evidence(project, id, report)?;
            let firing_run = report
                .event
                .as_ref()
                .and_then(|event| event.replay_of)
                .unwrap_or(id);
            if crate::hooks::DomainEvent::ALL
                .iter()
                .any(|event| event.name() == report.source)
            {
                self.attach_firing(project, firing_run, report)?;
            }
        }
        Ok(run)
    }

    fn attach_run_evidence(
        &mut self,
        project: &str,
        id: Uuid,
        report: &mut ExecutionRunReport,
    ) -> Result<()> {
        report.transitions = super::timeline::read(&mut self.connection, project, id)?;
        report.event = self.execution_event_report(project, id)?;
        report.delivery_evidence = self.execution_delivery_evidence(project, id)?;
        report.work_evidence = super::related::work(&mut self.connection, project, id)?;
        Ok(())
    }

    fn read_run_report(&mut self, project: &str, id: Uuid) -> Result<Option<ExecutionRunReport>> {
        let joined = runs::table
            .inner_join(
                jobs::table.on(jobs::project_id
                    .eq(runs::project_id)
                    .and(jobs::run_id.eq(runs::id))),
            )
            .left_join(
                cancellations::table.on(cancellations::project_id
                    .eq(runs::project_id)
                    .and(cancellations::run_id.eq(runs::id))),
            )
            .left_join(
                attempts::table.on(attempts::project_id
                    .eq(jobs::project_id)
                    .and(attempts::job_id.eq(jobs::id))),
            )
            .left_join(
                evidence::table.on(evidence::project_id
                    .eq(attempts::project_id)
                    .and(evidence::attempt_id.eq(attempts::id))),
            );
        let rows = joined
            .filter(runs::project_id.eq(project))
            .filter(runs::id.eq(id.to_string()))
            .order(jobs::ordinal)
            .limit(i64::try_from(MAX_RUN_ACTIONS + 1)?)
            .select((
                RunSummary::as_select(),
                ActionSummary::as_select(),
                Option::<AttemptSummary>::as_select(),
                cancellations::requested_at.nullable(),
                evidence::detail.nullable(),
            ))
            .load(&mut self.connection)?;
        ensure!(
            rows.len() <= MAX_RUN_ACTIONS,
            "run exceeds its action limit"
        );
        summarize(rows)
    }
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = runs)]
struct RunSummary {
    id: String,
    project_id: String,
    hook_id: String,
    hook_revision: String,
    source: String,
    submission_digest: String,
    created_at: String,
    deadline: String,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = jobs)]
struct ActionSummary {
    id: String,
    ordinal: i32,
    project_alias: String,
    capability: String,
    policy_revision: String,
    status: String,
    binding_failure: Option<String>,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = attempts)]
struct AttemptSummary {
    id: String,
    runner: String,
    leased_at: String,
    expires_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
    result: Option<String>,
}

type InspectionRow = (
    RunSummary,
    ActionSummary,
    Option<AttemptSummary>,
    Option<String>,
    Option<String>,
);

fn summarize(rows: Vec<InspectionRow>) -> Result<Option<ExecutionRunReport>> {
    let mut rows = rows.into_iter();
    let Some((run, first, attempt, cancellation, detail)) = rows.next() else {
        return Ok(None);
    };
    let actions = std::iter::once((first, attempt, detail))
        .chain(rows.map(|(_, action, attempt, _, detail)| (action, attempt, detail)))
        .map(|(action, attempt, detail)| action.report(attempt, detail))
        .collect::<Result<_>>()?;
    run.report(actions, cancellation).map(Some)
}

impl RunSummary {
    fn report(
        self,
        actions: Vec<ExecutionActionReport>,
        cancellation: Option<String>,
    ) -> Result<ExecutionRunReport> {
        Ok(ExecutionRunReport {
            id: self.id.parse()?,
            project_id: self.project_id,
            hook_id: self.hook_id,
            hook_revision: self.hook_revision,
            source: self.source,
            submission_digest: self.submission_digest,
            event: None,
            papercut_firing: None,
            domain_firing: None,
            created_at: self.created_at.parse()?,
            deadline: self.deadline.parse()?,
            cancellation_requested_at: cancellation.map(|time| time.parse()).transpose()?,
            actions,
            transitions: Vec::new(),
            work_evidence: Default::default(),
            delivery_evidence: Vec::new(),
        })
    }
}

impl ActionSummary {
    fn report(
        self,
        attempt: Option<AttemptSummary>,
        detail: Option<String>,
    ) -> Result<ExecutionActionReport> {
        Ok(ExecutionActionReport {
            id: self.id.parse()?,
            ordinal: self.ordinal,
            project: self.project_alias,
            capability: self.capability,
            policy_revision: self.policy_revision,
            state: decode_state(&self.status)?,
            binding_failure: self
                .binding_failure
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
            attempt: attempt.map(|attempt| attempt.report(detail)).transpose()?,
        })
    }
}

type AttemptProcessWindow = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);

impl AttemptSummary {
    fn report(self, detail: Option<String>) -> Result<ExecutionAttemptReport> {
        let (leased_at, expires_at) = self.lease_window()?;
        let (started_at, finished_at) = self.process_window()?;
        Ok(ExecutionAttemptReport {
            id: self.id.parse()?,
            runner: self.runner,
            leased_at,
            expires_at,
            started_at,
            finished_at,
            evidence: detail
                .map(|detail| serde_json::from_str(&detail))
                .transpose()?,
            result: self.result.as_deref().map(decode_state).transpose()?,
        })
    }

    fn process_window(&self) -> Result<AttemptProcessWindow> {
        Ok((
            self.started_at.as_deref().map(str::parse).transpose()?,
            self.finished_at.as_deref().map(str::parse).transpose()?,
        ))
    }

    fn lease_window(&self) -> Result<(DateTime<Utc>, DateTime<Utc>)> {
        Ok((self.leased_at.parse()?, self.expires_at.parse()?))
    }
}

fn decode_state<T: DeserializeOwned>(state: &str) -> Result<T> {
    Ok(T::deserialize(
        StrDeserializer::<serde::de::value::Error>::new(state),
    )?)
}
