# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Partition SQLite and PostgreSQL migration syntax rejected by the generic grammar."""

from __future__ import annotations

import re
from collections.abc import Iterator, Sequence
from dataclasses import dataclass


SQL_TOKEN = re.compile(
    rb"(?P<comment>--[^\r\n]*|/\*.*?\*/)"
    rb"|(?P<quoted>\$(?P<dollar>[a-zA-Z_][a-zA-Z_0-9]*|)\$.*?\$(?P=dollar)\$"
    rb"|'(?:''|[^'])*'|\"(?:\"\"|[^\"])*\"|`(?:``|[^`])*`|\[[^]]*\])"
    rb"|[A-Za-z_][\w$]*|\d+(?:\.\d+)?|::|->>|->|<=|>=|<>|!=|\|\||[\xc2-\xf4][\x80-\xbf]+|[^\s]",
    re.S,
)
IDENTIFIER = re.compile(r"[A-Za-z_][\w$]*\Z")
CREATE_MODIFIERS = frozenset({"TEMP", "TEMPORARY", "OR", "REPLACE", "MATERIALIZED", "UNIQUE"})
DECLARATION_TYPES = frozenset({"TABLE", "VIEW", "TRIGGER", "INDEX", "FUNCTION", "TYPE", "SCHEMA"})
NON_TABLE = frozenset({"SELECT", "VALUES", "UPDATE", "DELETE", "INSERT", "DO", "OF", "SET"})


@dataclass(frozen=True)
class SqlToken:
    text: str
    start: int
    end: int

    @property
    def keyword(self) -> str:
        return self.text.upper()


@dataclass(frozen=True)
class SqlReference:
    kind: str
    name: str
    byte: int


def sql_tokens(content: bytes) -> list[SqlToken]:
    return [
        SqlToken(match[0].decode("utf-8"), match.start(), match.end())
        for match in SQL_TOKEN.finditer(content)
        if match["comment"] is None
    ]


def create_kind(words: Sequence[str]) -> tuple[str, int]:
    if not words or words[0] != "CREATE":
        return "", 0
    for index, word in enumerate(words[1:5], 1):
        if word not in CREATE_MODIFIERS:
            return (word, index) if word in DECLARATION_TYPES else ("", 0)
    return "", 0


def sql_statements(tokens: Sequence[SqlToken]) -> Iterator[Sequence[SqlToken]]:
    start, parentheses, body_depth, case_depth = 0, 0, 0, 0
    words = [token.keyword for token in tokens]
    for index, word in enumerate(words):
        parentheses += (word == "(") - (word == ")")
        case_depth += word == "CASE"
        if word == "END" and case_depth:
            case_depth -= 1
        elif word in {"BEGIN", "END"} and create_kind(words[start:start + 5])[0] == "TRIGGER":
            body_depth += (word == "BEGIN") - (word == "END")
        if word == ";" and parentheses == body_depth == 0:
            yield tokens[start:index + 1]
            start, case_depth = index + 1, 0
    if start < len(tokens):
        yield tokens[start:]


def identifier(token: str) -> str | None:
    if token.startswith(('"', "`", "[")):
        return token[1:-1]
    return token.lower() if IDENTIFIER.fullmatch(token) and token.upper() not in NON_TABLE else None


def object_name(lexemes: Sequence[SqlToken], index: int) -> tuple[str, int] | None:
    if index + 2 < len(lexemes) and [token.keyword for token in lexemes[index:index + 3]] == ["IF", "NOT", "EXISTS"]:
        index += 3
    if index >= len(lexemes) or (name := identifier(lexemes[index].text)) is None:
        return None
    if index + 2 < len(lexemes) and lexemes[index + 1].text == ".":
        if child := identifier(lexemes[index + 2].text):
            name = f"{name}.{child}"
    return name, lexemes[index].start


def clause_kind(words: Sequence[str], index: int, create: str) -> str | None:
    word = words[index]
    previous = words[index - 1] if index else ""
    if word == "FROM":
        return "writes" if previous == "DELETE" else "reads"
    if word == "INTO" or (word == "UPDATE" and previous not in {"AFTER", "BEFORE", "ON", "OR", "DO"}):
        return "writes"
    if word in {"REFERENCES", "TABLE"} and (word == "REFERENCES" or previous in {"ALTER", "DROP"}):
        return "schema_references"
    if word == "ON" and create in {"TRIGGER", "INDEX"} and words.count("ON") == 1:
        return "schema_references"
    return "reads" if word == "JOIN" else None


def cte_names(words: Sequence[str], lexemes: Sequence[SqlToken]) -> set[str]:
    if "WITH" not in words:
        return set()
    return {
        name for index in range(len(lexemes) - 2)
        if words[index + 1:index + 3] == ["AS", "("] and (name := identifier(lexemes[index].text)) is not None
    }


def sql_resource_references(lexemes: Sequence[SqlToken]) -> list[SqlReference]:
    words = [token.keyword for token in lexemes]
    create, offset = create_kind(words)
    aliases = cte_names(words, lexemes)
    references: list[SqlReference] = []
    if create in {"TABLE", "VIEW"} and (declaration := object_name(lexemes, offset + 1)):
        references.append(SqlReference("resource", *declaration))
    for index, word in enumerate(words):
        kind = clause_kind(words, index, create)
        value = object_name(lexemes, index + 1) if kind else None
        if kind and value and value[0] not in aliases:
            references.append(SqlReference(kind, *value))
        if word.startswith("$$") or (word.startswith("$") and "\n" in word):
            references.append(SqlReference("state_unknown", "SQL procedural body", lexemes[index].start))
    return references


def sql_name(lexemes: Sequence[SqlToken]) -> str:
    words = [token.keyword for token in lexemes]
    kind, offset = create_kind(words)
    if kind and (name := object_name(lexemes, offset + 1)):
        return f"{kind.lower()}:{name[0]}"
    return words[0].lower()


def sql_control(tokens: Sequence[SqlToken]) -> tuple[int, int]:
    decisions, nesting, depth = 0, 0, 0
    for token in tokens:
        decisions += token.keyword == "WHEN"
        depth += token.keyword == "CASE"
        if token.keyword == "END":
            depth = max(0, depth - 1)
        nesting = max(nesting, depth)
    return decisions, nesting
