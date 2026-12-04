// @feature delivery-coordination
// @feature coordination
// @spec docs/features/delivery-coordination.md
// @spec docs/features/coordination.md
use crate::delivery::RemediationNotice;
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

/// Bounds the process-local record of surfaced handoffs; the oldest keys are forgotten first.
const MAX_SURFACED_NOTICES: usize = 4_096;

/// Project, recipient agent, recipient session and request ID.
type NoticeKey = (String, String, String, String);

/// Tool hooks fire on every call, so each pending remediation request reaches a session's
/// tool hooks once per service process. User prompts keep repeating an unacknowledged request.
/// The record is deliberately not durable: a restart may surface a request one more time,
/// which is harmless for an at-least-once handoff and needs no stored delivery state.
#[derive(Default)]
pub(crate) struct ToolNoticeLedger {
    surfaced: Mutex<SurfacedNotices>,
}

#[derive(Default)]
struct SurfacedNotices {
    keys: HashSet<NoticeKey>,
    order: VecDeque<NoticeKey>,
}

impl ToolNoticeLedger {
    /// Returns the pending requests this session's tool hooks have not shown yet and records them.
    pub(crate) fn unsurfaced(
        &self,
        project: &str,
        agent: &str,
        session: &str,
        pending: Vec<RemediationNotice>,
    ) -> Vec<RemediationNotice> {
        let Ok(mut surfaced) = self.surfaced.lock() else {
            return Vec::new();
        };
        pending
            .into_iter()
            .filter(|notice| {
                surfaced.insert((
                    project.to_owned(),
                    agent.to_owned(),
                    session.to_owned(),
                    notice.id.clone(),
                ))
            })
            .collect()
    }
}

impl SurfacedNotices {
    fn insert(&mut self, key: NoticeKey) -> bool {
        if !self.keys.insert(key.clone()) {
            return false;
        }
        self.order.push_back(key);
        while self.order.len() > MAX_SURFACED_NOTICES {
            if let Some(oldest) = self.order.pop_front() {
                self.keys.remove(&oldest);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(id: &str) -> RemediationNotice {
        RemediationNotice {
            id: id.into(),
            title: format!("title {id}"),
            message: format!("message {id}"),
        }
    }

    #[test]
    fn each_request_reaches_a_session_once_and_other_sessions_independently() {
        let ledger = ToolNoticeLedger::default();
        let first = ledger.unsurfaced("p", "codex", "s1", vec![notice("a"), notice("b")]);
        assert_eq!(first, vec![notice("a"), notice("b")]);
        let repeat = ledger.unsurfaced("p", "codex", "s1", vec![notice("a"), notice("c")]);
        assert_eq!(repeat, vec![notice("c")]);
        let other = ledger.unsurfaced("p", "codex", "s2", vec![notice("a")]);
        assert_eq!(other, vec![notice("a")]);
    }

    #[test]
    fn the_oldest_surfaced_keys_are_forgotten_beyond_the_bound() {
        let ledger = ToolNoticeLedger::default();
        let flood = (0..=MAX_SURFACED_NOTICES)
            .map(|index| notice(&index.to_string()))
            .collect::<Vec<_>>();
        assert_eq!(
            ledger.unsurfaced("p", "a", "s", flood).len(),
            MAX_SURFACED_NOTICES + 1
        );
        assert_eq!(ledger.unsurfaced("p", "a", "s", vec![notice("0")]).len(), 1);
        assert!(ledger
            .unsurfaced(
                "p",
                "a",
                "s",
                vec![notice(&MAX_SURFACED_NOTICES.to_string())]
            )
            .is_empty());
    }
}
