// @feature execution
// @spec docs/features/execution.md
// @feature work-history
// @spec docs/features/work-history.md
use crate::{
    execution::ExecutionWorkEvidence,
    persistence::{backend::DbConnection, schema::work_links},
    work_history::WorkSubject,
};
use anyhow::{bail, Result};
use diesel::prelude::*;
use uuid::Uuid;

const WORK_LINK_LIMIT: i64 = 20;

pub(super) fn work(
    connection: &mut DbConnection,
    project: &str,
    run: Uuid,
) -> Result<ExecutionWorkEvidence> {
    let rows = work_links::table
        .filter(work_links::project_id.eq(project))
        .filter(work_links::target_scope.eq("execution_run"))
        .filter(work_links::target_id.eq(run.to_string()))
        .order(work_links::event_id)
        .limit(WORK_LINK_LIMIT + 1)
        .select((work_links::source_scope, work_links::source_id))
        .load::<(String, String)>(connection)?;
    let truncated = rows.len() > WORK_LINK_LIMIT as usize;
    let subjects = rows
        .into_iter()
        .take(WORK_LINK_LIMIT as usize)
        .map(|(scope, id)| -> Result<WorkSubject> {
            match scope.as_str() {
                "session" => Ok(WorkSubject::Session { id }),
                "activity" => Ok(WorkSubject::Activity { id }),
                _ => bail!("malformed work subject scope"),
            }
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ExecutionWorkEvidence {
        subjects,
        truncated,
    })
}
