// @feature hooks
// @spec docs/features/hooks.md
// @entrypoint domain_event_catalog
use super::{Condition, Firing, PapercutTransition, PAPERCUT_SOURCE};
use serde::Serialize;

#[derive(Serialize)]
pub struct DomainEventCatalog {
    events: Vec<DomainEventDefinition>,
}

#[derive(Serialize)]
struct DomainEventDefinition {
    event: &'static str,
    version: u8,
    payload_schema: schemars::Schema,
    condition_schema: schemars::Schema,
    firing_schema: schemars::Schema,
}

pub fn domain_event_catalog() -> DomainEventCatalog {
    DomainEventCatalog {
        events: vec![DomainEventDefinition {
            event: PAPERCUT_SOURCE,
            version: 1,
            payload_schema: schemars::schema_for!(PapercutTransition),
            condition_schema: schemars::schema_for!(Condition),
            firing_schema: schemars::schema_for!(Firing),
        }],
    }
}
