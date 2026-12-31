// @feature hooks
// @spec docs/features/hooks.md
// @entrypoint domain_event_catalog
use super::{
    Condition, CountField, DomainEvent, DomainTransition, Firing, PapercutTransition, SubjectField,
};
use serde::Serialize;

#[derive(Serialize)]
pub struct DomainEventCatalog {
    events: Vec<DomainEventDefinition>,
}

#[derive(Serialize)]
struct DomainEventDefinition {
    event: &'static str,
    version: u8,
    condition_types: &'static [&'static str],
    firing_policies: &'static [&'static str],
    count_field: CountField,
    subject_field: SubjectField,
    payload_schema: schemars::Schema,
    condition_schema: schemars::Schema,
    firing_schema: schemars::Schema,
}

pub fn domain_event_catalog() -> DomainEventCatalog {
    let events = DomainEvent::ALL
        .iter()
        .map(|event| {
            let legacy = *event == DomainEvent::PapercutUpvoteCountChanged;
            let payload_schema = if legacy {
                schemars::schema_for!(PapercutTransition)
            } else {
                schemars::schema_for!(DomainTransition)
            };
            DomainEventDefinition {
                event: event.name(),
                version: 1,
                condition_types: if legacy {
                    &["threshold_crossing"]
                } else {
                    &["event", "threshold_crossing", "elapsed"]
                },
                firing_policies: if legacy {
                    &["once_per_subject"]
                } else {
                    &["once_per_subject", "per_event"]
                },
                count_field: event.count_field(),
                subject_field: event.subject_field(),
                payload_schema,
                condition_schema: schemars::schema_for!(Condition),
                firing_schema: schemars::schema_for!(Firing),
            }
        })
        .collect();
    DomainEventCatalog { events }
}
