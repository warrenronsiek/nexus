// @feature execution
// @spec docs/features/execution.md
// @boundary execution-journal-fixture: simulate retained chunks from a synthetic uncertain attempt.
use super::*;
use crate::execution::{ExecutionLogChunk, ExecutionStream};
use std::os::unix::fs::PermissionsExt;
use uuid::Uuid;

#[derive(Default)]
struct JournalTransport(Vec<ExecutionLogChunk>);

impl AttemptTransport for JournalTransport {
    fn accept(&mut self, _: &ExecutionFence) -> Result<ExecutionLease> {
        panic!("a recovered journal cannot accept the assignment again")
    }

    fn start(&mut self, _: &ExecutionFence) -> Result<DateTime<Utc>> {
        panic!("a recovered journal cannot launch another process")
    }

    fn heartbeat(&mut self, _: &ExecutionFence, _: DateTime<Utc>) -> Result<ExecutionHeartbeat> {
        panic!("no new process should be supervised from an uncertain journal")
    }

    fn publish(&mut self, _: &ExecutionFence, publication: ExecutionPublication) -> Result<()> {
        match publication {
            ExecutionPublication::Log { chunk } => {
                self.0.push(chunk);
                Ok(())
            }
            ExecutionPublication::Outcome { .. } => {
                panic!("an uncertain process has no confirmed outcome")
            }
        }
    }
}

#[test]
fn a_prior_start_intent_replays_chunks_without_running_or_completing() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let fence = ExecutionFence {
        project_id: "fixture".into(),
        job_id: Uuid::new_v4(),
        attempt_id: Uuid::new_v4(),
        runner: "fixture".into(),
    };
    let stopped = AtomicBool::new(false);
    let context = WorkerContext {
        directory: temp.path(),
        protected: temp.path(),
        stopped: &stopped,
    };
    write_journal(
        &context.journal_path(&fence),
        &Journal::StartIntent {
            fence: fence.clone(),
            digest: "fixture-policy-revision".into(),
            log_chunks: vec![ExecutionLogChunk {
                sequence: 0,
                stream: ExecutionStream::Stderr,
                text: "saved before acknowledgement".into(),
            }],
        },
    )
    .unwrap();
    let mut transport = JournalTransport::default();
    let outcome = context.run(&mut transport, &fence);
    assert!(matches!(outcome, Err(error) if error.to_string().contains("requires reconciliation")));
    assert_eq!(transport.0.len(), 1);
    assert_eq!(transport.0[0].text, "saved before acknowledgement");
}
