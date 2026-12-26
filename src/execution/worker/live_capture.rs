// @feature execution
// @spec docs/features/execution.md
// @boundary execution-log-capture: retain only bounded prefixes of opted-in process streams.
use crate::execution::evidence::LOG_STREAM_BYTES;
use std::{
    io::{self, Read},
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub(super) struct LogCapture(Option<Arc<Mutex<Vec<u8>>>>);

impl LogCapture {
    pub(super) fn new(enabled: bool) -> Self {
        Self(enabled.then(|| Arc::new(Mutex::new(Vec::new()))))
    }

    pub(super) fn observe<R: Read>(&self, reader: R) -> ObservedReader<R> {
        ObservedReader {
            reader,
            capture: self.clone(),
        }
    }

    pub(super) fn text(&self) -> String {
        let Some(capture) = &self.0 else {
            return String::new();
        };
        let bytes = capture
            .lock()
            .expect("execution capture lock remains valid");
        stable_utf8(&bytes)
    }

    fn append(&self, bytes: &[u8]) {
        if let Some(capture) = &self.0 {
            let mut stored = capture
                .lock()
                .expect("execution capture lock remains valid");
            let available = (LOG_STREAM_BYTES + 4).saturating_sub(stored.len());
            stored.extend_from_slice(&bytes[..bytes.len().min(available)]);
        }
    }
}

pub(super) struct ObservedReader<R> {
    reader: R,
    capture: LogCapture,
}

impl<R: Read> Read for ObservedReader<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(bytes)?;
        self.capture.append(&bytes[..count]);
        Ok(count)
    }
}

fn stable_utf8(mut bytes: &[u8]) -> String {
    let mut result = String::new();
    loop {
        match std::str::from_utf8(bytes) {
            Ok(text) => {
                result.push_str(text);
                return result;
            }
            Err(error) => {
                let (valid, remainder) = bytes.split_at(error.valid_up_to());
                result.push_str(
                    std::str::from_utf8(valid).expect("valid prefix reported by UTF-8 validator"),
                );
                let Some(invalid) = error.error_len() else {
                    return result;
                };
                result.push('\u{fffd}');
                bytes = &remainder[invalid..];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_utf8_cannot_change_already_published_text() {
        let capture = LogCapture::new(true);
        capture.append(&[b'a', 0xe2, 0x82]);
        assert_eq!(capture.text(), "a");
        capture.append(&[0xac, 0xff, b'b']);
        assert_eq!(capture.text(), "a€�b");
    }
}
