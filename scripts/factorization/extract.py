# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary factorization-index: serialize language-neutral parser evidence for the analysis commands
"""Parse first-party sources and assign each syntax token one physical owner."""

from __future__ import annotations

import re
import tomllib
from bisect import bisect_right
from collections import Counter
from dataclasses import dataclass, field, replace
from functools import cached_property
from pathlib import Path, PurePosixPath
from typing import Mapping, Sequence

from tree_sitter import Node
from tree_sitter_language_pack import get_parser

from .extract_cohesion import instance_cohesion
from .extract_language import GRAMMARS, OPAQUE_TOKENS, Grammar, is_comment
from .extract_relationships import Reference, node_references, resolve_relationships
from .extract_repair import Overlay, Repair, parser_overlay
from .extract_sql import sql_control, sql_name, sql_resource_references, sql_statements, sql_tokens


@dataclass(frozen=True)
class Document:
    path: str
    language: str
    corpus: str
    content: bytes
    overlay: Overlay | None = None

    @cached_property
    def newline_offsets(self) -> list[int]:
        return [match.start() for match in re.finditer(b"\n", self.content)]

    def text(self, node: Node) -> str:
        start, end = self.span(node)
        return self.content[start:end].decode("utf-8")

    def span(self, node: Node) -> tuple[int, int]:
        if self.overlay is None:
            return node.start_byte, node.end_byte
        return self.overlay.original_byte(node.start_byte), self.overlay.original_byte(node.end_byte)

    def line_at(self, byte: int) -> int:
        return bisect_right(self.newline_offsets, byte - 1) + 1


@dataclass
class Unit:
    id: str
    document: Document
    node: Node
    kind: str
    symbol: str
    parent: Unit | None
    corpus: str
    decisions: int | None
    nesting: int | None
    tokens: list[str] = field(default_factory=list)
    owned_spans: list[list[int]] = field(default_factory=list)
    dialect_span: tuple[int, int] | None = None

    def record(self) -> dict[str, object]:
        start, end = self.dialect_span or self.document.span(self.node)
        cohesion_type, instance_fields = instance_cohesion(self.document, self.node, self.kind, self.parent)
        return {
            "id": self.id,
            "path": self.document.path,
            "language": self.document.language,
            "kind": self.kind,
            "symbol": self.symbol,
            "parent": self.parent.id if self.parent else None,
            "module": PurePosixPath(self.document.path).parent.as_posix(),
            "line": self.document.line_at(start),
            "end_line": self.document.line_at(end),
            "start_byte": start,
            "end_byte": end,
            "tokens": self.tokens,
            "mass": len(self.tokens),
            "owned_spans": self.owned_spans,
            "decisions": self.decisions,
            "nesting": self.nesting,
            "corpus": self.corpus,
            "cohesion_type": cohesion_type,
            "instance_fields": instance_fields,
        }

    def add_token(self, node: Node) -> None:
        start, end = self.document.span(node)
        if end > start:
            self.tokens.append(self.document.text(node))
            self.owned_spans.append([start, end])

    def observe_control(self, node: Node, syntax: Grammar, depth: int) -> int:
        inside = depth + (node.type in syntax.nesting)
        if self.decisions is not None and syntax.decisions and node.type in syntax.decisions:
            self.decisions += 1
        if self.nesting is not None:
            self.nesting = max(self.nesting, inside)
        return inside


NAME_NODES = frozenset({
    "identifier", "simple_identifier", "type_identifier", "lower_case_identifier",
    "upper_case_identifier", "lower_pattern", "dotted_key", "bare_key", "quoted_key",
    "tag_name", "Name", "selectors", "variable_declaration", "object_reference",
})


def declaration_name(document: Document, node: Node, kind: str) -> str:
    for key in ("name", "key", "as", "type", "functionDeclarationLeft"):
        named = node.child_by_field_name(key)
        if named is not None:
            return document.text(named.named_children[0] if key == "functionDeclarationLeft" else named)
    for child in node.named_children:
        if child.type in NAME_NODES:
            return document.text(child)
        if child.type in {"start_tag", "self_closing_tag", "STag", "EmptyElemTag"}:
            return document.text(child.named_children[0]) if child.named_children else kind
    return kind


def source_corpus(document: Document, node: Node, owner: Unit | None) -> str:
    default = owner.corpus if owner else document.corpus
    if default == "test" or document.language not in {"rust", "kotlin"}:
        return default
    previous = node.prev_named_sibling
    while previous is not None and previous.type == "attribute_item":
        attribute = "".join(document.text(previous).split())
        if attribute in {"#[cfg(test)]", "#[test]", "#[tokio::test]", "#[rstest]"}:
            return "test"
        previous = previous.prev_named_sibling
    return default


@dataclass
class SourceExtraction:
    document: Document
    syntax: Grammar
    units: list[Unit] = field(default_factory=list)
    references: list[Reference] = field(default_factory=list)
    issues: list[dict[str, object]] = field(default_factory=list)
    identities: Counter[tuple[str | None, str, str]] = field(default_factory=Counter)

    def make_unit(self, node: Node, kind: str, parent: Unit | None, name: str | None = None) -> Unit:
        name = name or (declaration_name(self.document, node, kind) if parent is not None else self.document.path)
        parent_id = parent.id if parent is not None else None
        key = (parent_id, kind, name)
        self.identities[key] += 1
        ordinal = self.identities[key]
        base = f"{parent_id}/{kind}:{name}" if parent_id else f"{self.document.path}#file"
        identity = f"{base}@{ordinal}" if ordinal > 1 else base
        nested = parent is not None and parent.kind != "file"
        symbol = f"{parent.symbol}::{name}" if nested else name
        control = 0 if self.syntax.decisions is not None else None
        unit = Unit(identity, self.document, node, kind, symbol, parent, source_corpus(self.document, node, parent), control, control)
        self.units.append(unit)
        return unit

    def visit(self, node: Node, owner: Unit, depth: int) -> None:
        if is_comment(node.type):
            return
        kind = self.syntax.declarations.get(node.type)
        if kind and node.id != owner.node.id:
            owner, depth = self.make_unit(node, kind, owner), 0
        if node.is_error or node.is_missing:
            start, end = self.document.span(node)
            self.issues.append({
                "path": self.document.path,
                "line": self.document.line_at(start),
                "stage": "extraction",
                "reason": "missing syntax node" if node.is_missing else "unparsed syntax fragment",
                "syntax": node.type,
                "start_byte": start,
                "end_byte": end,
            })
        depth = owner.observe_control(node, self.syntax, depth)
        self.references.extend(node_references(self.document, node, owner.id))
        if not node.children or (node.type in OPAQUE_TOKENS and not node.has_error):
            self.add_physical_token(owner, node)
            return
        for child in node.children:
            self.visit(child, owner, depth)

    def add_physical_token(self, owner: Unit, node: Node) -> None:
        overlay = self.document.overlay
        marker = overlay.markers.get(node.start_byte) if overlay is not None else None
        if marker:
            self.record_marker(owner, marker)
        else:
            owner.add_token(node)

    def record_marker(self, owner: Unit, marker: Repair) -> None:
        for start, end in marker.tokens:
            owner.tokens.append(self.document.content[start:end].decode("utf-8"))
            owner.owned_spans.append([start, end])
        if marker.dependency:
            document = self.document
            self.references.append(Reference(
                owner.id, document.path, document.language, document.line_at(marker.start), marker.start,
                "type_uses", marker.dependency,
            ))


def parse_document(document: Document) -> SourceExtraction:
    parser = get_parser(document.language)
    root = parser.parse(document.content).root_node
    if root.has_error and (overlay := parser_overlay(document.language, document.content)):
        root = parser.parse(overlay.content).root_node
        document = replace(document, overlay=overlay)
    parsed = SourceExtraction(document, GRAMMARS[document.language])
    owner = parsed.make_unit(root, "file", None)
    if document.language == "sql" and root.has_error:
        parse_sql_dialect(parsed, owner)
    else:
        parsed.visit(root, owner, 0)
    return parsed


def parse_sql_dialect(parsed: SourceExtraction, file: Unit) -> None:
    document = parsed.document
    for statement in sql_statements(sql_tokens(document.content)):
        unit = parsed.make_unit(file.node, "statement", file, sql_name(statement))
        unit.dialect_span = (statement[0].start, statement[-1].end)
        unit.tokens = [token.text for token in statement]
        unit.owned_spans = [[token.start, token.end] for token in statement]
        unit.decisions, unit.nesting = sql_control(statement)
        parsed.references.extend(
            Reference(unit.id, document.path, document.language, document.line_at(ref.byte), ref.byte, ref.kind, ref.name)
            for ref in sql_resource_references(statement)
        )


def cargo_library_name(root: Path) -> str | None:
    try:
        with (root / "Cargo.toml").open("rb") as handle:
            cargo = tomllib.load(handle)
    except (FileNotFoundError, tomllib.TOMLDecodeError):
        return None
    name = cargo.get("lib", {}).get("name") or cargo.get("package", {}).get("name")
    return name.replace("-", "_") if isinstance(name, str) else None


def extract(root: Path, inventory: Sequence[Mapping[str, object]]) -> dict[str, list[dict[str, object]]]:
    units: list[dict[str, object]] = []
    references: list[Reference] = []
    issues: list[dict[str, object]] = []
    for item in sorted(inventory, key=lambda entry: str(entry["path"])):
        if item["disposition"] != "analyzed":
            continue
        path, language = str(item["path"]), str(item["language"])
        try:
            if language not in GRAMMARS:
                raise LookupError(f"no adapter for {language}")
            document = Document(path, language, str(item["corpus"]), (root / path).read_bytes())
            document.content.decode("utf-8")
            parsed = parse_document(document)
        except (OSError, LookupError, UnicodeError) as error:
            issues.append({"path": path, "stage": "extraction", "reason": str(error)})
            continue
        units.extend(unit.record() for unit in parsed.units)
        references.extend(parsed.references)
        issues.extend(parsed.issues)
    edges, resources, gaps = resolve_relationships(units, references, cargo_library_name(root))
    return {"units": units, "edges": edges, "resources": resources, "issues": issues + gaps}
