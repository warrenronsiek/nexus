// @feature coordination
// @spec docs/features/coordination.md
use super::{is_bounded_path, BoundedPathIntents, ToolIntentExtractor, MAX_TOOL_PATH_INTENTS};
use crate::coordination::domain::{PathIntent, ToolPayload};
use std::path::{Component, Path, PathBuf};

pub(crate) struct ShellInvocation<'a> {
    pub command: &'a str,
    pub directory: Option<&'a str>,
}

pub(crate) fn shell_invocation<'a>(
    tool_name: &str,
    input: &'a ToolPayload,
) -> Option<ShellInvocation<'a>> {
    if !matches!(
        ToolIntentExtractor::for_tool(tool_name),
        ToolIntentExtractor::Shell
    ) {
        return None;
    }
    Some(ShellInvocation {
        command: super::shell_command(input.as_json())?,
        directory: input.first_string(&["workdir", "cwd"]),
    })
}

pub fn extract_path_intents(
    tool_name: &str,
    input: &ToolPayload,
    project_root: Option<&str>,
) -> Vec<PathIntent> {
    let project_root = project_root.filter(|root| is_bounded_path(root));
    let extractor = ToolIntentExtractor::for_tool(tool_name);
    BoundedPathIntents::normalize(extractor.extract(input.as_json()), project_root)
}

pub(crate) fn bounded_reported_intents(
    reported: &[PathIntent],
    root: Option<&str>,
) -> Vec<PathIntent> {
    BoundedPathIntents::normalize(
        reported
            .iter()
            .take(MAX_TOOL_PATH_INTENTS)
            .cloned()
            .collect(),
        root,
    )
}

pub(crate) fn canonical_claim_path(path: &str, project_root: Option<&str>) -> String {
    let path = Path::new(path);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else if let Some(root) = project_root {
        Path::new(root).join(path)
    } else {
        path.to_path_buf()
    };
    let normalized = PathBuf::from(normalize_path(&joined.to_string_lossy()));
    project_root
        .filter(|root| is_bounded_path(root))
        .and_then(|root| strip_project_root(&normalized, Path::new(root)))
        .map(|relative| normalize_path(&relative.to_string_lossy()))
        .unwrap_or_else(|| normalized.to_string_lossy().into_owned())
}

fn strip_project_root(target: &Path, root: &Path) -> Option<PathBuf> {
    if let Ok(relative) = target.strip_prefix(root) {
        return Some(relative.to_path_buf());
    }
    let canonical_root = std::fs::canonicalize(root).ok()?;
    let canonical_target = canonicalize_with_missing_suffix(target)?;
    canonical_target
        .strip_prefix(&canonical_root)
        .ok()
        .map(Path::to_path_buf)
}

fn canonicalize_with_missing_suffix(target: &Path) -> Option<PathBuf> {
    target.ancestors().find_map(|ancestor| {
        let resolved = std::fs::canonicalize(ancestor).ok()?;
        let suffix = target.strip_prefix(ancestor).ok()?;
        Some(if suffix.as_os_str().is_empty() {
            resolved
        } else {
            resolved.join(suffix)
        })
    })
}

fn normalize_path(path: &str) -> String {
    let mut result = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn symlinked_input_paths_strip_canonical_project_roots() {
        let temp = tempfile::tempdir().unwrap();
        let real_root = temp.path().join("real");
        let alias_root = temp.path().join("alias");
        std::fs::create_dir_all(&real_root).unwrap();
        std::os::unix::fs::symlink(&real_root, &alias_root).unwrap();
        let canonical_root = std::fs::canonicalize(&real_root).unwrap();
        let intents = extract_path_intents(
            "edit_file",
            &json!({"Path": alias_root.join("tracked.txt").to_string_lossy()}).into(),
            Some(&canonical_root.to_string_lossy()),
        );
        assert_eq!(intents.len(), 1);
        assert_eq!(intents[0].path, "tracked.txt");
    }

    #[test]
    fn native_shell_metadata_accepts_object_aliases_and_bare_commands() {
        for payload in [
            json!({"cmd":"rm shared.txt","workdir":"/repo"}),
            json!({"command":"rm shared.txt","cwd":"/repo"}),
            json!("rm shared.txt"),
        ] {
            let input = ToolPayload::from(payload);
            let invocation = shell_invocation("Bash", &input).unwrap();
            assert_eq!(invocation.command, "rm shared.txt");
            assert_eq!(
                extract_path_intents("Bash", &input, None)[0].path,
                "shared.txt"
            );
        }
        assert!(shell_invocation("Read", &json!({"cmd":"rm shared.txt"}).into()).is_none());
    }
}
