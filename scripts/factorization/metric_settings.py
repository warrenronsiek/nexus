# @feature complexity-analysis
# @spec docs/features/complexity-analysis.md
# @boundary Reads structured metric settings from TOML.
"""Resolve the settings shared by the integrity check and metric execution."""


def settings_table(settings: dict, name: str) -> dict:
    table = settings.get(name, {})
    if not isinstance(table, dict):
        raise ValueError(f"{name} must be a table in factorization-analysis.toml")
    return table


def integer_setting(name: str, value: object, minimum: int, maximum: int | None = None) -> int:
    if type(value) is not int or value < minimum or (maximum is not None and value > maximum):
        range_text = f"between {minimum} and {maximum}" if maximum is not None else f"at least {minimum}"
        raise ValueError(f"{name} must be an integer {range_text}")
    return value


def clone_minimum(settings: dict) -> int:
    config = settings_table(settings, "clones")
    return integer_setting("clones.minimum_tokens", config.get("minimum_tokens", 48), 1)


def compression_settings(settings: dict) -> tuple[int, int]:
    config = settings_table(settings, "compression")
    return (
        integer_setting("compression.level", config.get("level", 6), 0, 9),
        integer_setting("compression.minimum_payload_bytes", config.get("minimum_payload_bytes", 64), 1),
    )
