// @feature execution
// @spec docs/features/execution.md
// @feature hooks
// @spec docs/features/hooks.md
// @boundary automation-input: bounded manifest assets and JSON Schema declarations.
use crate::config::read_bounded_config_file;
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

pub(crate) const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_EVENT_BYTES: usize = 64 * 1024;
const MAX_SCHEMA_DEPTH: usize = 32;
pub(crate) const MAX_ASSET_BYTES: usize = 256 * 1024;
const MAX_TOTAL_ASSET_BYTES: usize = 1024 * 1024;
const JSON_SCHEMA_DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";

pub(crate) struct ManifestAssets<'a> {
    directory: &'a Path,
    pub(crate) contents: BTreeMap<PathBuf, String>,
    total_bytes: usize,
}

impl<'a> ManifestAssets<'a> {
    pub(crate) fn new(directory: &'a Path) -> Self {
        Self {
            directory,
            contents: BTreeMap::new(),
            total_bytes: 0,
        }
    }

    pub(crate) fn read(&mut self, reference: &Path) -> Result<&str> {
        use std::collections::btree_map::Entry;
        match self.contents.entry(reference.to_path_buf()) {
            Entry::Occupied(asset) => Ok(asset.into_mut()),
            Entry::Vacant(asset) => {
                check_asset_reference(reference)?;
                let resolved = self
                    .directory
                    .join(reference)
                    .canonicalize()
                    .context("locate manifest asset")?;
                ensure!(
                    resolved.starts_with(self.directory),
                    "asset escapes the manifest directory"
                );
                let remaining = MAX_TOTAL_ASSET_BYTES - self.total_bytes;
                let contents = read_bounded_config_file(&resolved, remaining.min(MAX_ASSET_BYTES))?;
                self.total_bytes += contents.len();
                Ok(asset.insert(contents))
            }
        }
    }
}

pub(crate) fn check_asset_reference(reference: &Path) -> Result<()> {
    ensure!(
        reference
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
        "asset needs a relative path beneath the manifest directory"
    );
    Ok(())
}

pub(crate) fn validate_schema(source: &str) -> Result<jsonschema::Validator> {
    let schema: Value = serde_json::from_str(source).context("parse input JSON Schema")?;
    ensure!(schema.is_object(), "input schema must be an object");
    if let Some(draft) = schema.get("$schema") {
        ensure!(
            draft.as_str() == Some(JSON_SCHEMA_DRAFT),
            "unsupported input schema draft"
        );
    }
    check_schema_tree(&schema, 0)?;
    jsonschema::draft202012::new(&schema)
        .map_err(|error| anyhow::anyhow!("invalid input schema at {}", error.schema_path))
}

fn check_schema_tree(value: &Value, depth: usize) -> Result<()> {
    ensure!(
        depth <= MAX_SCHEMA_DEPTH,
        "input schema nesting limit exceeded"
    );
    match value {
        Value::Object(fields) => {
            for (name, child) in fields {
                ensure!(
                    !matches!(name.as_str(), "$ref" | "$dynamicRef" | "$recursiveRef"),
                    "references are unsupported in capability input schemas"
                );
                check_schema_tree(child, depth + 1)?;
            }
        }
        Value::Array(items) => {
            for child in items {
                check_schema_tree(child, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn valid_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|part| part.is_ascii_alphanumeric() || b"_.-".contains(&part))
}

pub(crate) fn validate_pointer(pointer: &str) -> Result<()> {
    ensure!(
        pointer.len() <= 1024
            && (pointer.is_empty() || pointer.starts_with('/'))
            && pointer
                .split('~')
                .skip(1)
                .all(|part| part.starts_with(['0', '1'])),
        "invalid JSON Pointer"
    );
    Ok(())
}
