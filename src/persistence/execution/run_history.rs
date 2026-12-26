// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::list_execution_runs
use super::{attempts, jobs, runs, timestamp, Store};
use crate::execution::{
    ExecutionRunCursor, ExecutionRunFilter, ExecutionRunListItem, ExecutionRunPage,
};
use crate::persistence::backend::DbBackend;
use anyhow::Result;
use diesel::{dsl::exists, prelude::*};
use uuid::Uuid;

const PAGE_SIZE: usize = 20;
type RunSelection<'a> = runs::BoxedQuery<'a, DbBackend>;

impl Store {
    pub fn list_execution_runs(
        &mut self,
        project: &str,
        filter: ExecutionRunFilter,
    ) -> Result<ExecutionRunPage> {
        filter.validate()?;
        let rows = matching_runs(project, filter)
            .order((runs::created_at.desc(), runs::id.desc()))
            .limit((PAGE_SIZE + 1) as i64)
            .select(ListRow::as_select())
            .load(&mut self.connection)?;
        page(rows)
    }
}

fn matching_runs(project: &str, filter: ExecutionRunFilter) -> RunSelection<'_> {
    let mut query = runs::table
        .filter(runs::project_id.eq(project))
        .into_boxed();
    if let Some(hook) = filter.hook {
        query = query.filter(runs::hook_id.eq(hook));
    }
    if let Some(source) = filter.source {
        query = query.filter(runs::source.eq(source));
    }
    if let Some(from) = filter.from {
        query = query.filter(runs::created_at.ge(timestamp(from)));
    }
    if let Some(until) = filter.until {
        query = query.filter(runs::created_at.lt(timestamp(until)));
    }
    if let Some(state) = filter.action_state {
        let actions = jobs::table
            .filter(jobs::project_id.eq(runs::project_id))
            .filter(jobs::run_id.eq(runs::id))
            .filter(jobs::status.eq(state.as_str()));
        query = query.filter(exists(actions));
    }
    let query = by_runner(query, project, filter.runner_id);
    before_cursor(query, filter.before)
}

fn by_runner<'a>(
    query: RunSelection<'a>,
    project: &'a str,
    runner: Option<Uuid>,
) -> RunSelection<'a> {
    let Some(runner) = runner else { return query };
    let matching = jobs::table
        .inner_join(
            attempts::table.on(attempts::project_id
                .eq(jobs::project_id)
                .and(attempts::job_id.eq(jobs::id))),
        )
        .filter(jobs::project_id.eq(project))
        .filter(attempts::runner.eq(crate::runner_identity::machine_runner(runner)))
        .select(jobs::run_id);
    query.filter(runs::id.eq_any(matching))
}

fn before_cursor(query: RunSelection<'_>, cursor: Option<ExecutionRunCursor>) -> RunSelection<'_> {
    let Some(cursor) = cursor else { return query };
    let date = timestamp(cursor.created_at);
    query.filter(
        runs::created_at.lt(date.clone()).or(runs::created_at
            .eq(date)
            .and(runs::id.lt(cursor.id.to_string()))),
    )
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = runs)]
struct ListRow {
    id: String,
    hook_id: String,
    hook_revision: String,
    source: String,
    created_at: String,
    deadline: String,
}

fn page(mut rows: Vec<ListRow>) -> Result<ExecutionRunPage> {
    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let runs = rows
        .into_iter()
        .map(ListRow::report)
        .collect::<Result<Vec<_>>>()?;
    let next_before = runs
        .last()
        .filter(|_| has_more)
        .map(|run| ExecutionRunCursor {
            id: run.id,
            created_at: run.created_at,
        });
    Ok(ExecutionRunPage { runs, next_before })
}

impl ListRow {
    fn report(self) -> Result<ExecutionRunListItem> {
        Ok(ExecutionRunListItem {
            id: self.id.parse::<Uuid>()?,
            hook_id: self.hook_id,
            hook_revision: self.hook_revision,
            source: self.source,
            created_at: self.created_at.parse()?,
            deadline: self.deadline.parse()?,
        })
    }
}
