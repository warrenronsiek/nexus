// @feature execution
// @spec docs/features/execution.md
// @boundary structured-process-output: read an owned file descriptor into a bounded validated JSON result.
use crate::{
    automation_input::validate_schema,
    execution::{evidence::RESULT_BYTES, Capability, PolicySnapshot},
};
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::{
    ffi::OsStr,
    io::{Read, Seek},
    path::Path,
};

pub(super) struct ResultFile {
    file: tempfile::NamedTempFile,
    schema: jsonschema::Validator,
}

impl ResultFile {
    pub(super) fn prepare(
        snapshot: &PolicySnapshot,
        capability: &Capability,
        project: &Path,
    ) -> Result<Option<Self>> {
        capability
            .result_schema
            .as_ref()
            .map(|schema| {
                let pinned = snapshot
                    .assets
                    .get(schema)
                    .context("result schema was not pinned")?;
                Ok(Self {
                    schema: validate_schema(pinned)?,
                    file: tempfile::Builder::new()
                        .prefix(".nexus-result-")
                        .tempfile_in(project)?,
                })
            })
            .transpose()
    }

    pub(super) fn name(&self) -> &OsStr {
        self.file
            .path()
            .file_name()
            .expect("temporary result has a filename")
    }

    pub(super) fn read(mut self) -> Result<Value> {
        let file = self.file.as_file_mut();
        file.rewind()?;
        let mut bytes = Vec::new();
        file.take((RESULT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        validate_result(&bytes, &self.schema)
    }
}

fn validate_result(bytes: &[u8], schema: &jsonschema::Validator) -> Result<Value> {
    ensure!(
        bytes.len() <= RESULT_BYTES,
        "execution result exceeds size limit"
    );
    let value: Value = serde_json::from_slice(bytes)?;
    ensure!(
        value.is_object() && schema.is_valid(&value),
        "execution result did not match its local object schema"
    );
    ensure!(
        serde_json::to_vec(&value)?.len() <= RESULT_BYTES,
        "encoded execution result exceeds size limit"
    );
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bounded_schema_valid_objects_are_results() {
        let schema = validate_schema(
            r#"{"type":"object","required":["verified"],"properties":{"verified":{"type":"boolean"}},"additionalProperties":false}"#,
        )
        .unwrap();
        let result = validate_result(br#"{"verified":true}"#, &schema).unwrap();
        assert_eq!(result["verified"], true);
        for invalid in [
            br#"{"verified":"true"}"#.as_slice(),
            b"null",
            b"ordinary process output",
        ] {
            assert!(validate_result(invalid, &schema).is_err());
        }
        assert!(validate_result(&vec![b' '; RESULT_BYTES + 1], &schema).is_err());
    }
}
