# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
"""Versioned grammar mappings for the Factorization source index."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Grammar:
    declarations: dict[str, str]
    decisions: frozenset[str] | None = None
    nesting: frozenset[str] = frozenset()


def grammar(declarations: dict[str, str], decisions: str = "", nesting: str = "") -> Grammar:
    return Grammar(
        declarations,
        frozenset(decisions.split()) if decisions else None,
        frozenset((nesting or decisions).split()),
    )


JS_DECLARATIONS = {
    "class_declaration": "type", "function_declaration": "function",
    "generator_function_declaration": "function", "method_definition": "method",
    "arrow_function": "closure", "function_expression": "closure",
    "generator_function": "closure", "interface_declaration": "type",
    "type_alias_declaration": "type", "enum_declaration": "type",
    "internal_module": "module", "variable_declarator": "binding",
}
JS_CONTROL = (
    "if_statement for_statement for_in_statement while_statement do_statement "
    "switch_case catch_clause ternary_expression"
)
JS_NESTING = (
    "if_statement for_statement for_in_statement while_statement do_statement "
    "switch_statement catch_clause ternary_expression"
)
JAVASCRIPT = grammar(JS_DECLARATIONS, JS_CONTROL, JS_NESTING)

GRAMMARS = {
    "rust": grammar(
        {
            "function_item": "function", "function_signature_item": "method",
            "mod_item": "module", "struct_item": "type", "enum_item": "type",
            "union_item": "type", "type_item": "type", "trait_item": "type",
            "impl_item": "implementation", "const_item": "binding", "static_item": "binding",
            "macro_definition": "macro", "closure_expression": "closure",
        },
        "if_expression if_let_expression match_arm for_expression while_expression loop_expression",
        "if_expression if_let_expression match_expression for_expression while_expression loop_expression",
    ),
    "python": grammar(
        {"function_definition": "function", "class_definition": "type", "lambda": "closure"},
        "if_statement elif_clause for_statement while_statement except_clause case_clause "
        "conditional_expression for_in_clause if_clause boolean_operator",
        "if_statement elif_clause for_statement while_statement try_statement match_statement "
        "conditional_expression for_in_clause if_clause",
    ),
    "javascript": JAVASCRIPT,
    "typescript": JAVASCRIPT,
    "tsx": JAVASCRIPT,
    "elm": grammar(
        {"value_declaration": "binding", "type_declaration": "type", "type_alias_declaration": "type", "anonymous_function_expr": "closure"},
        "if_else_expr case_of_branch", "if_else_expr case_of_expr let_in_expr",
    ),
    "kotlin": grammar(
        {
            "class_declaration": "type", "object_declaration": "type", "function_declaration": "function",
            "secondary_constructor": "method", "property_declaration": "binding", "lambda_literal": "closure",
            "type_alias": "type",
        },
        "if_expression when_entry for_statement while_statement do_while_statement catch_block",
        "if_expression when_expression for_statement while_statement do_while_statement catch_block",
    ),
    "bash": grammar(
        {"function_definition": "function"},
        "if_statement elif_clause for_statement c_style_for_statement while_statement case_item",
        "if_statement elif_clause for_statement c_style_for_statement while_statement case_statement",
    ),
    "sql": grammar({"statement": "statement"}, "when_clause", "case"),
    "yaml": grammar({"block_mapping_pair": "declaration", "block_sequence_item": "declaration"}),
    "toml": grammar({"table": "section", "table_array_element": "section", "pair": "declaration"}),
    "json": grammar({"pair": "declaration"}),
    "dockerfile": grammar({"from_instruction": "stage"}),
    "html": grammar({"element": "element", "script_element": "element", "style_element": "element"}),
    "css": grammar({"rule_set": "rule", "media_statement": "rule", "keyframes_statement": "rule"}),
    "xml": grammar({"element": "element"}),
    "gitignore": grammar({}),
}

IMPORT_NODES = {
    "rust": frozenset({"use_declaration"}),
    "python": frozenset({"import_statement", "import_from_statement"}),
    "javascript": frozenset({"import_statement", "export_statement"}),
    "typescript": frozenset({"import_statement", "export_statement"}),
    "tsx": frozenset({"import_statement", "export_statement"}),
    "elm": frozenset({"import_clause"}),
    "kotlin": frozenset({"import_header", "import"}),
}

CALL_NODES = {
    "rust": "call_expression", "python": "call", "javascript": "call_expression",
    "typescript": "call_expression", "tsx": "call_expression", "elm": "function_call_expr",
    "kotlin": "call_expression", "bash": "command",
}

OPAQUE_TOKENS = frozenset({
    "raw_string_literal", "string_literal", "interpreted_string_literal", "character_literal",
    "char_literal", "string", "template_string", "line_comment", "block_comment",
    "comment", "multiline_comment", "documentation_comment", "shebang",
})


def is_comment(kind: str) -> bool:
    return "comment" in kind or kind in {"shebang", "hash_bang_line", "script_directive"}
