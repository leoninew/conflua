from pydantic import TypeAdapter

from conflua.domain.rooms.text import NulFreeText


def test_nul_free_text_preserves_unicode_and_message_line_breaks() -> None:
    content = "  第一行\n第二行 🌱  "
    assert TypeAdapter(NulFreeText).validate_python(content) == content
