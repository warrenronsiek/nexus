# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-relationships: convert parser reference evidence to portable graph records
"""Collect typed references and resolve only targets supported by static evidence."""

from __future__ import annotations

import builtins
import posixpath
import re
import sys
from collections import defaultdict
from dataclasses import dataclass, replace
from pathlib import PurePosixPath
from typing import Callable, Mapping, Protocol, Sequence

from tree_sitter import Node

from .extract_language import CALL_NODES, IMPORT_NODES


class Source(Protocol):
    path: str
    language: str

    def text(self, node: Node) -> str: ...
    def span(self, node: Node) -> tuple[int, int]: ...
    def line_at(self, byte: int) -> int: ...


@dataclass(frozen=True)
class Reference:
    source: str
    path: str
    language: str
    line: int
    byte: int
    kind: str
    expression: str
    alias: str | None = None

    def edge(self, target: str | None, status: str) -> dict[str, object]:
        return {
            "source": self.source, "target": target, "kind": self.kind, "status": status,
            "path": self.path, "line": self.line, "byte": self.byte, "expression": self.expression,
        }


def field_text(source: Source, node: Node, name: str) -> str | None:
    child = node.child_by_field_name(name)
    return source.text(child) if child is not None else None


def unquote(value: str) -> str:
    return value[1:-1] if len(value) > 1 and value[0] == value[-1] and value[0] in "'\"`" else value


def qualified(prefix: str, suffix: str, separator: str) -> str:
    return separator.join(part for part in (prefix, suffix) if part)


def rust_imports(source: Source, node: Node, prefix: str = "") -> list[tuple[str, str | None]]:
    if node.type == "scoped_use_list":
        path = field_text(source, node, "path") or ""
        children = node.child_by_field_name("list")
        return rust_imports(source, children, qualified(prefix, path, "::")) if children is not None else []
    if node.type == "use_list":
        return [value for child in node.named_children for value in rust_imports(source, child, prefix)]
    return rust_import_leaf(source, node, prefix)


def rust_import_leaf(source: Source, node: Node, prefix: str) -> list[tuple[str, str | None]]:
    alias = field_text(source, node, "alias")
    name = field_text(source, node, "path") if alias else source.text(node)
    if not name:
        return []
    if name == "self" and prefix:
        return [(prefix, alias or prefix.rsplit("::", 1)[-1])]
    expression = qualified(prefix, name, "::")
    return [(expression, alias or name.rsplit("::", 1)[-1])]


def python_imports(source: Source, node: Node) -> list[tuple[str, str | None]]:
    module = node.child_by_field_name("module_name")
    prefix = source.text(module) if module is not None else ""
    result: list[tuple[str, str | None]] = []
    for child in node.named_children:
        if child == module:
            continue
        name = field_text(source, child, "name") if child.type == "aliased_import" else source.text(child)
        alias = field_text(source, child, "alias")
        if name:
            separator = "" if prefix.endswith(".") else "."
            result.append((qualified(prefix, name, separator), alias or name.split(".")[0]))
    return result


ECMASCRIPT = frozenset({"javascript", "typescript", "tsx"})


def ecmascript_aliases(source: Source, node: Node, path: str) -> list[tuple[str, str | None]]:
    if node.type == "named_imports":
        named = [(field_text(source, item, "name"), field_text(source, item, "alias")) for item in node.named_children]
        return [(f"{path}#{name}", alias or name) for name, alias in named if name]
    if node.type in {"identifier", "namespace_import"}:
        name = source.text(node.named_children[-1] if node.named_children else node)
        return [(path, name)]
    return []


def ecmascript_imports(source: Source, node: Node) -> list[tuple[str, str | None]]:
    path = field_text(source, node, "source")
    if not path:
        return []
    path = unquote(path)
    result: list[tuple[str, str | None]] = [(path, None)]
    clause = next((child for child in node.named_children if child.type == "import_clause"), None)
    if clause is None:
        return result
    for child in clause.named_children:
        result.extend(ecmascript_aliases(source, child, path))
    return result


def rust_statement_imports(source: Source, node: Node) -> list[tuple[str, str | None]]:
    child = node.child_by_field_name("argument")
    return rust_imports(source, child) if child is not None else []


def elm_imports(source: Source, node: Node) -> list[tuple[str, str | None]]:
    name = field_text(source, node, "moduleName")
    clause = node.child_by_field_name("asClause")
    alias = field_text(source, clause, "name") if clause is not None else None
    return [(name, alias or name)] if name else []


def kotlin_imports(source: Source, node: Node) -> list[tuple[str, str | None]]:
    name = next((source.text(item) for item in node.named_children if item.type in {"identifier", "qualified_identifier"}), None)
    alias = next((source.text(item.named_children[0]) for item in node.named_children if item.type == "import_alias" and item.named_children), None)
    return [(name, alias or name.rsplit(".", 1)[-1])] if name else []


IMPORT_EXTRACTORS = {
    "rust": rust_statement_imports, "python": python_imports, "elm": elm_imports, "kotlin": kotlin_imports,
    **dict.fromkeys(ECMASCRIPT, ecmascript_imports),
}


def direct_call_text(source: Source, node: Node) -> str | None:
    for key in ("function", "target", "name"):
        target = node.child_by_field_name(key)
        if target is not None:
            return source.text(target)
    if source.language == "kotlin" and node.named_children:
        return source.text(node.named_children[0])
    return None


DB_WRITES = frozenset({"insert_into", "insert_or_ignore_into", "replace_into", "update", "delete"})
DB_READS = frozenset({"load", "get_result", "get_results", "first", "find", "select", "count", "filter"})
SQL_DECLARATIONS = frozenset({"create_table", "create_view", "create_materialized_view"})
SQL_WRITES = frozenset({"insert", "update", "delete", "truncate", "merge"})
SQL_DDL = frozenset({"alter_table", "drop_table", "create_index", "drop_index", "create_trigger"})


def db_node_name(source: Source, node: Node) -> str:
    text = source.text(node).strip()
    return unquote(text) if text.startswith(('"', "`")) else text.lower()


def sql_relation_kind(node: Node, parent: Node) -> str | None:
    if parent.type in SQL_DECLARATIONS:
        first_object = next((child for child in parent.named_children if child.type == "object_reference"), None)
        return "resource" if node == first_object else None
    if parent.type in {"column_definition", "foreign_key", "column_constraint"} | SQL_DDL:
        return "schema_references"
    if parent.type in SQL_WRITES:
        return "writes"
    return sql_relation_access(parent)


def sql_relation_access(parent: Node) -> str | None:
    if parent.type not in {"from", "relation"}:
        return None
    surrounding = parent.parent
    if surrounding is not None:
        if surrounding.type == "update" or any(child.type == "delete" for child in surrounding.named_children):
            return "writes"
    return "reads"


def sql_references(source: Source, node: Node) -> list[tuple[str, str]]:
    parent = node.parent
    if node.type != "object_reference" or parent is None:
        return []
    kind = sql_relation_kind(node, parent)
    return [(kind, db_node_name(source, node))] if kind else []


RUST_TABLE = re.compile(r"\b([a-z][a-z_\d]*)\s*::\s*(?:table|dsl\b)")
RUST_TABLE_DECLARATION = re.compile(r"^(?:\s*(?://[^\n]*\n|#\s*\[[^\]]*\]))*\s*\{\s*([a-z][a-z_\d]*)\s*\(")
RUST_WRITE_RECEIVER = re.compile(r"\b(?:" + "|".join(sorted(DB_WRITES)) + r")\s*\(")


def diesel_declaration(source: Source, node: Node) -> list[tuple[str, str]]:
    name = field_text(source, node, "macro")
    if name not in {"diesel::table", "table"}:
        return []
    token_tree = next((child for child in node.named_children if child.type == "token_tree"), None)
    declaration = RUST_TABLE_DECLARATION.match(source.text(token_tree)) if token_tree is not None else None
    return [("resource", declaration[1])] if declaration else []


def diesel_write(source: Source, node: Node) -> list[tuple[str, str]]:
    arguments = node.child_by_field_name("arguments")
    if arguments is None or not arguments.named_children:
        return []
    first = source.text(arguments.named_children[0])
    target = RUST_TABLE.search(first)
    return [("writes", target[1] if target else first)]


def diesel_read(source: Source, node: Node) -> list[tuple[str, str]]:
    function = node.child_by_field_name("function")
    if function is None or function.type != "field_expression":
        return []
    operation = field_text(source, function, "field") or ""
    receiver = field_text(source, function, "value") or ""
    if operation in DB_READS and not RUST_WRITE_RECEIVER.search(receiver):
        match = RUST_TABLE.search(receiver)
        return [("reads", match[1])] if match else []
    return []


def rust_state(source: Source, node: Node, callee: str | None) -> list[tuple[str, str]]:
    if node.type == "macro_invocation":
        return diesel_declaration(source, node)
    if not callee:
        return []
    simple = callee.rsplit("::", 1)[-1]
    if simple in DB_WRITES:
        return diesel_write(source, node)
    if simple == "sql_query":
        return [("state_unknown", "raw SQL query")]
    return diesel_read(source, node)


def rust_type_reference(source: Source, node: Node) -> str | None:
    parent = node.parent
    if node.type not in {"type_identifier", "scoped_type_identifier"} or parent is None:
        return None
    if parent.type in {"scoped_type_identifier", "type_parameter", "type_parameters"}:
        return None
    return None if parent.child_by_field_name("name") == node else source.text(node)


Position = tuple[str, str, str, int, int]


def rust_evidence(source: Source, node: Node, callee: str | None, position: Position) -> list[Reference]:
    if node.type == "mod_item" and node.child_by_field_name("body") is None:
        child = field_text(source, node, "name")
        return [Reference(*position, "imports", f"self::{child}")] if child else []
    refs = [Reference(*position, kind, text) for kind, text in rust_state(source, node, callee)]
    if type_reference := rust_type_reference(source, node):
        refs.append(Reference(*position, "type_uses", type_reference))
    return refs


def node_references(source: Source, node: Node, owner: str) -> list[Reference]:
    start = source.span(node)[0]
    position = (owner, source.path, source.language, source.line_at(start), start)
    if node.type in IMPORT_NODES.get(source.language, ()):
        return [Reference(*position, "imports", name, alias) for name, alias in IMPORT_EXTRACTORS[source.language](source, node)]
    callee = direct_call_text(source, node) if node.type == CALL_NODES.get(source.language) else None
    refs = [Reference(*position, "calls", callee)] if callee else []
    if source.language == "rust":
        refs.extend(rust_evidence(source, node, callee, position))
    if source.language == "sql":
        refs.extend(Reference(*position, kind, text) for kind, text in sql_references(source, node))
    return refs


def rust_path(path: str) -> str:
    directory, *parts = PurePosixPath(path).with_suffix("").parts
    if directory == "src":
        return rust_source_module(parts)
    if directory in {"tests", "examples"} and parts:
        return rust_module(f"{directory}:{parts[0]}", parts[1:])
    return rust_module(f"target:{directory}", parts)


def rust_module(namespace: str, parts: Sequence[str]) -> str:
    members = parts[:-1] if parts and parts[-1] in {"lib", "main", "mod"} else parts
    return "::".join((namespace, *members))


def rust_source_module(parts: list[str]) -> str:
    if parts[0] == "main":
        return rust_module("bin:main", parts[1:])
    if len(parts) > 1 and parts[0] == "bin":
        return rust_module(f"bin:{parts[1]}", parts[2:])
    return rust_module("crate", parts)


def python_path(path: str) -> str:
    parts = PurePosixPath(path).with_suffix("").parts
    return ".".join(parts[:-1] if parts[-1] == "__init__" else parts)


def module_names(path: str, language: str) -> set[str]:
    if language == "rust":
        return {rust_path(path)}
    if language == "python":
        return {python_path(path)}
    if language in ECMASCRIPT:
        no_suffix = PurePosixPath(path).with_suffix("").as_posix()
        result = {path, no_suffix}
        if language in {"typescript", "tsx"}:
            result.add(f"{no_suffix}.js")
        if no_suffix.endswith("/index"):
            result.add(no_suffix.removesuffix("/index"))
        return result
    if language == "elm":
        parts = PurePosixPath(path).with_suffix("").parts
        boundary = max((i for i, part in enumerate(parts) if part in {"src", "tests"}), default=-1)
        return {".".join(parts[boundary + 1:])}
    return set()


CALLABLE = frozenset({"function", "method", "closure", "binding", "type"})
RESOURCE_KINDS = frozenset({"reads", "writes", "schema_references", "state_unknown"})
TARGET_KINDS = {"calls": CALLABLE, "type_uses": frozenset({"type", "implementation"})}


class Relationships:
    def __init__(
        self, units: Sequence[Mapping[str, object]], references: Sequence[Reference], cargo_library: str | None,
    ) -> None:
        self.cargo_library = cargo_library
        self.units = {str(unit["id"]): unit for unit in units}
        self.modules: dict[tuple[str, str], set[str]] = defaultdict(set)
        self.symbols: dict[tuple[str, str], set[str]] = defaultdict(set)
        self.names: dict[tuple[str, str, str], set[str]] = defaultdict(set)
        self.imports: dict[tuple[str, str], set[str]] = defaultdict(set)
        self.resources: dict[str, list[Reference]] = defaultdict(list)
        for unit in units:
            self.index_unit(unit)
        for ref in references:
            if ref.kind == "resource":
                self.resources[f"db.{ref.expression}"].append(ref)
            if ref.kind == "imports" and ref.alias and ref.alias != "*":
                self.imports[(ref.source, ref.alias)].add(ref.expression)

    def index_unit(self, unit: Mapping[str, object]) -> None:
        path, language, symbol = (str(unit[key]) for key in ("path", "language", "symbol"))
        identity, kind = str(unit["id"]), str(unit["kind"])
        modules = module_names(path, language)
        if kind == "file":
            for module in modules:
                self.modules[(language, module)].add(identity)
            return
        self.names[(language, path, symbol.rsplit("::", 1)[-1])].add(identity)
        separator = "::" if language == "rust" else "#" if language in ECMASCRIPT else "."
        for module in modules:
            name = symbol.replace("::", separator)
            self.symbols[(language, qualified(module, name, separator))].add(identity)

    def module_or_symbol(self, language: str, expression: str) -> set[str]:
        return self.symbols.get((language, expression), set()) | self.modules.get((language, expression), set())

    def direct(self, ref: Reference) -> set[str]:
        if ref.language == "rust":
            return self.module_or_symbol("rust", self.rust_reference_path(ref))
        if ref.language == "python" and ref.expression.startswith("."):
            absolute = ref.expression.lstrip(".")
            levels = len(ref.expression) - len(absolute)
            current = python_path(ref.path).split(".")
            return self.module_or_symbol("python", ".".join(current[:-levels] + [absolute]))
        if ref.language in ECMASCRIPT and ref.expression.startswith("."):
            target = posixpath.normpath(posixpath.join(posixpath.dirname(ref.path), ref.expression))
            return set().union(*(self.module_or_symbol(language, target) for language in ECMASCRIPT))
        return self.module_or_symbol(ref.language, ref.expression)

    def rust_reference_path(self, ref: Reference) -> str:
        current = rust_path(ref.path)
        name = ref.expression
        root = current.split("::", 1)[0]
        head, _, tail = name.partition("::")
        if head == "crate":
            return qualified(root, tail, "::")
        if head == self.cargo_library:
            return qualified("crate", tail, "::")
        while name.startswith("super::"):
            current = current.rsplit("::", 1)[0]
            name = name.removeprefix("super::")
        return qualified(current, name.removeprefix("self::"), "::")

    def ancestor_ids(self, owner: str | None) -> list[str]:
        ancestors: list[str] = []
        while owner:
            ancestors.append(owner)
            parent = self.units[owner]["parent"]
            owner = str(parent) if parent is not None else None
        return ancestors

    def scoped_aliases(self, ref: Reference, name: str) -> set[str]:
        return next((self.imports[(owner, name)] for owner in self.ancestor_ids(ref.source)
                     if (owner, name) in self.imports), set())

    def local_call(self, ref: Reference) -> set[str]:
        candidates = self.names.get((ref.language, ref.path, ref.expression), set())
        ancestors = set(self.ancestor_ids(ref.source))
        return {
            candidate for candidate in candidates
            if self.units[candidate]["kind"] in CALLABLE and self.units[candidate]["parent"] in ancestors
        }

    def resource_edge(self, ref: Reference) -> tuple[set[str], str]:
        expression = ref.expression
        aliases = self.scoped_aliases(ref, expression)
        names = {expression} | {alias.rsplit("::", 1)[-1] for alias in aliases}
        targets = {f"db.{name}" for name in names if f"db.{name}" in self.resources}
        return targets, resolution(targets)

    def relationship(self, ref: Reference) -> tuple[set[str], str]:
        if ref.kind in RESOURCE_KINDS:
            return self.resource_edge(ref)
        targets = self.direct(ref)
        if ref.kind == "calls":
            targets |= self.local_call(ref)
        targets = self.valid_targets(ref.kind, targets)
        if targets:
            return targets, resolution(targets)
        return self.via_import(ref)

    def valid_targets(self, kind: str, targets: set[str]) -> set[str]:
        accepted = TARGET_KINDS.get(kind)
        return {target for target in targets if self.units[target]["kind"] in accepted} if accepted else targets

    def via_import(self, ref: Reference) -> tuple[set[str], str]:
        separator = "." if ref.language != "rust" else "::"
        aliases = expand_aliases(ref, separator, self.scoped_aliases(ref, ref.expression.split(separator)[0]))
        targets = self.valid_targets(ref.kind, set().union(*(self.direct(replace(ref, expression=alias)) for alias in aliases)))
        if targets:
            return targets, resolution(targets)
        for name in sorted(aliases | {ref.expression}):
            if self.external_target(ref, name):
                return {f"external:{ref.language}:{name}"}, "external"
        return set(), "unresolved"

    def external_target(self, ref: Reference, name: str) -> bool:
        if ref.language == "rust" and name.split("::", 1)[0] == self.cargo_library:
            return False
        return external_name(ref, name, self.modules)


def resolution(targets: set[str]) -> str:
    return {0: "unresolved", 1: "resolved"}.get(len(targets), "possible")


def expand_aliases(ref: Reference, separator: str, aliases: set[str]) -> set[str]:
    if ref.kind == "imports":
        return set()
    _, marker, remaining = ref.expression.partition(separator)
    if ref.language in ECMASCRIPT and marker:
        return {f"{alias}#{remaining}" for alias in aliases}
    return {qualified(alias, remaining, separator) for alias in aliases}


PYTHON_EXTERNAL = frozenset(sys.stdlib_module_names) | frozenset(dir(builtins))
RUST_EXTERNAL = frozenset({"std", "core", "alloc"})
SHELL_STATIC = frozenset({"test", "echo", "printf", "cd", "command", "type", "set", "export", "local", "read", "exit", "return", "source", ".", ":", "true", "false"})


ModuleIndex = Mapping[tuple[str, str], set[str]]


def external_rust(ref: Reference, name: str, modules: ModuleIndex) -> bool:
    first = name.split("::")[0]
    if first in RUST_EXTERNAL:
        return True
    return ref.kind == "imports" and first not in {"crate", "self", "super"} and ("rust", f"crate::{first}") not in modules


def external_python(ref: Reference, name: str, modules: ModuleIndex) -> bool:
    first = name.split(".")[0]
    known = any(language == "python" and module.split(".")[0] == first for language, module in modules)
    return first in PYTHON_EXTERNAL or (ref.kind == "imports" and bool(first) and not known)


EXTERNAL_RESOLVERS: dict[str, Callable[[Reference, str, ModuleIndex], bool]] = {
    "rust": external_rust, "python": external_python,
}


def external_name(ref: Reference, name: str, modules: ModuleIndex) -> bool:
    if resolver := EXTERNAL_RESOLVERS.get(ref.language):
        return resolver(ref, name, modules)
    if ref.language in ECMASCRIPT:
        return ref.kind == "imports" and not name.startswith((".", "/"))
    if ref.language in {"elm", "kotlin"}:
        return ref.kind == "imports" and bool(name)
    return ref.language == "bash" and name in SHELL_STATIC


def resource_records(resources: Mapping[str, list[Reference]]) -> list[dict[str, object]]:
    return [
        {
            "id": resource,
            "kind": "database_table_or_view",
            "path": declarations[0].path,
            "line": declarations[0].line,
            "locations": [{"path": ref.path, "line": ref.line} for ref in declarations],
        }
        for resource, declarations in sorted(resources.items())
    ]


def resolve_relationships(
    units: Sequence[Mapping[str, object]], references: Sequence[Reference], cargo_library: str | None,
) -> tuple[list[dict[str, object]], list[dict[str, object]], list[dict[str, object]]]:
    index = Relationships(units, references, cargo_library)
    edges: list[dict[str, object]] = []
    gaps: list[dict[str, object]] = []
    for ref in references:
        if ref.kind == "resource":
            continue
        targets, status = index.relationship(ref)
        if targets:
            edges.extend(ref.edge(target, status) for target in sorted(targets))
        else:
            edges.append(ref.edge(None, status))
            gaps.append({
                "path": ref.path, "line": ref.line, "stage": "resolution", "kind": ref.kind,
                "reason": "no uniquely evidenced static target", "expression": ref.expression,
            })
    return edges, resource_records(index.resources), gaps
