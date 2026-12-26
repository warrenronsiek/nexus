// @feature execution
// @spec docs/features/execution.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::read_execution_logs
// @boundary execution-evidence-store: read bounded retained process content and typed outcome metadata.
use super::{complete, fenced_attempt, timestamp, DbConnection, Store};
use crate::{
    execution::{
        ExecutionEvidence, ExecutionFence, ExecutionLogChunk, ExecutionLogEntry, ExecutionLogPage,
        ExecutionPublication,
    },
    persistence::schema::{execution_evidence as evidence, execution_logs as logs},
};
use anyhow::{ensure, Result};
use chrono::{DateTime, TimeDelta, Utc};
use diesel::{dsl::max, prelude::*};
use uuid::Uuid;

const RETENTION: TimeDelta = TimeDelta::hours(24);
const PAGE_LIMIT: i64 = 8;

impl Store {
    pub fn publish_execution(
        &mut self,
        fence: &ExecutionFence,
        publication: &ExecutionPublication,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.write_execution(|connection| publish(connection, fence, publication, now))
    }

    pub fn read_execution_logs(
        &mut self,
        project: &str,
        attempt: Uuid,
        after: Option<i32>,
        now: DateTime<Utc>,
    ) -> Result<ExecutionLogPage> {
        let rows = logs::table
            .filter(logs::project_id.eq(project))
            .filter(logs::attempt_id.eq(attempt.to_string()))
            .filter(logs::sequence.gt(after.unwrap_or(-1)))
            .filter(logs::expires_at.gt(timestamp(now)))
            .order(logs::sequence.asc())
            .limit(PAGE_LIMIT + 1)
            .select(LogRow::as_select())
            .load(&mut self.connection)?;
        page(rows)
    }

    pub fn purge_execution_logs(&mut self, now: DateTime<Utc>) -> Result<usize> {
        self.write_execution(|connection| purge_logs(connection, now))
    }
}

fn page(mut rows: Vec<LogRow>) -> Result<ExecutionLogPage> {
    let more = rows.len() > PAGE_LIMIT as usize;
    rows.truncate(PAGE_LIMIT as usize);
    let next_after = rows.last().filter(|_| more).map(|row| row.sequence);
    let entries = rows.into_iter().map(LogRow::entry).collect::<Result<_>>()?;
    Ok(ExecutionLogPage {
        entries,
        next_after,
    })
}

pub(super) fn publish(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    publication: &ExecutionPublication,
    now: DateTime<Utc>,
) -> Result<()> {
    match publication {
        ExecutionPublication::Log { chunk } => append(connection, fence, chunk, now),
        ExecutionPublication::Outcome { evidence } => {
            complete_with_evidence(connection, fence, evidence, now)
        }
    }
}

fn append(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    chunk: &ExecutionLogChunk,
    now: DateTime<Utc>,
) -> Result<()> {
    chunk.validate()?;
    let attempt = fenced_attempt(connection, fence)?;
    let row = LogRow::new(fence, chunk, now)?;
    if let Some(existing) = existing_chunk(connection, &row)? {
        ensure!(existing == row.content, "conflicting execution log replay");
        return Ok(());
    }
    ensure!(
        attempt.started_at.is_some()
            && attempt.result.is_none()
            && attempt.expires_at > timestamp(now),
        "execution log requires a current running attempt"
    );
    insert_next_log(connection, &row)
}

fn existing_chunk(connection: &mut DbConnection, row: &LogRow) -> QueryResult<Option<String>> {
    logs::table
        .find((&row.project_id, &row.attempt_id, row.sequence))
        .select(logs::content)
        .first(connection)
        .optional()
}

fn insert_next_log(connection: &mut DbConnection, row: &LogRow) -> Result<()> {
    let last = logs::table
        .filter(logs::project_id.eq(&row.project_id))
        .filter(logs::attempt_id.eq(&row.attempt_id))
        .select(max(logs::sequence))
        .first::<Option<i32>>(connection)?;
    ensure!(
        row.sequence == last.map_or(0, |last| last + 1),
        "out-of-order execution log sequence"
    );
    diesel::insert_into(logs::table)
        .values(row)
        .execute(connection)?;
    Ok(())
}

fn purge_logs(connection: &mut DbConnection, now: DateTime<Utc>) -> Result<usize> {
    Ok(
        diesel::delete(logs::table.filter(logs::expires_at.le(timestamp(now))))
            .execute(connection)?,
    )
}

fn complete_with_evidence(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    detail: &ExecutionEvidence,
    now: DateTime<Utc>,
) -> Result<()> {
    stage_evidence(connection, fence, detail)?;
    complete(connection, fence, detail.result, now)
}

fn stage_evidence(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    detail: &ExecutionEvidence,
) -> Result<()> {
    detail.validate()?;
    let row = EvidenceRow::new(fence, detail)?;
    let previous = known_evidence(connection, &row)?;
    if is_legacy_replay(connection, fence, detail, previous.as_deref())? {
        Ok(())
    } else {
        record_evidence(connection, &row, previous)
    }
}

fn is_legacy_replay(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
    detail: &ExecutionEvidence,
    retained: Option<&str>,
) -> Result<bool> {
    let legacy = retained.is_none() && fenced_attempt(connection, fence)?.result.is_some();
    ensure!(
        !legacy || detail.output.is_none(),
        "terminal attempt has no structured result receipt"
    );
    Ok(legacy)
}

pub(super) fn previous_output(
    connection: &mut DbConnection,
    fence: &ExecutionFence,
) -> Result<Option<serde_json::Value>> {
    let serialized = evidence::table
        .find((&fence.project_id, fence.attempt_id.to_string()))
        .select(evidence::detail)
        .first::<String>(connection)
        .optional()?;
    let detail: Option<ExecutionEvidence> = serialized
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    Ok(detail.and_then(|detail| detail.output))
}

fn known_evidence(connection: &mut DbConnection, row: &EvidenceRow) -> QueryResult<Option<String>> {
    evidence::table
        .find((&row.project_id, &row.attempt_id))
        .select(evidence::detail)
        .first::<String>(connection)
        .optional()
}

fn record_evidence(
    connection: &mut DbConnection,
    row: &EvidenceRow,
    previous: Option<String>,
) -> Result<()> {
    if let Some(previous) = previous {
        ensure!(
            previous == row.detail,
            "conflicting execution evidence replay"
        );
    } else {
        diesel::insert_into(evidence::table)
            .values(row)
            .execute(connection)?;
    }
    Ok(())
}

#[derive(Insertable, Queryable, Selectable)]
#[diesel(table_name = logs)]
struct LogRow {
    project_id: String,
    attempt_id: String,
    sequence: i32,
    content: String,
    recorded_at: String,
    expires_at: String,
}

impl LogRow {
    fn new(fence: &ExecutionFence, chunk: &ExecutionLogChunk, now: DateTime<Utc>) -> Result<Self> {
        Ok(Self {
            project_id: fence.project_id.clone(),
            attempt_id: fence.attempt_id.to_string(),
            sequence: chunk.sequence,
            content: serde_json::to_string(chunk)?,
            recorded_at: timestamp(now),
            expires_at: timestamp(now + RETENTION),
        })
    }

    fn entry(self) -> Result<ExecutionLogEntry> {
        Ok(ExecutionLogEntry {
            recorded_at: self.recorded_at.parse()?,
            chunk: serde_json::from_str(&self.content)?,
        })
    }
}

#[derive(Insertable, Queryable, Selectable, serde::Serialize, serde::Deserialize)]
#[diesel(table_name = evidence)]
pub(in crate::persistence) struct EvidenceRow {
    project_id: String,
    attempt_id: String,
    detail: String,
}

impl EvidenceRow {
    fn new(fence: &ExecutionFence, detail: &ExecutionEvidence) -> Result<Self> {
        Ok(Self {
            project_id: fence.project_id.clone(),
            attempt_id: fence.attempt_id.to_string(),
            detail: serde_json::to_string(detail)?,
        })
    }
}
