// @feature hooks
// @spec docs/features/hooks.md
// @feature remote-connectivity
// @spec docs/features/remote-connectivity.md
use super::{DatabaseOperation, NexusService};
use crate::persistence::Store;
use anyhow::Result;

impl NexusService {
    pub(crate) fn with_execution_store<T>(
        &self,
        operation: impl FnOnce(&mut Store) -> Result<T>,
    ) -> Result<T> {
        let mut store = self.store.acquire(DatabaseOperation::Maintenance)?;
        operation(&mut store)
    }
}
