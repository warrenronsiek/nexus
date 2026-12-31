// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
use super::{runs, timestamp, DbConnection};
use crate::hooks::{DomainEvent, DomainFact};
use crate::{
    execution::ExecutionTransition, persistence::schema::execution_transitions as transitions,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use diesel::{dsl::max, prelude::*};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_READ_ROWS: i64 = 200;

#[derive(Deserialize, Insertable, Queryable, Selectable, Serialize)]
#[diesel(table_name = transitions)]
pub(in crate::persistence) struct TransitionRow {
    project_id: String,
    run_id: String,
    ordinal: i32,
    job_id: Option<String>,
    attempt_id: Option<String>,
    kind: String,
    occurred_at: String,
}

pub(super) struct Timeline<'a> {
    pub project: &'a str,
    pub run: &'a str,
    pub now: DateTime<Utc>,
}

impl Timeline<'_> {
    pub fn append(
        &self,
        connection: &mut DbConnection,
        kind: &str,
        job: Option<String>,
        attempt: Option<Uuid>,
    ) -> Result<()> {
        let ordinal = transitions::table
            .filter(transitions::project_id.eq(self.project))
            .filter(transitions::run_id.eq(self.run))
            .select(max(transitions::ordinal))
            .first::<Option<i32>>(connection)?
            .unwrap_or(0)
            + 1;
        let event = TransitionRow {
            project_id: self.project.into(),
            run_id: self.run.into(),
            ordinal,
            job_id: job,
            attempt_id: attempt.map(|id| id.to_string()),
            kind: kind.into(),
            occurred_at: timestamp(self.now),
        };
        diesel::insert_into(transitions::table)
            .values(&event)
            .execute(connection)?;
        // An automatically generated run cannot trigger another run through its
        // own execution timeline, including on retries, cancellation and replay.
        let hooks = crate::persistence::hooks::listening(
            connection,
            self.project,
            DomainEvent::ExecutionChanged,
        )?;
        if hooks {
            let delivery = runs::table
                .find((self.project, self.run))
                .select(runs::delivery_id)
                .first::<String>(connection)?;
            if !delivery.starts_with("internal:") && !delivery.starts_with("replay:") {
                let record = event.job_id.as_deref().unwrap_or(self.run);
                crate::persistence::hooks::publish_subscribed(
                    connection,
                    self.project,
                    DomainFact::new(DomainEvent::ExecutionChanged, self.run)
                        .record(record)
                        .state(kind)
                        .at(self.now),
                )?;
            }
        }
        Ok(())
    }

    pub fn actions(
        &self,
        connection: &mut DbConnection,
        kind: &str,
        mut jobs: Vec<String>,
    ) -> Result<()> {
        jobs.sort_unstable();
        for job in jobs {
            self.append(connection, kind, Some(job), None)?;
        }
        Ok(())
    }
}

pub(super) fn read(
    connection: &mut DbConnection,
    project: &str,
    run: Uuid,
) -> Result<Vec<ExecutionTransition>> {
    let rows = transitions::table
        .filter(transitions::project_id.eq(project))
        .filter(transitions::run_id.eq(run.to_string()))
        .order(transitions::ordinal)
        .limit(MAX_READ_ROWS)
        .select(TransitionRow::as_select())
        .load(connection)?;
    rows.into_iter().map(TransitionRow::report).collect()
}

impl TransitionRow {
    fn report(self) -> Result<ExecutionTransition> {
        Ok(ExecutionTransition {
            ordinal: self.ordinal,
            job_id: self.job_id.map(|id| id.parse()).transpose()?,
            attempt_id: self.attempt_id.map(|id| id.parse()).transpose()?,
            kind: self.kind,
            occurred_at: self.occurred_at.parse()?,
        })
    }
}
