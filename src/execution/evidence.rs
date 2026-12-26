// @feature execution
// @spec docs/features/execution.md
// @boundary execution-evidence: bounded opt-in process content decoded from authorized attempts.
use super::Completion;
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) const LOG_CHUNK_BYTES: usize = 4096;
pub(crate) const LOG_STREAM_BYTES: usize = 32 * 1024;
pub(crate) const MAX_LOG_CHUNKS: i32 = 18;
pub(crate) const RESULT_BYTES: usize = 8 * 1024;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionStream {
    Stdout,
    Stderr,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionLogChunk {
    pub sequence: i32,
    pub stream: ExecutionStream,
    pub text: String,
}

impl ExecutionLogChunk {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            (0..MAX_LOG_CHUNKS).contains(&self.sequence)
                && (1..=LOG_CHUNK_BYTES).contains(&self.text.len()),
            "invalid execution log chunk bounds"
        );
        Ok(())
    }
}

#[derive(Serialize)]
pub struct ExecutionLogEntry {
    pub recorded_at: DateTime<Utc>,
    #[serde(flatten)]
    pub chunk: ExecutionLogChunk,
}

#[derive(Serialize)]
pub struct ExecutionLogPage {
    pub entries: Vec<ExecutionLogEntry>,
    pub next_after: Option<i32>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExecutionPublication {
    Log { chunk: ExecutionLogChunk },
    Outcome { evidence: ExecutionEvidence },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionEvidence {
    pub result: Completion,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output_truncated: bool,
    #[serde(default)]
    pub result_invalid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
}

impl ExecutionEvidence {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.output.is_none() || matches!(self.result, Completion::Succeeded),
            "only a successful action can report structured output"
        );
        ensure!(
            !(self.timed_out || self.result_invalid) || matches!(self.result, Completion::Failed),
            "timeout or invalid result must report failed completion"
        );
        if let Some(output) = &self.output {
            ensure!(
                output.is_object() && serde_json::to_vec(output)?.len() <= RESULT_BYTES,
                "execution result exceeds size limit"
            );
        }
        Ok(())
    }
}
