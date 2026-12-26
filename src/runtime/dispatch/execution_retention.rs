// @feature execution
// @spec docs/features/execution.md
use super::{Arc, Duration, FirstRun, NexusService, PeriodicMaintenance, Schedule};

impl PeriodicMaintenance {
    pub(in crate::runtime) fn execution_expiry(service: Arc<NexusService>) -> Self {
        Self::start(
            service,
            Duration::from_secs(5),
            FirstRun::AfterOnePeriod,
            Schedule::Serial,
            |service| {
                let _ = service.with_execution_store(|store| {
                    store.reconcile_execution_expiry(chrono::Utc::now())
                });
            },
        )
    }

    pub(in crate::runtime) fn execution_log_retention(service: Arc<NexusService>) -> Self {
        Self::start(
            service,
            Duration::from_secs(60),
            FirstRun::AfterOnePeriod,
            Schedule::Serial,
            |service| {
                let _ = service
                    .with_execution_store(|store| store.purge_execution_logs(chrono::Utc::now()));
            },
        )
    }
}
