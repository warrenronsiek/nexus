// @feature execution
// @spec docs/features/execution.md
// @boundary execution-log-outbox: pending cursor receipts contain bounded captured process text.
use super::{AttemptTransport, LocalExecutionReport};
use crate::execution::{
    evidence::{LOG_CHUNK_BYTES, LOG_STREAM_BYTES, MAX_LOG_CHUNKS},
    ExecutionFence, ExecutionLogChunk, ExecutionPublication, ExecutionStream,
};
use anyhow::Result;

#[derive(Default)]
pub(super) struct LiveDelivery {
    chunks: Vec<ExecutionLogChunk>,
    stdout: usize,
    stderr: usize,
    sent: usize,
}

impl LiveDelivery {
    pub(super) fn harvest(&mut self, stdout: &str, stderr: &str) -> bool {
        let before = self.chunks.len();
        self.collect(stdout, ExecutionStream::Stdout);
        self.collect(stderr, ExecutionStream::Stderr);
        self.chunks.len() != before
    }

    fn collect(&mut self, text: &str, stream: ExecutionStream) {
        let offset = match stream {
            ExecutionStream::Stdout => &mut self.stdout,
            ExecutionStream::Stderr => &mut self.stderr,
        };
        let limit = boundary(text, LOG_STREAM_BYTES);
        while *offset < limit && self.chunks.len() < MAX_LOG_CHUNKS as usize {
            let pending = &text[*offset..limit];
            let size = boundary(pending, LOG_CHUNK_BYTES);
            let sequence = self.chunks.len() as i32;
            self.chunks.push(ExecutionLogChunk {
                sequence,
                stream,
                text: pending[..size].to_owned(),
            });
            *offset += size;
        }
    }

    pub(super) fn chunks(&self) -> &[ExecutionLogChunk] {
        &self.chunks
    }

    pub(super) fn into_chunks(self) -> Vec<ExecutionLogChunk> {
        self.chunks
    }

    pub(super) fn truncated(&self, stdout: &str, stderr: &str) -> bool {
        self.stdout < stdout.len() || self.stderr < stderr.len()
    }

    pub(super) fn send_one(
        &mut self,
        transport: &mut impl AttemptTransport,
        fence: &ExecutionFence,
    ) -> Result<()> {
        if let Some(chunk) = self.chunks.get(self.sent) {
            send_chunk(transport, fence, chunk)?;
            self.sent += 1;
        }
        Ok(())
    }
}

pub(super) fn send_legacy(
    transport: &mut impl AttemptTransport,
    fence: &ExecutionFence,
    report: &LocalExecutionReport,
) -> Result<()> {
    if report.retain_logs {
        let mut delivery = LiveDelivery::default();
        delivery.harvest(&report.stdout, &report.stderr);
        send_chunks(transport, fence, &delivery.into_chunks())?;
    }
    Ok(())
}

pub(super) fn send_chunks(
    transport: &mut impl AttemptTransport,
    fence: &ExecutionFence,
    chunks: &[ExecutionLogChunk],
) -> Result<()> {
    for chunk in chunks {
        send_chunk(transport, fence, chunk)?;
    }
    Ok(())
}

fn send_chunk(
    transport: &mut impl AttemptTransport,
    fence: &ExecutionFence,
    chunk: &ExecutionLogChunk,
) -> Result<()> {
    transport.publish(
        fence,
        ExecutionPublication::Log {
            chunk: chunk.clone(),
        },
    )
}

fn boundary(text: &str, limit: usize) -> usize {
    let mut offset = text.len().min(limit);
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::{ExecutionHeartbeat, ExecutionLease};
    use chrono::{DateTime, Utc};
    use uuid::Uuid;

    #[derive(Default)]
    struct LostAcknowledgement {
        retained: Vec<ExecutionLogChunk>,
    }

    impl AttemptTransport for LostAcknowledgement {
        fn accept(&mut self, _: &ExecutionFence) -> Result<ExecutionLease> {
            unreachable!()
        }

        fn start(&mut self, _: &ExecutionFence) -> Result<DateTime<Utc>> {
            unreachable!()
        }

        fn heartbeat(
            &mut self,
            _: &ExecutionFence,
            _: DateTime<Utc>,
        ) -> Result<ExecutionHeartbeat> {
            unreachable!()
        }

        fn publish(&mut self, _: &ExecutionFence, publication: ExecutionPublication) -> Result<()> {
            let ExecutionPublication::Log { chunk } = publication else {
                unreachable!()
            };
            let index = usize::try_from(chunk.sequence)?;
            if let Some(previous) = self.retained.get(index) {
                assert_eq!(previous.text, chunk.text);
                assert!(previous.stream == chunk.stream);
                return Ok(());
            }
            assert_eq!(index, self.retained.len());
            self.retained.push(chunk);
            if index == 0 {
                anyhow::bail!("fixture lost the first acknowledgement");
            }
            Ok(())
        }
    }

    #[test]
    fn unicode_logs_fit_chunk_and_total_bounds() {
        let text = "€".repeat(LOG_STREAM_BYTES);
        let mut delivery = LiveDelivery::default();
        assert!(delivery.harvest(&text, &text));
        let chunks = delivery.into_chunks();
        assert!(chunks.len() <= MAX_LOG_CHUNKS as usize);
        let stdout: String = chunks
            .iter()
            .filter(|chunk| chunk.stream == ExecutionStream::Stdout)
            .map(|chunk| {
                assert!(chunk.text.len() <= LOG_CHUNK_BYTES);
                chunk.text.as_str()
            })
            .collect();
        assert_eq!(stdout, &text[..boundary(&text, LOG_STREAM_BYTES)]);
    }

    #[test]
    fn live_delivery_reuses_a_sequence_after_an_acknowledgement_is_lost() {
        let fence = ExecutionFence {
            project_id: "project".into(),
            job_id: Uuid::nil(),
            attempt_id: Uuid::nil(),
            runner: "fixture".into(),
        };
        let mut delivery = LiveDelivery::default();
        let mut transport = LostAcknowledgement::default();
        assert!(delivery.harvest("first", ""));
        assert!(delivery.send_one(&mut transport, &fence).is_err());
        assert!(delivery.harvest("first later", "second stream"));
        delivery.send_one(&mut transport, &fence).unwrap();
        send_chunks(&mut transport, &fence, delivery.chunks()).unwrap();
        assert_eq!(
            transport
                .retained
                .iter()
                .map(|chunk| chunk.text.as_str())
                .collect::<Vec<_>>(),
            ["first", " later", "second stream",]
        );
    }
}
