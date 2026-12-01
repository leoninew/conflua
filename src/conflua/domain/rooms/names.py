from conflua.domain.rooms.text import validate_nul_free_text

DEFAULT_SESSION_NAME_MAX_LENGTH = 40
DEFAULT_NAME_MAX_LENGTH = DEFAULT_SESSION_NAME_MAX_LENGTH


def validate_member_name(value: str) -> str:
    normalized = validate_nul_free_text(value).strip()
    if not 1 <= len(normalized) <= 80:
        raise ValueError("Member name must contain between 1 and 80 characters")
    if any(character.isspace() for character in normalized):
        raise ValueError("Member name cannot contain whitespace")
    return normalized


def truncate_name(value: str, max_length: int = DEFAULT_NAME_MAX_LENGTH) -> str:
    normalized = value.strip()
    return f"{normalized[:max_length]}…" if len(normalized) > max_length else normalized


def format_member_reference(
    name: str, member_id: str, *, max_length: int = DEFAULT_NAME_MAX_LENGTH
) -> str:
    normalized = truncate_name("".join(name.split()), max_length)
    return f"{normalized}（{member_id}）"
