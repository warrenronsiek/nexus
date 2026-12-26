// @feature execution
// @spec docs/features/execution.md
// @feature configuration
// @feature coordination
// @feature analyst
// @feature commit-review
// @feature agent-memory
// @spec docs/features/configuration.md
// @spec docs/features/coordination.md
// @spec docs/features/analyst.md
// @spec docs/features/commit-review.md
// @spec docs/features/agent-memory.md
// @boundary bounded-child-process-output
use std::io::Read;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const CAPTURE_POLL_INTERVAL: Duration = Duration::from_millis(10);

pub(crate) type OutputReader = std::thread::JoinHandle<std::io::Result<CapturedOutput>>;

pub(crate) struct CapturedOutput {
    pub(crate) bytes: Vec<u8>,
    pub(crate) exceeded: bool,
}

pub(crate) fn spawn_bounded_capture<R, F>(
    reader: R,
    byte_limit: usize,
    cancellation: Arc<AtomicBool>,
    on_limit: F,
) -> OutputReader
where
    R: Read + Send + 'static,
    F: FnOnce() + Send + 'static,
{
    std::thread::spawn(move || {
        let output = capture_output(reader, byte_limit, &cancellation, Overflow::Stop)?;
        if output.exceeded {
            on_limit();
        }
        Ok(output)
    })
}

pub(crate) fn spawn_draining_capture(
    reader: impl Read + Send + 'static,
    byte_limit: usize,
    cancellation: Arc<AtomicBool>,
) -> OutputReader {
    std::thread::spawn(move || capture_output(reader, byte_limit, &cancellation, Overflow::Drain))
}

#[derive(Clone, Copy)]
enum Overflow {
    Stop,
    Drain,
}

fn capture_output(
    mut reader: impl Read,
    byte_limit: usize,
    cancellation: &AtomicBool,
    overflow: Overflow,
) -> std::io::Result<CapturedOutput> {
    let mut bytes = Vec::with_capacity(byte_limit.min(8_192));
    let mut buffer = [0_u8; 8_192];
    let mut exceeded = false;
    let mut final_reads = 0;
    loop {
        let remaining = byte_limit.saturating_sub(bytes.len());
        let read_limit = match overflow {
            Overflow::Stop => remaining.saturating_add(1).min(buffer.len()),
            Overflow::Drain => buffer.len(),
        };
        // Observe cancellation before the read: data may arrive between a
        // WouldBlock result and the owner publishing the child's completion.
        let cancelled = cancellation.load(Ordering::Acquire);
        if !allow_final_read(overflow, cancelled, &mut final_reads) {
            return Ok(CapturedOutput {
                bytes,
                exceeded: true,
            });
        }
        let Some(count) = read_available(&mut reader, &mut buffer[..read_limit], cancelled)? else {
            continue;
        };
        if count == 0 {
            return Ok(CapturedOutput { bytes, exceeded });
        }
        bytes.extend_from_slice(&buffer[..count.min(remaining)]);
        if count > remaining {
            exceeded = true;
            if matches!(overflow, Overflow::Stop) {
                return Ok(CapturedOutput { bytes, exceeded });
            }
        }
    }
}

fn read_available(
    reader: &mut impl Read,
    buffer: &mut [u8],
    cancelled: bool,
) -> std::io::Result<Option<usize>> {
    match reader.read(buffer) {
        Ok(count) => Ok(Some(count)),
        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
            if cancelled {
                Ok(Some(0))
            } else {
                std::thread::sleep(CAPTURE_POLL_INTERVAL);
                Ok(None)
            }
        }
        Err(error) => Err(error),
    }
}

fn allow_final_read(overflow: Overflow, cancelled: bool, final_reads: &mut u8) -> bool {
    if matches!(overflow, Overflow::Drain) && cancelled {
        *final_reads += 1;
        *final_reads <= 16
    } else {
        true
    }
}

pub(crate) fn set_nonblocking(descriptor: &impl AsRawFd) -> std::io::Result<()> {
    let file_descriptor = descriptor.as_raw_fd();
    // SAFETY: fcntl only reads or updates flags for the valid descriptor
    // borrowed from the caller for the duration of this function.
    let flags = unsafe { libc::fcntl(file_descriptor, libc::F_GETFL) };
    if flags == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the borrowed descriptor remains open for this call and the
    // existing flags are preserved while adding O_NONBLOCK.
    if unsafe { libc::fcntl(file_descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{set_nonblocking, spawn_bounded_capture, spawn_draining_capture};
    use std::io::{Cursor, Read};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn capture_is_exactly_bounded_and_notifies_once() {
        let notifications = Arc::new(AtomicUsize::new(0));
        let observed_notifications = notifications.clone();
        let reader = spawn_bounded_capture(
            Cursor::new(b"abcdef"),
            3,
            Arc::new(AtomicBool::new(false)),
            move || {
                observed_notifications.fetch_add(1, Ordering::Relaxed);
            },
        );

        let output = reader.join().unwrap().unwrap();

        assert_eq!(output.bytes, b"abc");
        assert!(output.exceeded);
        assert_eq!(notifications.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn draining_capture_keeps_the_prefix_and_consumes_excess() {
        use std::sync::atomic::AtomicUsize;
        struct CountedInput(Arc<AtomicUsize>, Cursor<&'static [u8]>);
        impl Read for CountedInput {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let read = self.1.read(buffer)?;
                self.0.fetch_add(read, Ordering::Relaxed);
                Ok(read)
            }
        }

        let count = Arc::new(AtomicUsize::new(0));
        let reader = CountedInput(count.clone(), Cursor::new(b"abcdef"));
        let result = spawn_draining_capture(reader, 3, Arc::new(AtomicBool::new(false)))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(result.bytes, b"abc");
        assert!(result.exceeded);
        assert_eq!(count.load(Ordering::Relaxed), 6);
    }

    struct CancellationRace {
        cancellation: Arc<AtomicBool>,
        pending: Cursor<&'static [u8]>,
        first_read: bool,
    }

    impl Read for CancellationRace {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if self.first_read {
                self.first_read = false;
                // The read saw no bytes; before it returns, the child finishes
                // and the owner publishes cancellation with output now buffered.
                self.cancellation.store(true, Ordering::Release);
                Err(std::io::ErrorKind::WouldBlock.into())
            } else {
                self.pending.read(buffer)
            }
        }
    }

    #[test]
    fn cancellation_racing_with_would_block_preserves_buffered_output() {
        let cancellation = Arc::new(AtomicBool::new(false));
        let reader = CancellationRace {
            cancellation: cancellation.clone(),
            pending: Cursor::new(b"analysis text".as_slice()),
            first_read: true,
        };
        let output = spawn_bounded_capture(reader, 64, cancellation, || {})
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(output.bytes, b"analysis text");
        assert!(!output.exceeded);
    }

    #[test]
    fn configured_descriptor_reports_would_block_without_input() {
        let (mut reader, _writer) = UnixStream::pair().unwrap();
        set_nonblocking(&reader).unwrap();

        let error = reader.read(&mut [0_u8; 1]).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    }
}
