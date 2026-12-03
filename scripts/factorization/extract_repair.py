# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Project narrow grammar workarounds back to unchanged physical source."""

from __future__ import annotations

import re
from bisect import bisect_right
from dataclasses import dataclass


@dataclass(frozen=True)
class Repair:
    start: int
    end: int
    parser_bytes: bytes
    tokens: tuple[tuple[int, int], ...] = ()
    dependency: str | None = None


@dataclass(frozen=True)
class ProjectedRepair:
    repair: Repair
    start: int
    end: int

    def original_byte(self, offset: int) -> int:
        return self.repair.start + min(offset - self.start, self.repair.end - self.repair.start) + max(0, offset - self.end)


class Overlay:
    def __init__(self, original: bytes, repairs: list[Repair]) -> None:
        source = bytearray()
        offset = 0
        self.regions: list[ProjectedRepair] = []
        self.markers: dict[int, Repair] = {}
        for repair in repairs:
            source.extend(original[offset:repair.start])
            current = len(source)
            source.extend(repair.parser_bytes)
            self.regions.append(ProjectedRepair(repair, current, len(source)))
            if repair.tokens:
                self.markers[current] = repair
            offset = repair.end
        source.extend(original[offset:])
        self.starts = [region.start for region in self.regions]
        self.content = bytes(source)

    def original_byte(self, offset: int) -> int:
        region = bisect_right(self.starts, offset) - 1
        return self.regions[region].original_byte(offset) if region >= 0 else offset


ELM_LAYOUT = re.compile(
    rb"(?P<skip>--[^\n]*|\{-.*?-\}|\"\"\".*?\"\"\"|\"(?:\\.|[^\"\\])*\"|'(?:\\.|[^'\\\n])')"
    rb"|\bcase\b|\bof\b|[()\[\]{}]",
    re.S,
)
DELIMITERS = {b")": b"(", b"]": b"[", b"}": b"{"}


@dataclass
class ElmDelimiter:
    opener: bytes
    case_start: int | None = None
    of_position: int | None = None

    def case_layout(self, word: bytes, position: int) -> None:
        if word == b"case":
            self.case_start, self.of_position = position, None
        elif self.case_start is not None:
            self.of_position = position

    def closing_repair(self, content: bytes, position: int) -> Repair | None:
        if self.case_start is None or self.of_position is None:
            return None
        line = content.rfind(b"\n", 0, position) + 1
        if self.of_position >= line or not content[line:position].strip():
            return None
        case_line = content.rfind(b"\n", 0, self.case_start) + 1
        before_case = content[case_line:self.case_start]
        indent = before_case[:len(before_case) - len(before_case.lstrip(b" "))]
        return Repair(position, position, b"\n" + indent)


def elm_repairs(content: bytes) -> list[Repair]:
    stack: list[ElmDelimiter] = []
    repairs: list[Repair] = []
    for match in ELM_LAYOUT.finditer(content):
        word = match[0]
        if word in DELIMITERS.values():
            stack.append(ElmDelimiter(word))
        elif stack and DELIMITERS.get(word) == stack[-1].opener:
            delimiter = stack.pop()
            if repair := delimiter.closing_repair(content, match.start()):
                repairs.append(repair)
        elif stack and word in {b"case", b"of"}:
            stack[-1].case_layout(word, match.start())
    return repairs


TS_IMPORT_TYPE = re.compile(
    rb"\b(import)\s*(\()\s*('(?:\\.|[^'\\])*'|\"(?:\\.|[^\"\\])*\")\s*(\))\s*(\.)\s*([A-Za-z_$][\w$]*)\s*(?=\[\s*\])",
)


def typescript_repairs(content: bytes) -> list[Repair]:
    repairs: list[Repair] = []
    for match in TS_IMPORT_TYPE.finditer(content):
        package, symbol = match[3][1:-1].decode(), match[6].decode()
        marker = match[6].ljust(len(match[0]), b" ")
        repairs.append(Repair(match.start(), match.end(), marker, tuple(match.regs[1:]), f"{package}#{symbol}"))
    return repairs


REPAIR_EXTRACTORS = {"elm": elm_repairs, "typescript": typescript_repairs, "tsx": typescript_repairs}


def parser_overlay(language: str, content: bytes) -> Overlay | None:
    extractor = REPAIR_EXTRACTORS.get(language)
    repairs = extractor(content) if extractor else []
    return Overlay(content, repairs) if repairs else None
