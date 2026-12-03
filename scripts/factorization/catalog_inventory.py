# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-inventory-contract: normalize Git paths and policy records.
"""Account for repository inputs before extraction or classification."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess

PATH_SELECTORS = ("path", "prefix", "basename", "basename_prefix", "suffix")
CORPORA = {"production", "test", "tooling", "schema", "configuration"}
POLICY_DISPOSITIONS = {"binary", "data", "documentation", "generated", "private", "vendor"}


def matches(path: str, selector: dict) -> bool:
    relative = PurePosixPath(path)
    if "prefix" in selector:
        return path.startswith(selector["prefix"])
    if "basename_prefix" in selector:
        return relative.name.startswith(selector["basename_prefix"])
    values = {"path": path, "basename": relative.name, "suffix": relative.suffix}
    return any(selector.get(key) == value for key, value in values.items())


def validate_selector(rule: dict) -> None:
    keys = [key for key in PATH_SELECTORS if key in rule]
    if len(keys) != 1:
        raise ValueError(f"selector requires exactly one of {', '.join(PATH_SELECTORS)}")
    key = keys[0]
    value = rule[key]
    if (
        not isinstance(value, str)
        or not value
        or PurePosixPath(value).is_absolute()
        or ".." in PurePosixPath(value).parts
        or key == "prefix" and not value.endswith("/")
        or key in {"basename", "basename_prefix", "suffix"} and "/" in value
    ):
        raise ValueError(f"invalid {key} selector {value!r}")


def git_paths(root: Path, *args: str) -> list[str]:
    completed = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z", *args],
        check=True,
        stdout=subprocess.PIPE,
    )
    return [os.fsdecode(value) for value in completed.stdout.split(b"\0") if value]


def repository_paths(root: Path, dispositions: list[dict]) -> dict[str, tuple[str, str]]:
    results = {
        path: ("working", "")
        for path in git_paths(root, "--others", "--exclude-standard")
    }
    for entry in git_paths(root, "--cached", "--stage"):
        info, path = entry.split("\t", 1)
        mode = info.split()[0]
        results[path] = ("tracked", mode)
    for path in git_paths(root, "--others", "--ignored", "--exclude-standard", "--directory"):
        if not path.endswith("/") or any(matches(path, rule) for rule in dispositions):
            results.setdefault(path, ("ignored", ""))
            continue
        # Git can collapse an ignored directory. Recover its contents when
        # the inventory has no policy permitting a boundary at that directory.
        for child in git_paths(root, "--others", "--ignored", "--exclude-standard", "--", path):
            results.setdefault(child, ("ignored", ""))
    return results


def language_of(path: str, languages: dict) -> str | None:
    relative = PurePosixPath(path)
    return languages.get(relative.name, languages.get(relative.suffix))


def corpus_of(path: str, language: str | None, policy: dict) -> str:
    for rule in policy.get("corpora", []):
        if matches(path, rule):
            return rule["corpus"]
    return policy.get("language_corpora", {}).get(language, "production")


def excluded(rule: dict, row: dict) -> dict:
    return {
        **row,
        "disposition": rule["disposition"],
        "reason": rule["reason"],
        "rule": rule["id"],
        "corpus": rule.get("corpus", row["corpus"]),
    }


def special_file(root: Path, relative: str, mode: str) -> tuple[str, str] | None:
    if mode == "160000":
        return "submodule", "Git submodule contents belong to their own repository"
    path = root / relative
    if any((root / ancestor).is_symlink() for ancestor in PurePosixPath(relative).parents):
        return "symlink", "A path ancestor is a symbolic link"
    return working_file_type(path)


def working_file_type(path: Path) -> tuple[str, str] | None:
    try:
        file_mode = path.lstat().st_mode
    except FileNotFoundError:
        return "deleted", "Tracked path is absent in the working tree"
    if stat.S_ISLNK(file_mode):
        return "symlink", "Symbolic links are inventoried without following their targets"
    if not stat.S_ISREG(file_mode):
        return "unsupported", "Path has no regular file contents"
    return None


def content_disposition(contents: bytes, language: str | None) -> tuple[str, str, str]:
    try:
        contents.decode("utf-8")
    except UnicodeDecodeError:
        disposition = "unsupported" if language else "binary"
        return disposition, "File does not contain UTF-8 source", "file-encoding"
    if b"\x00" in contents:
        disposition = "unsupported" if language else "binary"
        return disposition, "File contains a binary NUL byte", "file-encoding"
    if language:
        return "analyzed", "First-party source and behavioral configuration", "language-adapter"
    return "unsupported", "Text file has no declared language or exclusion", "unrecognized-text"


def inventory_item(root: Path, path: str, source: str, mode: str, policy: dict) -> dict:
    language = language_of(path, policy["languages"])
    row = {
        "path": path,
        "language": language,
        "corpus": corpus_of(path, language, policy),
        "source": source,
        "sha256": None,
        "bytes": None,
    }
    rule = next((rule for rule in policy.get("dispositions", []) if matches(path, rule)), None)
    if rule and (rule["disposition"] == "private" or path.endswith("/")):
        return excluded(rule, row)
    if special := special_file(root, path, mode):
        disposition, reason = special
        return {**row, "disposition": disposition, "reason": reason, "rule": "git-file-type"}
    contents = (root / path).read_bytes()
    row.update(bytes=len(contents), sha256=hashlib.sha256(contents).hexdigest())
    if rule:
        return excluded(rule, row)
    disposition, reason, rule_id = content_disposition(contents, language)
    return {**row, "disposition": disposition, "reason": reason, "rule": rule_id}


def validate_inventory_policy(policy: dict) -> None:
    if policy.get("roots", ["."]) != ["."]:
        raise ValueError("Inventory must cover the complete repository root")
    seen: set[str] = set()
    for rule in policy.get("dispositions", []):
        validate_selector(rule)
        rule_id = rule.get("id", "")
        if not rule_id or rule_id in seen:
            raise ValueError(f"Inventory rule has an empty or duplicate ID {rule_id!r}")
        if not rule.get("reason") or rule.get("disposition") not in POLICY_DISPOSITIONS:
            raise ValueError(f"Inventory rule {rule_id!r} requires an explicit exclusion and reason")
        if "corpus" in rule and rule["corpus"] not in CORPORA:
            raise ValueError(f"Inventory rule {rule_id!r} specifies an unregistered corpus")
        seen.add(rule_id)
    for rule in policy.get("corpora", []):
        validate_selector(rule)
        if rule.get("corpus") not in CORPORA:
            raise ValueError(f"Unknown corpus in {rule!r}")


def is_rust_test_file(path: str) -> bool:
    relative = PurePosixPath(path)
    return (
        relative.parts[0] == "src"
        and relative.suffix == ".rs"
        and ("tests" in relative.parts or re.search(r"(?:^test_|_tests$)", relative.stem) is not None)
    )


def inventory(root: Path, config: dict) -> list[dict]:
    """Read the index and working paths, expanding only unclassified ignore boundaries."""
    policy = config["inventory"]
    validate_inventory_policy(policy)
    paths = repository_paths(root, policy.get("dispositions", []))
    rows = [
        inventory_item(root, path, source, mode, policy)
        for path, (source, mode) in sorted(paths.items())
    ]
    for row in rows:
        if is_rust_test_file(row["path"]):
            row["corpus"] = "test"
    return rows
