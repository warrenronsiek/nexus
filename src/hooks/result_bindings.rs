// @feature hooks
// @spec docs/features/hooks.md
// @feature execution
// @spec docs/features/execution.md
// @boundary resolved-hook-inputs: assemble typed queue intents from bounded preview JSON.
use super::{Action, PreviewAction};
use crate::execution::{LocalPolicyRoutes, QueueAction, ResultInputMapping};
use anyhow::Result;
use std::collections::BTreeMap;

pub(super) type Bindings = BTreeMap<usize, ResultInputMapping>;

pub(super) fn compile_result_mappings(
    policy: &LocalPolicyRoutes,
    source: &str,
    actions: &[Action],
) -> Result<Bindings> {
    let mut bindings = Bindings::new();
    for (index, pair) in actions.windows(2).enumerate() {
        let [previous, target] = pair else {
            unreachable!("windows produce adjacent action pairs")
        };
        let fields = target.previous_inputs();
        if !fields.is_empty() {
            let binding = policy.previous_result_mapping(
                source,
                (&previous.capability, &previous.project),
                (&target.capability, &target.project),
                fields,
            )?;
            bindings.insert(index + 1, binding);
        }
    }
    Ok(bindings)
}

impl PreviewAction {
    pub(super) fn queue_action(
        self,
        revision: &str,
        result_mapping: Option<ResultInputMapping>,
    ) -> QueueAction {
        QueueAction {
            capability: self.capability,
            project: self.project,
            policy_revision: revision.into(),
            inputs: serde_json::Value::Object(self.inputs.into_iter().collect()),
            result_mapping,
        }
    }
}
