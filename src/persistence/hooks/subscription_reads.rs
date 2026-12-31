// @feature hooks
// @spec docs/features/hooks.md
// @feature persistence
// @spec docs/features/persistence.md
// @entrypoint Store::list_internal_hook_subscriptions
// @boundary hook-registry: decode the applied immutable definition for a bounded project read.
use super::{revisions, subscriptions, DbConnection, Store};
use crate::{
    automation_input::valid_name,
    hooks::{HookSubscriptionPage, HookSubscriptionReport, InternalHookRegistration},
};
use anyhow::{ensure, Result};
use diesel::prelude::*;

const PAGE_SIZE: usize = 20;

impl Store {
    pub fn list_papercut_hook_subscriptions(
        &mut self,
        project: &str,
        after: Option<&str>,
    ) -> Result<HookSubscriptionPage> {
        self.list_internal_hook_subscriptions(project, after)
    }

    pub fn list_internal_hook_subscriptions(
        &mut self,
        project: &str,
        after: Option<&str>,
    ) -> Result<HookSubscriptionPage> {
        ensure!(
            after.is_none_or(valid_name),
            "invalid hook subscription cursor"
        );
        let rows = subscriptions_for(&mut self.connection, project, after)?;
        let next_after = (rows.len() > PAGE_SIZE).then(|| rows[PAGE_SIZE - 1].id.clone());
        let subscriptions = rows
            .into_iter()
            .take(PAGE_SIZE)
            .map(Entry::report)
            .collect::<Result<_>>()?;
        Ok(HookSubscriptionPage {
            subscriptions,
            next_after,
            webhooks: Vec::new(),
        })
    }
}

#[derive(Queryable)]
struct Entry {
    id: String,
    revision: String,
    enabled: bool,
    retry_after: Option<String>,
    definition: String,
}

fn subscriptions_for(
    connection: &mut DbConnection,
    project: &str,
    after: Option<&str>,
) -> QueryResult<Vec<Entry>> {
    subscriptions::table
        .inner_join(
            revisions::table.on(revisions::project_id
                .eq(subscriptions::project_id)
                .and(revisions::hook_id.eq(subscriptions::hook_id))
                .and(revisions::revision.eq(subscriptions::revision))),
        )
        .filter(subscriptions::project_id.eq(project))
        .filter(subscriptions::hook_id.gt(after.unwrap_or("")))
        .order(subscriptions::hook_id)
        .limit((PAGE_SIZE + 1) as i64)
        .select((
            subscriptions::hook_id,
            subscriptions::revision,
            subscriptions::enabled,
            subscriptions::retry_after,
            revisions::definition,
        ))
        .load(connection)
}

impl Entry {
    fn report(self) -> Result<HookSubscriptionReport> {
        let hook: InternalHookRegistration = serde_json::from_str(&self.definition)?;
        let retry_after = self.retry_after.as_deref().map(str::parse).transpose()?;
        Ok(HookSubscriptionReport {
            id: self.id,
            revision: self.revision,
            enabled: self.enabled,
            retry_after,
            threshold: u64::try_from(hook.threshold)?,
            event: hook.event.name(),
            condition: hook.condition(),
            firing: if hook.per_event {
                "per_event"
            } else {
                "once_per_subject"
            },
            cooldown_seconds: hook.cooldown_seconds,
            actions: hook.action_names(),
            runner: hook.runner,
        })
    }
}
