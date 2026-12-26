// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @boundary action-result-mapping: map bounded data from one typed result into the next action.
use crate::automation_input::{
    valid_name, validate_pointer, validate_schema, MAX_EVENT_BYTES, MAX_MANIFEST_BYTES,
};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultInputMapping {
    fields: BTreeMap<String, String>,
    input_schema: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultInputFailure {
    MissingPreviousResult,
    MissingResultField,
    InvalidResolvedInputs,
    ResolvedInputsTooLarge,
}

impl ResultInputMapping {
    pub(crate) fn new(fields: BTreeMap<String, String>, input_schema: String) -> Self {
        Self {
            fields,
            input_schema,
        }
    }

    pub(super) fn validate(&self, inputs: &Value) -> Result<()> {
        let inputs = inputs
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("result-bound action needs object inputs"))?;
        ensure!(
            !self.fields.is_empty() && self.fields.len() + inputs.len() <= 128,
            "invalid number of result-bound inputs"
        );
        for (field, pointer) in &self.fields {
            ensure!(
                valid_name(field) && !inputs.contains_key(field),
                "invalid or overlapping result-bound input"
            );
            validate_pointer(pointer)?;
        }
        ensure!(
            self.input_schema.len() <= MAX_MANIFEST_BYTES,
            "result mapping schema exceeds its byte limit"
        );
        validate_schema(&self.input_schema)?;
        Ok(())
    }

    pub(crate) fn resolve(
        &self,
        inputs: Value,
        previous: Option<&Value>,
    ) -> Result<Result<Value, ResultInputFailure>> {
        let Some(previous) = previous else {
            return Ok(Err(ResultInputFailure::MissingPreviousResult));
        };
        let Some(value) = self.map_fields(inputs, previous) else {
            return Ok(Err(ResultInputFailure::MissingResultField));
        };
        if serde_json::to_vec(&value)?.len() > MAX_EVENT_BYTES {
            return Ok(Err(ResultInputFailure::ResolvedInputsTooLarge));
        }
        let schema = validate_schema(&self.input_schema)?;
        Ok(if schema.is_valid(&value) {
            Ok(value)
        } else {
            Err(ResultInputFailure::InvalidResolvedInputs)
        })
    }

    fn map_fields(&self, mut inputs: Value, previous: &Value) -> Option<Value> {
        let fields = inputs.as_object_mut()?;
        for (field, pointer) in &self.fields {
            fields.insert(field.clone(), previous.pointer(pointer)?.clone());
        }
        Some(inputs)
    }
}
