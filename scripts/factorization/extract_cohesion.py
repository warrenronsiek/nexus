# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Collect explicit receiver-field facts for class and implementation cohesion."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass
import re
from typing import Protocol

from tree_sitter import Node

from .extract_relationships import Source, field_text


class Owner(Protocol):
    id: str
    kind: str
    node: Node


NESTED = {"function_item", "function_definition", "class_definition", "closure_expression", "lambda"}
RUST_RECEIVER_WRAPPERS = {"parenthesized_expression", "reference_expression", "unary_expression"}
PYTHON_NON_INSTANCE = {"staticmethod", "classmethod"}
PYTHON_KNOWN_DECORATORS = {"property", "cached_property", "abstractmethod", "setter", "getter", "deleter"}


def descendants(node: Node) -> Iterator[Node]:
    # Nested declarations have independent method/closure ownership.
    pending = list(reversed(node.named_children))
    while pending:
        child = pending.pop()
        if child.type not in NESTED:
            yield child
            pending.extend(reversed(child.named_children))


def is_direct_call(node: Node) -> bool:
    parent = node.parent
    candidate = node
    if parent is not None and parent.type == "generic_function":
        candidate, parent = parent, parent.parent
    return parent is not None and parent.type in {"call", "call_expression"} and (
        parent.child_by_field_name("function") == candidate
    )


def rust_receiver(node: Node) -> bool:
    parameters = node.child_by_field_name("parameters")
    if parameters is None:
        return False
    for parameter in parameters.named_children:
        pattern = parameter.child_by_field_name("pattern")
        if parameter.type == "self_parameter" or (pattern is not None and pattern.type == "self"):
            return True
    return False


def rust_direct_receiver(node: Node | None) -> bool:
    while node is not None and node.type in RUST_RECEIVER_WRAPPERS:
        children = [child for child in node.named_children if child.type not in {"mutable_specifier", "lifetime"}]
        node = children[0] if len(children) == 1 else None
    return node is not None and node.type == "self"


def rust_field(source: Source, node: Node) -> str | None:
    if node.type == "field_expression" and rust_direct_receiver(node.child_by_field_name("value")) and not is_direct_call(node):
        return field_text(source, node, "field")
    return None


def rust_fields(source: Source, node: Node) -> list[str] | None:
    body = node.child_by_field_name("body")
    if body is None or body.has_error:
        return None
    fields = set()
    for child in descendants(body):
        if child.type == "macro_invocation" and re.search(r"\bself\b", source.text(child)):
            return None  # Macro token trees do not establish evaluated field expressions.
        if name := rust_field(source, child):
            fields.add(name)
    return sorted(fields)


def python_decorators(source: Source, node: Node) -> set[str]:
    parent = node.parent
    if parent is None or parent.type != "decorated_definition":
        return set()
    return {source.text(child)[1:].strip().rsplit(".", 1)[-1] for child in parent.named_children
            if child.type == "decorator"}


def python_receiver(source: Source, node: Node) -> str | None:
    parameters = node.child_by_field_name("parameters")
    if parameters is None or not parameters.named_children:
        return None
    first = parameters.named_children[0]
    if first.type == "typed_parameter" and first.named_children:
        first = first.named_children[0]
    return source.text(first) if first.type == "identifier" else None


def python_fields(source: Source, node: Node, receiver: str) -> list[str] | None:
    body = node.child_by_field_name("body")
    if body is None or body.has_error:
        return None
    return sorted({attribute for child in descendants(body) if child.type == "attribute" and
                   field_text(source, child, "object") == receiver and not is_direct_call(child) and
                   (attribute := field_text(source, child, "attribute"))})


def python_cohesion(source: Source, node: Node, owner: Owner) -> tuple[str | None, list[str] | None]:
    decorations = python_decorators(source, node)
    receiver = python_receiver(source, node)
    if decorations & PYTHON_NON_INSTANCE or receiver is None:
        return None, None
    if decorations - PYTHON_KNOWN_DECORATORS:
        return owner.id, None
    return owner.id, python_fields(source, node, receiver)


@dataclass(frozen=True)
class ReceiverMethod:
    source: Source
    node: Node
    owner: Owner

    def fields(self) -> tuple[str | None, list[str] | None]:
        if self.source.language == "rust" and self.owner.node.type == "impl_item":
            return (self.owner.id, rust_fields(self.source, self.node)) if rust_receiver(self.node) else (None, None)
        if self.source.language == "python" and self.owner.node.type == "class_definition":
            return python_cohesion(self.source, self.node, self.owner)
        if self.owner.node.type in {"class_declaration", "object_declaration"}:
            return self.owner.id, None
        return None, None


def instance_cohesion(source: Source, node: Node, kind: str, owner: Owner | None) -> tuple[str | None, list[str] | None]:
    if owner is None or kind not in {"function", "method"}:
        return None, None
    return ReceiverMethod(source, node, owner).fields()
