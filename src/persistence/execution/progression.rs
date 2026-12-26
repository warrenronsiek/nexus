// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @boundary action-progression: decode a pinned result mapping and commit resolved inputs before queueing.
use super::{evidence::previous_output, jobs, timeline::Timeline, DbConnection};
use crate::execution::{Completion, ExecutionFence, ResultInputFailure, ResultInputMapping};
use anyhow::Result;
use chrono::{DateTime, Utc};
use diesel::prelude::*;

pub(super) fn progress_run(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    completion: Completion,
    now: DateTime<Utc>,
) -> Result<()> {
    let (run, ordinal): (String, i32) = jobs::table
        .find((&fence.project_id, fence.job_id.to_string()))
        .select((jobs::run_id, jobs::ordinal))
        .first(connection)?;
    let scope = Timeline {
        project: &fence.project_id,
        run: &run,
        now,
    };
    if matches!(completion, Completion::Succeeded) {
        scope.advance(connection, ordinal + 1, fence)
    } else {
        scope.cancel_waiting(connection)
    }
}

type Waiting<'a> = diesel::dsl::Filter<
    jobs::table,
    diesel::dsl::And<
        diesel::dsl::And<
            diesel::dsl::Eq<jobs::project_id, &'a str>,
            diesel::dsl::Eq<jobs::run_id, &'a str>,
        >,
        diesel::dsl::Eq<jobs::status, &'static str>,
    >,
>;

impl Timeline<'_> {
    fn waiting(&self) -> Waiting<'_> {
        jobs::table.filter(
            jobs::project_id
                .eq(self.project)
                .and(jobs::run_id.eq(self.run))
                .and(jobs::status.eq("waiting")),
        )
    }

    fn advance(
        &self,
        connection: &mut DbConnection,
        ordinal: i32,
        fence: &ExecutionFence,
    ) -> Result<()> {
        let next = self.waiting().filter(jobs::ordinal.eq(ordinal));
        let binding = next
            .select(BoundInputs::as_select())
            .first(connection)
            .optional()?;
        let Some(binding) = binding else {
            return Ok(());
        };
        match binding.resolve(connection, fence)? {
            Ok(inputs) => {
                let job = diesel::update(next)
                    .set((jobs::inputs_json.eq(inputs), jobs::status.eq("queued")))
                    .returning(jobs::id)
                    .get_result(connection)?;
                self.append(connection, "queued", Some(job), None)
            }
            Err(failure) => self.fail_binding(connection, ordinal, failure),
        }
    }

    fn fail_binding(
        &self,
        connection: &mut DbConnection,
        ordinal: i32,
        failure: ResultInputFailure,
    ) -> Result<()> {
        let next = self.waiting().filter(jobs::ordinal.eq(ordinal));
        let reason = serde_json::to_string(&failure)?;
        let job = diesel::update(next)
            .set((
                jobs::status.eq("failed"),
                jobs::binding_failure.eq(reason),
                jobs::inputs_json.eq(super::EMPTY_INPUTS),
            ))
            .returning(jobs::id)
            .get_result(connection)?;
        self.append(connection, "failed", Some(job), None)?;
        self.cancel_waiting(connection)
    }

    fn cancel_waiting(&self, connection: &mut DbConnection) -> Result<()> {
        let jobs = diesel::update(self.waiting())
            .set((
                jobs::status.eq("cancelled"),
                jobs::inputs_json.eq(super::EMPTY_INPUTS),
            ))
            .returning(jobs::id)
            .get_results(connection)?;
        self.actions(connection, "cancelled", jobs)
    }
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = jobs)]
struct BoundInputs {
    inputs_json: String,
    result_bindings_json: Option<String>,
}

impl BoundInputs {
    fn resolve(
        self,
        connection: &mut DbConnection,
        fence: &ExecutionFence,
    ) -> Result<Result<String, ResultInputFailure>> {
        let Some(mapping) = self.result_bindings_json else {
            return Ok(Ok(self.inputs_json));
        };
        let (mapping, inputs) = decode_mapping(&mapping, &self.inputs_json)?;
        let previous = previous_output(connection, fence)?;
        match mapping.resolve(inputs, previous.as_ref())? {
            Ok(inputs) => Ok(Ok(serde_json::to_string(&inputs)?)),
            Err(failure) => Ok(Err(failure)),
        }
    }
}

fn decode_mapping(mapping: &str, inputs: &str) -> Result<(ResultInputMapping, serde_json::Value)> {
    Ok((
        serde_json::from_str(mapping)?,
        serde_json::from_str(inputs)?,
    ))
}
